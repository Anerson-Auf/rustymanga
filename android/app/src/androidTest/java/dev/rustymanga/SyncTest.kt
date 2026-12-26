package dev.rustymanga

import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Test
import uniffi.rustymanga_mobile.*
import java.io.File

class SyncTest {
    @Test fun twoDevices() {
        if (InstrumentationRegistry.getArguments().getString("sync") != "local") return
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val key = context.cacheDir.resolve("fixture.rmkey").readText().trim()
        val path = java.nio.file.Files.createTempDirectory(context.cacheDir.toPath(), "library-test").toFile()
        fun client(name: String) = Mobile(File(path, name).path)
        val title = Title("mangalib", "fiction", "Тест", null, null, "", null, null, null)
        val first = client("one")
        val second = client("two")
        try {
            assertFalse(first.connected(true))
            assertTrue(runCatching { first.linkAddress(key, false) }.isFailure)
            val volume = first.localVolume(title, listOf(LocalChapter("11", null, title.site, null)))
            first.progress(volume, 0, 0, 4, .371f, true)
            first.editWork(title, WorkEdit("Читаю", listOf("Издания"), true, null))
            assertTrue(first.synchronize(key, true).serverOk)
            assertTrue(second.synchronize(key, true).serverOk)
            val read = second.shelf()
            assertEquals(4, read.history.single().page)
            assertEquals(.371f, read.works.single().offset, .001f)
            assertEquals(4, read.pins.single().page)
            assertEquals(listOf("Издания"), read.works.single().folders)
            second.editWork(title, WorkEdit("Отложено", emptyList(), false, null))
            assertTrue(second.synchronize(null, true).serverOk)
            assertTrue(first.synchronize(null, true).serverOk)
            assertEquals("Отложено", first.shelf().works.single().status)
            assertFalse(first.shelf().works.single().watch)
            first.disconnect(true)
            assertFalse(first.connected(true))
            assertEquals(1, first.shelf().history.size)
        } finally {
            first.close()
            second.close()
            path.deleteRecursively()
        }
    }
}
