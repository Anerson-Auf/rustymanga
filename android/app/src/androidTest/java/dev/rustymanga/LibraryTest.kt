package dev.rustymanga

import android.graphics.Bitmap
import android.graphics.Color
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.lifecycle.ViewModelProvider
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.*
import org.junit.Assert.*
import uniffi.rustymanga_mobile.*
import java.util.UUID
import java.io.File

class LibraryTest {
    @get:Rule val ui = createAndroidComposeRule<MainActivity>()
    val title = Title("mangalib","test-local","Длинное название для проверки чтения без интернета", "Sample",null,"","Манга",2001,"原作")

    @Test fun mergeAlternativeTitles() {
        val alternate = title.copy(site = "mangabuff",name = "Sample",english = null)
        assertEquals(1,mergeTitles(listOf(title,alternate)).size)
        assertEquals(2,mergeTitles(listOf(title,alternate.copy(year = 2020))).size)
        assertEquals(2,mergeTitles(listOf(title,alternate.copy(kind = "Новелла"))).size)
    }
    @Test fun downloadChapter() {
        Assume.assumeTrue(InstrumentationRegistry.getArguments().getString("download") == "yes" &&
            android.os.Build.MODEL.contains("sdk",true))
        val app = ui.activity.application as MangaApp
        val book = Title("mangalib", "195--naruto", "Наруто", "Naruto", null, "https://mangalib.me/", "Манга", 1999, null)
        kotlinx.coroutines.runBlocking {
            val volume = app.core.discover(book,object: Preview { override fun update(volume: Volume) { volume.close() } })
            val rows = volume.rows()
            val chapter = rows.first { it.number == "17" && it.choices.any { c -> !c.locked && c.site == book.site } }
            val selection = Selection(volume,rows,emptyList())
            val before = app.vault.list()
            val options = Options(site = book.site)
            try {
                assertEquals(1, app.vault.download(book,selection,listOf(chapter),options))
                assertEquals(0, app.vault.download(book,selection,listOf(chapter),options))
                val saved = app.vault.list().single { it.id == chapter.id && it.title.key == book.key }
                assertTrue(saved.count > 1)
                val pages = saved.pages(0)
                for (url in listOf(pages.urls.first(),pages.urls.last())) {
                    val decoder = app.pages.open(url, "")
                    assertTrue(decoder.height > 0 && decoder.width > 0)
                    assertTrue(decoder.margins().height() > 0)
                    decoder.recycle()
                }
                assertFalse(saved.dir.resolve("manifest").readText().contains(pages.urls.first()))
            } finally {
                app.vault.remove(app.vault.list().filter { fresh -> fresh.title.key == book.key && before.none { old -> old.dir == fresh.dir } })
            }
        }
    }

    @Test fun offlineStrip() {
        Assume.assumeTrue(InstrumentationRegistry.getArguments().getString("fixtureLibrary") == "yes" &&
            android.os.Build.MODEL.contains("sdk",true))
        val m = ui.runOnIdle { ViewModelProvider(ui.activity)[MangaModel::class.java] }
        ui.waitUntil(20000) { m.shelf != null }
        val app = m.mangaApp
        val dir = File(app.filesDir, "offline/" + UUID.randomUUID()).apply { mkdirs() }
        try {
            val bmp = Bitmap.createBitmap(480, 4800, Bitmap.Config.RGB_565)
            bmp.eraseColor(Color.BLUE)
            dir.resolve("0").outputStream().use { bmp.compress(Bitmap.CompressFormat.PNG,100,it) }
            bmp.recycle()
            val chapter = LocalChapter("55", "4", title.site, "Fox")
            val local = Saved(title,chapter,0,dir,1,dir.resolve("0").length())
            dir.resolve("manifest").writeText(local.manifest())
            val stored = app.vault.list()
            val volume = app.core.localVolume(title,listOf(chapter))
            app.core.progress(volume,0,0,0,.4f,false)
            val state = app.core.editWork(title,WorkEdit("Читаю",listOf("Полка"),false,true))
            ui.runOnIdle {
                m.shelf = state
                m.stored = stored
                m.offline(title, state.history.first())
            }
            ui.waitUntil(15000) { ui.onAllNodesWithContentDescription(tr(R.string.page_description, 1)).fetchSemanticsNodes().isNotEmpty() }
            ui.waitForIdle()
            assertTrue(m.continuous)
            assertEquals(.4f, m.reading!!.fraction,.01f)
            ui.runOnIdle { m.volumeKeys = true }
            ui.waitForIdle()
            ui.runOnIdle {
                assertTrue(ui.activity.dispatchKeyEvent(android.view.KeyEvent(
                    android.view.KeyEvent.ACTION_DOWN, android.view.KeyEvent.KEYCODE_VOLUME_DOWN
                )))
            }
            ui.waitUntil(10000) { (m.reading?.fraction ?: 0f) > .42f }
            ui.waitUntil(10000) { (m.work?.offset ?: 0f) > .42f }
            val saved = m.work!!.offset
            ui.runOnIdle { m.closeReader(); m.open(m.selection!!.rows.first()) }
            ui.waitUntil(15000) { ui.onAllNodesWithContentDescription(tr(R.string.page_description, 1)).fetchSemanticsNodes().isNotEmpty() }
            assertEquals(saved,m.reading!!.fraction,.01f)
            ui.onNodeWithContentDescription(tr(R.string.show_controls)).performClick()
            ui.onNodeWithContentDescription(tr(R.string.save_panel)).performClick()
            ui.waitUntil(8000) { ui.onAllNodesWithText(tr(R.string.save)).fetchSemanticsNodes().isNotEmpty() }
            ui.onNodeWithText(tr(R.string.save)).performClick()
            ui.waitUntil(8000) { File(app.filesDir,"panels").listFiles().orEmpty().isNotEmpty() }
            ui.runOnIdle { m.closeBook(); m.section = Section.Library }
            ui.onNodeWithText(tr(R.string.downloads)).assertExists()
            ui.onNodeWithContentDescription(tr(R.string.saved_panels)).performClick()
            ui.onNodeWithText(tr(R.string.panels)).assertExists()
            ui.onNodeWithText(tr(R.string.close)).performClick()
            ui.onNodeWithContentDescription(tr(R.string.statistics)).performClick()
            ui.onNodeWithText(tr(R.string.reading_time)).assertExists()
        } finally { dir.deleteRecursively() }
    }

    @Test fun jumpBackAndNextChapter() {
        Assume.assumeTrue(InstrumentationRegistry.getArguments().getString("fixtureLibrary") == "yes" &&
            android.os.Build.MODEL.contains("sdk", true))
        val m = ui.runOnIdle { ViewModelProvider(ui.activity)[MangaModel::class.java] }
        ui.waitUntil(20000) { m.shelf != null }
        val book = title.copy(slug = "test-jump", name = "Переход между главами")
        val dir = File(m.mangaApp.filesDir, "offline/" + UUID.randomUUID()).apply { mkdirs() }
        try {
            val bmp = Bitmap.createBitmap(240, 240, Bitmap.Config.RGB_565)
            repeat(6) { i ->
                bmp.eraseColor(Color.rgb(20 * i, 80, 140))
                dir.resolve(i.toString()).outputStream().use { bmp.compress(Bitmap.CompressFormat.PNG, 100, it) }
            }
            bmp.recycle()
            val local = (1..2).map { i ->
                Saved(book, LocalChapter(i.toString(), "1", book.site, "Fox"), i, dir, 6, 0)
            }
            ui.runOnIdle {
                m.stored = local
                m.offline(book, Mark(book, "1", "1", 0, false))
                m.continuous = false
                m.options = Options()
            }
            ui.waitUntil(15000) { ui.onAllNodesWithContentDescription(tr(R.string.page_description, 1)).fetchSemanticsNodes().isNotEmpty() }
            ui.onNodeWithContentDescription(tr(R.string.page_description, 1)).performTouchInput { click(center) }
            val slider = ui.onNodeWithContentDescription(tr(R.string.page))
            fun end() {
                slider.assertIsDisplayed()
                ui.waitForIdle()
                slider.performTouchInput { swipe(percentOffset(.04f, .5f), percentOffset(.96f, .5f), 400) }
                ui.waitUntil(10000) { m.reading?.page == 5 &&
                    ui.onAllNodesWithContentDescription(tr(R.string.page_description, 6)).fetchSemanticsNodes().isNotEmpty() }
            }
            end()
            ui.onNodeWithText(tr(R.string.return_page, 1)).assertIsDisplayed().performClick()
            ui.waitUntil(5000) { m.reading?.page == 0 }
            end()
            ui.onNodeWithContentDescription(tr(R.string.hide_controls)).performClick()
            ui.onNodeWithText(tr(R.string.next_number, 2)).performScrollTo().performClick()
            ui.waitUntil(10000) { m.reading?.row?.number == "2" && m.reading?.page == 0 &&
                ui.onAllNodesWithContentDescription(tr(R.string.page_description, 1)).fetchSemanticsNodes().isNotEmpty() }
            ui.onNodeWithContentDescription(tr(R.string.show_controls)).performClick()
            end()
            ui.onNodeWithContentDescription(tr(R.string.hide_controls)).performClick()
            ui.onNodeWithText(tr(R.string.back_to_other_titles)).performScrollTo().performClick()
            ui.runOnIdle { assertNull(m.title); assertEquals(Section.Home, m.section) }
        } finally { dir.deleteRecursively() }
    }
}
