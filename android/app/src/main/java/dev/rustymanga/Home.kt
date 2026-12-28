package dev.rustymanga

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.grid.*
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.*
import androidx.compose.ui.platform.*
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import uniffi.rustymanga_mobile.*

@Composable
fun Home(m: MangaModel) {
    var filters by rememberSaveable { mutableStateOf(false) }
    var sync by rememberSaveable { mutableStateOf(false) }
    var accounts by remember { mutableStateOf(false) }
    var personalize by remember { mutableStateOf(false) }
    var settings by rememberSaveable { mutableStateOf(false) }
    var interestQuery by rememberSaveable { mutableStateOf("") }
    var libraryQuery by rememberSaveable { mutableStateOf("") }
    var filter by rememberSaveable { mutableStateOf("Все") }
    var folder by rememberSaveable { mutableStateOf<String?>(null) }
    var tag by rememberSaveable { mutableStateOf<String?>(null) }
    var matches by remember { mutableStateOf(emptyList<Title>()) }
    var searchDialog by remember { mutableStateOf(false) }
    var stats by remember { mutableStateOf(false) }
    var gallery by remember { mutableStateOf(false) }
    var confirm by remember { mutableStateOf<List<Saved>?>(null) }
    val focus = LocalFocusManager.current
    val request = notifications()
    val browsing = m.section == Section.Browse
    val lib = m.shelf!!
    val ignored = dismissedKeys(m, when {
        browsing && (lib.hideDismissed || m.similar != null) -> m.results
        m.section == Section.Home -> m.featured + m.suggestions
        else -> emptyList()
    })
    val featured = remember(m.featured, ignored) { m.featured.filterNot { it.key in ignored } }
    val suggestions = remember(m.suggestions, ignored) { m.suggestions.filterNot { it.key in ignored } }
    val calendar = if (m.section == Section.Library && filter == "Календарь") unlocks(m) else null
    val groups = m.groups
    if (browsing) LaunchedEffect(groups, lib) {
        snapshotFlow { m.results }.collect { rows ->
            groups.verify(m.mangaApp.core, rows, lib)
        }
    }
    val merged by remember(groups, lib, browsing, ignored) {
        derivedStateOf {
            if (!browsing) emptyList() else groups.visible(m.results).filterNot { group ->
                group.any { it.key in ignored } || m.hideRead && group.any { lib.work(it.key)?.status == "Прочитано" }
            }
        }
    }
    val home = m.section == Section.Home
    val interests = m.section == Section.Library && filter == "Интересы"
    if (interests) {
        LaunchedEffect(lib, m.interests.revision) {
            m.interests.load(m.mangaApp.core, lib)
        }
    }
    val recent = remember(lib) { lib.continuations().distinctBy { it.title.key }.take(12) }
    val fresh = remember(lib, m.checking) { lib.works.filter { updates(m, it).isNotEmpty() }.sortedByDescending { it.lastRead } }
    fun enabled(row: ShelfRow) = row.name !in m.hiddenShelves
    val full: LazyGridItemSpanScope.() -> GridItemSpan = { GridItemSpan(maxLineSpan) }
    val homeState = rememberLazyGridState()
    val browseState = rememberLazyGridState()
    val libraryState = rememberLazyGridState()
    val newState = rememberLazyGridState()
    val state = when (m.section) {
        Section.Home -> homeState
        Section.Browse -> browseState
        Section.Library -> libraryState
        Section.New -> newState
    }
    if (settings) {
        SettingsScreen(m, onSites = { accounts = true }, onSync = { sync = true }) { settings = false }
    } else Column {
        val font = LocalDensity.current.fontScale
        LazyVerticalGrid(
            columns = GridCells.Adaptive(if (font > 1.15f) 132.dp else m.density.size.dp),
            state = state, modifier = Modifier.weight(1f),
            contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = 16.dp),
            horizontalArrangement = Arrangement.spacedBy(9.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp)
        ) {
            item(span = full) {
                Row(Modifier.fillMaxWidth().padding(top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    Image(painterResource(R.drawable.fox), null, Modifier.size(39.dp))
                    Spacer(Modifier.width(8.dp))
                    Text(if (home) "RustyManga" else m.section.label, fontWeight = FontWeight.Bold,
                        fontSize = if (m.section == Section.Library) 20.sp else 23.sp, modifier = Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                    if (m.section == Section.Library) Tool(tr(R.string.saved_panels), { gallery = true }) { Symbol(Glyph.Crop) }
                    if (browsing) Tool(tr(R.string.saved_searches), { focus.clearFocus(); searchDialog = true }) {
                        Symbol(Glyph.Bookmark, if (m.searches.isNotEmpty()) Link else TextMain)
                    }
                    if (home) Tool(tr(R.string.customize_home), { personalize = true }) { Icon(Icons.Default.Edit, null) }
                    if (m.section == Section.Library) Tool(tr(R.string.statistics), { stats = true }) { Symbol(Glyph.Stats) }
                    Tool(tr(R.string.settings), { settings = true }) { Icon(Icons.Default.Settings, null) }
                }
            }
            if (home) {
                if (!m.updates.busy && m.updates.release != null &&
                    (m.updates.ready != null || !m.updates.autoDownload)) {
                    item(span = full, key = "app-update") { UpdateNotice(m.updates) }
                }
                if (recent.isNotEmpty()) item(span = full, key = "recent") {
                    key(recent.first().key) { ContinueShelf(m, recent) }
                }
                m.shelfOrder.filter(::enabled).forEach { shelf ->
                    if (shelf == ShelfRow.Fresh && fresh.isNotEmpty()) item(span = full, key = "fresh") {
                        Column { FreshShelf(m, fresh) }
                    }
                    if (shelf == ShelfRow.Picks && suggestions.isNotEmpty()) item(span = full, key = "picks") {
                        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            Heading(tr(R.string.for_you))
                            RelatedRow(m, suggestions, m.reasons)
                        }
                    }
                    if (shelf == ShelfRow.Mood && featured.isNotEmpty()) item(span = full, key = "mood") { MoodShelf(m, featured) }
                    if (shelf == ShelfRow.Popular && featured.isNotEmpty()) {
                        item(span = full) { Heading(tr(R.string.popular)) }
                        items(featured.take(18), key = { it.key }) { title -> Tile(title) { m.book(title) } }
                    }
                }
                if (featured.isEmpty() && m.searching) item(span = full) { RunningFox() }
                if (featured.isEmpty() && !m.searching && m.catalogError && m.choices.isEmpty() && m.query.isBlank() && m.byline == null)
                    item(span = full) { Retry(tr(R.string.recommendations_failed)) { m.search() } }
                item(span = full) { TextButton({ m.navigate(Section.Browse) }) { Text(tr(R.string.browse_the_catalog)) } }
            } else if (m.section == Section.New) {
                item(span = full) {
                    TextButton(m::checkUpdates, enabled = !m.checking) { Text(if (m.checking) tr(R.string.checking) else tr(R.string.check_for_updates)) }
                }
                if (fresh.isEmpty()) item(span = full) {
                    Caption(tr(R.string.subscriptions_empty), lines = 3)
                }
                items(fresh, key = { it.title.key }) { work ->
                    Column {
                        Tile(work.title) { m.book(work.title) }
                        Caption(updates(m, work).joinToString(", ", prefix = tr(R.string.short_chapter), limit = 3) { it.substringAfter(':') }, lines = 2)
                    }
                }
            } else if (browsing) {
                m.similar?.let { book ->
                    item(span = full) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Tool(tr(R.string.back_to_results), m::leaveSimilar) { Icon(Icons.Default.Close, null) }
                            Heading(tr(R.string.more_like, book.name))
                        }
                    }
                }
                item(span = full, key = "catalog-search") {
                    SearchBox(m.query, { m.query = it }, tr(R.string.title_or_tags), { m.search() }) {
                        Tool(tr(R.string.filters), { focus.clearFocus(); filters = true }) {
                            val active = m.choices.isNotEmpty() || m.hidden.isNotEmpty() || m.sort != 0 || m.hideRead || m.flexible || lib.hideDismissed
                            Symbol(Glyph.Filter, if (active) Link else TextMain)
                        }
                    }
                }
                if (m.choices.isNotEmpty() || (m.flexible && m.byline == null)) item(span = full) {
                    SelectedTerms(m.choices, m.flexible && m.byline == null, {
                        m.flexible = false
                        m.search()
                    }) { choice ->
                        m.choices = m.choices - choice
                        m.search()
                    }
                }
                val by = m.byline
                if (by != null) {
                    item(span = full) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Column(Modifier.weight(1f)) {
                                Caption("${by.roleLabel} · ${by.site}")
                                Heading(by.name)
                            }
                            Tool(if (by in m.people) tr(R.string.unfollow) else tr(R.string.follow), {
                                if (by !in m.people) request()
                                m.follow(by)
                            }) { Icon(Icons.Default.Notifications, null, tint = if (by in m.people) Link else Muted) }
                            Tool(tr(R.string.clear_contributor), { m.byline = null; m.search() }) {
                                Icon(Icons.Default.Close, null)
                            }
                        }
                    }
                }
                item(span = full) {
                    CatalogOrder(m.sort, merged.size, m.searching) { order ->
                        if (m.sort != order) {
                            m.sort = order
                            m.search()
                        }
                    }
                }
                if (m.failedSites.isNotEmpty() && merged.isNotEmpty()) item(span = full) {
                    Caption(tr(R.string.missing_sources, m.failedSites.joinToString(", ", transform = ::catalogSource)), lines = 3)
                }
                items(merged, key = { it.first().key }) { group ->
                    val ordered = by == null && (m.sort == 1 || m.choices.isNotEmpty())
                    val item = if (ordered) group.first() else
                        group.firstOrNull { lib.work(it.key)?.title?.key == it.key && !it.cover.isNullOrBlank() }
                            ?: group.firstOrNull { !it.cover.isNullOrBlank() } ?: group.first()
                    Column {
                        Tile(item) { m.book(item) }
                        if (ordered) {
                            val source = catalogSource(item.site)
                            if (group.size == 1) Caption(source)
                            else Text("$source  +${group.size - 1}  ›",
                                Modifier.clickable(onClickLabel = tr(R.string.sources)) { matches = group }.padding(vertical = 4.dp),
                                color = Link, fontSize = 13.sp, lineHeight = 17.sp)
                        }
                        PartialMatch(m, item)
                        if (m.similar != null && !m.flexible && m.choices.any { !it.excluded }) {
                            Caption(m.choices.filterNot { it.excluded }.joinToString(" · ", limit = 2) { it.term.name }, lines = 2)
                        }
                        if (!ordered && group.size > 1) Caption(tr(R.string.sources_count, group.size), Modifier.clickable { matches = group }.padding(vertical = 4.dp))
                    }
                }
                item(span = full) {
                    Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                        when {
                            m.searching -> RunningFox()
                            m.catalogError -> Retry(tr(R.string.sources_did_not_respond)) { m.search() }
                            merged.isEmpty() && !m.more -> Caption(tr(R.string.empty_search), lines = 3)
                            m.more -> TextButton(onClick = { m.search(true) }) { Text(tr(R.string.show_more)) }
                        }
                    }
                }
            } else {
                val history = filter == "История"
                val term = (if (interests) interestQuery else libraryQuery).trim()
                fun Title.matchesQuery() = term.isEmpty() || names().any { it.contains(term, ignoreCase = true) }
                val watches = m.searches.filter { it.watch && it.name.contains(term, ignoreCase = true) }
                val people = m.people.filter { it.name.contains(term, ignoreCase = true) }
                item(span = full, key = "library-search") {
                    if (interests) SearchBox(interestQuery, { interestQuery = it }, tr(R.string.interest_search))
                    else SearchBox(libraryQuery, { libraryQuery = it }, tr(R.string.search_library))
                }
                item(span = full) {
                    Column {
                        Row(Modifier.horizontalScroll(rememberScrollState()),horizontalArrangement = Arrangement.spacedBy(7.dp)) {
                            (listOf("Все", "Интересы", "История", "Избранное", "Закладки", "Загрузки", "Подписки", "Календарь", "Вкладки с ПК", "Не интересно") + statuses).forEach { label ->
                                FilterChip(filter == label, { filter = label; folder = null; tag = null }, { Text(libraryLabel(label)) })
                            }
                        }
                        if (!interests && filter !in listOf("История","Избранное","Закладки","Загрузки","Подписки","Календарь","Вкладки с ПК","Не интересно")) {
                            CollectionFilters(m, folder, tag, { folder = it }, { tag = it })
                        }
                        if (filter == "Подписки") {
                            TextButton(m::checkUpdates, enabled = !m.checking) { Text(if (m.checking) tr(R.string.checking) else tr(R.string.check_for_updates)) }
                            watches.forEach { saved ->
                                Row(verticalAlignment = Alignment.CenterVertically) {
                                    Column(Modifier.weight(1f).clickable { m.applySearch(saved) }) {
                                        Text(saved.name, maxLines = 2, overflow = TextOverflow.Ellipsis)
                                        Caption(tr(R.string.saved_searches))
                                    }
                                    Tool(tr(R.string.stop_search_watch), { m.changeSearch(saved.copy(watch = false)) }) {
                                        Icon(Icons.Default.Close, null)
                                    }
                                }
                            }
                            people.forEach { by ->
                                Row(verticalAlignment = Alignment.CenterVertically) {
                                    Column(Modifier.weight(1f).clickable { m.browse(by) }) { Text(by.name); Caption(by.roleLabel) }
                                    Tool(tr(R.string.unfollow_name, by.name), { m.follow(by) }) { Icon(Icons.Default.Close, null) }
                                }
                            }
                        }
                        if (filter == "Загрузки") {
                            Caption(tr(R.string.storage_used, m.stored.sumOf { it.bytes } / 1048576))
                            m.loading?.let { TextButton(m::cancelDownload) { Text(tr(R.string.cancel_progress, it)) } }
                        }
                    }
                }
                if (interests) {
                    interestGrid(m.interests, lib, term) { m.book(it) }
                } else if (filter == "Календарь") {
                    calendarRows(calendar?.filter { it.title.matchesQuery() }) { m.book(it) }
                } else if (filter == "Вкладки с ПК" || filter == "Не интересно") {
                    val tabs = filter == "Вкладки с ПК"
                    val titles = (if (tabs) lib.desktopTabs else lib.dismissed).distinctBy { it.key }.filter { it.matchesQuery() }
                    if (titles.isEmpty()) item(span = full) {
                        Caption(tr(if (term.isNotEmpty()) R.string.no_matches else if (tabs) R.string.no_desktop_tabs
                            else R.string.no_dismissed), lines = 4)
                    }
                    items(titles, key = { it.key }) { title ->
                        Column {
                            Tile(title) { m.book(title) }
                            if (!tabs) TextButton({ m.restoreTitle(title) }) { Text(tr(R.string.restore_title)) }
                        }
                    }
                } else if (history || filter in listOf("Закладки","Избранное")) {
                    val list = when {
                        history -> lib.history.filter { it.number.isNotEmpty() }
                        filter == "Закладки" -> lib.pins
                        else -> lib.history.filter { it.favorite }
                    }.filter { it.title.matchesQuery() }
                    if (list.isEmpty()) item(span = full) {
                        Caption(when {
                            term.isNotEmpty() -> tr(R.string.no_matches)
                            history -> tr(R.string.history_empty)
                            filter == "Закладки" -> tr(R.string.bookmarks_empty)
                            else -> tr(R.string.favorites_empty)
                        }, lines = 4)
                    }
                    items(list, key = { it.key }) { mark ->
                        Column {
                            Tile(mark.title) { m.book(mark.title, mark.takeIf { history || filter == "Закладки" }) }
                            if (mark.number.isNotEmpty()) Caption(tr(R.string.short_position, mark.number, mark.page + 1))
                        }
                    }
                } else if (filter == "Загрузки") {
                    val downloads = m.stored.groupBy { it.title.key }.values.filter { it.first().title.matchesQuery() }
                    if (downloads.isEmpty()) item(span = full) {
                        Caption(tr(if (term.isEmpty()) R.string.downloads_empty else R.string.no_matches), lines = 3)
                    }
                    items(downloads, key = { it.first().title.key }) { files ->
                        val title = files.first().title
                        Column {
                            Tile(title) { m.offline(title) }
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                Caption(tr(R.string.chapter_count, files.size), Modifier.weight(1f))
                                Tool(tr(R.string.delete_download), { confirm = files }) { Icon(Icons.Default.Delete, null) }
                            }
                        }
                    }
                } else {
                    val books = lib.works.filter { w ->
                        val matching = when (filter) {
                            "Все" -> true
                            "Подписки" -> w.watch
                            else -> w.status == filter
                        }
                        !w.ratingOnly && matching && w.title.matchesQuery() && (folder == null || folder in w.folders) &&
                            (tag == null || tag in m.library.options(w.title.key).tags)
                    }.sortedByDescending { it.lastRead }
                    if (books.isEmpty() && (filter != "Подписки" || people.isEmpty() && watches.isEmpty())) item(span = full) {
                        Caption(tr(if (term.isEmpty()) R.string.library_empty else R.string.no_matches), lines = 3)
                    }
                    items(books, key = { it.title.key }) { work ->
                        Column {
                            Tile(work.title) { m.book(work.title) }
                            Caption(libraryLabel(work.status) + (work.score?.let { " · ★ $it/10" } ?: ""))
                            if (work.waitFor > 0) Caption(tr(R.string.wait_progress, work.unread, work.waitFor))
                            else if (work.unread > 0) Caption(tr(R.string.remaining, work.unread))
                        }
                    }
                }
            }
        }
        HorizontalDivider()
        Row(Modifier.fillMaxWidth().background(Panel)) {
            Section.entries.forEach { section ->
                val color = if (section == m.section) Link else Muted
                Column(Modifier.weight(1f).semantics { selected = section == m.section }.clickable { m.navigate(section) }.padding(vertical = 10.dp),
                    horizontalAlignment = Alignment.CenterHorizontally) {
                    when (section) {
                        Section.Home -> Icon(Icons.Default.Home, null, tint = color)
                        Section.Browse -> Icon(Icons.Default.Search, null, tint = color)
                        Section.Library -> Symbol(Glyph.Books, color)
                        Section.New -> Icon(Icons.Default.Notifications, null, tint = color)
                    }
                    Text(section.label, color = color, fontSize = 12.sp, maxLines = 1,
                        fontWeight = if (section == m.section) FontWeight.Bold else FontWeight.Normal)
                }
            }
        }
    }
    if (matches.isNotEmpty()) AlertDialog(onDismissRequest = { matches = emptyList() },title = { Text(tr(R.string.sources)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                matches.forEach { entry ->
                    Row(Modifier.fillMaxWidth().clickable { matches = emptyList(); m.book(entry) }
                        .padding(vertical = 5.dp), verticalAlignment = Alignment.CenterVertically) {
                        Cover(entry, Modifier.size(44.dp,60.dp))
                        Column(Modifier.padding(start = 9.dp)) {
                            Text(catalogSource(entry.site), color = Link)
                            PartialMatch(m, entry)
                            Caption(entry.name,lines = 2)
                        }
                    }
                }
            }
        },confirmButton = { TextButton({ matches = emptyList() }) { Text(tr(R.string.close)) } })
    if (browsing && searchDialog) SavedSearchDialog(m) { searchDialog = false }
    if (personalize) ShelfSettings(m) { personalize = false }
    if (stats) StatsDialog(m) { stats = false }
    if (gallery) Gallery(m) { gallery = false }
    confirm?.let { files -> AlertDialog(onDismissRequest = { confirm = null }, title = { Text(tr(R.string.confirm_delete_download)) },
        text = { Text(tr(R.string.delete_chapters_body, files.size)) },
        confirmButton = { TextButton({ m.remove(files); confirm = null }) { Text(tr(R.string.delete)) } },
        dismissButton = { TextButton({ confirm = null }) { Text(tr(R.string.cancel)) } }) }
    if (browsing && filters) Filters(m) { filters = false }
    if (sync) LinkDialog(m.links) { sync = false }
    if (accounts) AlertDialog(
        onDismissRequest = { accounts = false }, title = { Text(tr(R.string.sign_in_to_sites)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                Caption(tr(R.string.site_signin_help), lines = 5)
                sites.forEach { (name, url) ->
                    Column(Modifier.fillMaxWidth().clickable { accounts = false; m.sitePage = SitePage(url) }
                        .padding(vertical = 8.dp)) {
                        Text(name, color = Link, fontWeight = FontWeight.SemiBold)
                        val key = when (name) {
                            "MangaLib", "SlashLib" -> "cdnlibs"
                            "Com-X" -> "com-x.life"
                            else -> name.lowercase()
                        }
                        if (key == "mangabuff" && m.buffSignedIn != null) {
                            Caption(if (m.buffSignedIn == true) tr(R.string.signed_in) else tr(R.string.guest))
                        } else Caption(m.status(key), lines = 2)
                    }
                }
            }
        }, confirmButton = { TextButton({ accounts = false }) { Text(tr(R.string.close)) } })
}

@Composable
internal fun Tile(item: Title, click: () -> Unit) {
    Column(Modifier.clip(Shape).clickable(onClick = click)) {
        Cover(item, Modifier.fillMaxWidth().aspectRatio(.70f))
        Text(item.name, Modifier.padding(top = 5.dp), fontWeight = FontWeight.SemiBold, fontSize = 14.sp,
            lineHeight = 17.sp, maxLines = 2, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun SearchBox(value: String, onChange: (String) -> Unit, hint: String,
                      search: () -> Unit = {}, filters: (@Composable () -> Unit)? = null) {
    val focus = LocalFocusManager.current
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Row(Modifier.weight(1f).clip(Shape).background(Panel).heightIn(min = 48.dp),
            verticalAlignment = Alignment.CenterVertically) {
            Tool(tr(R.string.search), { focus.clearFocus(); search() }) { Icon(Icons.Default.Search, null) }
            BasicTextField(value, onChange, Modifier.weight(1f), singleLine = true,
                textStyle = MaterialTheme.typography.bodyLarge.copy(color = TextMain),
                cursorBrush = SolidColor(Link),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                keyboardActions = KeyboardActions(onSearch = { focus.clearFocus(); search() }),
                decorationBox = { inner ->
                    Box { if (value.isEmpty()) Text(hint, color = Muted, maxLines = 1); inner() }
                })
            if (value.isNotEmpty()) Tool(tr(R.string.clear), { onChange(""); search() }) {
                Icon(Icons.Default.Close, null)
            }
        }
        if (filters != null) {
            Spacer(Modifier.width(8.dp))
            Box(Modifier.background(Panel, Shape)) { filters() }
        }
    }
}

val Byline.roleLabel get() = creditLabel(role)
