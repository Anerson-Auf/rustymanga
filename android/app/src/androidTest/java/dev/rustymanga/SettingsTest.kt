package dev.rustymanga

import android.os.Build
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.lifecycle.ViewModelProvider
import org.junit.Assert.*
import org.junit.Assume.assumeTrue
import org.junit.Rule
import org.junit.Test

class SettingsTest {
    @get:Rule val ui = createAndroidComposeRule<MainActivity>()

    @Test fun previousSettingsAndOverrides() {
        assertEquals(ReadingMode.Strip, ReadingMode.from(true, true))
        assertEquals(ReadingMode.Strip, ReadingMode.from(true, false))
        assertEquals(ReadingMode.Auto, ReadingMode.from(false, true))
        assertEquals(ReadingMode.Pages, ReadingMode.from(false, false))
        for (mode in ReadingMode.entries) {
            assertEquals(mode != ReadingMode.Pages, mode.continuous("Манхва"))
            assertEquals(mode == ReadingMode.Strip, mode.continuous("Манга"))
            assertEquals(mode == ReadingMode.Strip, mode.continuous(null))
            assertTrue(mode.continuous("Манга", true))
            assertFalse(mode.continuous("Манхва", false))
        }
    }

    @Test fun gesturePreferences() {
        assumeTrue(Build.MODEL.contains("sdk", true))
        val lib = Library(ui.activity.application)
        val key = "gesture-test-${java.util.UUID.randomUUID()}"
        val pref = "work:$key"
        try {
            assertNull(lib.options(key).gestures)
            for ((code, mode) in listOf(0 to GestureMode.Tap, 1 to null, 2 to GestureMode.Swipe, 8 to null)) {
                lib.prefs.put(pref, org.json.JSONObject().put("zones", code).put("note", "заметка"))
                assertEquals(mode, lib.options(key).gestures)
            }
            for (mode in GestureMode.entries + listOf(null)) {
                lib.save(key, lib.options(key).copy(gestures = mode))
                val saved = lib.options(key)
                assertEquals(mode, saved.gestures)
                assertEquals("заметка", saved.note)
            }
        } finally {
            lib.prefs.edit().remove(pref).apply()
        }
    }

    @Test fun defaultGesturesAndTitleOverride() {
        assumeTrue(Build.MODEL.contains("sdk", true))
        val m = ui.runOnIdle { ViewModelProvider(ui.activity)[MangaModel::class.java] }
        ui.waitUntil(20000) { m.shelf != null }
        val original = m.defaultGestures
        val book = uniffi.rustymanga_mobile.Title("mangalib", "test-gestures", "Тест жестов",
            null, null, "", "Манга", 2024, null)
        val dir = java.io.File(m.mangaApp.filesDir, "offline/" + java.util.UUID.randomUUID()).apply { mkdirs() }
        fun tap() = ui.onRoot().performTouchInput { click(center) }
        fun choose(label: Int) {
            ui.onNodeWithText(tr(R.string.gesture_controls)).performScrollTo().performClick()
            ui.onNodeWithText(tr(label)).performScrollTo().performClick()
        }
        fun setOverride(label: Int, expected: GestureMode?) {
            ui.onNodeWithContentDescription(tr(R.string.title_settings)).performClick()
            choose(label)
            ui.onNodeWithText(tr(R.string.save)).performClick()
            ui.waitUntil(8000) { m.library.options(book.key).gestures == expected }
            ui.onNodeWithContentDescription(tr(R.string.hide_controls)).performClick()
        }
        try {
            ui.onNodeWithContentDescription(tr(R.string.settings)).performClick()
            choose(R.string.tap_to_advance)
            assertEquals(GestureMode.Tap, Library(m.mangaApp).defaultGestures)
            ui.activityRule.scenario.recreate()
            ui.onNodeWithText(tr(R.string.tap_to_advance)).assertIsDisplayed()
            ui.onNodeWithContentDescription(tr(R.string.back)).performClick()
            val bmp = android.graphics.Bitmap.createBitmap(300, 400, android.graphics.Bitmap.Config.RGB_565)
            repeat(5) { i ->
                dir.resolve(i.toString()).outputStream().use { bmp.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, it) }
            }
            bmp.recycle()
            val chapter = uniffi.rustymanga_mobile.LocalChapter("1", "1", book.site, "Fox")
            ui.runOnIdle {
                m.stored = listOf(Saved(book, chapter, 1, dir, 5, 0))
                m.offline(book, uniffi.rustymanga_mobile.Mark(book, "1", "1", 0, false))
            }
            ui.waitUntil(15000) { ui.onAllNodesWithContentDescription(tr(R.string.page_description, 1)).fetchSemanticsNodes().isNotEmpty() }
            tap()
            ui.waitUntil(5000) { m.reading?.page == 1 }
            ui.onNodeWithContentDescription(tr(R.string.show_controls)).performClick()
            setOverride(R.string.gestures_only, GestureMode.Swipe)
            tap()
            ui.runOnIdle { assertEquals(1, m.reading?.page) }
            ui.onRoot().performTouchInput { swipeLeft() }
            ui.waitUntil(5000) { m.reading?.page == 2 }
            ui.onNodeWithContentDescription(tr(R.string.show_controls)).performClick()
            setOverride(R.string.edges_turn_center_opens_menu, GestureMode.Edges)
            tap()
            ui.onNodeWithContentDescription(tr(R.string.title_settings)).assertIsDisplayed()
            setOverride(R.string.follow_app, null)
            tap()
            ui.waitUntil(5000) { m.reading?.page == 3 }
            assertEquals(GestureMode.Tap, m.library.defaultGestures)
        } finally {
            ui.runOnIdle { m.closeBook(); m.chooseGestures(original) }
            m.library.prefs.edit().remove("work:${book.key}").apply()
            dir.deleteRecursively()
        }
    }

    @Test fun selectAndRestore() {
        assumeTrue(Build.MODEL.contains("sdk", true))
        val m = ui.runOnIdle { ViewModelProvider(ui.activity)[MangaModel::class.java] }
        ui.waitUntil(20000) { m.shelf != null }
        val original = m.readingMode
        fun saved(mode: ReadingMode) = ReadingMode.from(m.mangaApp.core.shelf().continuous,
            m.library.enabled("autoStrip", true)) == mode
        fun select(mode: ReadingMode) {
            val item = ui.onNodeWithTag("mode-${mode.name}")
            item.performClick().assertIsSelected()
            ui.waitUntil(8000) { saved(mode) }
            ui.runOnIdle { assertEquals(mode, m.readingMode) }
        }
        try {
            ui.onNodeWithContentDescription(tr(R.string.settings)).performClick()
            select(ReadingMode.Pages)
            select(ReadingMode.Strip)
            select(ReadingMode.Auto)
            ui.onNodeWithText(tr(R.string.auto_mode_help)).assertIsDisplayed()
            ui.activityRule.scenario.recreate()
            ui.onNodeWithTag("mode-Auto").assertIsSelected()
            ui.onNodeWithText(tr(R.string.gesture_controls)).performClick()
            ui.onNodeWithText(tr(R.string.gesture_help)).assertIsDisplayed()
            ui.onNodeWithText(tr(R.string.gesture_controls)).performClick()
            ui.onNodeWithText(tr(R.string.delete_finished_downloads)).performScrollTo().assertIsDisplayed()
            ui.onNodeWithContentDescription(tr(R.string.back)).performClick()
            ui.onNodeWithText(tr(R.string.home)).assertIsDisplayed()
        } finally {
            ui.runOnIdle { m.setReadingMode(original) }
            ui.waitUntil(8000) { saved(original) }
        }
    }
}
