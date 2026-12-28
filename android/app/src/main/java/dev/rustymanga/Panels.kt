package dev.rustymanga

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.BitmapRegionDecoder
import android.graphics.Rect
import androidx.compose.foundation.*
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.grid.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.geometry.*
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import coil.compose.AsyncImage
import java.io.File
import kotlinx.coroutines.*
import kotlinx.coroutines.sync.withPermit
import kotlin.math.*

fun BitmapRegionDecoder.sample(rect: Rect, limit: Int): Bitmap {
    var sample = 1
    while (max(rect.width(),rect.height()) / sample > limit) sample *= 2
    return requireNotNull(decodeRegion(rect, BitmapFactory.Options().apply { inSampleSize = sample }))
}

fun BitmapRegionDecoder.margins(): Rect {
    val full = Rect(0,0,width,height)
    if (height > width * 3 || width < 128) return full
    val probe = sample(full, 350)
    val pixels = IntArray(probe.width * probe.height)
    probe.getPixels(pixels,0,probe.width,0,0,probe.width,probe.height)
    val w = probe.width
    val h = probe.height
    probe.recycle()
    fun blank(index: Int): Boolean {
        val c = pixels[index]
        return (c shr 16 and 255) > 243 && (c shr 8 and 255) > 243 && (c and 255) > 243
    }
    fun xEdge(end: Boolean) = (0 until w/6).takeWhile { x ->
        (0 until h).all { y -> blank(y*w + if (end) w-1-x else x) }
    }.size.minus(2).coerceAtLeast(0) * width / w
    fun yEdge(end: Boolean) = (0 until h/6).takeWhile { y ->
        (0 until w).all { x -> blank((if (end) h-1-y else y)*w + x) }
    }.size.minus(2).coerceAtLeast(0) * height / h
    return Rect(xEdge(false), yEdge(false), width-xEdge(true), height-yEdge(true))
}

@Composable
fun Thumbnail(m: MangaModel, r: Reading, page: Int, crop: Boolean, content: @Composable (Bitmap) -> Unit) {
    val url = r.pages.urls[page]
    val app = m.mangaApp
    var image by remember(url) { mutableStateOf<Bitmap?>(null) }
    var failed by remember(url) { mutableStateOf(false) }
    LaunchedEffect(url) {
        try {
            if (!crop) delay(200)
            image = withContext(Dispatchers.IO) {
                val d = app.pages.open(url, r.pages.referer, r.privatePage, r.temporary)
                try {
                    app.pages.decode.withPermit {
                        val h = min(d.height, d.width * 2)
                        val top = if (crop) (r.fraction * d.height).roundToInt().coerceIn(0,d.height - h) else 0
                        d.sample(Rect(0,top,d.width,top+h), if (crop) 2048 else 240)
                    }
                } finally { d.recycle() }
            }
        } catch (_: Exception) { ensureActive(); failed = true }
    }
    val bitmap = image
    when {
        bitmap != null -> content(bitmap)
        failed -> Caption(tr(R.string.no_preview))
        else -> LinearProgressIndicator()
    }
}

@Composable
fun FrameDialog(m: MangaModel, r: Reading, close: () -> Unit) {
    val scope = rememberCoroutineScope()
    val folder = m.mangaApp.filesDir.resolve("panels")
    Dialog(onDismissRequest = close) {
        Surface(color = Panel,shape = Shape) {
            Column(Modifier.padding(12.dp).verticalScroll(rememberScrollState())) {
                Heading(tr(R.string.save_panel))
                Caption(tr(R.string.drag_to_select_a_panel),Modifier.padding(vertical = 8.dp))
                Thumbnail(m,r,r.page,true) { bitmap ->
                    var a by remember { mutableStateOf(Offset.Zero) }
                    var b by remember { mutableStateOf(Offset(1f,1f)) }
                    val start = Offset(min(a.x,b.x),min(a.y,b.y))
                    val end = Offset(max(a.x,b.x),max(a.y,b.y))
                    var busy by remember { mutableStateOf(false) }
                    Box(Modifier.fillMaxWidth().aspectRatio(bitmap.width.toFloat()/bitmap.height)
                        .pointerInput(bitmap) {
                            fun scaled(point: Offset) = Offset((point.x / size.width).coerceIn(0f,1f),(point.y / size.height).coerceIn(0f,1f))
                            detectDragGestures(onDragStart = { a = scaled(it); b = a }) { change,_ ->
                                change.consume()
                                b = scaled(change.position)
                            }
                        }) {
                        Image(bitmap.asImageBitmap(),null,Modifier.fillMaxSize())
                        Canvas(Modifier.matchParentSize()) {
                            val top = Offset(start.x * size.width,start.y * size.height)
                            val rect = Size((end.x-start.x)*size.width,(end.y-start.y)*size.height)
                            drawRect(androidx.compose.ui.graphics.Color.White,top,rect,style = Stroke(6f))
                            drawRect(Accent,top,rect,style = Stroke(3f))
                        }
                    }
                    Row {
                        TextButton(close) { Text(tr(R.string.cancel)) }
                        TextButton({
                            busy = true
                            scope.launch {
                                m.issue = try {
                                    withContext(Dispatchers.IO) {
                                        folder.mkdirs()
                                        val x = (start.x*bitmap.width).toInt()
                                        val y = (start.y*bitmap.height).toInt()
                                        val part = Bitmap.createBitmap(bitmap,x,y,(end.x*bitmap.width).toInt()-x,(end.y*bitmap.height).toInt()-y)
                                        folder.resolve("${System.currentTimeMillis()}.jpg").outputStream().use {
                                            check(part.compress(Bitmap.CompressFormat.JPEG,93,it))
                                        }
                                    }
                                    tr(R.string.panel_saved)
                                } catch (_: Exception) { tr(R.string.could_not_save_panel) }
                                close()
                            }
                        }, enabled = !busy && end.x-start.x > .02f && end.y-start.y > .02f) { Text(tr(R.string.save)) }
                    }
                }
            }
        }
    }
}

@Composable
fun Gallery(m: MangaModel, close: () -> Unit) {
    val folder = m.mangaApp.filesDir.resolve("panels")
    var files by remember { mutableStateOf(emptyList<File>()) }
    var selected by remember { mutableStateOf<File?>(null) }
    var confirm by remember { mutableStateOf(false) }
    LaunchedEffect(folder) { files = withContext(Dispatchers.IO) { folder.listFiles().orEmpty().filter { it.extension == "jpg" }.sortedByDescending { it.name } } }
    AlertDialog(onDismissRequest = close, title = { Text(tr(R.string.panels)) }, text = {
        if (files.isEmpty()) Caption(tr(R.string.panels_empty), lines = 3)
        else LazyVerticalGrid(GridCells.Fixed(2), horizontalArrangement = Arrangement.spacedBy(6.dp),verticalArrangement = Arrangement.spacedBy(6.dp)) {
            items(files, key = { it.name }) { file ->
                AsyncImage(file, tr(R.string.panel), Modifier.fillMaxWidth().aspectRatio(1f).clickable { selected = file },contentScale = ContentScale.Crop)
            }
        }
    },confirmButton = { TextButton(close) { Text(tr(R.string.close)) } })
    selected?.let { file ->
        Dialog(onDismissRequest = { selected = null; confirm = false }) {
            Column(Modifier.background(Panel, Shape)) {
                AsyncImage(file, tr(R.string.panel), Modifier.fillMaxWidth().weight(1f,false))
                Row {
                    TextButton({ selected = null; confirm = false }) { Text(tr(R.string.back)) }
                    TextButton({
                        if (confirm) {
                            if (file.delete()) files = files - file
                            selected = null; confirm = false
                        } else confirm = true
                    }) { Text(if (confirm) tr(R.string.delete_this_panel) else tr(R.string.delete)) }
                }
            }
        }
    }
}
