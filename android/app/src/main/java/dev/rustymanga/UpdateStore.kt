package dev.rustymanga

import android.app.Application
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.os.Build
import java.io.File
import java.security.MessageDigest
import kotlinx.coroutines.*
import okhttp3.OkHttpClient
import okhttp3.Request
import org.json.JSONObject

private const val Repo = "Anerson-Auf/rustymanga"
private const val MaxApk = 256L * 1024 * 1024
private val versionPattern = Regex("v(0|[1-9][0-9]{0,3})\\.(0|[1-9][0-9]{0,2})\\.(0|[1-9][0-9]{0,2})")
data class Release(val version: String, val code: Long, val link: String, val size: Long, val digest: String)

fun parseRelease(json: JSONObject, current: Long): Release? {
    require(!json.getBoolean("draft") && !json.getBoolean("prerelease"))
    val tag = json.getString("tag_name")
    val (major, minor, patch) = requireNotNull(versionPattern.matchEntire(tag)).destructured
    val code = major.toLong() * 1000000 + minor.toLong() * 1000 + patch.toLong() + 1
    if (code <= current) return null
    val version = tag.drop(1)
    val name = "RustyManga-$version-android-arm64.apk"
    val assets = json.getJSONArray("assets")
    val apk = (0 until assets.length()).map { assets.getJSONObject(it) }.single { it.getString("name") == name }
    val link = "https://github.com/$Repo/releases/download/$tag/$name"
    require(apk.getString("browser_download_url") == link)
    val size = apk.getLong("size")
    require(size in 1..MaxApk)
    val hash = apk.getString("digest")
    require(Regex("sha256:[a-f0-9]{64}").matches(hash))
    return Release(version, code, link, size, hash.substringAfter(':'))
}

@Suppress("DEPRECATION")
internal val PackageInfo.code get() = if (Build.VERSION.SDK_INT >= 28) longVersionCode else versionCode.toLong()
@Suppress("DEPRECATION")
private val PackageInfo.certificates get() = if (Build.VERSION.SDK_INT >= 28) signingInfo?.apkContentsSigners else signatures
@Suppress("DEPRECATION")
internal val signingFlags = if (Build.VERSION.SDK_INT >= 28) PackageManager.GET_SIGNING_CERTIFICATES else PackageManager.GET_SIGNATURES

internal class UpdateStore(
    private val app: Application,
    private val installed: PackageInfo,
    clientFactory: () -> OkHttpClient
) {
    private val prefs = app.getSharedPreferences("updates", 0)
    private val client by lazy(clientFactory)
    private val folder = app.cacheDir.resolve("updates")
    private val file = folder.resolve("RustyManga.apk")

    suspend fun latest(): Release? = withContext(Dispatchers.IO) {
        val request = Request.Builder().url("https://api.github.com/repos/$Repo/releases/latest").build()
        client.newCall(request).execute().use {
            check(it.isSuccessful)
            parseRelease(JSONObject(requireNotNull(it.body).string()), installed.code)
        }
    }

    private fun validate(apkFile: File, target: Release) {
        require(target.code > installed.code && apkFile.length() == target.size)
        val apk = requireNotNull(app.packageManager.getPackageArchiveInfo(apkFile.path, signingFlags))
        require(apk.packageName == app.packageName && apk.code == target.code && apk.versionName == target.version)
        val signers = requireNotNull(installed.certificates)
        if (signers.isEmpty() || !signers.contentEquals(apk.certificates)) throw SecurityException()
    }

    private suspend fun copyChecked(input: java.io.InputStream, target: Release, output: java.io.OutputStream? = null) {
        val hash = MessageDigest.getInstance("SHA-256")
        val buffer = ByteArray(65536)
        var total = 0L
        while (true) {
            currentCoroutineContext().ensureActive()
            val n = input.read(buffer)
            if (n < 0) break
            total += n
            require(total <= target.size)
            hash.update(buffer, 0, n)
            output?.write(buffer, 0, n)
        }
        require(total == target.size && hash.digest().joinToString("") { "%02x".format(it) } == target.digest)
    }

    private suspend fun valid(target: Release): Boolean {
        if (!file.isFile || file.length() != target.size) return false
        return try {
            file.inputStream().use { copyChecked(it, target) }
            validate(file, target)
            true
        } catch (_: Exception) {
            currentCoroutineContext().ensureActive()
            false
        }
    }

    suspend fun restore(): Pair<Release, File>? = withContext(Dispatchers.IO) {
        folder.listFiles()?.filter { it.name.startsWith("update") && it.extension == "apk" }?.forEach { it.delete() }
        val raw = prefs.getString("verified", null)
        val target = raw?.let { runCatching { parseRelease(JSONObject(it), installed.code) }.getOrNull() }
        if (target != null && valid(target)) return@withContext target to file
        if (raw != null) prefs.edit().remove("verified").apply()
        file.delete()
        null
    }

    suspend fun prepare(target: Release): File = withContext(Dispatchers.IO) {
        if (valid(target)) return@withContext file
        folder.mkdirs()
        val temp = File.createTempFile("update", ".apk", folder)
        try {
            client.newCall(Request.Builder().url(target.link).build()).execute().use { response ->
                check(response.isSuccessful)
                val body = requireNotNull(response.body)
                require(body.contentLength() == -1L || body.contentLength() == target.size)
                body.byteStream().use { input ->
                    temp.outputStream().use { copyChecked(input, target, it) }
                }
            }
            validate(temp, target)
            ensureActive()
            check(temp.renameTo(file))
            val asset = JSONObject().put("name", target.link.substringAfterLast('/'))
                .put("browser_download_url", target.link).put("size", target.size)
                .put("digest", "sha256:" + target.digest)
            val release = JSONObject().put("draft", false).put("prerelease", false)
                .put("tag_name", "v" + target.version).put("assets", org.json.JSONArray().put(asset))
            check(prefs.edit().putString("verified", release.toString()).commit())
            file
        } finally { temp.delete() }
    }
}
