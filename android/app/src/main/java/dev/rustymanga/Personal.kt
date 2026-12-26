package dev.rustymanga

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.os.SystemClock
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import coil.compose.AsyncImage
import java.time.LocalDate
import java.time.YearMonth
import java.util.UUID
import kotlinx.coroutines.*

@Composable
fun CollectionFilters(m: MangaModel, folder: String?, tag: String?, setFolder: (String?) -> Unit, setTag: (String?) -> Unit) {
    val works = m.shelf!!.works
    val folders = remember(works) { works.flatMap { it.folders }.distinct().sorted() }
    val tags = remember(m.shelf, m.title) { works.flatMap { m.library.options(it.title.key).tags }.distinct().sorted() }
    if (folders.isEmpty() && tags.isEmpty()) return
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        if (folders.isNotEmpty()) Picker(tr(R.string.collections), folder, folders, Modifier.weight(1f), setFolder)
        if (tags.isNotEmpty()) Picker(tr(R.string.labels), tag, tags, Modifier.weight(1f), setTag)
    }
    if (folder == null) return
    val app = m.mangaApp
    val key = "cover:$folder"
    val prefs = m.library.prefs
    val scope = rememberCoroutineScope()
    var cover by remember(folder) { mutableStateOf(prefs.getString(key, null)) }
    val select = rememberLauncherForActivityResult(ActivityResultContracts.GetContent()) { uri ->
        if (uri != null) scope.launch {
            try {
                val name = withContext(Dispatchers.IO) {
                    val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
                    app.contentResolver.openInputStream(uri).use { BitmapFactory.decodeStream(it,null,options) }
                    require(options.outWidth > 0 && options.outHeight > 0)
                    options.inJustDecodeBounds = false
                    while (maxOf(options.outWidth, options.outHeight) / options.inSampleSize.coerceAtLeast(1) > 1024)
                        options.inSampleSize = options.inSampleSize.coerceAtLeast(1) * 2
                    val image = requireNotNull(app.contentResolver.openInputStream(uri).use { BitmapFactory.decodeStream(it,null,options) })
                    val name = "collection-${UUID.randomUUID()}.jpg"
                    app.filesDir.resolve(name).outputStream().use { check(image.compress(Bitmap.CompressFormat.JPEG, 88, it)) }
                    image.recycle()
                    prefs.put(key, name)
                    cover?.let { app.filesDir.resolve(it).delete() }
                    name
                }
                cover = name
            } catch (_: Exception) { ensureActive(); m.issue = tr(R.string.could_not_open_cover) }
        }
    }
    Row(verticalAlignment = Alignment.CenterVertically) {
        cover?.let { AsyncImage(app.filesDir.resolve(it), folder, Modifier.size(60.dp).clip(Shape), contentScale = ContentScale.Crop) }
        TextButton({ select.launch("image/*") }) { Text(tr(R.string.choose_cover)) }
    }
}

@Composable
fun ReadingTime(m: MangaModel, page: Int, scroll: Float) {
    val key = m.workKey
    val scope = rememberCoroutineScope()
    val activity = remember(key) { longArrayOf(SystemClock.elapsedRealtime()) }
    LaunchedEffect(page,scroll) { activity[0] = SystemClock.elapsedRealtime() }
    LifecycleResumeEffect(key) {
        var tick = SystemClock.elapsedRealtime()
        activity[0] = tick
        fun save() {
            val now = SystemClock.elapsedRealtime()
            val active = minOf(now, activity[0] + 120000) - tick
            tick = now
            if (active > 0) m.library.record(key,active)
        }
        val timer = scope.launch { while (isActive) { delay(30000); save() } }
        onPauseOrDispose { timer.cancel(); save() }
    }
}

private fun duration(millis: Long): String {
    val minutes = millis / 60000
    return when {
        minutes >= 60 -> tr(R.string.hours_minutes, minutes/60, minutes%60)
        minutes > 0 -> tr(R.string.minutes, minutes)
        else -> tr(R.string.seconds, millis/1000)
    }
}

@Composable
fun StatsDialog(m: MangaModel, close: () -> Unit) {
    val today = LocalDate.now()
    var day by remember { mutableStateOf(today) }
    val history = remember { m.library.activity.all.entries.map { Triple(LocalDate.parse(it.key.substringBefore('/')),it.key.substringAfter('/'),it.value as Long) } }
    val month = YearMonth.from(day)
    val locale = Languages.resources.configuration.locales[0]
    val days = remember(month) { history.filter { YearMonth.from(it.first) == month }.groupBy { it.first }.mapValues { it.value.sumOf { entry -> entry.third } } }
    val totals = remember(month) { history.filter { YearMonth.from(it.first) == month }.groupBy { it.second }.mapValues { it.value.sumOf { entry -> entry.third } }.entries.sortedByDescending { it.value } }
    AlertDialog(onDismissRequest = close, title = { Text(tr(R.string.reading_time)) }, text = {
        LazyColumn(verticalArrangement = Arrangement.spacedBy(10.dp)) {
            item {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    TextButton({ day = day.minusMonths(1) }) { Text("‹") }
                    Text(month.format(java.time.format.DateTimeFormatter.ofPattern("LLLL yyyy",locale)).replaceFirstChar { it.titlecase(locale) },
                        Modifier.weight(1f), textAlign = androidx.compose.ui.text.style.TextAlign.Center)
                    TextButton({ day = day.plusMonths(1).coerceAtMost(today) }, enabled = month < YearMonth.from(today)) { Text("›") }
                }
                val pad = month.atDay(1).dayOfWeek.value - 1
                val peak = days.values.maxOrNull()?.coerceAtLeast(1) ?: 1L
                Row { listOf(tr(R.string.mon),tr(R.string.tue),tr(R.string.wed),tr(R.string.thu),tr(R.string.fri),tr(R.string.sat),tr(R.string.sun)).forEach { Caption(it,Modifier.weight(1f)) } }
                for (week in 0 until (pad + month.lengthOfMonth() + 6) / 7) Row {
                    for (n in 1..7) {
                        val index = week * 7 + n - pad
                        if (index !in 1..month.lengthOfMonth()) Spacer(Modifier.weight(1f)) else {
                            val date = month.atDay(index)
                            val time = days[date] ?: 0L
                            Box(Modifier.weight(1f).aspectRatio(1f).padding(1.dp).clip(Shape)
                                .background(Accent.copy(alpha = if (time == 0L) .05f else .20f + .5f*time/peak))
                                .then(if (date == day) Modifier.border(1.dp, Link, Shape) else Modifier)
                                .clickable(enabled = date <= today) { day = date }, contentAlignment = Alignment.Center) {
                                Text(index.toString(), style = MaterialTheme.typography.labelSmall)
                            }
                        }
                    }
                }
                Spacer(Modifier.height(10.dp))
                val date = day.format(java.time.format.DateTimeFormatter.ofPattern("d MMMM", locale))
                Text("$date · ${duration(days[day] ?: 0L)}")
                Caption(tr(R.string.month_and_year, duration(days.values.sum()), duration(history.filter { it.first.year == day.year }.sumOf { it.third })), lines = 2)
            }
            items(totals) { entry ->
                Column {
                    Text(m.shelf.work(entry.key)?.title?.name ?: entry.key)
                    Caption(duration(entry.value))
                }
            }
        }
    },confirmButton = { TextButton(close) { Text(tr(R.string.close)) } })
}
