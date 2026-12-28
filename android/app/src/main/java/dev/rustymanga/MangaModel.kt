package dev.rustymanga

import android.app.Application
import androidx.compose.runtime.*
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.*
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import uniffi.rustymanga_mobile.*

val Title.key get() = "$site:$slug"
val Mark.key get() = "${title.key}:$volume:$number:$page"
fun Mark.matches(row: Row) = number == row.number && (row.volume == null || volume == row.volume)
val Row.caption get() = listOfNotNull(volume?.let { tr(R.string.volume_number, it) }, tr(R.string.chapter_number, number)).joinToString(" · ")

enum class Section(private val titleRes: Int) {
    Home(R.string.home), Browse(R.string.catalog), Library(R.string.my_library), New(R.string.new_tab);

    val label get() = tr(titleRes)
}

internal enum class ReadingMode {
    Auto, Pages, Strip;

    fun continuous(kind: String?, override: Boolean? = null): Boolean =
        override ?: (this == Strip || (this == Auto && kind == "Манхва"))

    companion object {
        fun from(continuous: Boolean, autoStrip: Boolean) = when {
            continuous -> Strip
            autoStrip -> Auto
            else -> Pages
        }
    }
}

class Selection(val volume: Volume, val rows: List<Row>, val failed: List<String>, val offline: Boolean = false) {
    private val parents by lazy { volume.splitParents() }
    private val whole by lazy { rows.filterNot(::isPart) }

    fun isPart(row: Row) = row.index in parents

    fun chapters(excludeSplits: Boolean) = if (excludeSplits) whole else rows

    fun resume(mark: Mark?, excludeSplits: Boolean): Row? {
        if (mark == null) return null
        val row = rows.firstOrNull(mark::matches) ?: return null
        return if (excludeSplits) parents[row.index]?.let(rows::get) ?: row else row
    }

    fun adjacent(current: Row, delta: Int, excludeSplits: Boolean): Row? {
        val at = rows.firstOrNull { it.id == current.id }?.index ?: return null
        var next = at + delta
        if (excludeSplits && delta != 0) {
            while (next in parents) next += delta
        }
        return rows.getOrNull(next)
    }
}

fun Mark?.resumePage(row: Row) = if (this?.matches(row) == true) page else 0
enum class ReadingSession { Normal, Trial, Private }

data class Reading(val selection: Selection, val row: Row, val pages: Pages, val page: Int, val privatePage: Boolean = false, val fraction: Float = 0f,
    val session: ReadingSession = ReadingSession.Normal) {
    val temporary get() = session != ReadingSession.Normal
    val edition get() = row.choices.first { it.index == pages.edition }
}

data class SitePage(val url: String, val selection: Selection? = null, val row: Row? = null, val edition: Int? = null, val start: Int = 0,
    val session: ReadingSession = ReadingSession.Normal)

class MangaModel(app: Application) : AndroidViewModel(app) {
    val updates get() = mangaApp.updates
    suspend fun awaitProgress() = writes.withLock { Unit }
    val mangaApp = getApplication<MangaApp>()
    private val core get() = mangaApp.core
    val links = LibraryLinks(mangaApp, viewModelScope) { updated ->
        shelf = updated
        viewModelScope.launch(Dispatchers.IO) { schedule(mangaApp, updated); widget(mangaApp, updated) }
    }
    val library get() = mangaApp.library
    var options by mutableStateOf(Options())
    var defaultGestures by mutableStateOf(library.defaultGestures)
        private set
    fun chooseGestures(mode: GestureMode) {
        library.defaultGestures = mode
        defaultGestures = mode
    }
    var hideRead by mutableStateOf(false)
    var spoilers by mutableStateOf(false)
    var economy by mutableStateOf(false)
    var volumeKeys by mutableStateOf(false)
    var people by mutableStateOf(emptyList<Byline>())
    var related by mutableStateOf(emptyList<Title>())
    var suggestions by mutableStateOf(emptyList<Title>())
    var stored by mutableStateOf(emptyList<Saved>())
    var loading by mutableStateOf<String?>(null)
    var checking by mutableStateOf(false)
    private var offsetJob: Job? = null
    private var downloadJob: Job? = null
    private var prefetch: Deferred<Pages?>? = null
    private var warmChoice: Int? = null
    private var warmTarget: Pair<Selection, Int>? = null
    val work get() = shelf.work(title?.key)
    val workKey get() = work?.title?.key ?: title?.key.orEmpty()
    fun resumeLink(token: String) {
        if (token == "recent") {
            shelf?.continuations()?.firstOrNull()?.let { book(it.title, it) }
        } else runCatching {
            val data = mangaApp.getSharedPreferences("alerts",0).objectAt(token)
            val item = data.getJSONArray("book").title()
            val resume = data.optString("number").takeIf { it.isNotBlank() }?.let {
                Mark(item, it, data.optString("volume").ifEmpty { null }, 0, false)
            }
            book(item, resume)
        }
    }
    fun refresh() {
        viewModelScope.launch {
            try {
                val state = writes.withLock {
                    withContext(Dispatchers.IO) { core.shelf() }.also { shelf = it }
                }
                refreshExtras(state)
            } catch (_: Exception) { ensureActive(); issue = tr(R.string.could_not_refresh_the_library) }
        }
    }
    private suspend fun refreshExtras(state: Shelf) {
        people = library.following()
        stored = withContext(Dispatchers.IO) { mangaApp.vault.list() }
        val picks = withContext(Dispatchers.Default) { library.picks(state) }
        suggestions = picks.map { it.first }
        reasons = picks.associate { it.first.key to it.second }
    }
    internal var searches by mutableStateOf(library.savedSearches())
        private set

    internal fun currentSearch(name: String) = SavedSearch(name, query, CatalogFilters(sort, hidden, choices),
        flexible, hideRead, shelf?.hideDismissed == true, byline)

    internal fun applySearch(saved: SavedSearch) {
        navigate(Section.Browse)
        query = saved.query
        byline = saved.credit
        sort = saved.filters.sort
        hidden = saved.filters.hidden
        choices = saved.filters.choices
        flexible = saved.flexible
        hideRead = saved.hideRead
        library.toggle("hideRead", hideRead)
        hideDismissed(saved.hideDismissed)
        search()
    }

    internal fun changeSearch(saved: SavedSearch, remove: Boolean = false) {
        val old = searches
        searches = when {
            remove -> old.filterNot { it.id == saved.id }
            old.any { it.id == saved.id } -> old.map { if (it.id == saved.id) saved else it }
            else -> listOf(saved) + old
        }
        synchronized(library.changes) {
            library.saveSearches(searches)
            if (remove || !saved.watch) library.changes.edit().remove("search:${saved.id}").apply()
        }
        shelf?.let { state -> viewModelScope.launch(Dispatchers.IO) { schedule(mangaApp, state) } }
    }

    fun hideDismissed(hide: Boolean) {
        if (shelf?.hideDismissed != hide) write { core.setHideDismissed(hide) }
    }

    fun dismissTitle(item: Title) {
        val editions = groups.sources(item)
        val volume = selection?.takeIf { title?.key == item.key && !it.offline }?.volume
        write { core.dismiss(item, editions, volume) }
    }

    fun restoreTitle(item: Title) = write { core.restoreDismissed(item) }

    fun waitForChapters(count: Int) {
        val item = title ?: return
        val book = selection?.takeUnless { it.offline || discovering }
        write {
            val state = core.setWait(item, count, book?.volume)
            val chosen = state.work(item.key)
            if (count > 0 && book != null && chosen != null) baseline(library, chosen.title.key, book.rows)
            schedule(mangaApp, state)
            widget(mangaApp, state)
            state
        }
    }

    fun follow(by: Byline) {
        library.follow(by)
        people = library.following()
        schedule(mangaApp, shelf!!)
        if (by in people) {
            viewModelScope.launch(Dispatchers.IO) {
                val list = runCatching { core.search(by.site, "", by, newestWorks, 1).titles }.getOrNull()
                if (list != null && by in library.following() && !library.changes.contains(by.json()))
                    library.changes.edit().putStringSet(by.json(), list.map { it.key }.toSet()).apply()
            }
        }
    }
    internal val interests = InterestState()

    fun rate(score: Int?) {
        val item = title ?: return
        val info = details
        write { core.rate(item, score, info?.genres.orEmpty(), info?.tags.orEmpty()) }
    }

    fun fillRatingTerms(item: Title, info: Details) {
        if (info.genres.isEmpty() && info.tags.isEmpty()) return
        write { core.fillRatingTerms(item, info.genres, info.tags) }
    }

    val excludeSplits get() = work?.excludeSplits == true

    fun setSplitFilter(enabled: Boolean) {
        val item = title ?: return
        val book = selection?.takeUnless { discovering }
        write {
            val state = core.setExcludeSplits(item, enabled, book?.takeUnless { it.offline }?.volume)
            val work = state.work(item.key)
            if (work != null && book != null) library.clearHidden(work, book, core.readThrough(book.volume))
            state
        }
    }

    fun edit(edit: WorkEdit, settings: Options) {
        val item = title ?: return
        val key = workKey
        val book = selection?.takeUnless { it.offline }
        val tags = details?.let { it.genres + it.tags }.orEmpty()
        options = settings
        continuous = readingMode.continuous(item.kind, edit.continuous)
        write {
            val state = core.editWork(item, edit)
            val chosen = state.work(item.key)?.title?.key ?: key
            if (chosen != key) library.movePreferences(key, chosen)
            library.save(chosen, settings)
            val updated = if (book == null) state else core.inspectBook(book.volume, tags)
            if (edit.watch && book != null) baseline(library, chosen, book.rows)
            if (!edit.watch) library.changes.edit().remove(chosen).remove("changed:$chosen").apply()
            schedule(mangaApp, updated)
            widget(mangaApp, updated)
            updated
        }
    }
    fun checkUpdates() {
        if (checking) return
        checking = true
        viewModelScope.launch {
            try {
                val result = withContext(Dispatchers.IO) { scan(mangaApp) }
                refresh()
                issue = result
            } catch (_: Exception) { ensureActive(); issue = tr(R.string.could_not_update_subscriptions) }
            finally { checking = false }
        }
    }

    private var autoStrip by mutableStateOf(library.enabled("autoStrip", true))
    private var pendingMode by mutableStateOf<ReadingMode?>(null)
    internal val readingMode get() = pendingMode ?: ReadingMode.from(shelf?.continuous == true, autoStrip)

    fun offline(item: Title, mark: Mark? = null) {
        closeBook()
        title = item
        options = library.options(workKey)
        continuous = readingMode.continuous(item.kind, work?.continuous)
        val files = stored.filter { it.title.key == item.key }
        val volume = core.localVolume(item, files.map { it.chapter })
        selection = Selection(volume, volume.rows(), emptyList(), true)
        selection!!.resume(mark, excludeSplits)?.let { open(it, start = mark.resumePage(it)) }
    }

    fun download(start: Row, count: Int) {
        if (loading != null) return
        val item = title ?: return
        val s = selection ?: return
        val chapters = s.chapters(excludeSplits).dropWhile { it.index < start.index }.take(count)
        val settings = options
        loading = tr(R.string.loading)
        downloadJob = viewModelScope.launch {
            try {
                val total = mangaApp.vault.download(item, s, chapters, settings) {
                    launch(Dispatchers.Main) { loading = it }
                }
                issue = if (total == 0) tr(R.string.no_new_free_chapters_to_download) else tr(R.string.chapters_saved, total)
            } catch (_: StorageFull) { issue = tr(R.string.storage_full) }
            catch (_: Exception) { ensureActive(); issue = tr(R.string.download_error) }
            finally { loading = null; refresh() }
        }
    }
    fun cancelDownload() { downloadJob?.cancel() }
    fun remove(records: List<Saved>) {
        viewModelScope.launch {
            try { mangaApp.vault.remove(records) }
            catch (_: Exception) { ensureActive(); issue = tr(R.string.could_not_delete_the_download) }
            refresh()
        }
    }

    private var searchJob: Job? = null
    private var bookJob: Job? = null
    private var pageJob: Job? = null
    private val writes = Mutex()
    var section by mutableStateOf(Section.Home)
    internal var shelfOrder by mutableStateOf<List<ShelfRow>>(ShelfRow.entries)
    internal data class Category(val completed: Boolean, val genres: Set<String>)
    private fun Details.category() = Category(completed, (genres + tags).map { it.trim().lowercase() }.toSet())
    internal var categories by mutableStateOf(emptyMap<String, Category>())
        private set
    internal var density by mutableStateOf(Density.Normal)
    internal var hiddenShelves by mutableStateOf(emptySet<String>())
    var featured by mutableStateOf(emptyList<Title>())
        private set
    var lengths by mutableStateOf(emptyMap<String, Int>())
        private set
    var measured by mutableStateOf(emptySet<String>())
        private set
    var measuring by mutableStateOf(false)
        private set
    private fun checked(key: String, byInfo: Boolean) = if (byInfo) key in categories else key in measured
    fun canMeasure(byInfo: Boolean) = featured.any { !checked(it.key, byInfo) }
    var similar by mutableStateOf<Title?>(null)
        private set
    private var previous: (() -> Unit)? = null
    var reasons by mutableStateOf(emptyMap<String, List<String>>())
        private set

    fun measureBooks(byInfo: Boolean) {
        if (measuring) return
        val batch = featured.filterNot { checked(it.key, byInfo) }.take(8)
        measuring = true
        viewModelScope.launch {
            try {
                for (pair in batch.chunked(2)) coroutineScope {
                    pair.forEach { book -> launch {
                        try {
                            if (byInfo) {
                                val info = withTimeout(10000) { withContext(Dispatchers.IO) { core.details(book) } }
                                categories = categories + (book.key to info.category())
                            } else {
                                val count = withTimeout(10000) { withContext(Dispatchers.IO) { core.availableChapters(book) } }
                                lengths = lengths + (book.key to count)
                                measured = measured + book.key
                            }
                        } catch (_: Exception) { ensureActive() }
                    } }
                }
            } finally { measuring = false }
        }
    }

    fun alike(book: Title, selected: List<CatalogTerm>) {
        if (previous == null) {
            val text = query
            val old = choices
            val order = sort
            val source = byline
            val list = results
            val remaining = pending
            val nextPage = batch
            val wasLoading = searching
            val oldMore = more
            val oldFlexible = flexible
            val oldSkipped = skipped
            val oldFailed = failedSites
            savedFeed = activeFeed
            activeFeed = null
            savedGroups = groups
            groups = CatalogGroups()
            val prior = section
            val oldHidden = hidden
            val error = catalogError
            previous = {
                searchJob?.cancel()
                section = prior
                query = text
                choices = old
                sort = order
                hidden = oldHidden
                byline = source
                results = list
                pending = remaining
                batch = nextPage
                activeFeed?.close()
                activeFeed = savedFeed
                savedFeed = null
                groups.close()
                groups = checkNotNull(savedGroups)
                savedGroups = null
                more = oldMore
                flexible = oldFlexible
                skipped = oldSkipped
                failedSites = oldFailed
                catalogError = error
                searching = false
                if (wasLoading) search()
            }
        }
        closeBook()
        similar = book
        section = Section.Browse
        byline = null
        query = ""
        choices = selected.distinct().map { CatalogChoice(it, false) }
        search()
    }

    fun leaveSimilar() {
        similar = null
        previous?.invoke()
        previous = null
    }

    fun navigate(page: Section) {
        if (similar != null) leaveSimilar()
        section = page
    }
    var shelf by mutableStateOf<Shelf?>(null)
    var issue by mutableStateOf<String?>(null)
    var initError by mutableStateOf(false)
    var query by mutableStateOf("")
    var sort by mutableIntStateOf(0)
    var hidden by mutableStateOf(emptyList<String>())
    var choices by mutableStateOf(emptyList<CatalogChoice>())
    var flexible by mutableStateOf(false)
    var skipped by mutableStateOf<Map<String, List<String>>>(emptyMap())
        private set
    var failedSites by mutableStateOf<List<String>>(emptyList())
        private set
    var termSites by mutableStateOf<Map<CatalogTerm, List<String>>>(emptyMap())
        private set
    var catalogTerms by mutableStateOf<List<CatalogTerm>?>(null)
        private set
    var loadingTerms by mutableStateOf(false)
        private set
    var byline by mutableStateOf<Byline?>(null)
    var results by mutableStateOf(emptyList<Title>())
    var searching by mutableStateOf(false)
    var catalogError by mutableStateOf(false)
    private var pending = emptyList<String>()
    private var batch = 1
    private var activeFeed: CatalogFeed? = null
    private var savedFeed: CatalogFeed? = null
    internal var groups by mutableStateOf(CatalogGroups())
        private set
    private var savedGroups: CatalogGroups? = null

    override fun onCleared() {
        activeFeed?.close()
        savedFeed?.close()
        groups.close()
        savedGroups?.close()
        super.onCleared()
    }
    var more by mutableStateOf(false)
    var title by mutableStateOf<Title?>(null)
    var details by mutableStateOf<Details?>(null)
    var selection by mutableStateOf<Selection?>(null)
    var discovering by mutableStateOf(false)
    var sitePage by mutableStateOf<SitePage?>(null)
    var opening by mutableStateOf<Row?>(null)
    var buffSignedIn by mutableStateOf<Boolean?>(null)
        private set
    fun updateBuffSession(signedIn: Boolean) {
        buffSignedIn = signedIn
        viewModelScope.launch(Dispatchers.IO) { android.webkit.CookieManager.getInstance().flush() }
    }
    var failedSession = ReadingSession.Normal
        private set
    var failedStart = 0
        private set
    var failedRow by mutableStateOf<Row?>(null)
    var failedSelection: Selection? = null
        private set
    var reading by mutableStateOf<Reading?>(null)
    var continuous by mutableStateOf(false)
    val mark get() = shelf?.history?.firstOrNull { it.title.key == title?.key || work?.contains(it.title.key) == true }

    init { start() }

    fun start() {
        initError = false
        viewModelScope.launch {
            try {
                shelf = withContext(Dispatchers.IO) {
                    val current = library.migrateStars(core)
                    val missing = current.works.filter { it.title.cover.isNullOrBlank() }.map { it.title.key }.toSet()
                    if (missing.isEmpty()) current else {
                        val known = (library.known().map { it.first } + current.history.map { it.title } + mangaApp.vault.list().map { it.title })
                            .filter { it.key in missing && !it.cover.isNullOrBlank() }.distinctBy { it.key }
                        if (known.isEmpty()) current else core.restoreCards(known)
                    }
                }
                continuous = shelf!!.continuous
                withContext(Dispatchers.IO) { library.prefs.all }
                val rows = library.prefs.getString("shelfOrder", null).orEmpty().split(", ")
                shelfOrder = (rows.mapNotNull { name -> ShelfRow.entries.find { it.name == name } } + ShelfRow.entries).distinct()
                density = Density.entries.find { it.name == library.prefs.getString("density", null) } ?: Density.Normal
                hiddenShelves = library.prefs.getStringSet("hiddenShelves", emptySet()).orEmpty()
                economy = library.enabled("economy")
                hideRead = library.enabled("hideRead")
                spoilers = library.enabled("spoilers")
                volumeKeys = library.enabled("volume")
                refreshExtras(shelf!!)
                links.start()
                search()
            } catch (e: Exception) {
                currentCoroutineContext().ensureActive()
                initError = true
            }
        }
    }

    fun loadTerms() {
        if (loadingTerms || !catalogTerms.isNullOrEmpty()) return
        loadingTerms = true
        viewModelScope.launch {
            try {
                val options = withTimeoutOrNull(22000) {
                    withContext(Dispatchers.IO) {
                        core.catalogTerms().sortedBy { it.term.name.lowercase() }
                    }
                }.orEmpty()
                termSites = options.associate { it.term to it.sites }
                catalogTerms = termSites.keys.toList()
            } catch (_: Exception) {
                ensureActive()
                catalogTerms = emptyList()
            } finally { loadingTerms = false }
        }
    }

    fun search(append: Boolean = false) {
        if (append && (searching || !more)) return
        searchJob?.cancel()
        if (!append) {
            activeFeed?.close()
            activeFeed = null
            groups.close()
            groups = CatalogGroups()
            skipped = emptyMap()
            failedSites = emptyList()
            results = emptyList()
            batch = 1
            pending = byline?.let { listOf(it.site) } ?: core.sites()
        }
        val sites = pending
        val term = query.trim()
        val credit = byline
        val filter = hidden
        val options = CatalogFilters(sort, filter, choices)
        val page = batch
        val homeFeed = !append && options.choices.isEmpty() && credit == null && term.isBlank() && similar == null
        searching = true
        more = false
        catalogError = false
        val flexibleSearch = flexible
        val timeline = if (append) activeFeed != null else credit == null && (options.sort == 1 || options.choices.isNotEmpty())
        searchJob = viewModelScope.launch {
            if (timeline) {
                try {
                    val cursor = activeFeed ?: core.catalogFeed(term, options, flexibleSearch).also {
                        if (!isActive) it.close()
                        ensureActive()
                        activeFeed = it
                    }
                    val start = results.size
                    var rounds = 0
                    do {
                        val part = cursor.next()
                        ensureActive()
                        skipped = skipped + part.skipped
                        failedSites = (failedSites + part.failed).distinct()
                        results = results + part.titles
                        more = part.more
                        if (homeFeed) featured = mergeTitles(results).map { it.first() }
                        rounds++
                    } while (more && rounds < 3 && mergeTitles(results.drop(start)).count { group ->
                        !hideRead || group.none { shelf.work(it.key)?.status == "Прочитано" }
                    } < 10)
                    catalogError = failedSites.isNotEmpty() && results.isEmpty() && !more
                    if (!more) {
                        cursor.close()
                        activeFeed = null
                    }
                } catch (_: Exception) {
                    ensureActive()
                    catalogError = true
                } finally {
                    if (isActive) searching = false
                }
                return@launch
            }
            if (!append && options.sort == 0 && credit == null && options.choices.isEmpty() && term.isNotBlank() && '#' !in term) {
                results = withContext(Dispatchers.Default) {
                    (library.known().map { it.first } + shelf!!.works.filterNot { it.ratingOnly }.map { it.title }).distinctBy { it.key }
                        .filter { it.kind !in filter && it.names().any { name -> name.contains(term, true) } }
                }
            }
            val next = mutableListOf<String>()
            val seen = results.mapTo(mutableSetOf()) { it.key }
            var failed = 0
            coroutineScope {
                sites.forEach { site ->
                    launch {
                        try {
                            val r = withContext(Dispatchers.IO) {
                                core.search(site, term, credit, options, page)
                            }
                            if (r.more) next.add(site)
                            results = results + r.titles.filter { seen.add(it.key) }
                            if (homeFeed) featured = mergeTitles(results).map { group ->
                                group.firstOrNull { !it.cover.isNullOrBlank() } ?: group.first()
                            }
                        } catch (e: Exception) {
                            ensureActive()
                            failed++
                        }
                    }
                }
            }
            pending = next
            batch++
            more = next.isNotEmpty()
            catalogError = failed > 0 && results.isEmpty()
            searching = false
        }
    }

    fun browse(by: Byline) {
        closeBook()
        navigate(Section.Browse)
        byline = by
        choices = emptyList()
        query = ""
        search()
    }

    private var rememberCard = true

    fun book(item: Title, resume: Mark? = null) {
        closeBook()
        if (resume != null && stored.any { it.title.key == item.key && it.chapter.number == resume.number && it.chapter.volume == resume.volume }) {
            offline(item, resume)
            return
        }
        title = item
        options = library.options(workKey)
        continuous = readingMode.continuous(item.kind, work?.continuous)
        discovering = true
        val editions = if (section == Section.Browse) groups.sources(item) else emptyList()
        bookJob = viewModelScope.launch {
            launch {
                try {
                    val info = withContext(Dispatchers.IO) { core.details(item) }
                    details = info
                    categories = categories + (item.key to info.category())
                    related = withContext(Dispatchers.IO) {
                        library.related(shelf!!, item, info)
                    }
                } catch (_: Exception) { ensureActive() }
            }
            val scope = this
            var complete = false
            var target = resume
            fun show(s: Selection) {
                selection = s
                val m = target ?: return
                if (!complete && excludeSplits) return
                val row = s.resume(m, excludeSplits) ?: return
                if (!complete && row.choices.none { !it.locked && it.site == m.title.site }) return
                target = null
                open(row, start = m.resumePage(row))
            }
            try {
                val volume = withContext(Dispatchers.IO) {
                    core.discoverEditions(item, editions, object : Preview {
                        override fun update(volume: Volume) {
                            scope.launch {
                                val s = withContext(Dispatchers.Default) { volume.snapshot() }
                                if (!complete && s.rows.size >= (selection?.rows?.size ?: 0)) show(s)
                            }
                        }
                    })
                }
                val final = withContext(Dispatchers.Default) { volume.snapshot() }
                complete = true
                show(final)
                lengths = lengths + (item.key to final.rows.count { it.available })
                measured = measured + item.key
                if (work?.ratingOnly == false || excludeSplits) {
                    val before = work
                    write {
                        val state = core.inspectBook(volume, emptyList())
                        state.work(item.key)?.let {
                            library.clearHidden(it, final, core.readThrough(volume))
                            if (mangaApp.remind(before, it)) widget(mangaApp, state)
                        }
                        state
                    }
                }
                if (target != null) issue = tr(R.string.missing_chapter)
            } catch (e: Exception) {
                ensureActive()
                issue = tr(R.string.could_not_load_chapters)
            } finally {
                if (isActive) discovering = false
            }
        }
    }

    private fun Volume.snapshot() = Selection(this, rows(), unavailable())

    fun closeBook() {
        val item = title
        val info = details
        if (rememberCard && item != null && info != null) {
            viewModelScope.launch(Dispatchers.IO) { library.remember(item, info) }
        }
        rememberCard = true
        sitePage = null
        bookJob?.cancel()
        closeReader()
        title = null
        related = emptyList()
        continuous = shelf?.continuous ?: false
        details = null
        selection = null
        discovering = false
    }

    fun closeReader() {
        pageJob?.cancel()
        prefetch?.cancel()
        prefetch = null
        warmTarget = null
        if (offsetJob?.isActive == true) { offsetJob?.cancel(); save() }
        opening = null
        failedSelection = null
        failedRow = null
        if (reading?.temporary == true) continuous = readingMode.continuous(title?.kind, work?.continuous)
        if (reading?.temporary == false) links.afterReading()
        reading = null
    }

    fun continueTrial() {
        val r = reading?.takeIf { it.session == ReadingSession.Trial } ?: return
        if (opening != null) return
        rememberCard = true
        reading = r.copy(session = ReadingSession.Normal)
        save()
    }

    fun open(row: Row, choice: Int? = null, start: Int = 0, from: Selection? = selection, profile: Boolean = false,
        session: ReadingSession = reading?.session ?: ReadingSession.Normal) {
        val s = from ?: return
        rememberCard = session == ReadingSession.Normal
        failedSession = session
        val selected = choice ?: if (s.offline) null else options.preferred(row)
        val startAt = if (session == ReadingSession.Normal && mark?.matches(row) == true && mark?.page == start) work?.offset ?: 0f else 0f
        val local = stored.firstOrNull { it.title.key == title?.key && it.id == row.id }
        val savedChoice = local?.let { file -> row.choices.find {
            it.site == file.chapter.site && (selected == null || selected == it.index) &&
                (file.chapter.team == null || it.label.startsWith(file.chapter.team + " · "))
        } }
        if (s.offline && (local == null || savedChoice == null)) { issue = tr(R.string.download_not_found); return }
        pageJob?.cancel()
        if (!row.available && savedChoice == null && row.choices.none { it.site == "mangabuff" && it.link != null }) {
            opening = null
            failedStart = start
            failedSelection = s
            failedRow = row
            return
        }
        opening = row
        failedRow = null
        pageJob = viewModelScope.launch {
            try {
                val choice = selected
                val buff = row.choices.firstOrNull {
                    it.site == "mangabuff" && it.link != null && (choice == null || choice == it.index) &&
                        (!it.locked || choice != null || !row.available)
                }
                val preferBuff = buff != null && (choice != null ||
                    (reading?.edition?.site ?: title?.site) == "mangabuff")
                var privatePage = false
                suspend fun guest(index: Int?) = withContext(Dispatchers.IO) {
                    core.chapter(s.volume, row.index, index)
                }
                suspend fun account(): Pages {
                    val edition = requireNotNull(buff)
                    val request = SitePage(requireNotNull(edition.link), s, row, edition.index)
                    val pages = loadBuffChapter(getApplication(), request) { buffSignedIn = it }
                    privatePage = true
                    return pages
                }
                val reuse = preferBuff && reading?.privatePage == true && reading?.edition?.site == "mangabuff"
                val pages = when {
                    profile -> account()
                    local != null && savedChoice != null -> local.pages(savedChoice.index)
                    reuse -> try {
                        account()
                    } catch (_: Exception) {
                        ensureActive()
                        guest(choice)
                    }
                    else -> try {
                        val warm = if (warmTarget?.first === s && warmTarget?.second == row.index && choice == warmChoice)
                            prefetch?.await() else null
                        warm ?: guest(if (preferBuff) buff?.index else choice)
                    } catch (guestError: Exception) {
                        ensureActive()
                        if (buff == null) throw guestError
                        try {
                            account()
                        } catch (e: Exception) {
                            ensureActive()
                            if (choice != null || !preferBuff || row.choices.none { it.site != "mangabuff" && !it.locked }) throw e
                            guest(null)
                        }
                    }
                }
                val page = if (start < 0) pages.urls.lastIndex else start.coerceAtMost(pages.urls.lastIndex)
                val last = reading
                if (session == ReadingSession.Normal && last != null && last.page == last.pages.urls.lastIndex && last.row.index < row.index && library.enabled("clean")) {
                    val finished = stored.filter { it.title.key == title?.key && it.id == last.row.id }
                    if (finished.isNotEmpty()) remove(finished)
                }
                offsetJob?.cancel()
                prefetch?.cancel()
                prefetch = null
                warmTarget = null
                reading = Reading(s, row, pages, page, privatePage, startAt, session)
                save()
            } catch (e: Exception) {
                ensureActive()
                failedStart = start
                failedSelection = s
                failedRow = row
            } finally {
                if (isActive) opening = null
            }
        }
    }

    fun step(delta: Int, chapter: Boolean = false) {
        val r = reading ?: return
        if (opening != null) return
        if (!chapter && r.page + delta in r.pages.urls.indices) {
            turn(r.page + delta)
            return
        }
        val s = selection ?: r.selection
        val row = s.adjacent(r.row, delta, excludeSplits)
        if (row == null) {
            issue = if (delta > 0) tr(R.string.last_chapter) else tr(R.string.first_chapter)
        } else open(row, start = if (delta < 0 && !chapter) -1 else 0, from = s)
    }

    fun turn(index: Int) {
        val r = reading ?: return
        if (opening != null || index !in r.pages.urls.indices || r.page == index) return
        offsetJob?.cancel()
        reading = r.copy(page = index, fraction = 0f)
        save()
    }

    fun position(index: Int, fraction: Float) {
        val r = reading ?: return
        if (opening != null || r.page != index || kotlin.math.abs(r.fraction - fraction) < .0002f) return
        reading = r.copy(fraction = fraction)
        offsetJob?.cancel()
        if (!r.temporary) offsetJob = viewModelScope.launch { delay(600); save() }
    }

    fun warm(r: Reading) {
        if (r.temporary || r.privatePage || economy || r.selection.offline || !mangaApp.canPrefetch()) return
        val s = selection ?: r.selection
        val row = s.adjacent(r.row, 1, excludeSplits) ?: return
        if (warmTarget?.first === s || !row.available) return
        val prefer = options.preferred(row)
        if (row.choices.any { it.site == "mangabuff" } && (r.edition.site == "mangabuff" || prefer != null)) return
        prefetch?.cancel()
        warmChoice = prefer
        warmTarget = s to row.index
        prefetch = viewModelScope.async(Dispatchers.IO) {
            try {
                val pages = core.chapter(s.volume, row.index, prefer)
                launch { runCatching { mangaApp.pages.open(pages.urls.first(), pages.referer).recycle() } }
                pages
            } catch (_: Exception) { ensureActive(); null }
        }
    }
    private fun write(op: () -> Shelf) {
        viewModelScope.launch {
            try {
                writes.withLock { shelf = withContext(Dispatchers.IO) { op() } }
            } catch (e: Exception) {
                ensureActive()
                issue = tr(R.string.could_not_save_changes)
            }
        }
    }

    fun favorite(item: Title) = write { core.favorite(item) }

    fun status(site: String) = networkLabel(core.sourceStatus(site))
    internal fun setReadingMode(mode: ReadingMode) {
        if (readingMode == mode) return
        pendingMode = mode
        viewModelScope.launch {
            try {
                writes.withLock {
                    val updated = withContext(Dispatchers.IO) { core.mode(mode == ReadingMode.Strip) }
                    shelf = updated
                    autoStrip = mode == ReadingMode.Auto
                    library.toggle("autoStrip", autoStrip)
                    if (title == null) continuous = updated.continuous
                }
            } catch (_: Exception) {
                ensureActive()
                issue = tr(R.string.could_not_save_changes)
            } finally {
                if (pendingMode == mode) pendingMode = null
            }
        }
    }

    fun save(pin: Boolean = false) {
        val r = reading?.takeUnless { it.temporary } ?: return
        val key = workKey
        val tags = details?.let { it.genres + it.tags }.orEmpty()
        val describe = work?.tags.isNullOrEmpty() && tags.isNotEmpty() && !r.selection.offline
        write {
            if (describe) core.inspectBook(r.selection.volume, tags)
            val next = core.progress(r.selection.volume, r.row.index, r.pages.edition, r.page, r.fraction, pin)
            if (r.page == r.pages.urls.lastIndex && (r.page > 0 || r.fraction > 0f)) {
                val read = library.read.getStringSet(key, emptySet()).orEmpty()
                if (r.row.id !in read) library.read.edit().putStringSet(key, read + r.row.id).apply()
            }
            if (library.changes.contains("changed:$key")) {
                val through = core.readThrough(r.selection.volume) ?: r.row.index
                library.updateChanges(key, remove = r.selection.rows.take(through + 1)
                    .filter { it.available }.mapTo(mutableSetOf()) { it.id })
            }
            widget(mangaApp, next)
            next
        }
    }
}
