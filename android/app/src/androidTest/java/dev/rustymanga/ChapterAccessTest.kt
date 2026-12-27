package dev.rustymanga

import android.graphics.Bitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.*
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.lifecycle.ViewModelProvider
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Assume.assumeTrue
import org.junit.Rule
import org.junit.Test
import uniffi.rustymanga_mobile.*
import java.time.Instant

class ChapterAccessTest {
    @get:Rule val ui = createAndroidComposeRule<MainActivity>()

    private fun model(): MangaModel {
        val m = ui.runOnIdle { ViewModelProvider(ui.activity)[MangaModel::class.java] }
        ui.waitUntil(20000) { m.shelf != null }
        return m
    }

    private fun capture(name: String) {
        if (InstrumentationRegistry.getArguments().getString("captures") != "yes") return
        val image = ui.onRoot().captureToImage().asAndroidBitmap()
        ui.activity.cacheDir.resolve("$name.png").outputStream().use {
            image.compress(Bitmap.CompressFormat.PNG, 100, it)
        }
    }

    @Test fun splitProgress() {
        val folder = ui.activity.cacheDir.resolve("chapters-" + java.util.UUID.randomUUID())
        check(folder.mkdir())
        val title = Title("mangalib", "jump", "Переходы", null, null, "", null, null, null)
        val numbers = listOf("1", "2", "2.1", "2.2") + (3..21).map { it.toString() }
        val chapters = numbers.map { LocalChapter(it, "1", title.site, null) } +
            LocalChapter("2.1", "2", title.site, null)
        try {
            Mobile(folder.absolutePath).use { core ->
                val volume = core.localVolume(title, chapters)
                val book = Selection(volume, volume.rows(), emptyList())
                assertEquals(mapOf(2 to 1, 3 to 1), volume.splitParents())
                assertEquals(24, book.chapters(false).size)
                assertEquals(22, book.chapters(true).size)
                assertEquals("2", book.chapters(true).last().volume)
                val state = core.inspectBook(volume, emptyList())
                assertFalse(state.works.single().excludeSplits)
                assertEquals(24, state.works.single().unread)
                val mark = core.progress(volume, 3, 0, 7, .4f, false).history.single()
                val filtered = core.setExcludeSplits(title, true, volume)
                assertEquals(mark, filtered.history.single())
                val parent = requireNotNull(book.resume(mark, true))
                assertEquals("2", parent.number)
                assertEquals(0, mark.resumePage(parent))
                assertEquals(7, mark.resumePage(requireNotNull(book.resume(mark, false))))
                assertEquals(4, book.adjacent(parent, 1, true)?.index)
                assertEquals(2, book.adjacent(parent, 1, false)?.index)
                assertEquals(parent, book.adjacent(book.rows[4], -1, true))
                assertEquals(4, book.adjacent(book.rows[2], 1, true)?.index)
                for (n in listOf("5", "20", "7")) {
                    core.progress(volume, numbers.indexOf(n), 0, 1, 0f, false)
                }
                val after = core.inspectBook(volume, emptyList())
                assertEquals("7", after.history.single().number)
                assertEquals(numbers.indexOf("20"), core.readThrough(volume))
                assertEquals(2, after.works.single().unread)
                core.editWork(title.copy(slug = "other"), WorkEdit("Читаю", emptyList(), false, null))
            }
            Mobile(folder.absolutePath).use { core ->
                val state = core.shelf()
                assertTrue(state.work(title.key)!!.excludeSplits)
                assertFalse(state.work("mangalib:other")!!.excludeSplits)
                assertEquals("7", state.history.single().number)
                val volume = core.localVolume(title, chapters)
                assertEquals(numbers.indexOf("20"), core.readThrough(volume))
                assertFalse(core.setExcludeSplits(title, false, volume).work(title.key)!!.excludeSplits)
            }
        } finally { folder.deleteRecursively() }
    }

    @Test fun splitChaptersOnCard() {
        assumeTrue(InstrumentationRegistry.getArguments().getString("fixtureLibrary") == "yes" &&
            android.os.Build.MODEL.contains("sdk", true))
        val m = model()
        val title = Title("mangalib", "split-card", "Разделённые главы", null, null, "", "Новелла", 2026, null)
        val core = m.mangaApp.core
        val volume = core.localVolume(title, listOf("2", "2.1", "2.2", "3", "4").map {
            LocalChapter(it, null, title.site, "Север")
        })
        val rows = volume.rows().map { row ->
            if (row.number != "3") row else row.copy(choices = row.choices.map { it.copy(locked = true) })
        }
        val s = Selection(volume, rows, emptyList())
        val state = core.setExcludeSplits(title, false, null)
        ui.runOnIdle { m.shelf = state; m.title = title; m.selection = s }
        val toggle = ui.onNodeWithText(tr(R.string.exclude_splits))
        toggle.performScrollTo().assertIsOff()
        ui.onNodeWithText(rows[2].caption).performScrollTo().assertIsDisplayed()
        toggle.performScrollTo().performClick()
        ui.waitUntil(5000) { m.excludeSplits }
        toggle.assertIsOn()
        ui.onNodeWithText(rows[2].caption).assertDoesNotExist()
        ui.onNodeWithText(tr(R.string.chapters) + " · 2").assertIsDisplayed()
        ui.onNodeWithText(rows[4].caption).performScrollTo().assertIsDisplayed()
        capture("split-card")
        ui.onNodeWithContentDescription(tr(R.string.chapter_options, "4")).performClick()
        ui.onNodeWithText(rows[4].choices.first().label).assertIsDisplayed()
        ui.onNodeWithText(tr(R.string.close)).performClick()
        ui.onNodeWithText(tr(R.string.locked_chapters, 1)).performScrollTo().performClick()
        ui.onNodeWithText(rows[3].caption).performScrollTo().assertIsDisplayed()
        ui.runOnIdle {
            m.reading = Reading(s, rows[0], Pages(listOf("file:///fixture"), "", 0), 0)
            m.step(1, true)
            assertEquals(rows[3], m.failedRow)
            m.closeReader()
        }
        toggle.performScrollTo().performClick()
        ui.waitUntil(5000) { !m.excludeSplits }
        ui.onNodeWithText(rows[2].caption).performScrollTo().assertIsDisplayed()
    }

    @Test fun availabilityAndNavigation() {
        val m = model()
        val title = Title("mangalib", "access-fixture", "Герою непозволителен отдых",
            null, null, "", "Манхва", 2026, null)
        val volume = m.mangaApp.core.localVolume(title, (1..21).map { LocalChapter("$it", "1", title.site, "Север") })
        val early = Instant.parse("2027-01-01T22:15:00Z").epochSecond
        val rows = volume.rows().map { row ->
            val original = row.choices.first()
            val closed = original.copy(locked = true, paid = true, opensAt = early + 86400)
            when {
                row.number.toInt() < 14 -> row
                row.number == "14" -> row.copy(choices = listOf(closed, original.copy(index = 1, label = "Восток")))
                else -> row.copy(choices = listOf(closed, closed.copy(index = 1, label = "Восток", opensAt = early)))
            }
        }
        val s = Selection(volume, rows, emptyList())
        val current = rows[13]
        val next = rows[14]
        val preferred = Options(site = current.choices.first().site, team = current.choices.first().label)
        assertEquals(1, preferred.preferred(current))
        assertNull(preferred.preferred(next))
        assertEquals(14, rows.count { it.available })
        assertEquals(tr(R.string.free_from, "02.01.2027, 01:15"), next.accessLabel())
        val key = "changed:${title.key}"
        val previous = m.library.changes.getStringSet(key, null)
        try {
            m.library.changes.edit().putStringSet(key, rows.drop(13).map { it.id }.toSet()).apply()
            ui.runOnIdle { m.title = title; m.selection = s }
            ui.onNodeWithText(current.caption).performScrollTo().assertIsDisplayed()
            ui.onNodeWithText(next.caption).assertDoesNotExist()
            val work = WorkInfo(title, listOf("remanga:test"), "Читаю", emptyList(), true,
                emptyList(), 7, emptyList(), 0f, 0L, null, null, false, false, false)
            m.library.clearLocked(work, rows, listOf("remanga"))
            assertTrue(next.id in m.library.changes.getStringSet(key, null).orEmpty())
            m.library.clearLocked(work, rows, listOf("readmanga"))
            assertEquals(setOf(current.id), m.library.changes.getStringSet(key, null))
            val toggle = ui.onNodeWithText(tr(R.string.locked_chapters, 7))
            toggle.performScrollTo().performClick()
            ui.onNodeWithText(rows.last().caption).performScrollTo().assertIsDisplayed()
            ui.onAllNodesWithText(next.accessLabel()).onFirst().assertIsDisplayed()
            capture("locked-expanded")
            ui.onNodeWithText(rows.last().caption).performClick()
            ui.onNode(hasText(tr(R.string.free_from, "03.01.2027, 01:15")) and
                hasAnySibling(hasText(next.choices.first().label))).assertIsDisplayed()
            ui.onNode(hasText(tr(R.string.free_from, "02.01.2027, 01:15")) and
                hasAnySibling(hasText("Восток"))).assertIsDisplayed()
            ui.onNodeWithText(tr(R.string.download_chapter)).assertDoesNotExist()
            ui.onNodeWithText(tr(R.string.close)).performClick()
            toggle.performScrollTo().performClick()
            ui.onNodeWithText(rows.last().caption).assertDoesNotExist()
            ui.runOnIdle {
                val reading = Reading(s, current, Pages(listOf("file:///fixture"), "", 1), 0)
                m.reading = reading
                m.step(1, true)
                assertEquals(next, m.failedRow)
                assertNull(m.opening)
                assertSame(reading, m.reading)
                m.closeReader()
            }
        } finally {
            m.library.changes.edit().putStringSet(key, previous).apply()
        }
    }

    @Test fun mangaLibAccess() {
        assumeTrue(InstrumentationRegistry.getArguments().getString("chapterAccess") == "yes")
        val m = model()
        ui.waitUntil(35000) { !m.searching }
        val title = Title("mangalib", "274920--yongsaneun-swil-su-eobsda", "Герою непозволителен отдых",
            null, null, "https://mangalib.me/", "Манхва", null, null)
        ui.runOnIdle { m.book(title) }
        ui.waitUntil(60000) { !m.discovering }
        val rows = requireNotNull(m.selection).rows
        val closed = rows.filterNot { it.available }
        assertTrue(rows.any { it.available })
        assertTrue(closed.isNotEmpty())
        val split = closed.first { row -> row.choices.mapNotNull { it.opensAt }.distinct().size > 1 }
        android.util.Log.i("ChapterAccess", "Available ${rows.size - closed.size}, locked ${closed.size}, " +
            "split dates " + closed.associate { it.number to it.choices.map { c -> c.opensAt } })
        assertTrue(split.choices.all { it.paid })
        val toggle = ui.onNodeWithText(tr(R.string.locked_chapters, closed.size))
        toggle.performScrollTo().assertIsDisplayed()
        ui.onNodeWithText(split.caption).assertDoesNotExist()
        capture("access-default")
        toggle.performClick()
        ui.onNode(hasScrollToIndexAction()).performScrollToNode(hasText(split.caption))
        ui.onNodeWithText(split.caption).performScrollTo().assertIsDisplayed()
        ui.onAllNodesWithText(split.accessLabel()).onFirst().assertIsDisplayed()
        capture("access-expanded")
        ui.onNodeWithText(split.caption).performClick()
        split.choices.forEach { choice ->
            ui.onNodeWithText(choice.label).assertIsDisplayed()
            val date = split.copy(choices = listOf(choice)).accessLabel()
            ui.onNode(hasText(date) and hasAnySibling(hasText(choice.label))).assertIsDisplayed()
        }
    }
}
