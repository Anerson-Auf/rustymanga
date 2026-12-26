package dev.rustymanga

import android.content.ActivityNotFoundException
import androidx.browser.customtabs.CustomTabsIntent
import android.net.Uri
import android.webkit.*
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.*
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
        if (google) google = false
        else if (view?.canGoBack() == true) view.goBack() else close()
    }
    Column(Modifier.fillMaxSize()) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Tool("Закрыть сайт", { close() }) { Icon(Icons.Default.Close, null) }
            SelectionContainer(Modifier.weight(1f)) { Text(host.orEmpty(), maxLines = 1) }
            Tool("Обновить", { web?.reload() }) { Icon(Icons.Default.Refresh, null) }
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
                                    loading = false
                                    problem = "Сайт недоступен. Попробуйте обновить страницу."
                                }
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
            if (loading || busy) Surface(Modifier.align(Alignment.Center), color = Panel, shape = Shape) {
                RunningFox()
            }
        }
    }
}
