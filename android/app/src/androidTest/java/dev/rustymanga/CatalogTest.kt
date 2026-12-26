package dev.rustymanga

import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.lifecycle.ViewModelProvider
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Assume.assumeTrue
import org.junit.Rule
import org.junit.Test
import uniffi.rustymanga_mobile.CatalogChoice
import uniffi.rustymanga_mobile.CatalogTerm

class CatalogTest {
    @get:Rule val ui = createAndroidComposeRule<MainActivity>()

    @Test fun combineGenreAndTag() {
        assumeTrue(InstrumentationRegistry.getArguments().getString("catalog") == "yes")
        val m = ui.runOnIdle { ViewModelProvider(ui.activity)[MangaModel::class.java] }
        ui.waitUntil(20000) { m.shelf != null }
        ui.onNodeWithText("Каталог").performClick()
        ui.onNodeWithContentDescription("Фильтры").performClick()
        ui.waitUntil(25000) { m.catalogTerms != null }
        val genre = CatalogTerm("Боевик", false)
        val tag = CatalogTerm("ГГ имба", true)
        assertTrue(genre in m.catalogTerms.orEmpty())
        assertTrue(tag in m.catalogTerms.orEmpty())
        val field = ui.onNode(hasSetTextAction() and hasAnyAncestor(isDialog()))
        field.performTextInput("боев")
        ui.onNodeWithText(genre.name).performClick().assertIsOn()
        ui.activityRule.scenario.recreate()
        ui.waitUntil(10000) { ui.onAllNodesWithText("Жанры · 1").fetchSemanticsNodes().isNotEmpty() }
        ui.onNodeWithText("Теги").performClick()
        field.performTextInput("ггимба")
        val row = ui.onNodeWithText(tag.name)
        row.performClick().assertIsOn()
        row.performClick().assert(hasStateDescription("Исключено"))
        row.performClick().assertIsOff()
        row.performClick()
        ui.onNodeWithText("Применить · 2").performClick()
        ui.waitUntil(30000) { !m.searching }
        assertEquals(listOf(CatalogChoice(genre, false), CatalogChoice(tag, false)), m.choices)
        val first = m.results.first { it.site == "mangalib" }
        ui.runOnIdle { m.book(first) }
        ui.waitUntil(20000) { m.details != null }
        assertTrue(genre.name in m.details!!.genres)
        assertTrue(tag.name in m.details!!.tags)
        ui.onNodeWithText("Жанры").assertExists()
        ui.onNodeWithText("Теги").assertExists()
        val original = m.results
        val order = m.sort
        ui.onNodeWithText(tag.name).performScrollTo().performClick()
        ui.runOnIdle { assertEquals(listOf(CatalogChoice(tag, false)), m.choices) }
        ui.onNodeWithContentDescription("Вернуться к подборке").performClick()
        ui.runOnIdle {
            assertEquals(original, m.results)
            assertEquals(order, m.sort)
            assertEquals(2, m.choices.size)
        }
        ui.onNodeWithContentDescription("Фильтры").performClick()
        ui.onNodeWithText("Сбросить").performClick()
        ui.onNodeWithContentDescription("Закрыть фильтры").performClick()
        assertEquals(2, m.choices.size)
        ui.onNodeWithContentDescription("Фильтры").performClick()
        ui.onNodeWithText("Сбросить").performClick()
        ui.onNodeWithText("Применить").performClick()
        assertTrue(m.choices.isEmpty())
    }
}
