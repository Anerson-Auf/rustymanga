package dev.rustymanga

import androidx.compose.ui.graphics.asAndroidBitmap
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

    private fun capture(name: String, dialog: Boolean = false) {
        if (InstrumentationRegistry.getArguments().getString("captures") != "yes") return
        val node = if (dialog) ui.onNode(isDialog()) else ui.onRoot()
        val image = node.captureToImage().asAndroidBitmap()
        ui.activity.cacheDir.resolve("$name.png").outputStream().use {
            image.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, it)
        }
    }

    @Test fun independentLibrarySearch() {
        val m = ui.runOnIdle { ViewModelProvider(ui.activity)[MangaModel::class.java] }
        ui.waitUntil(35000) { m.shelf != null && !m.searching }
        val catalog = uniffi.rustymanga_mobile.Title("mangalib", "catalog", "Находка", null, null, "", null, null, null)
        fun work(name: String, english: String) = uniffi.rustymanga_mobile.WorkInfo(
            catalog.copy(slug = english, name = name, english = english), emptyList(), "Прочитано",
            emptyList(), false, emptyList(), 0, emptyList(), 0f, 0L, null, null, false, false)
        val choice = CatalogChoice(CatalogTerm("Боевик", false), false)
        val results = listOf(catalog)
        ui.runOnIdle {
            m.shelf = m.shelf!!.copy(works = listOf(work("Луна", "Moon"), work("Солнце", "Sun")))
            m.navigate(Section.Browse)
            m.query = "Наход"
            m.sort = 1
            m.hideRead = true
            m.flexible = true
            m.choices = listOf(choice)
            m.results = results
        }
        ui.onNodeWithText(catalog.name).assertIsDisplayed()
        ui.onNodeWithText(tr(R.string.my_library)).performClick()
        ui.onNodeWithText("Луна").assertIsDisplayed()
        ui.onNodeWithText("Солнце").assertIsDisplayed()
        ui.onNodeWithText(tr(R.string.search_library)).assertIsDisplayed()
        ui.onNode(hasSetTextAction()).performTextInput("moon")
        ui.onNode(hasSetTextAction()).performImeAction()
        ui.onNodeWithText("Луна").assertIsDisplayed()
        ui.onNodeWithText("Солнце").assertDoesNotExist()
        capture("library-search")
        ui.onNodeWithText(tr(R.string.interests)).performClick()
        ui.onNodeWithText(tr(R.string.interest_search)).assertIsDisplayed()
        ui.waitUntil(10000) { m.interests.profile != null }
        val rated = requireNotNull(m.interests.profile).rated
        ui.onNodeWithText(if (rated == 0) tr(R.string.interest_none) else tr(R.string.interest_count, rated)).assertIsDisplayed()
        ui.onNodeWithText(libraryLabel("Все")).performClick()
        ui.onNodeWithText("moon").assertIsDisplayed()
        ui.onNodeWithText(tr(R.string.catalog)).performClick()
        ui.onNodeWithText(catalog.name).assertIsDisplayed()
        ui.onNodeWithText("Наход").assertIsDisplayed()
        ui.runOnIdle {
            assertSame(results, m.results)
            assertEquals(listOf(choice), m.choices)
            assertTrue(m.hideRead && m.flexible)
            assertEquals(1, m.sort)
        }
        ui.onNodeWithText(tr(R.string.my_library)).performClick()
        ui.onNodeWithText("moon").assertIsDisplayed()
        ui.onNodeWithText("Солнце").assertDoesNotExist()
    }

    @Test fun combineGenreAndTag() {
        assumeTrue(InstrumentationRegistry.getArguments().getString("catalog") == "yes")
        val m = ui.runOnIdle { ViewModelProvider(ui.activity)[MangaModel::class.java] }
        ui.waitUntil(20000) { m.shelf != null }
        ui.onNodeWithText(tr(R.string.catalog)).performClick()
        ui.onNodeWithContentDescription(tr(R.string.filters)).performClick()
        ui.onNodeWithText(tr(R.string.strict_mode)).assertIsSelected()
        ui.onNodeWithText(tr(R.string.flexible_mode)).performClick().assertIsSelected()
        ui.onNodeWithText(tr(R.string.strict_mode)).performClick().assertIsSelected()
        ui.waitUntil(30000) { m.catalogTerms != null }
        val genre = CatalogTerm("Боевик", false)
        val tag = CatalogTerm("ГГ имба", true)
        assertTrue(genre in m.catalogTerms.orEmpty())
        assertTrue(tag in m.catalogTerms.orEmpty())
        assertTrue("mangalib" in m.termSites[genre].orEmpty())
        assertTrue("mangalib" in m.termSites[tag].orEmpty())
        capture("catalog-filters", dialog = true)
        val field = ui.onNode(hasSetTextAction() and hasAnyAncestor(isDialog()))
        field.performTextInput("боев")
        ui.onNodeWithText(genre.name).performClick().assertIsOn()
        ui.activityRule.scenario.recreate()
        ui.waitUntil(10000) { ui.onAllNodesWithText(tr(R.string.genres) + " · 1").fetchSemanticsNodes().isNotEmpty() }
        ui.onNodeWithText(tr(R.string.tags)).performClick()
        field.performTextInput("ггимба")
        val row = ui.onNodeWithText(tag.name)
        row.performClick().assertIsOn()
        row.performClick().assert(hasStateDescription(tr(R.string.excluded)))
        row.performClick().assertIsOff()
        row.performClick()
        ui.onNodeWithText(tr(R.string.apply_count, 2)).performClick()
        ui.waitUntil(70000) { !m.searching }
        val filters = listOf(CatalogChoice(genre, false), CatalogChoice(tag, false))
        assertEquals(filters, m.choices)
        ui.onNodeWithContentDescription(tr(R.string.sort_order)).performClick()
        ui.onNodeWithText(tr(R.string.sort_updated)).performClick()
        ui.waitUntil(70000) { !m.searching }
        assertEquals(1, m.sort)
        assertEquals(filters, m.choices)
        ui.onNodeWithText(tr(R.string.sort_updated)).assertIsDisplayed()
        assertTrue(m.skipped.isEmpty())
        capture("catalog-strict")
        val first = m.results.first { it.site == "mangalib" }
        ui.runOnIdle { m.book(first) }
        ui.waitUntil(20000) { m.details != null }
        assertTrue(genre.name in m.details!!.genres)
        assertTrue(tag.name in m.details!!.tags)
        ui.onNodeWithText(tr(R.string.genres)).assertExists()
        ui.onNodeWithText(tr(R.string.tags)).assertExists()
        val original = m.results
        val order = m.sort
        ui.onNodeWithText(tag.name).performScrollTo().performClick()
        ui.runOnIdle { assertEquals(listOf(CatalogChoice(tag, false)), m.choices) }
        ui.onNodeWithContentDescription(tr(R.string.back_to_results)).performClick()
        ui.runOnIdle {
            assertEquals(original, m.results)
            assertEquals(order, m.sort)
            assertEquals(2, m.choices.size)
        }
        ui.onNodeWithContentDescription(tr(R.string.filters)).performClick()
        ui.onNodeWithText(tr(R.string.reset)).performClick()
        ui.onNodeWithContentDescription(tr(R.string.close_filters)).performClick()
        assertEquals(2, m.choices.size)
        ui.onNodeWithContentDescription(tr(R.string.filters)).performClick()
        ui.onNodeWithText(tr(R.string.reset)).performClick()
        ui.onNodeWithText(tr(R.string.apply)).performClick()
        assertTrue(m.choices.isEmpty())
        assertEquals(0, m.sort)
        assertFalse(m.flexible)
    }

    @Test fun flexibleResultsContinueAcrossPages() {
        assumeTrue(InstrumentationRegistry.getArguments().getString("catalog") == "yes")
        val m = ui.runOnIdle { ViewModelProvider(ui.activity)[MangaModel::class.java] }
        ui.waitUntil(20000) { m.shelf != null }
        val missing = "test-unsupported-condition"
        ui.runOnIdle {
            m.navigate(Section.Browse)
            m.sort = 1
            m.flexible = true
            m.choices = listOf(CatalogChoice(CatalogTerm("Боевик", false), false),
                CatalogChoice(CatalogTerm(missing, true), false))
            m.search()
        }
        ui.waitUntil(70000) { !m.searching }
        val first = m.results
        assertTrue(first.isNotEmpty())
        assertTrue(first.all { missing in m.skipped[it.site].orEmpty() })
        ui.onAllNodesWithText(tr(R.string.unchecked_terms, missing)).onFirst().assertExists()
        assertTrue(m.more)
        ui.runOnIdle { m.search(true) }
        ui.waitUntil(70000) { !m.searching }
        assertEquals(first, m.results.take(first.size))
        assertTrue(m.results.size > first.size)
        assertEquals(m.results.size, m.results.distinctBy { it.key }.size)
        ui.onNodeWithContentDescription(tr(R.string.use_strict)).performClick()
        ui.runOnIdle {
            assertFalse(m.flexible)
            assertEquals(1, m.sort)
            assertEquals(2, m.choices.size)
        }
    }

    @Test fun updatedAcrossSites() {
        assumeTrue(InstrumentationRegistry.getArguments().getString("catalog") == "yes")
        val m = ui.runOnIdle { ViewModelProvider(ui.activity)[MangaModel::class.java] }
        ui.waitUntil(35000) { m.shelf != null && !m.searching && (m.results.isNotEmpty() || m.catalogError) }
        ui.runOnIdle {
            m.navigate(Section.Browse)
            m.sort = 1
            m.flexible = true
            m.choices = listOf(CatalogTerm("Боевик", false), CatalogTerm("Экшен", false),
                CatalogTerm("ГГ имба", true)).map { CatalogChoice(it, false) }
            m.search()
        }
        ui.waitUntil(75000) { !m.searching }
        val sites = m.results.map { it.site }
        val failures = m.failedSites.associateWith { m.status(it) }
        android.util.Log.i("CatalogTest", "Updated sources: $sites, skipped: ${m.skipped}, failed: $failures")
        assertTrue(sites.toString(), sites.containsAll(listOf("mangalib", "remanga")))
        assertEquals(m.results.first(), mergeTitles(m.results).first().first())
        ui.onNodeWithText(tr(R.string.sort_updated)).assertIsDisplayed()
        ui.onAllNodesWithText(catalogSource(sites.first()), substring = true).onFirst().assertIsDisplayed()
        capture("catalog-mixed")
    }
}
