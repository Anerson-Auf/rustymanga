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
import uniffi.rustymanga_mobile.CatalogEditions
import uniffi.rustymanga_mobile.Title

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

    @Test fun editionBoundaries() {
        val app = ui.activity.application as MangaApp
        fun group(vararg titles: Title) = kotlinx.coroutines.runBlocking {
            val rows = titles.toList()
            CatalogEditions().use { catalogGroups(rows, app.core.catalogGroups(it, rows)) }
        }
        val first = Title("mangalib", "local-1", "Другое название", "Sample", null, "", "Манга", 2001, null)
        val alias = first.copy(site = "mangabuff", name = "Sample", english = null)
        assertEquals(listOf(listOf(first, alias)), group(first, alias))
        assertEquals(2, group(first, alias.copy(year = 2020)).size)
        assertEquals(2, group(first, alias.copy(kind = "Новелла")).size)
        assertEquals(2, group(first.copy(original = "原作"), alias.copy(original = "別名")).size)
        assertEquals(2, group(first, alias.copy(name = "Другое похожее название", english = "Sample")).size)
        assertEquals(3, group(first, alias, alias.copy(slug = "ambiguous")).size)

        val ml = first.copy(name = "Разнорабочий Ким наслаждается жизнью с авто-охотой",
            english = null, original = "노가다 김씨, 자동사냥으로 꿀 빱니다", kind = "Манхва", year = null)
        val re = ml.copy(site = "remanga", name = "Ким-строитель кайфует благодаря автофарму", year = 2026)
        val buff = re.copy(site = "mangabuff", original = null)
        assertEquals(listOf(listOf(ml, re), listOf(alias)), group(ml, alias, re, ml))
        assertEquals(listOf(listOf(re, buff, ml)), group(re, buff, ml))
        assertEquals(listOf(listOf(ml, buff, re)), group(ml, buff, re))
        assertEquals(3, group(ml, re, ml.copy(slug = "second")).size)
        assertEquals(2, group(ml.copy(year = 2025), re).size)
    }

    @Test fun kimEditions() {
        assumeTrue(InstrumentationRegistry.getArguments().getString("catalog") == "yes")
        val m = ui.runOnIdle { ViewModelProvider(ui.activity)[MangaModel::class.java] }
        ui.waitUntil(35000) { m.shelf != null && !m.searching }
        ui.runOnIdle {
            m.navigate(Section.Browse)
            m.query = "nogada"
            m.search()
        }
        ui.waitUntil(65000) { !m.searching }
        val wanted = setOf("mangalib:272739--nogada-gimssi-jadongsanyang-eulo-kkul-ppabnida",
            "remanga:rmnogada-kim-honey-by-automatic-hunting")
        val pair = m.results.filter { it.key in wanted }
        assertEquals(m.results.map { it.key }.toString(), 2, pair.size)
        val editions = m.results.filter { it.key in wanted || (it.site == "mangabuff" &&
            it.name == pair.first { row -> row.site == "remanga" }.name) }
        try {
            ui.waitUntil(18000) { m.groups.sources(pair.first()) == editions }
        } catch (e: ComposeTimeoutException) {
            throw AssertionError(m.groups.visible(m.results).map { group -> group.map { it.key } }.toString(), e)
        }
        val shown = m.groups.visible(m.results)
        assertEquals(1, shown.count { group -> group.any { it.key in wanted } })
        ui.onNodeWithText(tr(R.string.shown_count, shown.size)).assertIsDisplayed()
        capture("kim-catalog")
        ui.onNodeWithText(tr(R.string.sources_count, editions.size)).performClick()
        editions.forEach { ui.onNodeWithText(catalogSource(it.site)).assertIsDisplayed() }
        capture("kim-sources", true)
        val alt = pair.last()
        ui.onNodeWithText(catalogSource(alt.site)).performClick()
        ui.waitUntil(60000) { !m.discovering && m.title?.key == alt.key }
        val sources = m.selection?.rows.orEmpty().flatMap { it.choices }.map { it.site }.toSet()
        assertTrue(sources.toString(), sources.containsAll(setOf("mangalib", "remanga")))
    }

    @Test fun independentLibrarySearch() {
        val m = ui.runOnIdle { ViewModelProvider(ui.activity)[MangaModel::class.java] }
        ui.waitUntil(35000) { m.shelf != null && !m.searching }
        val catalog = uniffi.rustymanga_mobile.Title("mangalib", "catalog", "Находка", null, null, "", null, null, null)
        fun work(name: String, english: String) = uniffi.rustymanga_mobile.WorkInfo(
            catalog.copy(slug = english, name = name, english = english), emptyList(), "Прочитано",
            emptyList(), false, emptyList(), 0, emptyList(), 0f, 0L, null, null, false, false, false, 0)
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
        val status = "Results ${first.groupingBy { it.site }.eachCount()}, failed ${m.failedSites}"
        assertTrue(status, first.isNotEmpty())
        assertTrue(first.all { missing in m.skipped[it.site].orEmpty() })
        ui.onAllNodesWithText(tr(R.string.unchecked_terms, missing)).onFirst().assertExists()
        assertTrue(status, m.more)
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
