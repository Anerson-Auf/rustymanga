package dev.rustymanga

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.grid.*
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.*
import uniffi.rustymanga_mobile.*
import java.time.Instant
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter

@Composable
internal fun dismissedKeys(m: MangaModel, titles: List<Title>): Set<String> {
    val shelf = m.shelf ?: return emptySet()
    if (shelf.dismissed.isEmpty() || titles.isEmpty()) return emptySet()
    var keys by remember(shelf.dismissed) { mutableStateOf(shelf.dismissed.map { it.key }.toSet()) }
    LaunchedEffect(titles, shelf) {
        keys = withContext(Dispatchers.Default) { m.mangaApp.core.dismissedKeys(titles).toSet() }
    }
    return keys
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun BookActions(m: MangaModel, item: Title, rows: List<Row>, dismissed: Boolean) {
    var remind by remember(item.key) { mutableStateOf(false) }
    val first = rows.firstOrNull { it.available }
    val wait = m.work?.waitFor ?: 0
    FlowRow(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        if (first != null) AssistChip({ m.open(first, session = ReadingSession.Trial) },
            { Text(tr(R.string.try_reading)) }, enabled = m.opening == null && !m.discovering)
        AssistChip({ m.dismissTitle(item) }, { Text(tr(if (dismissed) R.string.dismissed_title else R.string.uninterested)) },
            enabled = !dismissed)
        FilterChip(wait > 0, { remind = true }, {
            Text(if (wait > 0) tr(R.string.wait_progress, m.work?.unread ?: 0, wait) else tr(R.string.wait_for_chapters))
        }, enabled = wait > 0 || !m.discovering && m.selection != null)
    }
    if (remind) ReminderDialog(m, rows) { remind = false }
}

@Composable
private fun ReminderDialog(m: MangaModel, rows: List<Row>, close: () -> Unit) {
    val current = m.work?.waitFor ?: 0
    val unread = m.work?.takeUnless { it.ratingOnly }?.unread ?: rows.count { it.available }
    var text by remember { mutableStateOf((if (current > 0) current else maxOf(5, unread + 1)).toString()) }
    val number = text.toIntOrNull() ?: 0
    val request = notifications()
    AlertDialog(onDismissRequest = close, title = { Text(tr(R.string.wait_for_chapters)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(tr(R.string.wait_explanation, unread))
                OutlinedTextField(text, { text = it.filter(Char::isDigit).take(6) }, singleLine = true,
                    label = { Text(tr(R.string.chapter_threshold)) },
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                    isError = number <= unread)
                if (number <= unread) Caption(tr(R.string.wait_more, unread), lines = 3)
                if (current > 0) TextButton({ m.waitForChapters(0); close() }) { Text(tr(R.string.stop_wait)) }
            }
        }, confirmButton = {
            TextButton({ request(); m.waitForChapters(number); close() },
                enabled = number > unread && !m.discovering && m.selection != null) { Text(tr(R.string.save)) }
        }, dismissButton = { TextButton(close) { Text(tr(R.string.cancel)) } })
}

@Composable
internal fun unlocks(m: MangaModel): List<Unlock>? {
    var items by remember { mutableStateOf<List<Unlock>?>(null) }
    LaunchedEffect(m.shelf) {
        while (true) {
            val rows = withContext(Dispatchers.IO) { m.mangaApp.core.calendar() }
            items = rows
            val next = rows.firstOrNull()?.at ?: break
            delay((next * 1000 - System.currentTimeMillis() + 1000).coerceAtLeast(1000))
        }
    }
    return items
}

private val dayFormat = DateTimeFormatter.ofPattern("dd.MM.yyyy").withZone(ZoneOffset.ofHours(3))
private val timeFormat = DateTimeFormatter.ofPattern("HH:mm").withZone(ZoneOffset.ofHours(3))

internal fun LazyGridScope.calendarRows(entries: List<Unlock>?, open: (Title) -> Unit) {
    val full: LazyGridItemSpanScope.() -> GridItemSpan = { GridItemSpan(maxLineSpan) }
    if (entries.isNullOrEmpty()) {
        item(span = full) {
            if (entries == null) RunningFox() else Caption(tr(R.string.no_unlocks), lines = 4)
        }
        return
    }
    entries.groupBy { dayFormat.format(Instant.ofEpochSecond(it.at)) }.forEach { (day, rows) ->
        item(span = full) { Heading(day) }
        items(rows, span = { full() }) { entry ->
            Row(Modifier.fillMaxWidth().clip(Shape).clickable { open(entry.title) }.padding(vertical = 4.dp),
                horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
                Cover(entry.title, Modifier.size(46.dp, 64.dp))
                Column(Modifier.weight(1f)) {
                    Text(entry.title.name, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    Caption(listOfNotNull(entry.volume?.let { tr(R.string.volume_number, it) },
                        tr(R.string.chapter_number, entry.number), entry.team).joinToString(" · "), lines = 3)
                }
                Text(tr(R.string.unlock_time, timeFormat.format(Instant.ofEpochSecond(entry.at))), color = Link)
            }
        }
    }
}
