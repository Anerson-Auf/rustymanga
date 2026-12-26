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
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import uniffi.rustymanga_mobile.*

@Composable
fun Home(m: MangaModel) {
    var filters by remember { mutableStateOf(false) }
    var sync by rememberSaveable { mutableStateOf(false) }
    var accounts by remember { mutableStateOf(false) }
    var settings by remember { mutableStateOf(false) }
    var pins by rememberSaveable { mutableStateOf(false) }
    val browsing = m.section == Section.Browse
    val lib = m.shelf!!
    val recent = lib.history.firstOrNull { it.number.isNotEmpty() }
    val full: LazyGridItemSpanScope.() -> GridItemSpan = { GridItemSpan(maxLineSpan) }
    Column {
        val state = rememberLazyGridState()
        val font = LocalDensity.current.fontScale
        LazyVerticalGrid(
            columns = GridCells.Adaptive(if (font > 1.15f) 132.dp else 100.dp),
            state = state, modifier = Modifier.weight(1f),
            contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = 16.dp),
            horizontalArrangement = Arrangement.spacedBy(9.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp)
        ) {
            item(span = full) {
                Row(Modifier.fillMaxWidth().padding(top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                    Image(painterResource(R.drawable.fox), null, Modifier.size(39.dp))
                    Spacer(Modifier.width(8.dp))
                    Text(if (browsing) "RustyManga" else m.section.label, fontWeight = FontWeight.Bold,
                        fontSize = 23.sp, modifier = Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Tool("Настройки", { settings = true }) { Icon(Icons.Default.Settings, null) }
                }
            }
            if (browsing) {
                item(span = full) { SearchBox(m) { filters = true } }
                val by = m.byline
                if (by != null) {
                    item(span = full) {
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Column(Modifier.weight(1f)) {
                                Caption("${by.roleLabel} · ${by.site}")
                                Heading(by.name)
                            }
                            Tool("Сбросить участника", { m.byline = null; m.search() }) {
                                Icon(Icons.Default.Close, null)
                            }
                        }
                    }
                }
                val home = m.query.isBlank() && by == null
                if (home && recent != null) {
                    item(span = full) { Heading("Продолжить чтение") }
                    item(span = full) {
                        Box(Modifier.fillMaxWidth().heightIn(min = 132.dp).clip(Shape).background(Panel)
                            .clickable { m.book(recent.title, recent) }) {
                            Cover(recent.title, Modifier.matchParentSize())
                            Column(Modifier.fillMaxWidth().heightIn(min = 132.dp).background(Brush.horizontalGradient(
                                listOf(Color(0xf3090b12), Color(0xb3090b12), Color(0x33090b12))
                            )).padding(14.dp)) {
                                Heading(recent.title.name, Modifier.fillMaxWidth(.8f))
                                Text("Глава ${recent.number} · Стр. ${recent.page + 1}", fontSize = 14.sp)
                                Spacer(Modifier.height(12.dp))
                                Icon(Icons.Default.PlayArrow, "Продолжить", Modifier.size(34.dp)
                                    .background(Accent, androidx.compose.foundation.shape.CircleShape)
                                    .padding(4.dp), tint = Color.White)
                            }
                        }
                    }
                }
                item(span = full) {
                    Heading(if (home) orders[m.sort] else "Результаты")
                }
                items(m.results, key = { it.key }) { item ->
                    Tile(item) { m.book(item) }
                }
                item(span = full) {
                    Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                        when {
                            m.searching -> RunningFox()
                            m.catalogError -> Retry("Источники не ответили") { m.search() }
                            m.results.isEmpty() -> Caption("Ничего не найдено. Измените запрос или фильтры.", lines = 3)
                            m.more -> TextButton(onClick = { m.search(true) }) { Text("Показать ещё") }
                        }
                    }
                }
            } else {
                val library = m.section == Section.Library
                if (library) item(span = full) {
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        FilterChip(!pins, { pins = false }, { Text("Избранное") })
                        FilterChip(pins, { pins = true }, { Text("Закладки") })
                    }
                }
                val list = when {
                    !library -> lib.history.filter { it.number.isNotEmpty() }
                    pins -> lib.pins
                    else -> lib.history.filter { it.favorite }
                }
                if (list.isEmpty()) item(span = full) {
                    Caption(when {
                        !library -> "Здесь появятся недавно прочитанные главы."
                        pins -> "Нажмите на закладку в читалке, чтобы сохранить страницу."
                        else -> "Нажмите на сердце в карточке манги, чтобы добавить её сюда."
                    }, lines = 4)
                }
                items(list, key = { it.key }) { mark ->
                    Column {
                        Tile(mark.title) { m.book(mark.title, mark.takeIf { !library || pins }) }
                        if (mark.number.isNotEmpty()) Caption("Гл. ${mark.number} · Стр. ${mark.page + 1}")
                    }
                }
            }
        }
        HorizontalDivider()
        Row(Modifier.fillMaxWidth().background(Panel)) {
            Section.entries.forEach { section ->
                val color = if (section == m.section) Link else Muted
                Column(Modifier.weight(1f).clickable { m.section = section }.padding(vertical = 10.dp),
                    horizontalAlignment = Alignment.CenterHorizontally) {
                    Symbol(listOf(Glyph.Compass, Glyph.Books, Glyph.History)[section.ordinal], color)
                    Text(section.label, color = color, fontSize = 12.sp, maxLines = 1,
                        fontWeight = if (section == m.section) FontWeight.Bold else FontWeight.Normal)
                }
            }
        }
    }
    if (filters) Filters(m) { filters = false }
    if (sync) LinkDialog(m.links) { sync = false }
    if (accounts) AlertDialog(
        onDismissRequest = { accounts = false }, title = { Text("Вход на сайтах") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                Caption("После входа в MangaBuff открывайте главы прямо в читалке. Для других сайтов используйте меню главы.", lines = 5)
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
                            Caption(if (m.buffSignedIn == true) "Вход выполнен" else "Гость")
                        } else Caption(m.status(key), lines = 2)
                    }
                }
            }
        }, confirmButton = { TextButton({ accounts = false }) { Text("Закрыть") } })
    if (settings) AlertDialog(
        onDismissRequest = { settings = false },
        title = { Text("Настройки") }, text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text("Вертикальная лента", Modifier.weight(1f))
                    Switch(m.continuous, { m.continuous = it; m.saveMode() })
                }
                TextButton({ settings = false; sync = true }) { Text("Синхронизация") }
                TextButton({ settings = false; m.updates.check(true) }) { Text("Обновления · ${m.updates.installed.versionName}") }
                TextButton({ settings = false; accounts = true }) { Text("Вход на сайтах") }
                Caption("Касание страницы листает вперёд. Смахните вправо, чтобы вернуться. Для меню удерживайте страницу или коснитесь кнопки в углу.", lines = 8)
            }
        }, confirmButton = { TextButton({ settings = false }) { Text("Готово") } }
    )
}

@Composable
private fun Tile(item: Title, click: () -> Unit) {
    Column(Modifier.clip(Shape).clickable(onClick = click)) {
        Cover(item, Modifier.fillMaxWidth().aspectRatio(.70f))
        Text(item.name, Modifier.padding(top = 5.dp), fontWeight = FontWeight.SemiBold, fontSize = 14.sp,
            lineHeight = 17.sp, maxLines = 2, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun SearchBox(m: MangaModel, filters: () -> Unit) {
    val focus = LocalFocusManager.current
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Row(Modifier.weight(1f).clip(Shape).background(Panel).heightIn(min = 48.dp),
            verticalAlignment = Alignment.CenterVertically) {
            Tool("Искать", { focus.clearFocus(); m.search() }) { Icon(Icons.Default.Search, null) }
            BasicTextField(m.query, { m.query = it }, Modifier.weight(1f), singleLine = true,
                textStyle = MaterialTheme.typography.bodyLarge.copy(color = TextMain),
                cursorBrush = SolidColor(Link),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                keyboardActions = KeyboardActions(onSearch = { focus.clearFocus(); m.search() }),
                decorationBox = { inner ->
                    Box { if (m.query.isEmpty()) Text("Название или теги", color = Muted, maxLines = 1); inner() }
                })
            if (m.query.isNotEmpty()) Tool("Очистить", { m.query = ""; m.search() }) {
                Icon(Icons.Default.Close, null)
            }
        }
        Spacer(Modifier.width(8.dp))
        Box(Modifier.background(Panel, Shape)) {
            Tool("Фильтры", filters) { Symbol(Glyph.Filter, if (m.hidden.isEmpty() && m.sort == 0) TextMain else Link) }
        }
    }
}

val Byline.roleLabel get() = if (role == "Перевод") "Команда перевода" else role

private val orders = listOf("Популярное", "Обновления", "По рейтингу", "Новинки")

@Composable
private fun Filters(m: MangaModel, close: () -> Unit) {
    var order by remember { mutableIntStateOf(m.sort) }
    var excluded by remember { mutableStateOf(m.hidden) }
    AlertDialog(onDismissRequest = close, title = { Text("Фильтры") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState())) {
                orders.forEachIndexed { index, label ->
                    Row(Modifier.fillMaxWidth().clickable { order = index }, verticalAlignment = Alignment.CenterVertically) {
                        RadioButton(order == index, { order = index })
                        Text(label)
                    }
                }
                Caption("Скрыть типы")
                listOf("Манга","Манхва","Маньхуа","Новелла").forEach { label ->
                    val toggle = { excluded = if (label in excluded) excluded - label else excluded + label }
                    Row(Modifier.fillMaxWidth().clickable { toggle() }, verticalAlignment = Alignment.CenterVertically) {
                        Checkbox(label in excluded, { toggle() })
                        Text(label)
                    }
                }
                Caption("Теги можно задать в поиске, например #Магия #-Ужасы", lines = 3)
            }
        },
        confirmButton = { TextButton({ m.hidden = excluded; m.sort = order; close(); m.search() }) { Text("Применить") } },
        dismissButton = { TextButton({ order = 0; excluded = emptyList() }) { Text("Сбросить") } }
    )
}
