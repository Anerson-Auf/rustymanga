package dev.rustymanga

import android.graphics.BitmapFactory
import android.graphics.BitmapRegionDecoder
import android.graphics.Rect
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.*
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.*
import coil.disk.DiskCache
import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlin.math.*
import kotlinx.coroutines.*
import kotlinx.coroutines.sync.*
import okhttp3.Interceptor
import okhttp3.OkHttpClient
import okhttp3.Response
import okhttp3.Request

private const val MaxBytes = 32L * 1024 * 1024
private const val TileHeight = 768

internal object MangaLibPageFallback : Interceptor {
    private const val Origin = "https://mangalib.me/"
    private val page = Regex("/manga/[^/]+/chapters/[^/]+/[^/]+")

    override fun intercept(chain: Interceptor.Chain): Response {
        val request = chain.request()
        val response = chain.proceed(request)
        if (response.code !in 500..599 || response.priorResponse != null) return response
        val url = request.url
        if (!url.isHttps || url.host != "img3.cdnlibs.org" || url.port != 443 ||
            url.encodedUsername.isNotEmpty() || url.encodedPassword.isNotEmpty() ||
            url.query != null || url.fragment != null || !page.matches(url.encodedPath) ||
            request.method != "GET" || request.header("Referer") != Origin ||
            request.header("Authorization") != null || request.header("Cookie") != null) return response
        response.close()
        val mirror = url.newBuilder().host("img3.cdnrulib.link").build()
        return chain.proceed(Request.Builder().url(mirror).header("Referer", Origin).build())
    }
}

@OptIn(coil.annotation.ExperimentalCoilApi::class)
class PageImages(private val app: MangaApp) {
    private val cache = DiskCache.Builder().directory(app.cacheDir.resolve("pages"))
        .maxSizeBytes(192L * 1024 * 1024).build()
    private val client = OkHttpClient.Builder().callTimeout(30, TimeUnit.SECONDS)
        .followSslRedirects(false).build()
    private val publicClient = client.newBuilder().addInterceptor(MangaLibPageFallback).build()
    private val locks = Array(16) { Mutex() }
    private val network = Semaphore(3)
    val decode = Semaphore(1)

    suspend fun copyPublic(url: String, referer: String, dest: java.io.File) {
        open(url, referer).recycle()
        cache.openSnapshot("$referer\n$url")?.use { it.data.toFile().copyTo(dest) } ?: throw IOException("Cache miss")
    }

    @Suppress("DEPRECATION")
    suspend fun open(url: String, referer: String, privatePage: Boolean = false, temporary: Boolean = false): BitmapRegionDecoder = withContext(Dispatchers.IO) {
        val key = "$referer\n$url"
        locks[key.hashCode() and 15].withLock {
            fun decoder(file: String): BitmapRegionDecoder {
                val d = BitmapRegionDecoder.newInstance(file, false) ?: throw IOException("Image")
                if (d.width !in 1..32768 || d.height !in 1..200000 || d.height.toLong() * d.width > 140_000_000) {
                    d.recycle()
                    throw IOException("Dimensions")
                }
                return d
            }
            if (url.startsWith("offline:") && !privatePage) return@withLock decoder(app.vault.file(url).path)
            val ephemeral = privatePage || temporary
            if (!ephemeral) {
                val hit = cache.openSnapshot(key)?.use { runCatching { decoder(it.data.toString()) }.getOrNull() }
                if (hit != null) return@withLock hit
                cache.remove(key)
            }
            val edit = if (ephemeral) null else cache.openEditor(key) ?: throw IOException("Disk")
            val file = edit?.data?.toFile() ?: java.io.File.createTempFile("session-", ".page", app.cacheDir)
            try {
                network.withPermit {
                    val request = Request.Builder().url(url).apply {
                        if (referer.isNotBlank()) header("Referer", referer)
                    }.build()
                    require(request.url.isHttps)
                    val call = (if (privatePage) client else publicClient).newCall(request)
                    coroutineScope {
                        val guard = launch(start = CoroutineStart.UNDISPATCHED) {
                            try { awaitCancellation() } finally { call.cancel() }
                        }
                        try {
                            call.execute().use { response ->
                                val body = response.body ?: throw IOException("No data")
                                if (!response.isSuccessful || body.contentLength() > MaxBytes) throw IOException("HTTP")
                                body.byteStream().use { input ->
                                    file.outputStream().buffered().use { out ->
                                        val buffer = ByteArray(32768)
                                        var total = 0L
                                        while (true) {
                                            ensureActive()
                                            val read = input.read(buffer)
                                            if (read < 0) break
                                            total += read
                                            if (total > MaxBytes) throw IOException("Size")
                                            out.write(buffer, 0, read)
                                        }
                                    }
                                }
                            }
                        } finally { guard.cancel() }
                    }
                }
                val result = decoder(file.path)
                edit?.commit()
                result
            } catch (e: Exception) {
                runCatching { edit?.abort() }
                throw e
            } finally {
                if (ephemeral) file.delete()
            }
        }
    }
}

@Composable
fun PageImage(url: String, referer: String, index: Int, viewport: Int, width: Int, privatePage: Boolean, options: Options, strip: Boolean, temporary: Boolean, ready: (Int) -> Unit) {
    val images = (LocalContext.current.applicationContext as MangaApp).pages
    var retry by remember(url) { mutableIntStateOf(0) }
    var error by remember(url, retry) { mutableStateOf(false) }
    var region by remember(url, retry) { mutableStateOf<Rect?>(null) }
    var source by remember(url, retry) { mutableStateOf<BitmapRegionDecoder?>(null) }
    LaunchedEffect(url, retry) {
        try {
            val file = images.open(url, referer, privatePage, temporary)
            try {
                region = withContext(Dispatchers.Default) {
                    images.decode.withPermit { if (options.trim) file.margins() else Rect(0,0,file.width,file.height) }
                }
                source = file
                awaitCancellation()
            } finally {
                withContext(NonCancellable + Dispatchers.IO) { images.decode.withPermit { file.recycle() } }
            }
        } catch (_: Exception) { ensureActive(); error = true }
    }
    val decoder = source
    if (error || decoder == null) {
        Box(Modifier.fillMaxWidth().height(with(androidx.compose.ui.platform.LocalDensity.current) {
            (viewport * .8f).toDp()
        }), contentAlignment = Alignment.Center) {
            if (error) Retry(tr(R.string.page_failed, index + 1)) { retry++ }
            else RunningFox(tr(R.string.page_description, index + 1))
        }
        return
    }
    val area = region ?: return
    val w = area.width()
    val h = area.height()
    val fit = if (options.smart && !strip && h < w * 2) min(width, (viewport.toLong() * w / h).toInt().coerceAtLeast(1)) else width
    val total = (fit.toDouble() * h / w).roundToInt().coerceIn(1, 250000)
    LaunchedEffect(total) { ready(total) }
    var first by remember(url) { mutableIntStateOf(0) }
    val tiles = (total + TileHeight - 1) / TileHeight
    val sample = remember(width, w) {
        var n = 1
        while (w / n > min(2048, width + width / 2)) n *= 2
        n
    }
    val height = total
    Box(Modifier.width(with(androidx.compose.ui.platform.LocalDensity.current) { fit.toDp() }).height(with(androidx.compose.ui.platform.LocalDensity.current) { height.toDp() })
        .onGloballyPositioned {
            val top = it.positionInParent().y
            first = floor(-top / TileHeight).toInt().coerceIn(0, tiles - 1)
        }) {
        for (i in max(0, first - 1)..min(tiles - 1, first + viewport / TileHeight + 2)) key(i, fit, total, url, retry) {
            val y = i * TileHeight
            val end = min(total, y + TileHeight)
            val bitmap by produceState<android.graphics.Bitmap?>(null, decoder) {
                try {
                    value = withContext(Dispatchers.Default) {
                        images.decode.withPermit {
                            if (decoder.isRecycled) return@withPermit null
                            val top = (h.toLong() * y / total).toInt()
                            val bottom = (h.toLong() * end / total).toInt().coerceAtLeast(top + 1)
                            decoder.decodeRegion(Rect(area.left, area.top + top, area.right, area.top + bottom), BitmapFactory.Options().apply {
                                inSampleSize = sample
                            }) ?: throw IOException("Decode")
                        }
                    }
                } catch (_: Exception) { currentCoroutineContext().ensureActive(); error = true }
            }
            val box = Modifier.fillMaxWidth().offset { IntOffset(0, y) }
                .height(with(androidx.compose.ui.platform.LocalDensity.current) { (end - y).toDp() })
            val image = bitmap
            if (image != null) Image(image.asImageBitmap(), if (i == first) tr(R.string.page_description, index + 1) else null,
                box, contentScale = ContentScale.FillBounds)
            else Spacer(box.background(MaterialTheme.colorScheme.surfaceContainer))
        }
    }
}
