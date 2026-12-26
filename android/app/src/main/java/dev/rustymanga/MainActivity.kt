package dev.rustymanga

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.*
import androidx.activity.enableEdgeToEdge
import androidx.activity.SystemBarStyle
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.*
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.viewmodel.compose.viewModel
import coil.compose.AsyncImage
import coil.request.ImageRequest
import androidx.compose.ui.layout.ContentScale
import uniffi.rustymanga_mobile.Title

val Bg = Color(0xff111216)
val Panel = Color(0xff1b1d22)
val TextMain = Color(0xfff4f3f8)
val Muted = Color(0xffadb1c2)
val Accent = Color(0xff508cff)
val Link = Color(0xff84b2ff)
val Shape = RoundedCornerShape(10.dp)
private val mangaColors = darkColorScheme(
    background = Bg, surface = Bg, surfaceContainer = Panel, onBackground = TextMain,
    onSurface = TextMain, onSurfaceVariant = Muted, primary = Link,
    primaryContainer = Color(0xff1d2b48), onPrimaryContainer = Link,
    surfaceContainerHigh = Panel,
    secondaryContainer = Color(0xff23365a), onSecondaryContainer = Color(0xffb6d2ff),
    outlineVariant = Color(0xff30323b)
)

class MainActivity : ComponentActivity() {
    private var target by mutableStateOf<String?>(null)
    var onVolume: ((Int) -> Unit)? = null
    override fun attachBaseContext(base: android.content.Context) {
        super.attachBaseContext(Languages.forActivity(base))
    }

    override fun onNewIntent(intent: android.content.Intent) {
        super.onNewIntent(intent)
        target = intent.getStringExtra("open")
    }
    override fun dispatchKeyEvent(event: android.view.KeyEvent): Boolean {
        val move = onVolume
        val delta = when (event.keyCode) {
            android.view.KeyEvent.KEYCODE_VOLUME_UP -> -1
            android.view.KeyEvent.KEYCODE_VOLUME_DOWN -> 1
            else -> 0
        }
        if (move != null && delta != 0) {
            if (event.action == android.view.KeyEvent.ACTION_DOWN && event.repeatCount == 0) move(delta)
            return true
        }
        return super.dispatchKeyEvent(event)
    }
    @OptIn(ExperimentalLayoutApi::class)
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        Languages.refresh(application)
        if (savedInstanceState == null) target = intent.getStringExtra("open")
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(android.graphics.Color.TRANSPARENT),
            navigationBarStyle = SystemBarStyle.dark(0xff111216.toInt())
        )
        setContent {
            MaterialTheme(colorScheme = mangaColors) {
                val model: MangaModel = viewModel()
                LaunchedEffect(target, model.shelf != null) {
                    if (model.shelf != null) target?.let { model.resumeLink(it); target = null }
                }
                androidx.lifecycle.compose.LifecycleResumeEffect(model) {
                    if (model.shelf != null && model.reading == null) model.refresh()
                    onPauseOrDispose { if (model.reading != null) model.save() }
                }
                UpdateDialog(model)
                val snackbar = remember { SnackbarHostState() }
                val reading = model.reading
                var controls by remember { mutableStateOf(false) }
                val immersive = reading != null && !controls && model.sitePage == null
                LaunchedEffect(immersive) {
                    val bars = WindowCompat.getInsetsController(window, window.decorView)
                    bars.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                    if (immersive) bars.hide(WindowInsetsCompat.Type.systemBars())
                    else bars.show(WindowInsetsCompat.Type.systemBars())
                }
                LaunchedEffect(model.issue) {
                    model.issue?.let {
                        snackbar.showSnackbar(it, duration = SnackbarDuration.Short)
                        model.issue = null
                    }
                }
                BackHandler(model.title != null || model.byline != null || model.section != Section.Home) {
                    when {
                        reading != null || model.opening != null -> model.closeReader()
                        model.title != null -> model.closeBook()
                        model.similar != null -> model.leaveSimilar()
                        model.byline != null && model.section == Section.Browse -> { model.byline = null; model.search() }
                        else -> model.section = Section.Home
                    }
                }
                val states = androidx.compose.runtime.saveable.rememberSaveableStateHolder()
                val detailKey = model.title?.key
                DisposableEffect(detailKey) {
                    onDispose { if (detailKey != null) states.removeState("detail-" + detailKey) }
                }
                Surface(Modifier.fillMaxSize()) {
                    Box(when {
                        immersive -> Modifier
                        reading != null && model.sitePage == null -> Modifier.windowInsetsPadding(WindowInsets.systemBarsIgnoringVisibility)
                        else -> Modifier.safeDrawingPadding()
                    }) {
                        when {
                            model.sitePage != null -> SiteScreen(model, model.sitePage!!)
                            model.initError -> Retry(tr(R.string.could_not_open_the_library), model::start)
                            model.shelf == null -> RunningFox(modifier = Modifier.align(Alignment.Center))
                            reading != null -> key(reading.row.volume, reading.row.number, reading.pages.edition, model.continuous) {
                                Reader(model, reading, model.continuous, controls) { controls = it }
                            }
                            model.title != null -> states.SaveableStateProvider("detail-" + model.title!!.key) {
                                BookScreen(model, model.title!!)
                            }
                            else -> states.SaveableStateProvider(if (model.similar != null) "Similar" else model.section.name) { Home(model) }
                        }
                        model.opening?.let { target ->
                            if (reading != null) {
                                Surface(Modifier.fillMaxSize(), color = Bg) {
                                    Box(contentAlignment = Alignment.Center) {
                                        RunningFox(tr(R.string.opening_chapter, target.caption))
                                    }
                                }
                            } else {
                                Surface(Modifier.align(Alignment.Center), color = Panel, shape = Shape) {
                                    RunningFox(tr(R.string.opening_chapter, target.caption))
                                }
                            }
                        }
                        SnackbarHost(snackbar, Modifier.align(Alignment.BottomCenter).navigationBarsPadding())
                        model.failedRow?.let { row -> ChapterOptions(model, row, true) { model.failedRow = null } }
                    }
                }
            }
        }
    }
}

@Composable
fun Retry(text: String, retry: () -> Unit) {
    Column(Modifier.fillMaxWidth().padding(20.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Text(text, color = Muted)
        TextButton(onClick = retry) { Text(tr(R.string.retry)) }
    }
}

@Composable
fun Heading(text: String, modifier: Modifier = Modifier) {
    Text(text, modifier, fontSize = 20.sp, lineHeight = 24.sp, fontWeight = FontWeight.Bold,
        maxLines = 2, overflow = TextOverflow.Ellipsis)
}

@Composable
fun Caption(text: String, modifier: Modifier = Modifier, lines: Int = 1) {
    Text(text, modifier, color = Muted, fontSize = 13.sp, lineHeight = 17.sp,
        maxLines = lines, overflow = TextOverflow.Ellipsis)
}

@Composable
fun Cover(item: Title, modifier: Modifier) {
    val context = LocalContext.current
    val request = remember(item.key, item.cover, item.referer) {
        val url = item.cover?.trim()?.takeIf { it.isNotEmpty() }?.let {
            if (it.startsWith("//")) "https:$it" else it
        }
        ImageRequest.Builder(context).data(url)
            .apply { if (url != null) diskCacheKey("cover:${item.site}:${item.referer}:$url") }
            .apply { if (item.referer.isNotBlank()) setHeader("Referer", item.referer) }
            .error(R.drawable.fox).fallback(R.drawable.fox).build()
    }
    AsyncImage(request, null, modifier.clip(Shape).background(Panel), contentScale = ContentScale.Crop)
}

enum class Glyph(val svg: String) {
    Download("M12 3 V15 M7 10 L12 15 L17 10 M4 15 V19 Q4 21 6 21 H18 Q20 21 20 19 V15"),
    Crop("M4 8 H2 M8 4 V2 M8 5 H17 Q19 5 19 7 V16 M22 16 H7 Q5 16 5 14 V2 M16 19 V22"),
    Stats("M4 20 V13 H7 V20 Z M11 20 V4 H14 V20 Z M18 20 V9 H21 V20 Z"),
    Compass("M22 12 A10 10 0 1 1 2 12 A10 10 0 1 1 22 12 M16.5 7.5 L13.5 13.5 L7.5 16.5 L10.5 10.5Z"),
    Books("M12 6 Q7 3 2 5 L2 19 Q7 17 12 20 Q17 17 22 19 L22 5 Q17 3 12 6 L12 20"),
    History("M3 11 A9 9 0 1 1 5 18 M3 5 L3 11 L9 11 M12 7 L12 12 L16 14"),
    Filter("M3 7 H6 M10 7 H21 M3 17 H14 M18 17 H21 M10 7 A2 2 0 1 1 6 7 A2 2 0 1 1 10 7 M18 17 A2 2 0 1 1 14 17 A2 2 0 1 1 18 17"),
    Bookmark("M5 21 V5 Q5 3 7 3 H17 Q19 3 19 5 V21 L12 16Z"),
    Previous("M5 5 V19 M19 5 L9 12 L19 19Z"),
    Next("M19 5 V19 M5 5 L15 12 L5 19Z"),
    Sort("M3 8 L7 4 L11 8 M7 4 V20 M13 16 L17 20 L21 16 M17 20 V4"),
    Strip("M4 5 H20 M4 12 H20 M4 19 H20"),
    AutoMode("M3 5 Q3 3 5 3 H11 V21 H5 Q3 21 3 19 Z M14 3 H19 Q21 3 21 5 V10 H14 Z M14 13 H21 V19 Q21 21 19 21 H14 Z"),
    PageMode("M4 5 H10 V19 H4 Q2 19 2 17 V7 Q2 5 4 5Z M14 5 H20 Q22 5 22 7 V17 Q22 19 20 19 H14Z"),
    ScrollMode("M5 2 H19 V6 H5 Z M5 10 H19 V18 H5 Z M5 22 H19"),
    Volume("M3 9 H7 L12 5 V19 L7 15 H3 Z M16 9 Q19 12 16 15 M19 6 Q25 12 19 18"),
    Spoilers("M3 3 L21 21 M10 5 Q17 4 22 12 Q21 14 19 16 M15 18 Q7 21 2 12 Q3 9 6 7 M9 10 A3 3 0 0 0 14 15"),
    Touch("M7 10 A6 6 0 1 1 17 10 M10 14 V7 A2 2 0 0 1 14 7 V11 L19 12 Q21 13 20 17 L19 22 H10 L4 15 Q4 12 7 13 L10 16"),
    Profile("M16 8 A4 4 0 1 1 8 8 A4 4 0 1 1 16 8 M4 21 Q4 15 12 15 Q20 15 20 21"),
    Language("M22 12 A10 10 0 1 1 2 12 A10 10 0 1 1 22 12 M2 12 H22 M12 2 Q4 12 12 22 Q20 12 12 2"),
    Sync("M4 10 A8 8 0 0 1 18 7 L20 9 M20 4 V9 H15 M20 14 A8 8 0 0 1 6 17 L4 15 M4 20 V15 H9"),
    Data("M3 18 A10 10 0 1 1 21 18 Z M11 14 L16 9 M6 13 H7 M12 7 V8 M17 13 H18"),
    Clean("M3 6 H21 M9 3 H15 M6 6 L7 21 H17 L18 6 M10 10 V17 M14 10 V17")
}

@Composable
fun Symbol(glyph: Glyph, color: Color = LocalContentColor.current, filled: Boolean = false) {
    val path = remember(glyph) { PathParser().parsePathString(glyph.svg).toPath() }
    Canvas(Modifier.size(23.dp)) {
        val scale = size.width / 24
        drawContext.canvas.save()
        drawContext.canvas.scale(scale, scale)
        if (filled) drawPath(path, color)
        drawPath(path, color, style = Stroke(1.8f, cap = StrokeCap.Round, join = StrokeJoin.Round))
        drawContext.canvas.restore()
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun Tool(label: String, click: () -> Unit, content: @Composable () -> Unit) {
    TooltipBox(positionProvider = TooltipDefaults.rememberPlainTooltipPositionProvider(),
        tooltip = { PlainTooltip { Text(label) } }, state = rememberTooltipState()) {
        IconButton(onClick = click, modifier = Modifier.semantics { contentDescription = label }) { content() }
    }
}
