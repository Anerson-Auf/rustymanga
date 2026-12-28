package dev.rustymanga

import android.app.job.JobScheduler
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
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
        val prefs = app.getSharedPreferences("updates", Context.MODE_PRIVATE)
        val automatic = mode == "cache"
        val wasAutomatic = prefs.getBoolean("autoDownload", false)
        val preparedAt = prefs.getLong("prepared", 0)
        val checkedAt = prefs.getLong("last", 0)
        val bytes = app.cacheDir.resolve("fixture.apk").readBytes()
        val hash = MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }
        val version = InstrumentationRegistry.getArguments().getString("fixtureVersion") ?: "0.1.13"
        val release = sample(if (mode == "version") "0.1.99" else version)
        release.getJSONArray("assets").getJSONObject(0).put("size", bytes.size)
            .put("digest", "sha256:" + if (mode == "damaged") "0".repeat(64) else hash)
        if (mode == "size") release.getJSONArray("assets").getJSONObject(0).put("size", bytes.size + 1)
        val scope = CoroutineScope(Dispatchers.Main + SupervisorJob())
        try {
            val downloads = java.util.concurrent.atomic.AtomicInteger()
            if (automatic) prefs.edit().putBoolean("autoDownload", true).remove("prepared").apply()
            fun instance() = AppUpdates(app, scope) {
                OkHttpClient.Builder().addInterceptor { chain ->
                    val request = chain.request()
                    val body = if (request.url.host == "api.github.com") release.toString().toResponseBody()
                        else { downloads.incrementAndGet(); bytes.toResponseBody() }
                    Response.Builder().request(request).protocol(Protocol.HTTP_1_1).code(200).message("OK").body(body).build()
                }.build()
            }
            val update = instance()
            runBlocking {
                withTimeout(60000) {
                    withContext(Dispatchers.Main) {
                        suspend fun idle(u: AppUpdates) {
                            yield()
                            while (u.busy) delay(50)
                        }
                        if (automatic) {
                            assertTrue(update.background())
                            assertFalse(update.visible)
                            assertNotNull(update.message, update.ready)
                            val initial = downloads.get()
                            assertTrue(initial in 0..1)
                            val reopened = instance()
                            assertTrue(reopened.background())
                            assertNotNull(reopened.ready)
                            assertEquals(initial, downloads.get())
                            reopened.result(PackageInstaller.STATUS_PENDING_USER_ACTION, Intent("confirm"))
                            assertEquals("confirm", reopened.installer?.action)
                            reopened.result(PackageInstaller.STATUS_FAILURE_ABORTED, null)
                            assertFalse(reopened.installing)
                            assertNull(reopened.installer)
                            assertNotNull(reopened.ready)
                            withContext(Dispatchers.IO) { reopened.ready!!.outputStream().use { it.write(1) } }
                            val repaired = instance()
                            assertTrue(repaired.background())
                            assertEquals(initial + 1, downloads.get())
                            assertEquals(bytes.size.toLong(), repaired.ready!!.length())
                            return@withContext
                        }
                        update.check(true)
                        idle(update)
                        assertNotNull(update.release)
                        update.download()
                        idle(update)
                        if (mode == "install" || mode == "manual") {
                            assertNotNull(update.message, update.ready)
                            if (mode == "install") {
                                update.install()
                                delay(5000)
                            }
                        } else {
                            assertNull(update.ready)
                            if (mode == "different") assertTrue(update.message, update.message == tr(R.string.signer_mismatch))
                        }
                    }
                }
            }
        } finally {
            scope.cancel()
            check(prefs.edit().putBoolean("autoDownload", wasAutomatic).putLong("prepared", preparedAt)
                .putLong("last", checkedAt).commit())
        }
    }

    @Test fun updateSettings() {
        org.junit.Assume.assumeTrue(android.os.Build.MODEL.contains("sdk", true))
        val app = InstrumentationRegistry.getInstrumentation().targetContext.applicationContext as MangaApp
        val prefs = app.getSharedPreferences("updates", Context.MODE_PRIVATE)
        val old = prefs.getBoolean("auto", true)
        val downloads = prefs.getBoolean("autoDownload", false)
        val scheduler = requireNotNull(app.getSystemService(JobScheduler::class.java))
        val scope = MainScope()
        try {
            prefs.edit().remove("autoDownload").putBoolean("auto", false).apply()
            val update = AppUpdates(app, scope)
            assertFalse(update.autoDownload)
            assertFalse(update.auto)
            assertTrue(runBlocking { update.background() })
            assertNull(update.release)
            scheduleUpdates(app, true)
            val job = requireNotNull(scheduler.getPendingJob(PeriodicUpdate))
            assertTrue(job.isPersisted && job.isPeriodic && job.isRequireBatteryNotLow && job.isRequireStorageNotLow)
            update.automaticDownloads(false)
            assertNull(scheduler.getPendingJob(PeriodicUpdate))
            assertFalse(update.auto)
        } finally {
            check(prefs.edit().putBoolean("auto", old).putBoolean("autoDownload", downloads).commit())
            scheduleUpdates(app, downloads)
            scope.cancel()
        }
    }

    private val apk = "RustyManga-0.1.13-android-arm64.apk"
    private fun sample(version: String = "0.1.13") = JSONObject().apply {
        val name = "RustyManga-$version-android-arm64.apk"
        put("draft", false)
        put("prerelease", false)
        put("tag_name", "v$version")
        put("assets", JSONArray().put(JSONObject().apply {
            put("name", name)
            put("size", 20000000)
            put("browser_download_url", "https://github.com/Anerson-Auf/rustymanga/releases/download/v$version/$name")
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
