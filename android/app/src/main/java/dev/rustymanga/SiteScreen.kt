package dev.rustymanga

import android.content.ActivityNotFoundException
import androidx.browser.customtabs.CustomTabsIntent
import android.net.Uri
import android.webkit.*
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.*
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import kotlinx.coroutines.*

val sites = linkedMapOf(
    "MangaLib" to "https://mangalib.me/",
    "SlashLib" to "https://v2.shlib.life/ru",
    "ReManga" to "https://remanga.org/",
    "MangaBuff" to BuffLogin,
    "ReadManga" to "https://readmanga.me/",
    "Com-X" to "https://com-x.life/"
)

@Composable
fun SiteScreen(m: MangaModel, page: SitePage) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val allowed = remember(page) { Uri.parse(page.url).secureHost() }
    var web by remember { mutableStateOf<WebView?>(null) }
    var host by remember { mutableStateOf(allowed) }
    var problem by remember { mutableStateOf<String?>(null) }
    var loading by remember { mutableStateOf(true) }
    var busy by remember { mutableStateOf(false) }
    var google by remember { mutableStateOf(false) }
    var checkLogin by remember { mutableStateOf<Job?>(null) }
    var seenGuest by remember { mutableStateOf(false) }
    var navigation by remember { mutableIntStateOf(0) }
    var failure by remember { mutableStateOf<String?>(null) }
    fun fail(message: String) {
        loading = false
        failure = message
    }
    fun retry() {
        failure = null
        problem = null
        loading = true
        web?.loadUrl(page.url)
    }
    fun browser() {
        if (allowed == null) return
        try {
            CustomTabsIntent.Builder().setShowTitle(true).build().launchUrl(context, Uri.parse(page.url))
        } catch (_: ActivityNotFoundException) {
            problem = "На устройстве нет доступного браузера."
        }
    }
    LaunchedEffect(navigation, web) {
        val view = web ?: return@LaunchedEffect
        if (allowed != "remanga.org") return@LaunchedEffect
        repeat(8) {
            delay(2000)
            if (web !== view || failure != null) return@LaunchedEffect
            if (Uri.parse(view.url.orEmpty()).secureHost() == allowed &&
                withTimeoutOrNull(1200) { view.evaluate(SiteReady) } == "true") {
                loading = false
                return@LaunchedEffect
            }
        }
        fail("ReManga не показала содержимое страницы. Проверьте соединение или откройте сайт в браузере.")
    }
    val login = page.url == BuffLogin
    fun close() { m.sitePage = null }
    fun openGoogle() {
        google = true
        loading = false
        try {
            CustomTabsIntent.Builder().setShowTitle(true).build().launchUrl(context, Uri.parse(GoogleLogin))
        } catch (_: ActivityNotFoundException) {
            problem = "Для входа через Google нужен браузер. Можно войти по почте MangaBuff."
        }
    }
    fun finished(view: WebView, url: String) {
        if (web !== view || view.url != url) return
        host = Uri.parse(url).secureHost()
        loading = false
        if (host != BuffHost || allowed != BuffHost) return
        checkLogin?.cancel()
        checkLogin = scope.launch {
            val state = view.evaluate(BuffAuth).toBooleanStrictOrNull() ?: return@launch
            if (web !== view || view.url != url || m.sitePage != page) return@launch
            if (!state) seenGuest = true
            m.updateBuffSession(state)
            if (state && (login && page.row != null || seenGuest && (login || page.row != null))) {
                close()
                if (page.row != null) m.open(page.row, page.edition, page.start, page.selection, profile = true)
                else m.issue = "Вход в MangaBuff выполнен"
            }
        }
    }
    BackHandler {
        val view = web
        if (failure != null) close()
        else if (google) google = false
        else if (view?.canGoBack() == true) view.goBack() else close()
    }
    Column(Modifier.fillMaxSize()) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Tool("Закрыть сайт", { close() }) { Icon(Icons.Default.Close, null) }
            SelectionContainer(Modifier.weight(1f)) { Text(host.orEmpty(), maxLines = 1) }
            Tool("Обновить", { if (failure != null) retry() else web?.reload() }) { Icon(Icons.Default.Refresh, null) }
            if (!login && host == allowed && page.row != null && page.selection != null && page.edition != null) {
                TextButton(enabled = !busy && !loading, onClick = {
                    val view = web ?: return@TextButton
                    busy = true
                    scope.launch {
                        try {
                            val pages = view.collect(page)
                            m.reading = Reading(page.selection, page.row, pages, 0, privatePage = true)
                            m.save()
                            close()
                        } catch (_: Exception) {
                            ensureActive()
                            problem = "Откройте выбранную главу и дождитесь появления страниц."
                        } finally { busy = false }
                    }
                }) { Text("В читалку") }
            }
        }
        if (google) Surface(color = Panel) {
            Column(Modifier.padding(horizontal = 12.dp, vertical = 6.dp)) {
                Caption("Google открывается в браузере. Для чтения в приложении привяжите Gmail в настройках MangaBuff и войдите здесь по почте с паролем MangaBuff.", lines = 7)
                Row {
                    TextButton({
                        google = false
                        web?.loadUrl("https://mangabuff.ru/reset")
                    }) { Text("Восстановить пароль") }
                    TextButton({
                        google = false
                        web?.loadUrl(BuffLogin)
                    }) { Text("К входу") }
                }
            }
        }
        problem?.let { Caption(it, Modifier.padding(12.dp), lines = 4) }
        Box(Modifier.weight(1f)) {
            AndroidView(modifier = Modifier.fillMaxSize(),
                factory = {
                    WebView(it).apply {
                        setBackgroundColor(0xff111216.toInt())
                        web = this
                        configureSite()
                        webViewClient = object : WebViewClient() {
                            override fun shouldOverrideUrlLoading(v: WebView, r: WebResourceRequest): Boolean {
                                if (!r.isForMainFrame) return r.url.secureHost() == null
                                return when (route(allowed.orEmpty(), r.url)) {
                                    Route.INTERNAL -> false
                                    Route.GOOGLE -> { openGoogle(); true }
                                    Route.BLOCK -> {
                                        loading = false
                                        problem = "Переход заблокирован. Выберите другой способ входа."
                                        true
                                    }
                                }
                            }
                            override fun onPageStarted(v: WebView, url: String, icon: android.graphics.Bitmap?) {
                                navigation++
                                failure = null
                                checkLogin?.cancel()
                                host = Uri.parse(url).secureHost()
                                problem = null
                                loading = true
                            }
                            override fun onPageCommitVisible(v: WebView, url: String) {
                                if (v.url == url) loading = false
                            }
                            override fun onPageFinished(v: WebView, url: String) = finished(v, url)
                            override fun onReceivedError(v: WebView, request: WebResourceRequest, error: WebResourceError) {
                                if (request.isForMainFrame) {
                                    fail(when (error.errorCode) {
                                        ERROR_HOST_LOOKUP, ERROR_CONNECT -> "Нет соединения с сайтом. Проверьте сеть."
                                        ERROR_TIMEOUT -> "Сайт не ответил вовремя."
                                        ERROR_FAILED_SSL_HANDSHAKE -> "Не удалось проверить защищённое соединение с сайтом."
                                        else -> "Не удалось загрузить сайт."
                                    })
                                }
                            }
                            override fun onReceivedHttpError(v: WebView, request: WebResourceRequest, response: WebResourceResponse) {
                                if (request.isForMainFrame) fail("Сайт вернул ошибку ${response.statusCode}. Попробуйте позже.")
                            }
                        }
                        if (allowed != null) loadUrl(page.url)
                        else { loading = false; problem = "Некорректный адрес источника" }
                    }
                }, onRelease = {
                    checkLogin?.cancel()
                    web = null
                    it.stopLoading()
                    it.destroy()
                })
            failure?.let { message ->
                Surface(Modifier.fillMaxSize(), color = Bg) {
                    Column(Modifier.verticalScroll(rememberScrollState()).padding(20.dp),
                        verticalArrangement = Arrangement.Center, horizontalAlignment = Alignment.CenterHorizontally) {
                        Text(message)
                        Spacer(Modifier.height(16.dp))
                        Button(::retry) { Text("Повторить") }
                        TextButton(::browser) { Text("Открыть в браузере") }
                        if (page.row != null) TextButton(::close) { Text("Назад к главе") }
                    }
                }
            }
            if (failure == null && (loading || busy)) Surface(Modifier.align(Alignment.Center), color = Panel, shape = Shape) {
                RunningFox()
            }
        }
    }
}

internal const val SiteReady = """(() => {
    const body = document.body;
    if (!body) return false;
    const text = body.innerText.trim();
    return text.length > 12 && !/Application error|client-side exception|ERR_[A-Z_]+/i.test(text)
        && !!body.querySelector('a[href],button,input,[role=button]');
})()"""
