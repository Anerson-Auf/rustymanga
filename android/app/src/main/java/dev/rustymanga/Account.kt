package dev.rustymanga

import android.annotation.SuppressLint
import android.content.Context
import android.net.Uri
import android.webkit.*
import kotlinx.coroutines.*
import org.json.JSONObject
import uniffi.rustymanga_mobile.Pages
import kotlin.coroutines.resume

internal const val BuffHost = "mangabuff.ru"
internal const val BuffLogin = "https://$BuffHost/login"
internal const val GoogleLogin = "$BuffLogin/redirect/google"
internal const val BuffAuth = "location.origin === 'https://mangabuff.ru' && " +
    "[0,1,true,false].includes(window.isAuth) ? !!window.isAuth : null"

private val yandexHosts = setOf("oauth.yandex.ru", "passport.yandex.ru", "id.yandex.ru",
    "passport.yandex.com", "oauth.yandex.com", "id.yandex.com")

internal fun Uri.secureHost(): String? {
    val h = host ?: return null
    if (scheme != "https" || (encodedAuthority != h && encodedAuthority != "$h:443")) return null
    return h
}

internal enum class Route { INTERNAL, GOOGLE, BLOCK }

internal fun route(origin: String, uri: Uri): Route {
    val destination = uri.secureHost() ?: return Route.BLOCK
    if (origin == BuffHost) {
        if (destination == "accounts.google.com" ||
            destination == BuffHost && uri.path == "/login/redirect/google") return Route.GOOGLE
        if (destination in yandexHosts) return Route.INTERNAL
    }
    return if (destination == origin) Route.INTERNAL else Route.BLOCK
}

@SuppressLint("SetJavaScriptEnabled")
internal fun WebView.configureSite() {
    settings.apply {
        javaScriptEnabled = true
        domStorageEnabled = true
        allowFileAccess = false
        allowContentAccess = false
        mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
        cacheMode = WebSettings.LOAD_NO_CACHE
    }
    CookieManager.getInstance().setAcceptThirdPartyCookies(this, false)
}

internal suspend fun WebView.evaluate(script: String): String = suspendCancellableCoroutine { result ->
    evaluateJavascript(script) { result.resume(it ?: "null") }
}

internal suspend fun WebView.collect(page: SitePage): Pages {
    val app = context.applicationContext
    val script = withContext(Dispatchers.IO) {
        app.assets.open("reader.js").bufferedReader().use { it.readText() }
    }
    val result = evaluate("(() => {\n$script\nreturn collectChapter(); })()")
    return withContext(Dispatchers.Default) {
        require(result.length in 2..4_000_000)
        val response = JSONObject(result)
        val images = response.getJSONArray("pages")
        require(images.length() in 1..1500)
        requireNotNull(page.selection).volume.importPages(requireNotNull(page.row).index,
            requireNotNull(page.edition), response.getString("chapter"), List(images.length()) { images.getString(it) })
    }
}

internal suspend fun loadBuffChapter(context: Context, page: SitePage, status: (Boolean) -> Unit): Pages =
    withContext(Dispatchers.Main.immediate) {
        val expected = Uri.parse(page.url)
        require(expected.secureHost() == BuffHost && expected.path?.startsWith("/manga/") == true)
        val web = WebView(context.applicationContext)
        try {
            web.configureSite()
            web.settings.loadsImagesAutomatically = false
            web.settings.blockNetworkImage = true
            val loaded = CompletableDeferred<Boolean>()
            web.webViewClient = object : WebViewClient() {
                override fun shouldOverrideUrlLoading(v: WebView, r: WebResourceRequest): Boolean {
                    val block = r.url.secureHost() == null || r.isForMainFrame && r.url.host != BuffHost
                    if (block && r.isForMainFrame) loaded.complete(false)
                    return block
                }
                override fun onReceivedError(v: WebView, r: WebResourceRequest, error: WebResourceError) {
                    if (r.isForMainFrame) loaded.complete(false)
                }
                override fun onPageFinished(v: WebView, url: String) {
                    loaded.complete(Uri.parse(url).secureHost() == BuffHost)
                }
            }
            withTimeout(15000) {
                web.loadUrl(page.url)
                check(loaded.await())
                when (web.evaluate(BuffAuth)) {
                    "true" -> status(true)
                    "false" -> status(false)
                }
                check(Uri.parse(web.url.orEmpty()).path == expected.path)
                web.collect(page)
            }
        } finally {
            web.stopLoading()
            web.destroy()
        }
    }
