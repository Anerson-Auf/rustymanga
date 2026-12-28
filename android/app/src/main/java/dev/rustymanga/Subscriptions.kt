package dev.rustymanga

import android.Manifest
import android.app.*
import android.app.job.*
import android.appwidget.*
import android.content.*
import android.content.pm.PackageManager
import android.net.ConnectivityManager
import android.os.Build
import android.widget.RemoteViews
import kotlinx.coroutines.*
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import org.json.JSONObject
import uniffi.rustymanga_mobile.*
import java.util.UUID

val newestWorks = CatalogFilters(3, emptyList(), emptyList())

private const val JobId = 1817
private val scanLock = Mutex()
fun MangaApp.canPrefetch(): Boolean {
    val net = getSystemService(ConnectivityManager::class.java) ?: return false
    val am = getSystemService(ActivityManager::class.java) ?: return false
    if (am.isLowRamDevice || net.isActiveNetworkMetered || net.activeNetwork == null) return false
    val memory = ActivityManager.MemoryInfo()
    am.getMemoryInfo(memory)
    return !memory.lowMemory && memory.availMem > memory.threshold * 2
}

fun schedule(app: MangaApp, shelf: Shelf) {
    val scheduler = app.getSystemService(JobScheduler::class.java) ?: return
    if (shelf.works.none { it.watch || app.library.options(it.title.key).auto > 0 } && app.library.following().isEmpty() && app.library.savedSearches().none { it.watch }) {
        scheduler.cancel(JobId)
        return
    }
    val network = if (app.library.enabled("economy")) JobInfo.NETWORK_TYPE_UNMETERED else JobInfo.NETWORK_TYPE_ANY
    @Suppress("DEPRECATION")
    if (scheduler.getPendingJob(JobId)?.networkType == network) return
    scheduler.schedule(JobInfo.Builder(JobId, ComponentName(app, LibraryJob::class.java))
        .setRequiredNetworkType(network)
        .setRequiresBatteryNotLow(true).setRequiresStorageNotLow(true).setPersisted(true)
        .setPeriodic(6 * 3600000L).build())
}

class LibraryJob : JobService() {
    private var task: Job? = null
    override fun onStartJob(params: JobParameters): Boolean {
        task = CoroutineScope(Dispatchers.IO).launch {
            try {
                withTimeoutOrNull(8 * 60000L) { scan(application as MangaApp) }
                jobFinished(params, false)
            } catch (_: Exception) { if (isActive) jobFinished(params, true) }
        }
        return true
    }
    override fun onStopJob(params: JobParameters): Boolean { task?.cancel(); return true }
}

internal fun Library.updateChanges(key: String, remove: Set<String> = emptySet(), add: List<String> = emptyList()) {
    if (remove.isEmpty() && add.isEmpty()) return
    synchronized(changes) {
        val name = "changed:$key"
        val previous = changes.getStringSet(name, emptySet()).orEmpty()
        if (add.isEmpty() && remove.none { it in previous }) return
        val next = (previous - remove) + add
        if (next.isEmpty()) changes.edit().remove(name).apply()
        else changes.edit().putStringSet(name, next).apply()
    }
}

internal fun Library.clearLocked(work: WorkInfo, rows: List<Row>, failed: List<String>) {
    val key = work.title.key
    if (!changes.contains("changed:$key")) return
    if (work.title.site in failed || work.aliases.any { it.substringBefore(':') in failed }) return
    updateChanges(key, rows.filterNot { it.available }.mapTo(mutableSetOf()) { it.id })
}

internal fun Library.clearHidden(work: WorkInfo, book: Selection, through: Int?) {
    val key = work.title.key
    if (!changes.contains("changed:$key")) return
    if (!book.offline) clearLocked(work, book.rows, book.failed)
    val remove = book.rows.asSequence().filter {
        (work.excludeSplits && book.isPart(it)) || (it.available && it.index <= (through ?: -1))
    }.mapTo(mutableSetOf()) { it.id }
    updateChanges(key, remove)
}

private fun fingerprint(row: Row) = row.choices.filterNot { it.locked }.map { it.label }.distinct().sorted()
private fun versions(rows: List<Row>, old: JSONObject) = old.apply {
    for (row in rows) {
        val labels = fingerprint(row)
        if (labels.isNotEmpty()) put(row.id, org.json.JSONArray((optJSONArray(row.id)?.strings().orEmpty() + labels).distinct()))
    }
}
fun baseline(library: Library, key: String, rows: List<Row>) {
    if (!library.changes.contains(key)) library.changes.put(key, versions(rows, JSONObject()))
}

suspend fun scan(app: MangaApp): String = scanLock.withLock {
    val lib = app.library
    var count = 0
    var failed = 0
    val shelf = app.core.shelf()
    val targets = shelf.works.filter { it.watch || lib.options(it.title.key).auto > 0 }
    for (w in targets) {
        currentCoroutineContext().ensureActive()
        val key = w.title.key
        try {
            val volume = app.core.discover(w.title, object: Preview { override fun update(volume: Volume) { volume.close() } })
            val book = Selection(volume, volume.rows(), volume.unavailable())
            if (book.rows.isEmpty()) { failed++; continue }
            val updated = app.core.inspectBook(volume, emptyList())
            val current = updated.work(key) ?: continue
            val rows = book.chapters(current.excludeSplits)
            val through = app.core.readThrough(volume)
            lib.clearHidden(current, book, through)
            val old = lib.changes.objectAt(key)
            val added = if (old.length() == 0) emptyList() else rows.filter { row ->
                if (row.index <= (through ?: -1)) return@filter false
                val labels = old.optJSONArray(row.id)?.strings().orEmpty()
                fingerprint(row).any { it !in labels }
            }
            if (app.remind(w, current)) {
                count += current.unread
                widget(app, updated)
            } else if (w.watch && current.watch && current.waitFor == 0 && added.isNotEmpty()) {
                count += added.size
                val row = added.first()
                val label = if (old.has(row.id)) tr(R.string.new_translation) else tr(R.string.new_chapter)
                app.alert(w.title, "$label · ${row.number}" + if (added.size > 1) "  +${added.size - 1}" else "", row)
                lib.updateChanges(key, add = added.map { it.id })
            }
            lib.changes.put(key, versions(book.rows, old))
            val options = lib.options(key)
            if (options.auto > 0 && app.canPrefetch() && !lib.enabled("economy")) {
                val mark = updated.history.find { w.contains(it.title.key) }
                val resume = book.resume(mark, current.excludeSplits)
                val start = rows.indexOfFirst { it.index == resume?.index } + 1
                app.vault.download(w.title, book, rows.drop(start).take(options.auto).takeWhile { it.available }, options)
            }
        } catch (_: Exception) { currentCoroutineContext().ensureActive(); failed++ }
    }
    for (search in lib.savedSearches().filter { it.watch }) {
        try {
            val matches = search.matches(app.core, shelf)
            val fresh = lib.newMatches(search, matches.groups, matches.sites).filter { (shelf.work(it.key)?.waitFor ?: 0) == 0 }
            count += fresh.size
            fresh.firstOrNull()?.let { app.alert(it, tr(R.string.search_alert, search.name, fresh.size), null) }
        } catch (_: Exception) { currentCoroutineContext().ensureActive(); failed++ }
    }
    for (by in lib.following()) {
        try {
            val works = app.core.search(by.site, "", by, newestWorks, 1).titles
            val known = lib.changes.getStringSet(by.json(), null)
            if (known != null && known.isNotEmpty()) {
                val fresh = works.filter { it.key !in known && (shelf.work(it.key)?.waitFor ?: 0) == 0 }
                count += fresh.size
                fresh.firstOrNull()?.let { app.alert(it, tr(R.string.new_item_by, by.name), null) }
            }
            if (works.isNotEmpty()) lib.changes.edit().putStringSet(by.json(),
                (works.map { it.key } + known.orEmpty()).distinct().take(500).toSet()).apply()
        } catch (_: Exception) { currentCoroutineContext().ensureActive(); failed++ }
    }
    when {
        count > 0 -> tr(R.string.updates_count, count)
        failed > 0 -> tr(R.string.some_sources_did_not_respond)
        else -> tr(R.string.no_new_chapters_or_titles)
    }
}

private fun Context.openLink(key: String) = PendingIntent.getActivity(this, key.hashCode(),
    Intent(this, MainActivity::class.java).setAction("dev.rustymanga.READ").putExtra("open", key)
        .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP),
    PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)

internal fun MangaApp.remind(before: WorkInfo?, current: WorkInfo): Boolean {
    val threshold = before?.waitFor ?: return false
    if (threshold <= 0 || !current.watch || current.waitFor != 0 || current.unread < threshold) return false
    alert(current.title, tr(R.string.chapters_ready, current.unread), null)
    return true
}

private fun MangaApp.alert(title: Title, line: String, row: Row?) {
    if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) return
    val manager = getSystemService(NotificationManager::class.java) ?: return
    val channel = "chapters"
    manager.createNotificationChannel(NotificationChannel(channel, tr(R.string.following), NotificationManager.IMPORTANCE_DEFAULT))
    val token = UUID.randomUUID().toString()
    val prefs = getSharedPreferences("alerts",0)
    val existing = prefs.all
    if (existing.size >= 100) prefs.edit().remove(existing.minByOrNull { JSONObject(it.value.toString()).optLong("time") }!!.key).apply()
    prefs.put(token, JSONObject().put("time",System.currentTimeMillis()).put("book",title.json())
        .put("number",row?.number).put("volume",row?.volume))
    val notification = Notification.Builder(this,channel).setSmallIcon(R.drawable.fox)
        .setContentTitle(title.name).setContentText(line).setAutoCancel(true).setContentIntent(openLink(token)).build()
    manager.notify(title.key.hashCode(),notification)
}

class ContinueWidget : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
        val pending = goAsync()
        CoroutineScope(Dispatchers.IO).launch {
            try { widget(context, (context.applicationContext as MangaApp).core.shelf()) }
            finally { pending.finish() }
        }
    }
}
fun widget(context: Context, shelf: Shelf) {
    val manager = AppWidgetManager.getInstance(context)
    val ids = manager.getAppWidgetIds(ComponentName(context, ContinueWidget::class.java))
    if (ids.isEmpty()) return
    val mark = shelf.continuations().firstOrNull()
    val view = RemoteViews(context.packageName, R.layout.continue_widget)
    view.setTextViewText(R.id.chapter, tr(R.string.continue_reading))
    if (mark != null) {
        view.setTextViewText(R.id.book, mark.title.name)
        view.setTextViewText(R.id.chapter, tr(R.string.reading_position, mark.number, mark.page + 1))
    }
    view.setOnClickPendingIntent(R.id.resume, context.openLink("recent"))
    manager.updateAppWidget(ids, view)
}
