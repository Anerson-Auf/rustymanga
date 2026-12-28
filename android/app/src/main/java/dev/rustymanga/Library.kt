package dev.rustymanga

import android.content.Context
import android.content.SharedPreferences
import org.json.JSONArray
import org.json.JSONObject
import uniffi.rustymanga_mobile.*
import java.time.LocalDate

val statuses = listOf("Без статуса", "Читаю", "В планах", "Прочитано", "Отложено", "Брошено")
internal val Row.available get() = choices.any { !it.locked }
val Row.id get() = volume?.let { "$it:$number" } ?: number
fun WorkInfo.contains(key: String) = title.key == key || key in aliases
fun Shelf.continuations(): List<Mark> {
    val waiting = buildSet {
        for (work in works) if (work.waitFor > 0) {
            add(work.title.key)
            addAll(work.aliases)
        }
    }
    return history.filter { it.number.isNotEmpty() && it.title.key !in waiting }
}
fun Shelf?.work(key: String?) = if (key == null) null else this?.works?.find { it.contains(key) }
fun WorkInfo?.edit() = WorkEdit(this?.status ?: statuses.first(), this?.folders.orEmpty(), this?.watch ?: false, this?.continuous)
fun Title.names() = listOfNotNull(name, english, original).filter(String::isNotBlank)
internal fun String.normalized() = lowercase().replace('ё','е').filter(Char::isLetterOrDigit)
fun mergeTitles(items: List<Title>): List<List<Title>> {
    val groups = mutableListOf<MutableList<Title>>()
    val lookup = mutableMapOf<String, MutableList<MutableList<Title>>>()
    items.distinctBy { it.key }.forEach { item ->
        val names = item.names().map { it.normalized() }.filter { it.length > 1 }.distinct()
        val group = names.asSequence().flatMap { lookup[it].orEmpty() }.firstOrNull { candidates ->
            candidates.none {
                it.site == item.site || (it.year != null && item.year != null && it.year != item.year) ||
                    (it.kind != null && item.kind != null && it.kind != item.kind)
            }
        } ?: mutableListOf<Title>().also { groups.add(it) }
        group.add(item)
        names.forEach { name ->
            val matches = lookup.getOrPut(name) { mutableListOf() }
            if (matches.none { it === group }) matches.add(group)
        }
    }
    return groups
}

enum class GestureMode(val code: Int, val label: Int, val hint: Int) {
    Edges(1, R.string.edges_turn_center_opens_menu, R.string.gesture_help),
    Tap(0, R.string.tap_to_advance, R.string.tap_help),
    Swipe(2, R.string.gestures_only, R.string.swipe_help);

    companion object {
        fun from(code: Int) = entries.find { it.code == code }

        fun overrideFor(data: JSONObject): GestureMode? {
            if (data.has("gestures")) return from(data.optInt("gestures", -1))
            return from(data.optInt("zones", -1))?.takeUnless { it == Edges }
        }
    }
}

data class Options(
    val rtl: Boolean = false, val trim: Boolean = false, val smart: Boolean = true,
    val gestures: GestureMode? = null, val site: String = "", val team: String = "",
    val stars: Int = 0, val note: String = "", val tags: List<String> = emptyList(),
    val auto: Int = 0
) {
    fun preferred(row: Row): Int? = row.choices.firstOrNull { !it.locked && it.label == team }?.index
        ?: row.choices.firstOrNull { it.site == site && !it.locked }?.index
}

fun Title.json() = JSONArray(listOf(site, slug, name, english, cover, referer, kind, year, original))
fun JSONArray.title(): Title {
    fun value(i: Int) = if (isNull(i)) null else getString(i)
    return Title(getString(0),getString(1),getString(2),value(3),value(4),getString(5),value(6),
        value(7)?.toIntOrNull(),value(8))
}
fun JSONArray.strings() = List(length()) { getString(it) }
fun SharedPreferences.objectAt(key: String) = JSONObject(getString(key, "{}")!!)
fun SharedPreferences.put(key: String, value: Any) = edit().putString(key, value.toString()).apply()
fun Byline.json() = JSONArray(listOf(site, role, id, name)).toString()
fun String.credit() = JSONArray(this).run { Byline(getString(0), getString(1), getLong(2), getString(3)) }

class Library(context: Context) {
    val prefs = context.getSharedPreferences("mobile", Context.MODE_PRIVATE)
    val catalog = context.getSharedPreferences("related", Context.MODE_PRIVATE)
    val activity = context.getSharedPreferences("activity", Context.MODE_PRIVATE)
    val changes = context.getSharedPreferences("subscriptions", Context.MODE_PRIVATE)
    val read = context.getSharedPreferences("read", Context.MODE_PRIVATE)
    fun enabled(key: String, default: Boolean = false) = prefs.getBoolean(key, default)
    fun toggle(key: String, value: Boolean) = prefs.edit().putBoolean(key, value).apply()
    var defaultGestures: GestureMode
        get() = GestureMode.from(prefs.getInt("defaultGestures", -1)) ?: GestureMode.Edges
        set(value) { prefs.edit().putInt("defaultGestures", value.code).apply() }

    fun migrateStars(core: Mobile): Shelf {
        if (enabled("starsMigrated")) return core.shelf()
        val stars = prefs.all.mapNotNull { (key, value) ->
            if (!key.startsWith("work:") || value !is String) return@mapNotNull null
            val old = runCatching { JSONObject(value).optInt("stars") }.getOrNull() ?: return@mapNotNull null
            if (old in 1..5) key.removePrefix("work:") to old else null
        }.toMap()
        val state = if (stars.isEmpty()) core.shelf() else core.migrateStars(stars)
        toggle("starsMigrated", true)
        return state
    }

    fun options(key: String) = if (!prefs.contains("work:$key")) Options() else prefs.objectAt("work:$key").run {
        Options(optBoolean("rtl"), optBoolean("trim"), optBoolean("smart", true), GestureMode.overrideFor(this),
            optString("site"), optString("team"), optInt("stars"), optString("note"),
            optJSONArray("tags")?.strings().orEmpty(), optInt("auto"))
    }
    fun save(key: String, o: Options) = prefs.put("work:$key", JSONObject().apply {
        put("rtl", o.rtl); put("trim", o.trim); put("smart", o.smart)
        o.gestures?.let { put("gestures", it.code) }
        put("site", o.site); put("team", o.team); put("stars", o.stars); put("note", o.note)
        put("tags", JSONArray(o.tags)); put("auto", o.auto)
    })
    fun movePreferences(from: String, to: String) {
        read.getStringSet(from, null)?.let { old ->
            read.edit().putStringSet(to, old + read.getStringSet(to, emptySet()).orEmpty()).apply()
        }
        changes.getStringSet("changed:$from", null)?.let { old ->
            changes.edit().putStringSet("changed:$to", old + changes.getStringSet("changed:$to", emptySet()).orEmpty()).apply()
        }
        if (!changes.contains(to)) changes.getString(from, null)?.let { changes.edit().putString(to, it).apply() }
    }
    fun following() = prefs.getStringSet("people", emptySet()).orEmpty().map { it.credit() }
    fun follow(by: Byline) {
        val names = following().map { it.json() }.toMutableSet()
        if (!names.add(by.json())) {
            names.remove(by.json())
            changes.edit().remove(by.json()).apply()
        }
        prefs.edit().putStringSet("people", names).apply()
    }

    private fun terms(d: Details) = (d.genres + d.tags + d.credits.filter { it.role.startsWith("Автор") }.map { it.name }).distinct()

    fun remember(item: Title, d: Details) {
        val edit = catalog.edit()
        val rows = catalog.all
        if (rows.size >= 300 && item.key !in rows) {
            rows.entries.sortedBy { JSONObject(it.value.toString()).optLong("date") }
                .take(30).forEach { edit.remove(it.key) }
        }
        edit.putString(item.key, JSONObject().apply {
            put("title", item.copy(original = d.original.ifBlank { item.original }).json())
            put("date", System.currentTimeMillis())
            put("tags", JSONArray(terms(d)))
        }.toString()).apply()
    }
    fun known() = catalog.all.values.map { value ->
        val data = JSONObject(value.toString())
        data.getJSONArray("title").title() to data.getJSONArray("tags").strings()
    }
    fun related(shelf: Shelf, item: Title, details: Details) = picks(shelf, item, terms(details)).map { it.first }
    fun picks(shelf: Shelf, item: Title? = null, terms: List<String> = emptyList()): List<Pair<Title, List<String>>> {
        val cached = known()
        val library = shelf.works.filterNot { it.ratingOnly }.flatMap { listOf(it.title.key) + it.aliases }.toSet()
        val weights = mutableMapOf<String, Int>()
        if (item == null) {
            shelf.works.filter { it.lastRead > 0 && it.status != "Брошено" }.forEach { w ->
                val o = options(w.title.key)
                val tags = cached.find { it.first.key == w.title.key }?.second ?: w.tags
                tags.forEach { weights[it] = (weights[it] ?: 0) + 1 + o.stars }
            }
        } else terms.forEach { weights[it] = 1 }
        return cached.filter { (t, _) -> t.key != item?.key && (item != null || t.key !in library) }
            .map { (title, tags) -> title to tags.filter { it in weights }.sortedByDescending { weights[it] } }
            .filter { it.second.isNotEmpty() }.sortedByDescending { (_, tags) -> tags.sumOf { weights.getValue(it) } }.take(12)
    }
    fun record(key: String, millis: Long, date: LocalDate = LocalDate.now()) {
        val id = "$date/$key"
        activity.edit().putLong(id, activity.getLong(id, 0) + millis).apply()
    }
}
