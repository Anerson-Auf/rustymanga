package dev.rustymanga

import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.geometry.*
import androidx.compose.ui.graphics.*
import androidx.compose.ui.input.pointer.*
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.*
import kotlinx.coroutines.flow.*
import kotlin.math.*

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun Reader(m: MangaModel, r: Reading, mode: Boolean, controls: Boolean, menu: (Boolean) -> Unit) {
    val urls = r.pages.urls
    val current by rememberUpdatedState(r)
    val show by rememberUpdatedState(controls)
    val list = key(r.pages, mode) { rememberLazyListState(if (mode) r.page else 0) }
    val scope = rememberCoroutineScope()
    var zoom by remember(r.pages, mode) { mutableFloatStateOf(1f) }
    var pan by remember(r.pages, mode) { mutableStateOf(Offset.Zero) }
    fun reset() { zoom = 1f; pan = Offset.Zero }
    fun go(page: Int) {
        reset()
        if (mode) scope.launch { list.scrollToItem(page) }
        m.turn(page)
    }
    fun move(delta: Int) {
        if (m.opening != null) return
        val next = current.page + delta
        if (next in urls.indices) go(next)
        else m.step(delta)
    }
    LaunchedEffect(list) {
        if (mode) snapshotFlow { list.firstVisibleItemIndex }.collect { m.turn(it) }
    }

    val images = (LocalContext.current.applicationContext as MangaApp).pages
    LaunchedEffect(r.pages, r.page, mode) {
        val next = urls.getOrNull(r.page + 1) ?: return@LaunchedEffect
        if (!mode && !r.privatePage) {
            delay(550)
            try { images.open(next, r.pages.referer).recycle() } catch (_: Exception) { ensureActive() }
        }
    }

    BoxWithConstraints(Modifier.fillMaxSize().background(Color.Black)) {
        val height = constraints.maxHeight
        val width = constraints.maxWidth
        val gestures = Modifier.pointerInput(r.pages, mode) {
            awaitEachGesture {
                val down = awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                var dragged = false
                var multi = false
                var horizontal = false
                var offset = Offset.Zero
                var lastTime: Long
                do {
                    val event = awaitPointerEvent(PointerEventPass.Initial)
                    val point = event.changes.first()
                    lastTime = point.uptimeMillis
                    if (event.changes.size > 1) multi = true
                    offset = point.position - down.position
                    if (!dragged && offset.getDistance() > viewConfiguration.touchSlop) {
                        dragged = true
                        horizontal = abs(offset.x) > abs(offset.y) * 1.3f
                    }
                    if (multi || (dragged && zoom > 1f)) {
                        val old = zoom
                        zoom = (zoom * event.calculateZoom()).coerceIn(1f, 4f)
                        val focus = event.calculateCentroid(useCurrent = false)
                        val anchor = if (focus.isSpecified) focus - Offset(size.width / 2f, size.height / 2f) else Offset.Zero
                        val shift = pan + event.calculatePan() + (pan - anchor) * (zoom / old - 1f)
                        val limitX = size.width * (zoom - 1f) / 2
                        val limitY = size.height * (zoom - 1f) / 2
                        pan = Offset(shift.x.coerceIn(-limitX, limitX), shift.y.coerceIn(-limitY, limitY))
                        event.changes.forEach { it.consume() }
                    } else if (horizontal) event.changes.forEach { it.consume() }
                } while (event.changes.any { it.pressed })
                when {
                    multi -> Unit
                    !dragged && lastTime - down.uptimeMillis >= viewConfiguration.longPressTimeoutMillis -> menu(!show)
                    !dragged -> move(1)
                    horizontal && zoom == 1f && abs(offset.x) > size.width * .15f -> move(if (offset.x < 0) 1 else -1)
                }
            }
        }
        key(r.pages, mode, if (mode) 0 else r.page) {
            val state = if (mode) list else rememberLazyListState()
            LazyColumn(state = state, verticalArrangement = Arrangement.Center,
                modifier = Modifier.fillMaxSize().then(gestures).semantics {
                    onClick("Следующая страница") { move(1); true }
                }.graphicsLayer {
                    scaleX = zoom; scaleY = zoom; translationX = pan.x; translationY = pan.y
                }) {
                items(if (mode) urls.size else 1, key = { if (mode) it else r.page }) { i ->
                    val page = if (mode) i else r.page
                    PageImage(urls[page], r.pages.referer, page, height, width, r.privatePage)
                }
            }
        }
        if (!controls) {
            Box(Modifier.align(Alignment.TopEnd).statusBarsPadding().padding(4.dp)
                .background(Color.Black.copy(alpha = .54f), Shape)) {
                Tool("Показать управление", { menu(true) }) { Icon(Icons.Default.MoreVert, null) }
            }
        } else {
            Row(Modifier.fillMaxWidth().background(Bg).align(Alignment.TopCenter),
                verticalAlignment = Alignment.CenterVertically) {
                Tool("К списку глав", m::closeReader) { Icon(Icons.AutoMirrored.Filled.ArrowBack, null) }
                Column(Modifier.weight(1f).padding(vertical = 6.dp)) {
                    Text(m.title?.name.orEmpty(), maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
                    Caption("${r.row.caption} · ${r.edition.label}")
                }
                val pinned = m.shelf?.pins?.any { it.title.key == m.title?.key && it.matches(r.row) && it.page == r.page } == true
                Tool(if (pinned) "Удалить закладку" else "Добавить закладку", { m.save(pin = true) }) {
                    Symbol(Glyph.Bookmark, if (pinned) Link else TextMain, pinned)
                }
                Tool("Скрыть управление", { menu(false) }) { Icon(Icons.Default.Close, null) }
            }
            Column(Modifier.fillMaxWidth().align(Alignment.BottomCenter).background(Bg)
                .padding(horizontal = 16.dp, vertical = 4.dp)) {
                var value by remember(r.page) { mutableFloatStateOf(r.page.toFloat()) }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Slider(value, { value = it }, Modifier.weight(1f).semantics { contentDescription = "Страница" },
                        thumb = { Spacer(Modifier.size(14.dp).background(Accent, androidx.compose.foundation.shape.CircleShape)) },
                        track = {
                            Box(Modifier.fillMaxWidth().height(4.dp).background(Color(0xff505460), Shape)) {
                                Spacer(Modifier.fillMaxWidth(value / max(1, urls.lastIndex))
                                    .fillMaxHeight().background(Accent, Shape))
                            }
                        },
                        enabled = urls.size > 1, valueRange = 0f..max(1, urls.lastIndex).toFloat(),
                        onValueChangeFinished = { go(value.roundToInt()) })
                    Spacer(Modifier.width(14.dp))
                    Text("${value.roundToInt() + 1} / ${urls.size}")
                }
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.SpaceBetween) {
                    Tool("Предыдущая глава", { m.step(-1, true) }) { Symbol(Glyph.Previous) }
                    TextButton({ m.continuous = !mode; m.saveMode() }) {
                        Symbol(if (mode) Glyph.Strip else Glyph.Books)
                        Spacer(Modifier.width(8.dp))
                        Text(if (mode) "Лента" else "Страницы")
                    }
                    Tool("Следующая глава", { m.step(1, true) }) { Symbol(Glyph.Next) }
                }
            }
        }
    }
}
