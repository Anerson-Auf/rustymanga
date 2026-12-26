package dev.rustymanga

import android.Manifest
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.unit.dp
import uniffi.rustymanga_mobile.*

@Composable
fun notifications(): () -> Unit {
    val request = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {}
    return { if (Build.VERSION.SDK_INT >= 33) request.launch(Manifest.permission.POST_NOTIFICATIONS) }
}

@Composable
fun Toggle(label: String, on: Boolean, change: (Boolean) -> Unit) {
    Row(Modifier.fillMaxWidth().clickable { change(!on) }, verticalAlignment = Alignment.CenterVertically) {
        Text(label, Modifier.weight(1f))
        Switch(on, change)
    }
}

private fun String.tags() = split(',').map { it.trim().take(48) }.filter { it.isNotBlank() }.distinctBy { it.lowercase() }.take(30)

@Composable
fun WorkDialog(m: MangaModel, reader: Boolean = false, close: () -> Unit) {
    var reading by remember { mutableStateOf(reader) }
    val w = m.work
    var edit by remember { mutableStateOf(w.edit()) }
    var opt by remember { mutableStateOf(m.options) }
    var folders by remember { mutableStateOf(edit.folders.joinToString()) }
    var tags by remember { mutableStateOf(opt.tags.joinToString()) }
    val request = notifications()
    val modes = listOf("Страницы", "Лента")
    val names = remember { m.shelf!!.works.flatMap { it.folders }.distinct() }
    AlertDialog(onDismissRequest = close, containerColor = Panel, title = {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            FilterChip(!reading, { reading = false }, { Text("Библиотека") })
            FilterChip(reading, { reading = true }, { Text("Читалка") })
        }
    }, text = {
        if (!reading) Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Picker(statuses.first(), edit.status, statuses.drop(1), Modifier.fillMaxWidth()) { edit = edit.copy(status = it ?: statuses.first()) }
            Toggle("Следить за главами", edit.watch) { edit = edit.copy(watch = it) }
            OutlinedTextField(folders, { folders = it.take(500) }, label = { Text("Коллекции через запятую") }, maxLines = 3)
            if (names.isNotEmpty()) Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                names.forEach { name ->
                    val selected = name in folders.tags()
                    FilterChip(selected, {
                        folders = (if (selected) folders.tags() - name else folders.tags() + name).joinToString()
                    }, { Text(name) })
                }
            }
            OutlinedTextField(tags, { tags = it.take(500) }, label = { Text("Метки через запятую") }, maxLines = 3)
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceEvenly) {
                for (i in 1..5) IconButton({ opt = opt.copy(stars = if (opt.stars == i) 0 else i) }, Modifier.size(42.dp)) {
                    Icon(Icons.Default.Star, "Оценка $i из 5", tint = if (i <= opt.stars) Link else Muted.copy(alpha = .46f))
                }
            }
            OutlinedTextField(opt.note, { opt = opt.copy(note = it.take(4000)) }, label = { Text("Личная заметка") }, maxLines = 6)
        } else Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Caption("Для этой манги")
            Picker("Общий режим", edit.continuous?.let { modes[if (it) 1 else 0] }, modes, Modifier.fillMaxWidth()) {
                edit = edit.copy(continuous = it?.let { name -> name == modes[1] })
            }
            Toggle("Справа налево", opt.rtl) { opt = opt.copy(rtl = it) }
            Toggle("Обрезать белые поля", opt.trim) { opt = opt.copy(trim = it) }
            Toggle("Подгонять развороты", opt.smart) { opt = opt.copy(smart = it) }
            val zones = listOf("Касание вперёд", "Края и меню в центре", "Только жесты")
            Picker(zones.first(), zones[opt.zones], zones.drop(1), Modifier.fillMaxWidth()) { opt = opt.copy(zones = zones.indexOf(it).coerceAtLeast(0)) }
            Caption("Загружать следующие главы по Wi-Fi", lines = 2)
            Picker("Вручную", opt.auto.takeIf { it > 0 }?.toString(), listOf("5","10"), Modifier.fillMaxWidth()) {
                opt = opt.copy(auto = it?.toInt() ?: 0)
            }
        }
    }, confirmButton = { TextButton({
        if (edit.watch && w?.watch != true) request()
        m.edit(edit.copy(folders = folders.tags()), opt.copy(tags = tags.tags()))
        close()
    }) { Text("Сохранить") } }, dismissButton = { TextButton(close) { Text("Отмена") } })
}

@Composable
fun SourceDialog(m: MangaModel, rows: List<Row>, close: () -> Unit) {
    val sources = remember(rows) { rows.flatMap { row -> row.choices.map { it to row } }.groupBy { it.first.site } }
    fun pick(site: String, team: String) {
        m.edit(m.work.edit(), m.options.copy(site = site, team = team)); close()
    }
    AlertDialog(onDismissRequest = close, title = { Text("Приоритет перевода") }, text = {
        LazyColumn {
            item { TextButton({ pick("", "") }) { Text("Автоматически") } }
            sources.forEach { (site, pairs) ->
                item {
                    HorizontalDivider()
                    TextButton({ pick(site, "") }) { Text((if (m.options.site == site) "✓ " else "") + site + " · " + pairs.distinctBy { it.second.id }.size) }
                }
                items(pairs.groupBy { it.first.label }.entries.toList()) { (name, choices) ->
                    val chapters = choices.map { it.second }.distinctBy { it.id }
                    val ranges = remember(chapters) {
                        val parts = mutableListOf<String>()
                        var start = chapters.first()
                        chapters.forEachIndexed { index, row ->
                            val next = chapters.getOrNull(index + 1)
                            if (next == null || next.index > row.index + 1 || row.volume != next.volume) {
                                parts += start.number + if (start != row) "–${row.number}" else ""
                                if (next != null) start = next
                            }
                        }
                        parts.joinToString()
                    }
                    Column(Modifier.fillMaxWidth().clickable { pick(site,name) }.padding(start = 12.dp, bottom = 10.dp)) {
                        Text((if (m.options.team == name) "✓ " else "") + name.substringBefore(" · "))
                        Caption("Главы $ranges", lines = 3)
                    }
                }
            }
        }
    }, confirmButton = { TextButton(close) { Text("Закрыть") } })
}

@Composable
fun DownloadDialog(m: MangaModel, start: Row, close: () -> Unit) {
    AlertDialog(onDismissRequest = close, title = { Text("Без интернета") }, text = {
        Column {
            Text("Начиная с главы ${start.number}")
            Caption("Доступные без входа главы. Лимит загрузок 1 ГБ.", lines = 3)
            for (count in listOf(1,5,10)) TextButton({ m.download(start, count); close() }) {
                Text(if (count == 1) "Только эту главу" else "До $count глав")
            }
        }
    }, confirmButton = { TextButton(close) { Text("Отмена") } })
}

@Composable
fun RelatedRow(m: MangaModel, items: List<Title>, reasons: Map<String, List<String>> = emptyMap()) {
    LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        items(items, key = { it.key }) { item ->
            Column(Modifier.width(m.density.size.dp).clip(Shape).clickable { m.book(item) }) {
                Cover(item, Modifier.fillMaxWidth().aspectRatio(.70f))
                Caption(item.name, Modifier.padding(top = 4.dp), 2)
                reasons[item.key]?.takeIf { it.isNotEmpty() }?.let {
                    Text(it.take(2).joinToString(" · "), fontSize = androidx.compose.material3.MaterialTheme.typography.labelSmall.fontSize,
                        maxLines = 2, color = Link, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
                }
            }
        }
    }
}
