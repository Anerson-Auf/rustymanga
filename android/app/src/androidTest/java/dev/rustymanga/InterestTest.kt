package dev.rustymanga

import android.graphics.Bitmap
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.unit.dp
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.runBlocking
import org.junit.Assert.*
import org.junit.Assume.assumeTrue
import org.junit.Rule
import org.junit.Test
import uniffi.rustymanga_mobile.*
import java.io.File
import java.util.UUID

class InterestTest {
    @get:Rule val ui = createComposeRule()
    private val colors = darkColorScheme(surface = Bg, onSurface = TextMain, primary = Link,
        onSurfaceVariant = Muted, secondaryContainer = Color(0xff23365a), onSecondaryContainer = Color(0xffb6d2ff))
    private val cache get() = InstrumentationRegistry.getInstrumentation().targetContext.cacheDir
    private val title = Title("mangalib", "favorite", "Лисья тропа", "Trail of the Fox",
        null, "", "Манга", 2024, null)
    private val genres = listOf("Боевик")
    private val tags = listOf("ГГ имба")
    private val reading = WorkEdit("Читаю", listOf("Полка"), true, null)

    private fun capture(node: SemanticsNodeInteraction, name: String) {
        if (InstrumentationRegistry.getArguments().getString("captures") != "yes") return
        val image = node.captureToImage().asAndroidBitmap()
        cache.resolve("$name.png").outputStream().use { image.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }

    private fun temporary(block: (Mobile, File) -> Unit) {
        val folder = cache.resolve("ratings-" + UUID.randomUUID())
        check(folder.mkdir())
        val core = Mobile(folder.absolutePath)
        try { block(core, folder) } finally { core.close(); folder.deleteRecursively() }
    }

    @Test fun migrateAndClear() = temporary { core, folder ->
        core.editWork(title, reading)
        val old = mapOf(title.key to 4)
        val imported = core.migrateStars(old).works.single()
        assertEquals(8, imported.score)
        assertTrue(imported.needsRatingTerms)
        val enriched = core.fillRatingTerms(title, genres, tags).works.single()
        assertFalse(enriched.needsRatingTerms)
        assertEquals(reading, enriched.edit())
        assertEquals(8f, core.interests().tags.single().average, .001f)
        val second = title.copy(slug = "other", name = "Ветер", english = null)
        core.rate(second, 2, genres, emptyList())
        val profile = core.interests()
        assertEquals(2, profile.rated)
        assertEquals(5f, profile.genres.single().average, .001f)
        assertEquals(1, profile.genres.single().liked)
        assertEquals(1, profile.tags.single().count)
        assertTrue(core.shelf().history.isEmpty())
        core.rate(title, 10, genres, tags)
        assertEquals(10, core.migrateStars(old).work(title.key)?.score)
        core.rate(title, null, emptyList(), emptyList())
        assertNull(core.migrateStars(old).work(title.key)?.score)
        val reopened = Mobile(folder.absolutePath)
        try {
            val state = reopened.shelf()
            assertTrue(state.history.isEmpty())
            assertEquals(reading, state.work(title.key).edit())
            assertNull(state.work(title.key)?.score)
            assertEquals(2, state.work(second.key)?.score)
            assertEquals(1, reopened.interests().rated)
        } finally { reopened.close() }
    }

    @Test fun rateFromCard() = temporary { core, _ ->
        var score by mutableStateOf<Int?>(null)
        ui.setContent {
            MaterialTheme(colorScheme = colors) {
                ScoreButton(score) { score = core.rate(title, it, genres, tags).works.single().score }
            }
        }
        ui.onNodeWithContentDescription(tr(R.string.score_action)).performClick()
        capture(ui.onNode(isDialog()), "rating-picker")
        ui.onNodeWithText("10").performClick()
        ui.onNodeWithContentDescription(tr(R.string.star_rating, 10)).performClick()
        ui.onNodeWithText("1").performClick()
        ui.onNodeWithContentDescription(tr(R.string.star_rating, 1)).performClick()
        ui.onNodeWithText(tr(R.string.score_clear)).performClick()
        ui.onNodeWithContentDescription(tr(R.string.score_action)).assertIsDisplayed()
        assertEquals(0, core.interests().rated)
        assertTrue(core.shelf().history.isEmpty())
        assertTrue(core.shelf().works.single().ratingOnly)
    }

    @Test fun recommendations() = temporary { core, _ ->
        assumeTrue(InstrumentationRegistry.getArguments().getString("interests") == "yes")
        val shelf = core.rate(title, 9, genres, tags)
        val state = InterestState()
        runBlocking { state.load(core, shelf) }
        val candidates = state.items
        assertTrue("No live recommendations", candidates.isNotEmpty())
        assertTrue(candidates.all { it.reasons.isNotEmpty() && it.title.key != title.key })
        ui.setContent {
            MaterialTheme(colorScheme = colors) {
                Surface(color = Bg, contentColor = TextMain) {
                    LazyVerticalGrid(GridCells.Fixed(3), contentPadding = PaddingValues(16.dp),
                        horizontalArrangement = Arrangement.spacedBy(9.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                        interestGrid(state, shelf, "") {}
                    }
                }
            }
        }
        fun checkStat(name: String) {
            val label = ui.onAllNodesWithText(name).onFirst().assertIsDisplayed().fetchSemanticsNode().boundsInRoot
            val score = ui.onNodeWithText(tr(R.string.interest_score, 1, 1, 9f))
                .assertIsDisplayed().fetchSemanticsNode().boundsInRoot
            assertTrue(score.center.y in label.top..label.bottom)
        }
        checkStat("Боевик")
        ui.onNodeWithText(tr(R.string.tags)).performClick()
        checkStat("ГГ имба")
        ui.onNodeWithText(candidates.first().title.name).assertIsDisplayed()
        ui.waitForIdle()
        capture(ui.onRoot(), "reading-interests")
        val first = candidates.first().title
        val alternate = title.copy(site = "remanga", slug = "fox")
        assertFalse(core.unreadInterests(listOf(alternate)).single())
        val updated = core.editWork(first, reading)
        val otherSite = if (first.site == "mangalib") "remanga" else "mangalib"
        val related = first.copy(site = otherSite, slug = "linked-edition")
        assertFalse(core.unreadInterests(listOf(related)).single())
        runBlocking { state.load(core, updated) }
        assertFalse(state.items.any { it.title.key == first.key })
        assertTrue(state.items.size < candidates.size)
    }
}
