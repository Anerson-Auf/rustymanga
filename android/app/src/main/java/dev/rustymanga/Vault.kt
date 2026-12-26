package dev.rustymanga

import java.io.File
import java.io.IOException
import java.util.UUID
import kotlinx.coroutines.*
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import org.json.JSONObject
import uniffi.rustymanga_mobile.*

data class Saved(
    val title: Title, val chapter: LocalChapter, val order: Int, val dir: File, val count: Int, val bytes: Long
) {
    val id get() = chapter.volume?.let { "$it:${chapter.number}" } ?: chapter.number
    fun pages(edition: Int) = Pages(List(count) { "offline:${dir.name}/$it" }, "", edition)
    fun manifest() = JSONObject().apply {
        put("title", title.json()); put("number", chapter.number); put("volume", chapter.volume)
        put("site", chapter.site); put("team", chapter.team); put("order", order)
        put("count", count); put("size", bytes)
    }.toString()
}

class Vault(private val app: MangaApp) {
    private val folder = app.filesDir.resolve("offline")
    private val writing = Mutex()
    private val maxSize = 1024L * 1024 * 1024
    fun list(): List<Saved> = folder.listFiles().orEmpty().filterNot { it.name.startsWith(".") }.mapNotNull { dir ->
        runCatching {
            val data = JSONObject(dir.resolve("manifest").readText())
            val chapter = LocalChapter(data.getString("number"), data.optString("volume").ifEmpty { null },
                data.getString("site"), data.optString("team").ifEmpty { null })
            Saved(data.getJSONArray("title").title(), chapter, data.getInt("order"), dir,
                data.getInt("count"), data.getLong("size"))
        }.getOrNull()
    }.sortedBy { it.order }

    fun file(url: String): File {
        require(url.matches(Regex("offline:[a-f0-9-]{36}/[0-9]{1,6}")))
        return folder.resolve(url.removePrefix("offline:"))
    }

    suspend fun download(
        title: Title, selection: Selection, chapters: List<Row>, options: Options,
        progress: (String) -> Unit = {}
    ): Int = withContext(Dispatchers.IO) {
        writing.withLock {
            require(!selection.offline)
            folder.mkdirs()
            folder.listFiles().orEmpty().filter { it.name.startsWith(".part-") }.forEach { it.deleteRecursively() }
            val files = list()
            var used = files.sumOf { it.bytes }
            var saved = 0
            for (row in chapters) {
                ensureActive()
                if (files.any { it.title.key == title.key && it.id == row.id }) continue
                val choice = options.preferred(row)
                if (row.choices.none { !it.locked && (choice == null || choice == it.index) }) continue
                val pages = try { app.core.chapter(selection.volume, row.index, choice) }
                    catch (_: Exception) { ensureActive(); continue }
                if (pages.urls.size !in 1..3000) continue
                val edition = row.choices.find { it.index == pages.edition && !it.locked } ?: continue
                val dir = folder.resolve(".part-" + UUID.randomUUID())
                check(dir.mkdir())
                try {
                    var bytes = 0L
                    for ((i,url) in pages.urls.withIndex()) {
                        progress(tr(R.string.download_progress, row.number, i+1, pages.urls.size))
                        ensureActive()
                        if (used + bytes >= maxSize || folder.usableSpace < 256L * 1024 * 1024) throw StorageFull()
                        val file = dir.resolve(i.toString())
                        app.pages.copyPublic(url, pages.referer, file)
                        bytes += file.length()
                        if (bytes + used > maxSize) throw StorageFull()
                    }
                    val chapter = LocalChapter(row.number, row.volume, edition.site,
                        edition.label.substringBefore(" · ", "").ifBlank { null })
                    val record = Saved(title,chapter,row.index,dir,pages.urls.size,bytes)
                    dir.resolve("manifest").writeText(record.manifest())
                    check(dir.renameTo(folder.resolve(UUID.randomUUID().toString())))
                    used += bytes
                    saved++
                } catch (e: StorageFull) { throw e }
                catch (_: IOException) { ensureActive() }
                finally { if (dir.exists()) dir.deleteRecursively() }
            }
            saved
        }
    }

    suspend fun remove(records: List<Saved>) = withContext(Dispatchers.IO) {
        writing.withLock {
            records.forEach { saved ->
                require(saved.dir.parentFile == folder && saved.dir.name.matches(Regex("[a-f0-9-]{36}")))
                check(saved.dir.deleteRecursively())
            }
        }
    }
}
class StorageFull : IOException()
