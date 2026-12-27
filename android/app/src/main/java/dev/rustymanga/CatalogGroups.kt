package dev.rustymanga

import androidx.compose.runtime.*
import kotlinx.coroutines.*
import uniffi.rustymanga_mobile.*

internal class CatalogGroups : AutoCloseable {
    private var index: CatalogEditions? = null
    private var closed = false
    private var checked: List<Title> = emptyList()
    private var library: Shelf? = null
    private var groups by mutableStateOf<List<List<Title>>>(emptyList())

    override fun close() {
        closed = true
        index?.close()
        index = null
    }

    suspend fun verify(core: Mobile, rows: List<Title>, shelf: Shelf) {
        if (closed || rows.isEmpty() || (rows === checked && library === shelf)) return
        val current = index ?: CatalogEditions().also { index = it }
        val result = try {
            withContext(Dispatchers.Default) {
                catalogGroups(rows, core.catalogGroups(current, rows))
            }
        } catch (_: Exception) {
            currentCoroutineContext().ensureActive()
            return
        }
        if (closed) return
        checked = rows
        library = shelf
        groups = result
    }

    fun visible(rows: List<Title>): List<List<Title>> {
        val known = groups
        if (rows === checked) return known
        val prefix = if (rows.size >= checked.size && rows.subList(0, checked.size) == checked) known else emptyList()
        val seen = prefix.flatMapTo(mutableSetOf()) { group -> group.map { it.key } }
        return prefix + rows.filter { seen.add(it.key) }.map { listOf(it) }
    }

    fun sources(item: Title) = groups.firstOrNull { group -> group.any { it.key == item.key } }.orEmpty()
}

internal fun catalogGroups(rows: List<Title>, matches: List<EditionGroup>): List<List<Title>> {
    val aliases = matches.filter { it.allowAlias }.map { rows[it.positions.single()] }
    if (aliases.size < 2) return matches.map { it.positions.map(rows::get) }
    val counts = rows.distinctBy { it.key }.flatMap { title ->
        title.names().map { title.site to it.normalized() }.distinct()
    }.groupingBy { it }.eachCount()
    val joined = mutableMapOf<String, List<Title>>()
    for (group in mergeTitles(aliases)) {
        if (group.size < 2) continue
        val originals = group.mapNotNull { it.original?.normalized()?.takeIf(String::isNotBlank) }.distinct()
        if (originals.size > 1) continue
        val sameOriginal = originals.size == 1 && originals.single().length > 1 &&
            group.all { it.original?.normalized() == originals.single() }
        val directAlias = group.any { source ->
            val name = source.name.normalized()
            name.length > 1 && group.all { it === source || it.english?.normalized() == name }
        }
        if (!sameOriginal && !directAlias) continue
        if (group.any { title -> title.names().any { counts[title.site to it.normalized()] != 1 } }) continue
        group.forEach { joined[it.key] = group }
    }
    return matches.mapNotNull { match ->
        val item = rows[match.positions.first()]
        val group = joined[item.key]
        if (group == null) match.positions.map(rows::get) else group.takeIf { it.first() === item }
    }
}
