package dev.rustymanga


import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.lazy.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import uniffi.rustymanga_mobile.*
import java.time.Instant
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import java.util.Locale

private val releaseFormat = DateTimeFormatter.ofPattern("dd.MM.yyyy, HH:mm", Locale.ROOT)
    .withZone(ZoneOffset.ofHours(3))

private fun Choice.releaseLabel(): String? = opensAt?.let {
    tr(if (paid) R.string.free_from else R.string.chapter_opens, releaseFormat.format(Instant.ofEpochSecond(it)))
}

internal fun Row.accessLabel(): String {
    val first = choices.filter { it.opensAt != null }.minByOrNull { it.opensAt!! }
    return first?.releaseLabel() ?: tr(if (choices.any { it.paid }) R.string.paid_access else R.string.access_restricted_by_the_site)
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun BookScreen(m: MangaModel, item: Title) {
    var manage by remember { mutableStateOf(false) }
    var download by remember { mutableStateOf(false) }
    var sources by remember { mutableStateOf(false) }
    var gapsOnly by rememberSaveable { mutableStateOf(false) }
    var reveal by remember { mutableStateOf(false) }
    val mark = m.mark
    val details = m.details
    val needsTerms = m.work?.needsRatingTerms == true
    LaunchedEffect(item.key, needsTerms, details) {
        if (needsTerms && details != null) m.fillRatingTerms(item, details)
    }
    val ignored = dismissedKeys(m, listOf(item) + m.related)
    val related = m.related.filterNot { it.key in ignored }
    val catalogChoices = if (m.section == Section.Browse) m.choices else emptyList()
    val snapshot = m.selection
    val rows = snapshot?.chapters(m.excludeSplits).orEmpty()
    val resume = snapshot?.resume(mark, m.excludeSplits)
    val resumePage = resume?.let { mark.resumePage(it) } ?: 0
    val start = resume ?: rows.firstOrNull { it.available }
    var showLocked by rememberSaveable(item.key) { mutableStateOf(false) }
    var expanded by rememberSaveable(item.key) { mutableStateOf(false) }
    var ascending by rememberSaveable(item.key) { mutableStateOf(false) }
    var site by rememberSaveable(item.key) { mutableStateOf<String?>(null) }
    var team by rememberSaveable(item.key) { mutableStateOf<String?>(null) }
    var options by remember { mutableStateOf<Pair<Row, Selection>?>(null) }
    var participants by remember { mutableStateOf(false) }
    val choices = remember(rows) { rows.flatMap { it.choices } }
    var through by remember(snapshot) { mutableIntStateOf(-1) }
    LaunchedEffect(snapshot, m.work, mark) {
        through = if (snapshot == null || m.work == null) -1 else withContext(Dispatchers.IO) {
            m.mangaApp.core.readThrough(snapshot.volume) ?: -1
        }
    }
    LaunchedEffect(choices, m.excludeSplits, m.discovering) {
        if (m.excludeSplits && !m.discovering) {
            if (site != null && choices.none { it.site == site }) site = null
            if (team != null && choices.none { (site == null || site == it.site) && it.label == team }) team = null
        }
    }
    val read = remember(through, rows, m.shelf, m.workKey) {
        val completed = m.library.read.getStringSet(m.workKey, emptySet()).orEmpty()
        if (through < 0) completed else completed + rows.takeWhile { it.index <= through }
            .filter { it.available }.map { it.id }
    }
    val changed = remember(rows, m.shelf, m.workKey) {
        val ids = m.library.changes.getStringSet("changed:${m.workKey}", emptySet()).orEmpty()
        if (ids.isEmpty()) emptySet() else rows.filter { it.available && it.id in ids }.map { it.id }.toSet()
    }
    val skipped = remember(rows, resume, read) {
        if (read.isEmpty() || resume == null) emptySet() else rows.takeWhile { it.index < resume.index }
            .filter { it.available && it.id !in read }.map { it.id }.toSet()
    }
    val filtered = remember(rows, site, team, ascending, gapsOnly, skipped, changed) {
        rows.mapNotNull { row ->
            if (gapsOnly && row.id !in skipped && row.id !in changed) return@mapNotNull null
            if (site == null && team == null) return@mapNotNull row
            val selected = row.choices.filter { (site == null || site == it.site) && (team == null || team == it.label) }
            if (selected.isEmpty()) null else row.copy(choices = selected)
        }.let { if (ascending) it else it.asReversed() }
    }
    val available = remember(filtered) { filtered.filter { it.available } }
    val lockedCount = filtered.size - available.size
    val visible = if (showLocked) filtered else available
    val list = rememberLazyListState()
    val scope = rememberCoroutineScope()
    var located by rememberSaveable(item.key) { mutableStateOf<String?>(null) }
    val collapsed by remember { derivedStateOf { list.firstVisibleItemIndex > 0 } }
    LaunchedEffect(visible, resume?.id, m.discovering) {
        if (resume != null && !m.discovering && located != resume.id) {
            val index = visible.indexOfFirst { it.id == resume.id }
            if (index >= 0 && !list.isScrollInProgress) {
                if (located != null || !list.canScrollBackward) list.scrollToItem(index.coerceAtLeast(1))
                located = resume.id
            }
        }
    }
    Column(Modifier.fillMaxSize()) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            Tool(tr(R.string.back), m::closeBook) { Icon(Icons.AutoMirrored.Filled.ArrowBack, null) }
            TextButton({ manage = true }, Modifier.weight(1f)) {
                Text(m.work?.status?.takeUnless { it == statuses.first() }?.let(::libraryLabel) ?: tr(R.string.add_to_library), maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            if (snapshot?.offline == true) TextButton({ m.book(item) }) { Text(tr(R.string.online)) }
            else if (start?.available == true) Tool(tr(R.string.download_chapters), { download = true }) { Symbol(Glyph.Download) }
            val favorite = mark?.favorite == true
            Tool(if (favorite) tr(R.string.remove_from_favorites) else tr(R.string.add_to_favorites), { m.favorite(item) }) {
                Icon(if (favorite) Icons.Default.Favorite else Icons.Default.FavoriteBorder, null,
                    tint = if (favorite) Link else TextMain)
            }
        }
        if (collapsed) Row(Modifier.fillMaxWidth().clickable(onClickLabel = tr(R.string.title_details)) {
            scope.launch { list.scrollToItem(0) }
        }.padding(horizontal = 16.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            Cover(item, Modifier.size(32.dp, 44.dp))
            Text(item.name, Modifier.weight(1f).padding(horizontal = 10.dp), fontWeight = FontWeight.Bold,
                maxLines = 2, overflow = TextOverflow.Ellipsis)
            Icon(Icons.Default.KeyboardArrowUp, tr(R.string.title_details))
        }
        LazyColumn(Modifier.weight(1f), state = list, contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = 20.dp)) {
            item {
                Row(Modifier.padding(vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                    Cover(item, Modifier.fillMaxWidth(.35f).aspectRatio(.70f))
                    Column(verticalArrangement = Arrangement.spacedBy(5.dp)) {
                        Text(item.name, fontSize = 23.sp, lineHeight = 26.sp, fontWeight = FontWeight.Bold,
                            maxLines = if (expanded) Int.MAX_VALUE else 3, overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.clickable { expanded = !expanded })
                        Caption(listOfNotNull(item.kind?.let(::kindLabel), item.year, item.site).joinToString(" · "), lines = 2)
                        details?.let {
                            Text(if (it.completed) tr(R.string.finished) else tr(R.string.ongoing), color = Link, fontSize = 14.sp)
                        }
                        if (resume != null) Caption(tr(R.string.reading_position, resume.number, resumePage + 1), lines = 2)
                        ScoreButton(m.work?.score, m::rate)
                    }
                }
                m.loading?.let { Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(it, Modifier.weight(1f))
                    TextButton(m::cancelDownload) { Text(tr(R.string.cancel_action)) }
                } }
                if (expanded) Caption(listOfNotNull(item.english, item.original, details?.original)
                    .distinct().filter { it.isNotBlank() && it != item.name }.joinToString(" · "), lines = 4)
                if ((m.spoilers || resume != null) && !reveal && !details?.description.isNullOrBlank()) {
                    TextButton({ reveal = true }) { Text(tr(R.string.show_description)) }
                } else if (!details?.description.isNullOrBlank()) {
                    Text(details!!.description, Modifier.padding(top = 6.dp).clickable { expanded = !expanded },
                        fontSize = 15.sp, lineHeight = 21.sp, maxLines = if (expanded) Int.MAX_VALUE else 3,
                        overflow = TextOverflow.Ellipsis)
                }
                details?.let { info ->
                    BookTerms(tr(R.string.genres), info.genres, catalogChoices, false) { m.alike(item, listOf(it)) }
                    BookTerms(tr(R.string.tags), info.tags, catalogChoices, true) { m.alike(item, listOf(it)) }
                }
                if (!details?.credits.isNullOrEmpty()) {
                    TextButton(onClick = { participants = true }, contentPadding = PaddingValues(0.dp)) {
                        Text(tr(R.string.authors_publishers_and_translators))
                    }
                }
                Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (choices.isNotEmpty() && snapshot?.offline != true) AssistChip({ sources = true },
                        { Text(tr(R.string.sources_prefix) + choices.distinctBy { it.site }.size) })
                    if (skipped.isNotEmpty() || changed.isNotEmpty()) FilterChip(gapsOnly, { gapsOnly = !gapsOnly },
                        { Text(tr(R.string.skipped_new, skipped.size, changed.size)) })
                    details?.let { info ->
                        val terms = info.tags.take(2).map { CatalogTerm(it, true) }.ifEmpty {
                            info.genres.take(2).map { CatalogTerm(it, false) }
                        }
                        if (terms.isNotEmpty()) AssistChip({ m.alike(item, terms) }, { Text(tr(R.string.similar_titles)) })
                    }
                }
                BookActions(m, item, rows, item.key in ignored)
                if (related.isNotEmpty()) Row(Modifier.horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    related.forEach { other ->
                        Row(Modifier.clip(Shape).clickable { m.book(other) }, verticalAlignment = Alignment.CenterVertically) {
                            Cover(other, Modifier.size(32.dp, 44.dp))
                            Caption(other.name, Modifier.padding(start = 6.dp).widthIn(max = 145.dp), 2)
                        }
                    }
                }
                HorizontalDivider(Modifier.padding(top = 10.dp))
                FlowRow(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                    Heading(tr(R.string.chapters) + " · ${available.size}", Modifier.align(Alignment.CenterVertically))
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        if (lockedCount > 0) FilterChip(showLocked, { showLocked = !showLocked },
                            label = { Text(tr(R.string.locked_chapters, lockedCount)) },
                            leadingIcon = { Icon(Icons.Default.Lock, null, Modifier.size(15.dp)) },
                            trailingIcon = {
                                Icon(if (showLocked) Icons.Default.KeyboardArrowUp else Icons.Default.KeyboardArrowDown,
                                    null, Modifier.size(16.dp))
                            })
                        Tool(if (ascending) tr(R.string.newest_first) else tr(R.string.oldest_first), { ascending = !ascending }) {
                            Symbol(Glyph.Sort, if (ascending) Link else TextMain)
                        }
                    }
                }
                Row(Modifier.fillMaxWidth().clip(Shape).toggleable(
                    value = m.excludeSplits, role = Role.Checkbox, onValueChange = m::setSplitFilter
                ).heightIn(min = 48.dp), verticalAlignment = Alignment.CenterVertically) {
                    Checkbox(m.excludeSplits, onCheckedChange = null,
                        colors = CheckboxDefaults.colors(checkedColor = Link, uncheckedColor = Muted, checkmarkColor = Bg))
                    Text(tr(R.string.exclude_splits), Modifier.padding(start = 8.dp), fontSize = 14.sp)
                }
                if (rows.isNotEmpty()) Row(Modifier.padding(bottom = 6.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Picker(tr(R.string.all_sources), site, choices.map { it.site }.distinct(), Modifier.weight(1f)) {
                        site = it
                        team = null
                    }
                    Picker(tr(R.string.translation), team, choices.filter { site == null || it.site == site }.map { it.label }.distinct(),
                        Modifier.weight(1f)) { team = it }
                }
                if (filtered.isEmpty() && gapsOnly) TextButton({ gapsOnly = false }) { Text(tr(R.string.show_all_chapters)) }
                if (m.discovering) {
                    Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) { RunningFox(tr(R.string.finding_chapters)) }
                } else if (rows.isEmpty()) {
                    Retry(tr(R.string.could_not_find_chapters)) { m.book(item) }
                } else if (m.selection?.failed?.isNotEmpty() == true) {
                    Caption(tr(R.string.unavailable_sources, m.selection?.failed?.joinToString()), lines = 2)
                }
            }
            items(visible, key = { it.index }) { row ->
                val current = row.index == resume?.index
                val choice = row.choices.firstOrNull { !it.locked } ?: row.choices.first()
                Row(Modifier.fillMaxWidth().clip(Shape).background(if (current) Color(0xff1d2b48) else Bg)
                    .clickable {
                        if (choice.locked) options = snapshot?.let { row to it }
                        else m.open(row, if (site != null || team != null) choice.index else null,
                            if (current) resumePage else 0, from = snapshot)
                    }.padding(start = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    if (current) Icon(Icons.Default.PlayArrow, tr(R.string.current_chapter), tint = Link)
                    Column(Modifier.weight(1f).padding(vertical = 10.dp)) {
                        Text(row.caption, color = if (current) Link else TextMain, fontWeight = FontWeight.SemiBold)
                        if (!m.spoilers && (resume == null || row.id in read) && !row.heading.isNullOrBlank()) Caption(row.heading!!, lines = 2)
                        if (!choice.locked && row.id in changed) Text(tr(R.string.updated), color = Link, fontSize = 12.sp)
                        if (!choice.locked && row.id in skipped) Caption(tr(R.string.skipped))
                        when {
                            current -> Caption(tr(R.string.page_number, resumePage + 1))
                            row.id in read -> Caption(tr(R.string.status_completed))
                        }
                    }
                    if (choice.locked) Icon(Icons.Default.Lock, null, tint = Muted, modifier = Modifier.size(17.dp))
                    val original = requireNotNull(snapshot).rows[row.index]
                    TextButton({
                        options = snapshot?.let { original to it }
                    }, Modifier.semantics { contentDescription = tr(R.string.chapter_options, row.number) }) {
                        Text(translations(original.choices.size))
                    }
                }
                if (choice.locked) Caption(row.accessLabel(), Modifier.padding(start = 8.dp, bottom = 10.dp), lines = 3)
                HorizontalDivider()
            }
        }
        if (start != null) Button({
            if (!start.available) options = snapshot?.let { start to it }
            else m.open(start, start = resumePage)
        }, Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp).heightIn(min = 48.dp),
            enabled = m.opening == null, shape = Shape,
            colors = ButtonDefaults.buttonColors(containerColor = Color(0xff326adb), contentColor = Color.White)) {
            Icon(if (start.available) Icons.Default.PlayArrow else Icons.Default.Lock, null, Modifier.size(20.dp))
            Text(if (resume == null) tr(R.string.start) else tr(R.string.continue_chapter, resume.number), maxLines = 2)
        }
    }
    if (manage) WorkDialog(m) { manage = false }
    if (sources) SourceDialog(m, rows) { sources = false }
    if (download && start != null) DownloadDialog(m, start) { download = false }
    options?.let { (row, snapshot) -> ChapterOptions(m, row, false, snapshot) { options = null } }
    if (participants) AlertDialog(
        onDismissRequest = { participants = false }, title = { Text(tr(R.string.view_all)) },
        text = {
            LazyColumn(Modifier.testTag("participants")) {
                items(details?.credits.orEmpty()) { by ->
                    Column(Modifier.fillMaxWidth().clickable { participants = false; m.browse(by) }.padding(vertical = 10.dp)) {
                        Caption(by.roleLabel)
                        Text(by.name, color = Link)
                    }
                }
            }
        }, confirmButton = { TextButton({ participants = false }) { Text(tr(R.string.close)) } })
}

@Composable
fun Picker(label: String, value: String?, list: List<String>, modifier: Modifier, choose: (String?) -> Unit) {
    var show by remember { mutableStateOf(false) }
    Box(modifier) {
        Row(Modifier.fillMaxWidth().clip(Shape).background(Panel).clickable { show = true }
            .heightIn(min = 46.dp).padding(horizontal = 10.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(value ?: label, Modifier.weight(1f), fontSize = 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Icon(Icons.Default.ArrowDropDown, null)
        }
        DropdownMenu(show, { show = false }, Modifier.heightIn(max = 320.dp)) {
            DropdownMenuItem({ Text(label) }, { show = false; choose(null) })
            list.forEach { key -> DropdownMenuItem({ Text(key) }, { show = false; choose(key) }) }
        }
    }
}

private fun translations(count: Int) = Languages.resources.getQuantityString(R.plurals.translations, count, count)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ChapterOptions(m: MangaModel, row: Row, failed: Boolean, snapshot: Selection? = m.failedSelection, close: () -> Unit) {
    val session = if (failed) m.failedSession else ReadingSession.Normal
    val page = if (failed) m.failedStart else m.mark?.takeIf { it.matches(row) }?.page ?: 0
    val preferred = m.options.preferred(row)
    ModalBottomSheet(onDismissRequest = close, containerColor = Bg, contentColor = TextMain,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        LazyColumn(contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = 16.dp)) {
            item {
                Heading(row.caption)
                if (!failed && row.available) {
                    TextButton({
                        close()
                        m.open(row, from = snapshot, session = ReadingSession.Private)
                    }) { Text(tr(R.string.private_read)) }
                    Caption(tr(R.string.private_hint), lines = 3)
                }
                if (failed && row.available) Caption(when {
                    row.choices.none { it.site == "mangabuff" } -> tr(R.string.chapter_error)
                    m.buffSignedIn == true -> tr(R.string.buff_pages_error)
                    else -> tr(R.string.possible_login)
                }, lines = 4)
            }
            items(row.choices) { choice ->
                val selected = preferred == choice.index
                Column(Modifier.fillMaxWidth().padding(top = 12.dp)) {
                    Text(choice.label, fontWeight = FontWeight.Bold)
                    if (choice.locked) {
                        Caption(tr(if (choice.paid) R.string.paid_access else R.string.access_restricted_by_the_site), lines = 2)
                        choice.releaseLabel()?.let { Caption(it, lines = 3) }
                    }
                    if ((failed || choice.locked) && choice.site == "mangabuff" && choice.link != null && snapshot != null) {
                        TextButton({
                            close()
                            if (m.buffSignedIn == true) m.open(row, choice.index, page, snapshot, profile = true, session = session)
                            else m.sitePage = SitePage(BuffLogin, snapshot, row, choice.index, page, session)
                        }) { Text(if (m.buffSignedIn == true) tr(R.string.read_with_account) else tr(R.string.sign_in_to_mangabuff)) }
                    }
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        if (!choice.locked) TextButton({
                            close()
                            m.open(row, choice.index, page, from = snapshot, session = session)
                        }) { Text(tr(R.string.read)) }
                        choice.link?.let { url ->
                            TextButton({
                                close()
                                m.sitePage = SitePage(url, snapshot, row, choice.index, page, session)
                            }) { Text(tr(R.string.on_website)) }
                        }
                        if (session == ReadingSession.Normal && snapshot?.offline == false && !choice.locked) {
                            Spacer(Modifier.weight(1f))
                            TextButton({
                                val opt = if (selected) m.options.copy(site = "", team = "")
                                    else m.options.copy(site = choice.site, team = choice.label)
                                m.edit(m.work.edit(), opt)
                            }) { Text(if (selected) tr(R.string.preferred) else tr(R.string.set_as_preferred)) }
                        }
                    }
                }
                HorizontalDivider()
            }
            item {
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                    if (session == ReadingSession.Normal && snapshot?.offline == false && !failed && row.available) {
                        TextButton({ m.download(row, 1); close() }) { Text(tr(R.string.download_chapter)) }
                    }
                    TextButton(close) { Text(tr(R.string.close)) }
                }
            }
        }
    }
}
