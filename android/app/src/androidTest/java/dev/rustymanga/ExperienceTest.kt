package dev.rustymanga

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.*
import androidx.test.platform.app.InstrumentationRegistry
import coil.imageLoader
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assume.assumeTrue
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.lifecycle.ViewModelProvider
import org.junit.Rule
import org.junit.Test
import uniffi.rustymanga_mobile.*

class ExperienceTest {
    @get:Rule val ui = createAndroidComposeRule<MainActivity>()

    private fun capture(name: String) {
        if (InstrumentationRegistry.getArguments().getString("captures") != "yes") return
        val bitmap = ui.onRoot().captureToImage().asAndroidBitmap()
        ui.activity.cacheDir.resolve("$name.png").outputStream().use {
            bitmap.compress(Bitmap.CompressFormat.PNG, 100, it)
        }
    }

    private fun model(): MangaModel {
        val m = ui.runOnIdle { ViewModelProvider(ui.activity)[MangaModel::class.java] }
        ui.waitUntil(20000) { m.shelf != null }
        return m
    }

    private fun recent(i: Int) = Mark(
        Title("mangalib", "book-$i", "Книга $i с очень длинным названием в несколько строк на узком экране",
            null, null, "", "Манга", 2024, null), "17", "1", i, false
    )

    @OptIn(coil.annotation.ExperimentalCoilApi::class)
    @Test fun remangaCover() {
        assumeTrue(InstrumentationRegistry.getArguments().getString("remote") == "yes")
        val m = model()
        val app = m.mangaApp
        val title = runBlocking {
            val item = app.core.search("remanga", "Пастух", null, newestWorks, 1)
                .titles.first { it.slug == "shepherd-wizard" }
            val details = app.core.details(item)
            check(details.description.isNotBlank() || details.genres.isNotEmpty())
            item
        }
        assertEquals("https://remanga.org/", title.referer)
        val cover = requireNotNull(title.cover)
        ui.runOnIdle {
            m.shelf = m.shelf!!.copy(history = listOf(recent(1).copy(title = title)))
        }
        ui.onNodeWithContentDescription(title.name).assertIsDisplayed()
        val cache = requireNotNull(app.imageLoader.diskCache)
        val key = "cover:remanga:${title.referer}:$cover"
        ui.waitUntil(20000) {
            cache.openSnapshot(key)?.use { snapshot ->
                val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
                BitmapFactory.decodeFile(snapshot.data.toFile().path, options)
                options.outWidth > 0 && options.outHeight > 0
            } == true
        }
        capture("shepherd")
    }

    @Test fun shelfOrder() {
        val m = model()
        val first = m.shelfOrder.first()
        ui.onNodeWithContentDescription(tr(R.string.customize_home)).performClick()
        ui.onNodeWithContentDescription(tr(R.string.move_down, first.label)).performClick()
        ui.onNodeWithText(tr(R.string.done)).performClick()
        ui.runOnIdle { assertEquals(first, m.shelfOrder[1]) }
        ui.onNodeWithContentDescription(tr(R.string.customize_home)).performClick()
        ui.onNodeWithContentDescription(tr(R.string.move_up, first.label)).performClick()
        ui.onNodeWithText(tr(R.string.done)).performClick()
        ui.runOnIdle { assertEquals(first, m.shelfOrder.first()) }
    }

    @Test fun moodFilters() {
        val counts = listOf(null, 0, 1, 30, 31, 99, 100, 101)
        assertEquals(listOf(1, 30), counts.filter { Mood.Evening.matches(it, null) })
        assertEquals(listOf(100, 101), counts.filter { Mood.LongRead.matches(it, null) })
        val fantasy = MangaModel.Category(false, setOf("фэнтези"))
        val dark = MangaModel.Category(true, setOf("фэнтези", "ужасы"))
        val comedy = MangaModel.Category(false, setOf("комедия"))
        val books = listOf(null, comedy, fantasy, dark)
        assertEquals(listOf(dark), books.filter { Mood.Dark.matches(null, it) })
        assertEquals(listOf(comedy), books.filter { Mood.Light.matches(null, it) })
        assertEquals(listOf(dark), books.filter { Mood.Finished.matches(null, it) })
    }

    @Test fun recentBooks() {
        val m = model()
        val base = m.shelf!!
        fun show(n: Int) = ui.runOnIdle {
            m.shelf = base.copy(history = (1..n).map(::recent))
        }
        show(0)
        ui.onNodeWithText(tr(R.string.resume_reading)).assertDoesNotExist()
        capture("first")
        show(1)
        ui.onNodeWithText(tr(R.string.reading_position, 17, 2)).assertIsDisplayed()
        ui.onNodeWithContentDescription(tr(R.string.select_title, recent(1).title.name)).assertDoesNotExist()
        capture("single")
        show(5)
        ui.onNodeWithText(tr(R.string.number_of_total, 1, 5)).assertIsDisplayed()
        ui.onNodeWithContentDescription(tr(R.string.select_title, recent(4).title.name)).performScrollTo().performClick()
        ui.onNodeWithText(tr(R.string.number_of_total, 4, 5)).assertIsDisplayed()
        ui.onNodeWithText(tr(R.string.reading_position, 17, 5)).assertIsDisplayed()
        capture("five")
        ui.onNodeWithText(tr(R.string.new_tab)).performClick()
        ui.onNodeWithText(tr(R.string.check_for_updates)).assertIsDisplayed()
        ui.onNodeWithText(tr(R.string.home)).performClick()
        ui.onNodeWithText(tr(R.string.number_of_total, 4, 5)).assertIsDisplayed()
    }

    @Test fun currentChapterAndTranslations() {
        val m = model()
        val mark = recent(3)
        val volume = m.mangaApp.core.localVolume(mark.title, (1..50).map {
            LocalChapter(it.toString(), "1", mark.title.site, "Север")
        })
        val rows = volume.rows().map { row ->
            if (row.number != "17") row else {
                val original = row.choices.first()
                row.copy(choices = listOf(original, original.copy(index = 1, site = "mangabuff",
                    label = "Другой перевод", locked = true, link = "https://mangabuff.ru/")))
            }
        }
        ui.runOnIdle {
            m.shelf = m.shelf!!.copy(history = listOf(mark))
            m.title = mark.title
            m.selection = Selection(volume, rows, emptyList())
        }
        ui.onNodeWithText(tr(R.string.continue_chapter, 17)).assertIsDisplayed()
        capture("progress")
        ui.onNodeWithText(Languages.resources.getQuantityString(R.plurals.translations, 2, 2)).assertIsDisplayed().performClick()
        ui.onNodeWithText("Другой перевод").assertIsDisplayed()
        ui.onNodeWithText(tr(R.string.sign_in_to_mangabuff)).assertIsDisplayed()
        ui.onNodeWithText(tr(R.string.read)).assertIsDisplayed()
        ui.onNodeWithText(tr(R.string.close)).performClick()
        ui.onNodeWithContentDescription(tr(R.string.current_chapter)).assertIsDisplayed()
    }
}
