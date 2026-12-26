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
