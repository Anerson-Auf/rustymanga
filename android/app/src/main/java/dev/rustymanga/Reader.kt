package dev.rustymanga

import androidx.activity.compose.LocalActivity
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
    val options = m.options
    val gestureMode = options.gestures ?: m.defaultGestures
    var frame by remember { mutableStateOf(false) }
    var config by remember { mutableStateOf(false) }
    if (frame) FrameDialog(m,r) { frame = false }
    if (config) WorkDialog(m, reader = true) { config = false }
    if (!r.temporary) ReadingTime(m, r.page, r.fraction)
    val current by rememberUpdatedState(r)
    val show by rememberUpdatedState(controls)
    var returnTo by remember(r.pages, mode) { mutableStateOf<Pair<Int, Float>?>(null) }
    var restoreId by remember { mutableIntStateOf(0) }
    val list = remember(r.pages, mode, restoreId) { LazyListState(if (mode) r.page else 0) }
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
    val activity = LocalActivity.current as? MainActivity
    LaunchedEffect(r.page, m.selection) {
        if (r.page >= urls.size - 3) { delay(400); m.warm(r) }
    }

    val images = (LocalContext.current.applicationContext as MangaApp).pages
    LaunchedEffect(r.pages, r.page, mode) {
        val next = urls.getOrNull(r.page + 1) ?: return@LaunchedEffect
        if (!mode && !r.temporary && !r.privatePage && !m.economy && m.mangaApp.canPrefetch()) {
            delay(550)
            try { images.open(next, r.pages.referer).recycle() } catch (_: Exception) { ensureActive() }
        }
    }

    BoxWithConstraints(Modifier.fillMaxSize().background(Color.Black)) {
        val height = constraints.maxHeight
        val width = constraints.maxWidth
        val gestures = Modifier.pointerInput(r.pages, mode, options, gestureMode) {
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
                    !dragged && gestureMode == GestureMode.Tap -> move(1)
                    !dragged && gestureMode == GestureMode.Edges -> {
                        val x = down.position.x / size.width
                        if (x in .33f.. .67f) menu(!show)
                        else move(if ((x > .5f) xor options.rtl) 1 else -1)
                    }
                    horizontal && zoom == 1f && abs(offset.x) > size.width * .15f -> move(if ((offset.x < 0) xor options.rtl) 1 else -1)
                }
            }
        }
        key(r.pages, mode, restoreId, options.trim, options.smart, if (mode) 0 else r.page) {
            val state = if (mode) list else remember { LazyListState() }
            val volumeMove by rememberUpdatedState<(Int) -> Unit> { delta ->
                val scroll = if (delta > 0) state.canScrollForward else state.canScrollBackward
                if (scroll) scope.launch { state.animateScrollBy(height * .85f * delta) }
                else move(delta)
            }
            DisposableEffect(activity, m.volumeKeys, frame, config, m.failedRow) {
                if (m.volumeKeys && !frame && !config && m.failedRow == null)
                    activity?.onVolume = { volumeMove(it) }
                onDispose { activity?.onVolume = null }
            }
            val restore = remember { r.page to r.fraction }
            var restored by remember { mutableStateOf(restore.second <= 0f) }
            LaunchedEffect(state, restored) {
                if (!restored) return@LaunchedEffect
                snapshotFlow { state.firstVisibleItemIndex to state.isScrollInProgress }.collect { (at, moving) ->
                    val page = if (mode) at.coerceAtMost(urls.lastIndex) else r.page
                    if (mode) m.turn(page)
                    if (!moving && !state.isScrollInProgress) {
                        val item = state.layoutInfo.visibleItemsInfo.firstOrNull { it.index == at }
                        if (item != null && item.size > 0) m.position(page, state.firstVisibleItemScrollOffset.toFloat() / item.size)
                    }
                }
            }
            LazyColumn(state = state, verticalArrangement = Arrangement.Center, horizontalAlignment = Alignment.CenterHorizontally,
                modifier = Modifier.fillMaxSize().then(gestures).semantics {
                    onClick(tr(R.string.next_page)) { move(1); true }
                }.graphicsLayer {
                    scaleX = zoom; scaleY = zoom; translationX = pan.x; translationY = pan.y
                }) {
                items(if (mode) urls.size else 1, key = { if (mode) it else r.page }) { i ->
                    val page = if (mode) i else r.page
                    PageImage(urls[page], r.pages.referer, page, height, width, r.privatePage, options, mode, r.temporary) { total ->
                        if (!restored && page == restore.first) scope.launch {
                            withFrameNanos { }
                            state.scrollToItem(if (mode) page else 0, (total * restore.second).roundToInt().coerceIn(0,total-1))
                            restored = true
                        }
                    }
                }
                if (mode || r.page == urls.lastIndex) item(key = "end") { ChapterEnd(m, r, controls) { menu(false) } }
            }
            if (mode && state.isScrollInProgress && !controls) {
                LinearProgressIndicator(progress = {
                    val first = state.layoutInfo.visibleItemsInfo.firstOrNull()
                    val part = state.firstVisibleItemScrollOffset.toFloat() / (first?.size ?: 1).coerceAtLeast(1)
                    ((state.firstVisibleItemIndex + part) / urls.size).coerceIn(0f, 1f)
                }, modifier = Modifier.align(Alignment.TopCenter).fillMaxWidth().height(3.dp), color = Link)
            }
        }
        if (!controls) {
            Row(Modifier.align(Alignment.TopEnd).statusBarsPadding().padding(4.dp)
                .background(Color.Black.copy(alpha = .65f), Shape), verticalAlignment = Alignment.CenterVertically) {
                if (r.temporary) Text(tr(if (r.session == ReadingSession.Trial) R.string.try_reading else R.string.private_session),
                    Modifier.padding(start = 10.dp), style = MaterialTheme.typography.labelMedium, color = Color.White)
                Tool(tr(R.string.show_controls), { menu(true) }) { Icon(Icons.Default.MoreVert, null) }
            }
        } else {
            Row(Modifier.fillMaxWidth().background(Bg).align(Alignment.TopCenter),
                verticalAlignment = Alignment.CenterVertically) {
                Tool(tr(R.string.back_to_chapters), m::closeReader) { Icon(Icons.AutoMirrored.Filled.ArrowBack, null) }
                Column(Modifier.weight(1f).padding(vertical = 6.dp)) {
                    Text(m.title?.name.orEmpty(), maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
                    Caption("${r.row.caption} · ${r.edition.label}")
                }
                if (!r.temporary) Tool(tr(R.string.title_settings), { config = true }) { Icon(Icons.Default.Settings, null) }
                val pinned = m.shelf?.pins?.any { it.title.key == m.title?.key && it.matches(r.row) && it.page == r.page } == true
                if (!r.temporary) Tool(if (pinned) tr(R.string.remove_bookmark) else tr(R.string.add_bookmark), { m.save(pin = true) }) {
                    Symbol(Glyph.Bookmark, if (pinned) Link else TextMain, pinned)
                }
                Tool(tr(R.string.hide_controls), { menu(false) }) { Icon(Icons.Default.Close, null) }
            }
            Column(Modifier.fillMaxWidth().align(Alignment.BottomCenter).background(Bg)
                .padding(horizontal = 16.dp, vertical = 4.dp)) {
                if (r.session == ReadingSession.Trial) TextButton(m::continueTrial, enabled = m.opening == null) {
                    Text(tr(R.string.keep_reading))
                } else if (r.temporary) Caption(tr(R.string.private_hint), lines = 2)
                returnTo?.let { (page, fraction) ->
                    TextButton({
                        reset()
                        m.turn(page)
                        m.position(page, fraction)
                        restoreId++
                        returnTo = null
                    }, Modifier.align(Alignment.CenterHorizontally)) { Text(tr(R.string.return_page, page + 1)) }
                }
                var value by remember(r.page) { mutableFloatStateOf(r.page.toFloat()) }
                if (value.roundToInt() != r.page) Box(Modifier.fillMaxWidth().height(112.dp), contentAlignment = Alignment.Center) {
                    Thumbnail(m,r,value.roundToInt(),false) { Image(it.asImageBitmap(),tr(R.string.page_preview),Modifier.fillMaxHeight()) }
                }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Slider(value, { value = it }, Modifier.weight(1f).semantics { contentDescription = tr(R.string.page) },
                        thumb = { Spacer(Modifier.size(14.dp).background(Accent, androidx.compose.foundation.shape.CircleShape)) },
                        track = {
                            Box(Modifier.fillMaxWidth().height(4.dp).background(Color(0xff505460), Shape)) {
                                Spacer(Modifier.fillMaxWidth(value / max(1, urls.lastIndex))
                                    .fillMaxHeight().background(Accent, Shape))
                            }
                        },
                        enabled = urls.size > 1, valueRange = 0f..max(1, urls.lastIndex).toFloat(),
                        onValueChangeFinished = {
                            val target = value.roundToInt()
                            if (abs(target - current.page) >= 3) returnTo = current.page to current.fraction
                            go(target)
                        })
                    Spacer(Modifier.width(14.dp))
                    Text("${value.roundToInt() + 1} / ${urls.size}")
                }
                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.SpaceBetween) {
                    Tool(tr(R.string.previous_chapter), { m.step(-1, true) }) { Symbol(Glyph.Previous) }
                    if (!r.temporary) Tool(tr(R.string.save_panel), { frame = true }) { Symbol(Glyph.Crop) }
                    TextButton({
                        if (r.temporary) m.continuous = !mode
                        else m.edit(m.work.edit().copy(continuous = !mode), m.options)
                    }) {
                        Symbol(if (mode) Glyph.Strip else Glyph.Books)
                        Spacer(Modifier.width(8.dp))
                        Text(if (mode) tr(R.string.scroll) else tr(R.string.pages))
                    }
                    Tool(tr(R.string.next_chapter), { m.step(1, true) }) { Symbol(Glyph.Next) }
                }
            }
        }
    }
}

@Composable
private fun ChapterEnd(m: MangaModel, r: Reading, controls: Boolean, hide: () -> Unit) {
    val selection = m.selection ?: r.selection
    val next = remember(selection, r.row.id, m.excludeSplits) {
        selection.adjacent(r.row, 1, m.excludeSplits)
    }
    val request = notifications()
    Column(Modifier.fillMaxWidth().background(Bg).navigationBarsPadding().padding(16.dp),
        horizontalAlignment = Alignment.CenterHorizontally) {
        if (r.session == ReadingSession.Trial) {
            if (controls) Spacer(Modifier.height(48.dp))
            else Button(m::continueTrial, shape = Shape, enabled = m.opening == null) {
                Text(tr(R.string.keep_reading))
            }
        }
        if (next != null) {
            Button({ hide(); m.step(1, true) }, shape = Shape, enabled = m.opening == null) {
                if (!next.available) Icon(Icons.Default.Lock, null, Modifier.size(16.dp))
                Text(tr(R.string.next_number, next.number))
            }
            if (!next.available) Caption(next.accessLabel(), lines = 3)
        } else {
            when {
                r.temporary -> TextButton(m::closeReader) { Text(tr(R.string.back_to_chapters)) }
                selection.offline -> TextButton(m::closeReader) { Text(tr(R.string.downloaded_chapters)) }
                m.discovering -> Caption(tr(R.string.checking_for_more_chapters))
                m.details?.completed == true -> Heading(tr(R.string.end_of_this_title))
                m.work?.watch == true -> Caption(tr(R.string.following_new_chapters))
                else -> Button({
                    request()
                    m.edit(m.work.edit().copy(watch = true), m.options)
                }, shape = Shape) { Text(tr(R.string.notify_me_of_new_chapters)) }
            }
            TextButton({ m.closeBook(); m.navigate(Section.Home) }) { Text(tr(R.string.back_to_other_titles)) }
        }
    }
}
