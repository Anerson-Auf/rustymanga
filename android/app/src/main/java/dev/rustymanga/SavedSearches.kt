package dev.rustymanga

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.*
import org.json.JSONArray
import org.json.JSONObject
import uniffi.rustymanga_mobile.*
import java.util.UUID

internal data class CheckedSearch(val groups: List<List<Title>>, val sites: Set<String>)

internal data class SavedSearch(
    val name: String, val query: String, val filters: CatalogFilters, val flexible: Boolean,
    val hideRead: Boolean, val hideDismissed: Boolean, val credit: Byline?,
    val watch: Boolean = false, val id: String = UUID.randomUUID().toString()
) {
    fun json() = JSONObject().apply {
        put("id", id)
        put("name", name)
        put("query", query)
        put("sort", filters.sort)
        put("hidden", JSONArray(filters.hidden))
        put("choices", JSONArray(filters.choices.map {
            JSONArray(listOf(it.term.name, it.term.tag, it.excluded))
        }))
        put("flexible", flexible)
        put("hideRead", hideRead)
        put("hideDismissed", hideDismissed)
        put("credit", credit?.json())
        put("watch", watch)
    }

    companion object {
        fun parse(data: JSONObject): SavedSearch = with(data) {
            val conditions = getJSONArray("choices")
            val choices = List(conditions.length()) { i ->
                val row = conditions.getJSONArray(i)
                CatalogChoice(CatalogTerm(row.getString(0), row.getBoolean(1)), row.getBoolean(2))
            }
            SavedSearch(getString("name"), getString("query"),
                CatalogFilters(getInt("sort"), getJSONArray("hidden").strings(), choices),
                getBoolean("flexible"), getBoolean("hideRead"), getBoolean("hideDismissed"),
                if (isNull("credit")) null else getString("credit").credit(), getBoolean("watch"), getString("id"))
        }
    }

    suspend fun matches(core: Mobile, shelf: Shelf): CheckedSearch {
        val checked = mutableSetOf<String>()
        val rows = if (credit == null && (filters.sort == 1 || filters.choices.isNotEmpty())) {
            checked.addAll(core.sites())
            core.catalogFeed(query.trim(), filters, flexible).use { feed ->
                val items = mutableListOf<Title>()
                for (i in 0 until 3) {
                    val part = feed.next()
                    checked.removeAll(part.failed.toSet())
                    items += part.titles
                    if (!part.more || items.size >= 12) break
                }
                items
            }
        } else {
            val sites = credit?.let { listOf(it.site) } ?: core.sites()
            sites.chunked(2).flatMap { batch ->
                coroutineScope {
                    batch.map { site -> async {
                        try { site to core.search(site, query.trim(), credit, filters, 1).titles }
                        catch (_: Exception) { currentCoroutineContext().ensureActive(); null }
                    } }.awaitAll().filterNotNull().flatMap { (site, titles) ->
                        checked.add(site)
                        titles
                    }
                }
            }
        }
        val excluded = if (hideDismissed) core.dismissedKeys(rows).toSet() else emptySet()
        if (checked.isEmpty() && rows.isEmpty()) throw IllegalStateException()
        val groups = CatalogEditions().use { index ->
            catalogGroups(rows, core.catalogGroups(index, rows)).filterNot { group ->
                group.any { it.key in excluded || (hideRead && shelf.work(it.key)?.status == "Прочитано") }
            }
        }
        return CheckedSearch(groups, checked)
    }
}

internal fun Library.savedSearches(): List<SavedSearch> {
    val items = runCatching { JSONArray(prefs.getString("searches", "[]")) }.getOrNull() ?: return emptyList()
    return (0 until items.length()).mapNotNull { runCatching { SavedSearch.parse(items.getJSONObject(it)) }.getOrNull() }
}

internal fun Library.saveSearches(items: List<SavedSearch>) {
    prefs.put("searches", JSONArray(items.map { it.json() }))
}

internal fun Library.newMatches(search: SavedSearch, groups: List<List<Title>>, checked: Set<String> = emptySet()): List<Title> = synchronized(changes) {
    if (savedSearches().none { it.id == search.id && it.watch }) return@synchronized emptyList()
    val key = "search:${search.id}"
    val previous = changes.objectAt(key)
    val ids = groups.flatten().groupBy { it.site }.toMutableMap()
    for (site in checked) ids.putIfAbsent(site, emptyList())
    val known = ids.keys.associateWith { previous.optJSONArray(it)?.strings()?.toSet() }
    val fresh = groups.filter { group ->
        group.none { it.slug in known[it.site].orEmpty() } && group.any { known[it.site] != null }
    }.map { it.first() }
    for ((site, titles) in ids) {
        previous.put(site, JSONArray((titles.map { it.slug } + known[site].orEmpty()).distinct().take(2000)))
    }
    changes.put(key, previous)
    fresh
}

@Composable
internal fun SavedSearchDialog(m: MangaModel, close: () -> Unit) {
    var name by remember { mutableStateOf("") }
    var watch by remember { mutableStateOf(false) }
    var remove by remember { mutableStateOf<SavedSearch?>(null) }
    val request = notifications()
    val unique = name.isNotBlank() && m.searches.none { it.name.equals(name.trim(), true) }
    AlertDialog(onDismissRequest = close, title = { Text(tr(R.string.saved_searches)) }, text = {
        LazyColumn {
            item {
                OutlinedTextField(name, { name = it.take(60) }, singleLine = true,
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                    label = { Text(tr(R.string.search_name)) }, isError = name.isNotBlank() && !unique)
                Toggle(tr(R.string.new_titles), watch) { watch = it }
                Caption(tr(R.string.search_baseline), lines = 4)
            }
            items(m.searches, key = { it.id }) { saved ->
                HorizontalDivider(Modifier.padding(top = 8.dp))
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f).clickable { close(); m.applySearch(saved) }.padding(vertical = 10.dp)) {
                        Text(saved.name, color = Link, maxLines = 2, overflow = TextOverflow.Ellipsis)
                        val terms = listOfNotNull(saved.credit?.name, saved.query.takeIf { it.isNotBlank() }) +
                            saved.filters.choices.map { (if (it.excluded) "−" else "") + it.term.name }
                        if (terms.isNotEmpty()) Caption(terms.joinToString(" · "), lines = 2)
                    }
                    Tool(tr(if (saved.watch) R.string.stop_search_watch else R.string.new_titles), {
                        if (!saved.watch) request()
                        m.changeSearch(saved.copy(watch = !saved.watch))
                    }) { Icon(if (saved.watch) Icons.Default.Check else Icons.Default.Notifications,
                        null, tint = if (saved.watch) Link else Muted) }
                    Tool(tr(R.string.delete_search), { remove = saved }) { Icon(Icons.Default.Delete, null) }
                }
            }
        }
    }, confirmButton = {
        TextButton({
            if (watch) request()
            m.changeSearch(m.currentSearch(name.trim()).copy(watch = watch))
            close()
            m.issue = tr(R.string.search_saved)
        }, enabled = unique) { Text(tr(R.string.save)) }
    }, dismissButton = { TextButton(close) { Text(tr(R.string.close)) } })
    remove?.let { saved ->
        AlertDialog(onDismissRequest = { remove = null }, title = { Text(tr(R.string.delete_search)) },
            text = { Text(saved.name) }, confirmButton = {
                TextButton({ m.changeSearch(saved, remove = true); remove = null }) { Text(tr(R.string.delete_search)) }
            }, dismissButton = { TextButton({ remove = null }) { Text(tr(R.string.cancel)) } })
    }
}
