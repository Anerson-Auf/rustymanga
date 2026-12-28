package dev.rustymanga

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.foundation.pager.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.*
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import kotlinx.coroutines.launch
import uniffi.rustymanga_mobile.*

internal enum class ShelfRow(private val titleRes: Int) {
    Fresh(R.string.latest_chapters), Picks(R.string.for_you), Mood(R.string.by_mood), Popular(R.string.popular);

    val label get() = tr(titleRes)
}

internal enum class Density(private val titleRes: Int, val size: Int) {
    Compact(R.string.compact, 86), Normal(R.string.normal_size, 102), Large(R.string.large, 134);

    val label get() = tr(titleRes)
}

@Composable
internal fun ShelfSettings(m: MangaModel, close: () -> Unit) {
    var density by remember { mutableStateOf(m.density) }
    var order by remember { mutableStateOf(m.shelfOrder) }
    var off by remember { mutableStateOf(m.hiddenShelves) }
    AlertDialog(onDismissRequest = close, title = { Text(tr(R.string.customize_home)) }, text = {
        Column(Modifier.verticalScroll(rememberScrollState())) {
            Caption(tr(R.string.cover_size))
            Picker(tr(R.string.normal_size), density.label, Density.entries.filter { it != Density.Normal }.map { it.label }, Modifier.fillMaxWidth()) { label ->
                density = Density.entries.find { it.label == label } ?: Density.Normal
            }
            Caption(tr(R.string.shelves))
            order.forEachIndexed { index, row ->
                fun move(to: Int) {
                    order = order.toMutableList().apply { add(to, removeAt(index)) }
                }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Box(Modifier.weight(1f)) {
                        Toggle(row.label, row.name !in off) { show -> off = if (show) off - row.name else off + row.name }
                    }
                    if (index > 0) Tool(tr(R.string.move_up, row.label), { move(index - 1) }) { Icon(Icons.Default.KeyboardArrowUp, null) }
                    else Spacer(Modifier.width(48.dp))
                    if (index < order.lastIndex) Tool(tr(R.string.move_down, row.label), { move(index + 1) }) { Icon(Icons.Default.KeyboardArrowDown, null) }
                    else Spacer(Modifier.width(48.dp))
                }
            }
        }
    }, confirmButton = { TextButton({
        m.density = density
        m.hiddenShelves = off
        m.shelfOrder = order
        m.library.prefs.edit().putString("density", density.name).putStringSet("hiddenShelves", off)
            .putString("shelfOrder", order.joinToString { it.name }).apply()
        close()
    }) { Text(tr(R.string.done)) } }, dismissButton = { TextButton({ density = Density.Normal; off = emptySet(); order = ShelfRow.entries }) { Text(tr(R.string.reset)) } })
}

@Composable
internal fun ContinueShelf(m: MangaModel, recent: List<Mark>) {
    if (recent.isEmpty()) return
    val pager = rememberPagerState { recent.size }
    val scope = rememberCoroutineScope()
    val active = pager.currentPage.coerceIn(recent.indices)
    Column(verticalArrangement = Arrangement.spacedBy(9.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Heading(tr(R.string.resume_reading), Modifier.weight(1f))
            if (recent.size > 1) Caption(tr(R.string.number_of_total, active + 1, recent.size))
        }
        HorizontalPager(pager, pageSpacing = 10.dp, key = { recent[it].title.key }) { index ->
            val mark = recent[index]
            Row(Modifier.fillMaxWidth().clip(Shape).background(Brush.linearGradient(listOf(Color(0xff1d2b48), Panel)))
                .padding(12.dp), horizontalArrangement = Arrangement.spacedBy(13.dp), verticalAlignment = Alignment.CenterVertically) {
                Cover(mark.title, Modifier.fillMaxWidth(.32f).aspectRatio(.70f).clip(Shape)
                    .clickable(onClickLabel = tr(R.string.title_details)) { m.book(mark.title) }
                    .semantics { contentDescription = mark.title.name })
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(mark.title.name, fontWeight = FontWeight.Bold, fontSize = 19.sp, lineHeight = 22.sp,
                        maxLines = 3, overflow = TextOverflow.Ellipsis)
                    Caption(tr(R.string.reading_position, mark.number, mark.page + 1), lines = 2)
                    Button({ m.book(mark.title, mark) }, shape = Shape, contentPadding = PaddingValues(horizontal = 10.dp),
                        colors = ButtonDefaults.buttonColors(containerColor = Color(0xff326adb), contentColor = Color.White)) {
                        Icon(Icons.Default.PlayArrow, null, Modifier.size(19.dp))
                        Text(tr(R.string.resume_reading), fontSize = 14.sp)
                    }
                }
            }
        }
        if (recent.size > 1) {
            val strip = rememberLazyListState()
            LaunchedEffect(active) { if (strip.layoutInfo.visibleItemsInfo.none { it.index == active }) strip.scrollToItem(active) }
            LazyRow(state = strip, horizontalArrangement = Arrangement.spacedBy(9.dp)) {
                itemsIndexed(recent, key = { _, mark -> mark.title.key }) { i, mark ->
                    Cover(mark.title, Modifier.size(48.dp, 66.dp).clip(Shape)
                        .border(if (active == i) 2.dp else 0.dp, if (active == i) Link else Color.Transparent, Shape)
                        .clickable { scope.launch { pager.animateScrollToPage(i) } }
                        .semantics { selected = active == i; contentDescription = tr(R.string.select_title, mark.title.name) })
                }
            }
        }
    }
}

internal fun updates(m: MangaModel, w: WorkInfo) =
    if (w.waitFor > 0) emptyList() else (w.fresh + m.library.changes.getStringSet("changed:${w.title.key}", emptySet()).orEmpty()).distinct()

@Composable
internal fun FreshShelf(m: MangaModel, fresh: List<WorkInfo>) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Heading(tr(R.string.latest_chapters), Modifier.weight(1f))
        TextButton({ m.section = Section.New }) { Text(tr(R.string.all)) }
    }
    LazyRow(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        items(fresh, key = { it.title.key }) { work ->
            Column(Modifier.width(m.density.size.dp)) {
                Tile(work.title) { m.book(work.title) }
                Caption(tr(R.string.short_chapter) + updates(m, work).firstOrNull().orEmpty().substringAfter(':'))
            }
        }
    }
}

internal enum class Mood(private val titleRes: Int, private val hintRes: Int) {
    Evening(R.string.one_evening, R.string.short_length),
    LongRead(R.string.long_reads, R.string.long_length),
    Finished(R.string.completed_titles, R.string.finished_on_the_source_site),
    Light(R.string.light_reads, R.string.comedy_hint),
    Dark(R.string.dark_fantasy, R.string.dark_hint);

    val label get() = tr(titleRes)
    val hint get() = tr(hintRes)
    val byInfo get() = this != Evening && this != LongRead

    fun matches(count: Int?, info: MangaModel.Category?): Boolean = when (this) {
        Evening -> (count ?: 0) in 1..30
        LongRead -> (count ?: 0) >= 100
        Finished -> info?.completed == true
        Light -> info?.genres?.contains("комедия") == true
        Dark -> info?.genres?.containsAll(listOf("фэнтези", "ужасы")) == true
    }
}

@Composable
internal fun MoodShelf(m: MangaModel, featured: List<Title>) {
    var mood by rememberSaveable { mutableStateOf(Mood.Evening) }
    val books = remember(m.lengths, featured, mood, m.categories) {
        featured.filter { mood.matches(m.lengths[it.key], m.categories[it.key]) }
    }
    Column(verticalArrangement = Arrangement.spacedBy(5.dp)) {
        Heading(tr(R.string.by_mood))
        Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Mood.entries.forEach { option ->
                FilterChip(mood == option, { mood = option }, { Text(option.label) })
            }
        }
        Caption(mood.hint, lines = 2)
        if (books.isNotEmpty()) LazyRow(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            items(books, key = { it.key }) { title ->
                Column(Modifier.width(m.density.size.dp)) {
                    Tile(title) { m.book(title) }
                    if (!mood.byInfo) Caption(tr(R.string.chapter_count, m.lengths[title.key]))
                }
            }
        }
        when {
            m.measuring -> LinearProgressIndicator(Modifier.fillMaxWidth())
            m.canMeasure(mood.byInfo) -> TextButton({ m.measureBooks(mood.byInfo) }) { Text(if (books.isEmpty()) tr(R.string.find_titles) else tr(R.string.find_more)) }
            books.isEmpty() && !m.searching -> Caption(tr(R.string.no_matches), lines = 2)
        }
    }
}
