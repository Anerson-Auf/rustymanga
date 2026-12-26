package dev.rustymanga

import android.os.Build
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.lifecycle.ViewModelProvider
import org.junit.Assert.assertEquals
import org.junit.Assume.assumeTrue
import org.junit.Rule
import org.junit.Test

class LanguageTest {
    @get:Rule val ui = createAndroidComposeRule<MainActivity>()

    @Test fun switchAndRestore() {
        assumeTrue(Build.MODEL.contains("sdk", true))
        val m = ui.runOnIdle { ViewModelProvider(ui.activity)[MangaModel::class.java] }
        ui.waitUntil(20000) { m.shelf != null }
        val original = Languages.selected(m.mangaApp)
        val history = ui.runOnIdle { m.shelf!!.history.toList() }
        fun checkHistory() {
            ui.runOnIdle { assertEquals(history, m.shelf!!.history) }
            history.firstOrNull { it.number.isNotEmpty() }?.let { mark ->
                ui.onAllNodesWithText(mark.title.name).onFirst().assertIsDisplayed()
                ui.onNodeWithText(tr(R.string.reading_position, mark.number, mark.page + 1)).assertIsDisplayed()
            }
        }
        checkHistory()
        fun select(label: String, tag: String) {
            ui.onNodeWithTag("language").performScrollTo().performClick()
            ui.onNodeWithText(label).performScrollTo().performClick()
            ui.waitUntil(10000) { Languages.selected(m.mangaApp) == tag &&
                ui.onAllNodesWithTag("language").fetchSemanticsNodes().isNotEmpty() }
            ui.waitForIdle()
        }
        try {
            ui.onNodeWithContentDescription(tr(R.string.settings)).performClick()
            select("English", "en")
            ui.onNodeWithText("Language").assertIsDisplayed()
            ui.onNodeWithText("Sign in to sites").assertIsDisplayed()
            assertEquals("Chapter 17.5 · Page 7", tr(R.string.reading_position, "17.5", 7))
            assertEquals("Reading", libraryLabel("Читаю"))
            assertEquals("2 translations", Languages.resources.getQuantityString(R.plurals.translations, 2, 2))
            ui.activityRule.scenario.recreate()
            ui.onNodeWithText("English").assertIsDisplayed()
            select("Русский", "ru")
            ui.onNodeWithText("Язык").assertIsDisplayed()
            ui.onNodeWithText("Вход на сайтах").assertIsDisplayed()
            assertEquals("Глава 17.5 · Стр. 7", tr(R.string.reading_position, "17.5", 7))
            assertEquals("Читаю", libraryLabel("Читаю"))
            assertEquals("2 перевода", Languages.resources.getQuantityString(R.plurals.translations, 2, 2))
            assertEquals("5 переводов", Languages.resources.getQuantityString(R.plurals.translations, 5, 5))
            select("Как в системе", "")
            ui.activityRule.scenario.recreate()
            ui.onNodeWithText(tr(R.string.system_default)).assertIsDisplayed()
            ui.onNodeWithContentDescription(tr(R.string.back)).performClick()
            ui.onNodeWithText(tr(R.string.home)).assertIsDisplayed()
            checkHistory()
        } finally {
            ui.runOnIdle { Languages.select(ui.activity, original) }
        }
    }
}
