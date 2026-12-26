package dev.rustymanga


import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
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
import kotlinx.coroutines.launch

import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import uniffi.rustymanga_mobile.*

@Composable
fun BookScreen(m: MangaModel, item: Title) {
    var manage by remember { mutableStateOf(false) }
    var download by remember { mutableStateOf(false) }
    var sources by remember { mutableStateOf(false) }
    var gapsOnly by rememberSaveable { mutableStateOf(false) }
    var reveal by remember { mutableStateOf(false) }
    val mark = m.mark
    val details = m.details
    val snapshot = m.selection
    val rows = snapshot?.rows.orEmpty()
    val resume = rows.firstOrNull { mark?.matches(it) == true }
    val start = resume ?: rows.firstOrNull { row -> row.choices.any { !it.locked } } ?: rows.firstOrNull()
    var expanded by rememberSaveable(item.key) { mutableStateOf(false) }
    var ascending by rememberSaveable(item.key) { mutableStateOf(false) }
    var site by rememberSaveable(item.key) { mutableStateOf<String?>(null) }
    var team by rememberSaveable(item.key) { mutableStateOf<String?>(null) }
    var options by remember { mutableStateOf<Pair<Row, Selection>?>(null) }
    var participants by remember { mutableStateOf(false) }
    val choices = remember(rows) { rows.flatMap { it.choices } }
    val read = remember(mark, rows, m.shelf) { m.library.read.getStringSet(m.workKey, emptySet()).orEmpty() }
    val changed = remember(m.shelf) { m.library.changes.getStringSet("changed:${m.workKey}", emptySet()).orEmpty() }
    val skipped = remember(rows, mark, read) { if (read.isEmpty()) emptySet() else rows.takeWhile { mark?.matches(it) == false }.map { it.id }.filterNot { it in read }.toSet() }
    val visible = remember(rows, site, team, ascending, gapsOnly, skipped, changed) {
        rows.mapNotNull { row ->
            if (gapsOnly && row.id !in skipped && row.id !in changed) return@mapNotNull null
            val selected = row.choices.filter { (site == null || site == it.site) && (team == null || team == it.label) }
            if (selected.isEmpty()) null else row.copy(choices = selected)
        }.let { if (ascending) it else it.asReversed() }
    }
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
            Tool("Назад", m::closeBook) { Icon(Icons.AutoMirrored.Filled.ArrowBack, null) }
            TextButton({ manage = true }, Modifier.weight(1f)) {
                Text(m.work?.status?.takeUnless { it == statuses.first() } ?: "В библиотеку", maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            if (snapshot?.offline == true) TextButton({ m.book(item) }) { Text("Онлайн") }
            else if (start != null) Tool("Скачать главы", { download = true }) { Symbol(Glyph.Download) }
            val favorite = mark?.favorite == true
            Tool(if (favorite) "Убрать из избранного" else "В избранное", { m.favorite(item) }) {
                Icon(if (favorite) Icons.Default.Favorite else Icons.Default.FavoriteBorder, null,
                    tint = if (favorite) Link else TextMain)
            }
        }
        if (collapsed) Row(Modifier.fillMaxWidth().clickable(onClickLabel = "О произведении") {
            scope.launch { list.scrollToItem(0) }
        }.padding(horizontal = 16.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            Cover(item, Modifier.size(32.dp, 44.dp))
            Text(item.name, Modifier.weight(1f).padding(horizontal = 10.dp), fontWeight = FontWeight.Bold,
                maxLines = 2, overflow = TextOverflow.Ellipsis)
            Icon(Icons.Default.KeyboardArrowUp, "О произведении")
        }
        LazyColumn(Modifier.weight(1f), state = list, contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = 20.dp)) {
            item {
                Row(Modifier.padding(vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                    Cover(item, Modifier.fillMaxWidth(.35f).aspectRatio(.70f))
                    Column(verticalArrangement = Arrangement.spacedBy(5.dp)) {
                        Text(item.name, fontSize = 23.sp, lineHeight = 26.sp, fontWeight = FontWeight.Bold,
                            maxLines = if (expanded) Int.MAX_VALUE else 3, overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.clickable { expanded = !expanded })
                        Caption(listOfNotNull(item.kind, item.year, item.site).joinToString(" · "), lines = 2)
                        details?.let {
                            Text(if (it.completed) "Завершено" else "Выходит", color = Link, fontSize = 14.sp)
                        }
                        if (resume != null) Caption("Глава ${resume.number} · Стр. ${(mark?.page ?: 0) + 1}", lines = 2)
                    }
                }
                m.loading?.let { Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(it, Modifier.weight(1f))
                    TextButton(m::cancelDownload) { Text("Отменить") }
                } }
                if (expanded) Caption(listOfNotNull(item.english, item.original, details?.original)
                    .distinct().filter { it.isNotBlank() && it != item.name }.joinToString(" · "), lines = 4)
                if ((m.spoilers || resume != null) && !reveal && !details?.description.isNullOrBlank()) {
                    TextButton({ reveal = true }) { Text("Показать описание") }
                } else if (!details?.description.isNullOrBlank()) {
                    Text(details!!.description, Modifier.padding(top = 6.dp).clickable { expanded = !expanded },
                        fontSize = 15.sp, lineHeight = 21.sp, maxLines = if (expanded) Int.MAX_VALUE else 3,
                        overflow = TextOverflow.Ellipsis)
                }
                details?.let { info ->
                    BookTerms("Жанры", info.genres, m.choices, false) { m.alike(item, listOf(it)) }
                    BookTerms("Теги", info.tags, m.choices, true) { m.alike(item, listOf(it)) }
                }
                if (!details?.credits.isNullOrEmpty()) {
                    TextButton(onClick = { participants = true }, contentPadding = PaddingValues(0.dp)) {
                        Text("Авторы, издатели и переводчики  ›")
                    }
                }
                Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (choices.isNotEmpty() && snapshot?.offline != true) AssistChip({ sources = true },
                        { Text("Источники · " + choices.distinctBy { it.site }.size) })
                    if (skipped.isNotEmpty() || changed.isNotEmpty()) FilterChip(gapsOnly, { gapsOnly = !gapsOnly },
                        { Text("Пропущено · ${skipped.size}   Новое · ${changed.size}") })
                    details?.let { info ->
                        val terms = info.tags.take(2).map { CatalogTerm(it, true) }.ifEmpty {
                            info.genres.take(2).map { CatalogTerm(it, false) }
                        }
                        if (terms.isNotEmpty()) AssistChip({ m.alike(item, terms) }, { Text("Похожие работы") })
                    }
                }
                if (m.related.isNotEmpty()) Row(Modifier.horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    m.related.forEach { other ->
                        Row(Modifier.clip(Shape).clickable { m.book(other) }, verticalAlignment = Alignment.CenterVertically) {
                            Cover(other, Modifier.size(32.dp, 44.dp))
                            Caption(other.name, Modifier.padding(start = 6.dp).widthIn(max = 145.dp), 2)
                        }
                    }
                }
                HorizontalDivider(Modifier.padding(top = 10.dp))
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Heading("Главы")
                    Text("  ${visible.size}", color = Muted)
                    Spacer(Modifier.weight(1f))
                    Tool(if (ascending) "Сначала новые" else "Сначала первые", { ascending = !ascending }) {
                        Symbol(Glyph.Sort, if (ascending) Link else TextMain)
                    }
                }
                if (rows.isNotEmpty()) Row(Modifier.padding(bottom = 6.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Picker("Все источники", site, choices.map { it.site }.distinct(), Modifier.weight(1f)) {
                        site = it
                        team = null
                    }
                    Picker("Перевод", team, choices.filter { site == null || it.site == site }.map { it.label }.distinct(),
                        Modifier.weight(1f)) { team = it }
                }
                if (visible.isEmpty() && gapsOnly) TextButton({ gapsOnly = false }) { Text("Показать все главы") }
                if (m.discovering) {
                    Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) { RunningFox("Ищем главы…") }
                } else if (rows.isEmpty()) {
                    Retry("Не удалось найти главы") { m.book(item) }
                } else if (m.selection?.failed?.isNotEmpty() == true) {
                    Caption("Не ответили: ${m.selection?.failed?.joinToString()}", lines = 2)
                }
            }
            items(visible, key = { it.index }) { row ->
                val current = mark?.matches(row) == true
                val choice = row.choices.firstOrNull { !it.locked } ?: row.choices.first()
                Row(Modifier.fillMaxWidth().clip(Shape).background(if (current) Color(0xff1d2b48) else Bg)
                    .clickable {
                        if (choice.locked) options = snapshot?.let { row to it }
                        else m.open(row, if (site != null || team != null) choice.index else null,
                            if (current) mark?.page ?: 0 else 0, from = snapshot)
                    }.padding(start = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    if (current) Icon(Icons.Default.PlayArrow, "Текущая глава", tint = Link)
                    Column(Modifier.weight(1f).padding(vertical = 10.dp)) {
                        Text(row.caption, color = if (current) Link else TextMain, fontWeight = FontWeight.SemiBold)
                        if (!m.spoilers && (resume == null || row.id in read) && !row.heading.isNullOrBlank()) Caption(row.heading!!, lines = 2)
                        if (row.id in changed) Text("Обновлено", color = Link, fontSize = 12.sp)
                        if (row.id in skipped) Caption("Пропущено")
                        when {
                            current -> Caption("Стр. ${(mark?.page ?: 0) + 1}")
                            row.id in read -> Caption("Прочитано")
                        }
                    }
                    if (choice.locked) Icon(Icons.Default.Lock, "Доступ на сайте", tint = Muted)
                    val original = rows[row.index]
                    TextButton({
                        options = snapshot?.let { original to it }
                    }, Modifier.semantics { contentDescription = "Варианты главы ${row.number}" }) {
                        Text(translations(original.choices.size))
                    }
                }
                HorizontalDivider()
            }
        }
        if (start != null) Button({
            if (start.choices.all { it.locked }) options = snapshot?.let { start to it }
            else m.open(start, start = if (resume != null) mark?.page ?: 0 else 0)
        }, Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp).heightIn(min = 48.dp),
            enabled = m.opening == null, shape = Shape,
            colors = ButtonDefaults.buttonColors(containerColor = Color(0xff326adb), contentColor = Color.White)) {
            Icon(Icons.Default.PlayArrow, null, Modifier.size(20.dp))
            Text(if (resume == null) "Начать" else "Продолжить · Глава ${resume.number}", maxLines = 2)
        }
    }
    if (manage) WorkDialog(m) { manage = false }
    if (sources) SourceDialog(m, rows) { sources = false }
    if (download && start != null) DownloadDialog(m, start) { download = false }
    options?.let { (row, snapshot) -> ChapterOptions(m, row, false, snapshot) { options = null } }
    if (participants) AlertDialog(
        onDismissRequest = { participants = false }, title = { Text("Посмотреть всё") },
        text = {
            LazyColumn(Modifier.testTag("participants")) {
                items(details?.credits.orEmpty()) { by ->
                    Column(Modifier.fillMaxWidth().clickable { participants = false; m.browse(by) }.padding(vertical = 10.dp)) {
                        Caption(by.roleLabel)
                        Text(by.name, color = Link)
                    }
                }
            }
        }, confirmButton = { TextButton({ participants = false }) { Text("Закрыть") } })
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

private fun translations(count: Int) = "$count " + when {
    count % 100 in 11..14 -> "переводов"
    count % 10 == 1 -> "перевод"
    count % 10 in 2..4 -> "перевода"
    else -> "переводов"
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ChapterOptions(m: MangaModel, row: Row, failed: Boolean, snapshot: Selection? = m.failedSelection, close: () -> Unit) {
    val page = if (failed) m.failedStart else m.mark?.takeIf { it.matches(row) }?.page ?: 0
    val preferred = m.options.preferred(row)
    ModalBottomSheet(onDismissRequest = close, containerColor = Bg, contentColor = TextMain,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        LazyColumn(contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = 16.dp)) {
            item {
                Heading(row.caption)
                if (failed) Caption(when {
                    row.choices.none { it.site == "mangabuff" } -> "Глава не открылась. Попробуйте ещё раз или выберите другой перевод."
                    m.buffSignedIn == true -> "MangaBuff не отдал страницы. Проверьте доступ к главе."
                    else -> "Возможно, нужен вход. После входа попробуем открыть главу в читалке."
                }, lines = 4)
            }
            items(row.choices) { choice ->
                val selected = preferred == choice.index
                Column(Modifier.fillMaxWidth().padding(top = 12.dp)) {
                    Text(choice.label, fontWeight = FontWeight.Bold)
                    if (choice.locked) Caption("Доступ ограничен на сайте")
                    if ((failed || choice.locked) && choice.site == "mangabuff" && choice.link != null && snapshot != null) {
                        TextButton({
                            close()
                            if (m.buffSignedIn == true) m.open(row, choice.index, page, snapshot, profile = true)
                            else m.sitePage = SitePage(BuffLogin, snapshot, row, choice.index, page)
                        }) { Text(if (m.buffSignedIn == true) "Читать с аккаунтом" else "Войти в MangaBuff") }
                    }
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        if (!choice.locked) TextButton({
                            close()
                            m.open(row, choice.index, page, from = snapshot)
                        }) { Text("Читать") }
                        choice.link?.let { url ->
                            TextButton({
                                close()
                                m.sitePage = SitePage(url, snapshot, row, choice.index, page)
                            }) { Text("На сайте") }
                        }
                        if (snapshot?.offline == false && !choice.locked) {
                            Spacer(Modifier.weight(1f))
                            TextButton({
                                val opt = if (selected) m.options.copy(site = "", team = "")
                                    else m.options.copy(site = choice.site, team = choice.label)
                                m.edit(m.work.edit(), opt)
                            }) { Text(if (selected) "✓ Основной" else "Сделать основным") }
                        }
                    }
                }
                HorizontalDivider()
            }
            item {
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                    if (snapshot?.offline == false && !failed) {
                        TextButton({ m.download(row, 1); close() }) { Text("Скачать главу") }
                    }
                    TextButton(close) { Text("Закрыть") }
                }
            }
        }
    }
}
