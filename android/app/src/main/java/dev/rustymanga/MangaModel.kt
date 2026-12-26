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
val Row.caption get() = listOfNotNull(volume?.let { "Том $it" }, "Глава $number").joinToString(" · ")

enum class Section(val label: String) {
    Browse("Обзор"), Library("Библиотека"), History("История")
}

data class Selection(val volume: Volume, val rows: List<Row>, val failed: List<String>)
data class Reading(val selection: Selection, val row: Row, val pages: Pages, val page: Int, val privatePage: Boolean = false) {
    val edition get() = row.choices.first { it.index == pages.edition }
}

data class SitePage(val url: String, val selection: Selection? = null, val row: Row? = null, val edition: Int? = null, val start: Int = 0)

class MangaModel(app: Application) : AndroidViewModel(app) {
    val updates = AppUpdates(app, viewModelScope)
    val mangaApp = getApplication<MangaApp>()
    private val core get() = mangaApp.core
    val links = LibraryLinks(mangaApp, viewModelScope) { updated -> shelf = updated }
    private var searchJob: Job? = null
    private var bookJob: Job? = null
    private var pageJob: Job? = null
    private val writes = Mutex()
    var section by mutableStateOf(Section.Browse)
    var shelf by mutableStateOf<Shelf?>(null)
    var issue by mutableStateOf<String?>(null)
    var initError by mutableStateOf(false)
    var query by mutableStateOf("")
    var sort by mutableIntStateOf(0)
    var hidden by mutableStateOf(emptyList<String>())
    var byline by mutableStateOf<Byline?>(null)
    var results by mutableStateOf(emptyList<Title>())
    var searching by mutableStateOf(false)
    var catalogError by mutableStateOf(false)
    private var pending = emptyList<String>()
    private var batch = 1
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
    var failedStart = 0
        private set
    var failedRow by mutableStateOf<Row?>(null)
    var failedSelection: Selection? = null
        private set
    var reading by mutableStateOf<Reading?>(null)
    var continuous by mutableStateOf(false)
    val mark get() = shelf?.history?.firstOrNull { it.title.key == title?.key }

    init { start() }

    fun start() {
        initError = false
        viewModelScope.launch {
            try {
                shelf = withContext(Dispatchers.IO) {
                    core.shelf()
                }
                continuous = shelf!!.continuous
                links.start()
                search()
            } catch (e: Exception) {
                currentCoroutineContext().ensureActive()
                initError = true
            }
        }
    }

    fun search(append: Boolean = false) {
        searchJob?.cancel()
        if (!append) {
            results = emptyList()
            batch = 1
            pending = byline?.let { listOf(it.site) } ?: core.sites()
        }
        val sites = pending
        val term = query.trim()
        val credit = byline
        val filter = hidden
        val order = sort
        val page = batch
        searching = true
        more = false
        catalogError = false
        searchJob = viewModelScope.launch {
            val next = mutableListOf<String>()
            val seen = results.mapTo(mutableSetOf()) { it.key }
            var failed = 0
            coroutineScope {
                sites.forEach { site ->
                    launch {
                        try {
                            val r = withContext(Dispatchers.IO) {
                                core.search(site, term, credit, order, filter, page)
                            }
                            if (r.more) next.add(site)
                            results = results + r.titles.filter { seen.add(it.key) }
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
        section = Section.Browse
        byline = by
        query = ""
        search()
    }

    fun book(item: Title, resume: Mark? = null) {
        closeBook()
        title = item
        discovering = true
        bookJob = viewModelScope.launch {
            launch {
                try {
                    details = withContext(Dispatchers.IO) { core.details(item) }
                } catch (_: Exception) { ensureActive() }
            }
            val scope = this
            var complete = false
            var target = resume
            fun show(s: Selection) {
                selection = s
                val m = target ?: return
                val row = s.rows.find(m::matches) ?: return
                if (!complete && row.choices.none { !it.locked && it.site == m.title.site }) return
                target = null
                open(row, start = m.page)
            }
            try {
                val volume = withContext(Dispatchers.IO) {
                    core.discover(item, object : Preview {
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
                if (target != null) issue = "Сохранённая глава недоступна. Выберите другую."
            } catch (e: Exception) {
                ensureActive()
                issue = "Не удалось получить главы"
            } finally {
                if (isActive) discovering = false
            }
        }
    }

    private fun Volume.snapshot() = Selection(this, rows(), unavailable())

    fun closeBook() {
        sitePage = null
        bookJob?.cancel()
        closeReader()
        title = null
        details = null
        selection = null
        discovering = false
    }

    fun closeReader() {
        pageJob?.cancel()
        opening = null
        failedSelection = null
        failedRow = null
        if (reading != null) links.afterReading()
        reading = null
    }

    fun open(row: Row, choice: Int? = null, start: Int = 0, from: Selection? = selection, profile: Boolean = false) {
        val s = from ?: return
        pageJob?.cancel()
        opening = row
        failedRow = null
        pageJob = viewModelScope.launch {
            try {
                val buff = row.choices.firstOrNull {
                    it.site == "mangabuff" && it.link != null && (choice == null || choice == it.index)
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
                    reuse -> try {
                        account()
                    } catch (_: Exception) {
                        ensureActive()
                        guest(choice)
                    }
                    else -> try {
                        guest(if (preferBuff) buff?.index else choice)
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
                reading = Reading(s, row, pages, page, privatePage)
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
        val at = s.rows.indexOfFirst { it.number == r.row.number && it.volume == r.row.volume }
        val row = if (at >= 0) s.rows.getOrNull(at + delta) else null
        if (row == null) {
            issue = if (delta > 0) "Последняя глава" else "Первая глава"
        } else open(row, start = if (delta < 0 && !chapter) -1 else 0, from = s)
    }

    fun turn(index: Int) {
        val r = reading ?: return
        if (opening != null || index !in r.pages.urls.indices || r.page == index) return
        reading = r.copy(page = index)
        save()
    }

    private fun write(op: () -> Shelf) {
        viewModelScope.launch {
            try {
                writes.withLock { shelf = withContext(Dispatchers.IO) { op() } }
            } catch (e: Exception) {
                ensureActive()
                issue = "Не удалось сохранить изменения"
            }
        }
    }

    fun favorite(item: Title) = write { core.favorite(item) }

    fun status(site: String) = core.sourceStatus(site)
    fun saveMode() {
        val mode = continuous
        write { core.mode(mode) }
    }

    fun save(pin: Boolean = false) {
        val r = reading ?: return
        write { core.progress(r.selection.volume, r.row.index, r.pages.edition, r.page, 0f, pin) }
    }
}
