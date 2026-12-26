package dev.rustymanga

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import androidx.test.platform.app.InstrumentationRegistry
import kotlinx.coroutines.*
import okhttp3.*
import okhttp3.ResponseBody.Companion.toResponseBody
import java.security.MessageDigest

class UpdateTest {
    @Test fun updateInstaller() {
        val mode = InstrumentationRegistry.getArguments().getString("fixture") ?: return
        val app = InstrumentationRegistry.getInstrumentation().targetContext.applicationContext as MangaApp
        check(android.os.Build.MODEL.contains("sdk", true))
        val bytes = app.cacheDir.resolve("fixture.apk").readBytes()
        val hash = MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }
        val release = sample()
        release.getJSONArray("assets").getJSONObject(0).put("size", bytes.size)
            .put("digest", "sha256:" + if (mode == "damaged") "0".repeat(64) else hash)
        val scope = CoroutineScope(Dispatchers.Main + SupervisorJob())
        try {
            val update = AppUpdates(app, scope) {
                OkHttpClient.Builder().addInterceptor { chain ->
                    val request = chain.request()
                    val body = if (request.url.host == "api.github.com") release.toString().toResponseBody() else bytes.toResponseBody()
                    Response.Builder().request(request).protocol(Protocol.HTTP_1_1).code(200).message("OK").body(body).build()
                }.build()
            }
            runBlocking {
                withTimeout(30000) {
                    withContext(Dispatchers.Main) {
                        update.check(true)
                        while (update.busy) delay(100)
                        assertNotNull(update.release)
                        update.download()
                        while (update.busy) delay(100)
                        if (mode == "install") {
                            assertNotNull(update.message, update.ready)
                            update.install()
                            delay(5000)
                        } else {
                            assertNull(update.ready)
                            if (mode == "different") assertTrue(update.message, update.message == tr(R.string.signer_mismatch))
                        }
                    }
                }
            }
        } finally { scope.cancel() }
    }

    private val apk = "RustyManga-0.1.13-android-arm64.apk"
    private fun sample() = JSONObject().apply {
        put("draft", false)
        put("prerelease", false)
        put("tag_name", "v0.1.13")
        put("assets", JSONArray().put(JSONObject().apply {
            put("name", apk)
            put("size", 20000000)
            put("browser_download_url", "https://github.com/Anerson-Auf/rustymanga/releases/download/v0.1.13/$apk")
            put("digest", "sha256:" + "ab".repeat(32))
        }))
    }
    @Test fun onlyNextStableRelease() {
        assertEquals(1014L, parseRelease(sample(), 1013L)?.code)
        assertNull(parseRelease(sample(), 1014L))
        assertNull(parseRelease(sample(), 1015L))
        for (attr in listOf("draft","prerelease"))
            assertTrue(runCatching { parseRelease(sample().put(attr, true), 1) }.isFailure)
        for ((attr, bad) in listOf("name" to "other.apk", "size" to 0, "size" to 300000000,
            "digest" to "sha256:0", "browser_download_url" to "https://example.org/$apk")) {
            val json = sample()
            json.getJSONArray("assets").getJSONObject(0).put(attr, bad)
            assertTrue(runCatching { parseRelease(json, 1) }.isFailure)
        }
    }
}
