package dev.rustymanga

import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.runBlocking
import okhttp3.*
import okhttp3.ResponseBody.Companion.toResponseBody
import org.junit.Assert.*
import org.junit.Assume.assumeTrue
import org.junit.Test

class PageFallbackTest {
    private val page = "https://img3.cdnlibs.org/manga/jungse-pantajiui-mabeobsaga-doeeossda/chapters/" +
        "4754129/8a7ad7e5-18bb-4805-a93b-6b7d9a60654a.png"
    private val ref = "https://mangalib.me/"

    @Test fun onlyPublicMangaLibServerErrors() {
        val sent = mutableListOf<Request>()
        var code = 503
        val client = OkHttpClient.Builder().addInterceptor(MangaLibPageFallback).addInterceptor { chain ->
            sent += chain.request()
            Response.Builder().protocol(Protocol.HTTP_1_1).request(chain.request()).code(code)
                .message("test").body("test".toResponseBody()).build()
        }.build()
        fun check(url: String = page, referer: String = ref, header: String? = null, calls: Int = 1) {
            sent.clear()
            val request = Request.Builder().url(url).header("Referer", referer)
            header?.let { request.header(it, "test") }
            client.newCall(request.build()).execute().close()
            assertEquals(calls, sent.size)
        }
        check(header = "X-Test", calls = 2)
        assertEquals(page.replace("img3.cdnlibs.org", "img3.cdnrulib.link"), sent.last().url.toString())
        assertEquals(setOf("Referer"), sent.last().headers.names())
        check(header = "Authorization")
        check(header = "Cookie")
        check(referer = "https://remanga.org/")
        check(page.replace("img3.", "img4."))
        check(page.replace("/chapters/", "/covers/"))
        check("$page?key=1")
        check("$page#fragment")
        check(page.replace("https:", "http:"))
        for (status in listOf(200, 302, 401, 403, 404, 429)) {
            code = status
            check()
        }
    }

    @Test fun chapterTwoPageEight() {
        assumeTrue(InstrumentationRegistry.getArguments().getString("pageMirror") == "yes")
        val app = InstrumentationRegistry.getInstrumentation().targetContext.applicationContext as MangaApp
        runBlocking {
            val image = app.pages.open(page, ref)
            try { assertTrue(image.width > 0 && image.height > 0) }
            finally { image.recycle() }
        }
    }
}
