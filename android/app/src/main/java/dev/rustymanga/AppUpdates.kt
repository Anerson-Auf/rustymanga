package dev.rustymanga

import android.app.Application
import android.content.Intent
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Column
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.FileProvider
import java.io.File
import java.security.MessageDigest
import java.util.concurrent.TimeUnit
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
private val PackageInfo.code get() = if (Build.VERSION.SDK_INT >= 28) longVersionCode else versionCode.toLong()
@Suppress("DEPRECATION")
private val PackageInfo.certificates get() = if (Build.VERSION.SDK_INT >= 28) signingInfo?.apkContentsSigners else signatures
@Suppress("DEPRECATION")
private val signingFlags = if (Build.VERSION.SDK_INT >= 28) PackageManager.GET_SIGNING_CERTIFICATES else PackageManager.GET_SIGNATURES

class AppUpdates(private val app: Application, private val scope: CoroutineScope,
    clientFactory: () -> OkHttpClient = { OkHttpClient.Builder().followSslRedirects(false).callTimeout(2, TimeUnit.MINUTES).build() }
) {
    val installed = app.packageManager.getPackageInfo(app.packageName, signingFlags)
    private val prefs = app.getSharedPreferences("updates", 0)
    private val client by lazy(clientFactory)
    var auto by mutableStateOf(prefs.getBoolean("auto", true))
        private set
    var visible by mutableStateOf(false)
    var busy by mutableStateOf(false)
        private set
    var message by mutableStateOf("")
        private set
    var release by mutableStateOf<Release?>(null)
        private set
    var ready by mutableStateOf<File?>(null)
        private set

    fun automatic(on: Boolean) {
        auto = on
        prefs.edit().putBoolean("auto", on).apply()
    }

    fun check(manual: Boolean) {
        if (!manual && (app.applicationInfo.flags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE) != 0) return
        if (manual) visible = true
        if (busy || ready != null) return
        val now = System.currentTimeMillis()
        if (!manual && (!auto || now - prefs.getLong("last", 0) in 0 until 43200000L)) return
        busy = true
        release = null
        message = "Проверяем GitHub…"
        scope.launch {
            try {
                val result = withContext(Dispatchers.IO) {
                    val request = Request.Builder().url("https://api.github.com/repos/$Repo/releases/latest").build()
                    client.newCall(request).execute().use {
                        check(it.isSuccessful)
                        parseRelease(JSONObject(requireNotNull(it.body).string()), installed.code)
                    }
                }
                prefs.edit().putLong("last", now).apply()
                release = result
                message = if (result == null) "Установлена последняя версия" else
                    "Доступна ${result.version} · ${(result.size + 1048575) / 1048576} МБ"
                if (!manual && result != null) visible = true
            } catch (_: Exception) { ensureActive(); message = "Не удалось проверить релизы. Попробуйте позже." }
            finally { busy = false }
        }
    }

    fun download() {
        val target = release ?: return
        if (busy) return
        busy = true
        message = "Загружаем ${target.version}…"
        scope.launch {
            try {
                ready = withContext(Dispatchers.IO) {
                    val folder = app.cacheDir.resolve("updates").apply { mkdirs() }
                    val temp = File.createTempFile("update", ".apk", folder)
                    val file = folder.resolve("RustyManga.apk")
                    try {
                        val hash = MessageDigest.getInstance("SHA-256")
                        client.newCall(Request.Builder().url(target.link).build()).execute().use { response ->
                            check(response.isSuccessful)
                            requireNotNull(response.body).byteStream().use { input ->
                                temp.outputStream().buffered().use { output ->
                                    val buffer = ByteArray(65536)
                                    var total = 0L
                                    while (true) {
                                        ensureActive()
                                        val n = input.read(buffer)
                                        if (n < 0) break
                                        total += n
                                        require(total <= target.size)
                                        hash.update(buffer, 0, n)
                                        output.write(buffer, 0, n)
                                    }
                                    require(total == target.size)
                                }
                            }
                        }
                        require(hash.digest().joinToString("") { "%02x".format(it) } == target.digest)
                        val apk = requireNotNull(app.packageManager.getPackageArchiveInfo(temp.path, signingFlags))
                        require(apk.packageName == app.packageName && apk.code == target.code && apk.versionName == target.version)
                        val signers = requireNotNull(installed.certificates)
                        if (signers.isEmpty() || !signers.contentEquals(apk.certificates)) throw SecurityException()
                        check(temp.renameTo(file))
                        file
                    } finally { temp.delete() }
                }
                message = "Версия ${target.version} готова к установке"
            } catch (_: SecurityException) {
                message = "Подпись отличается от установленного приложения. Обновление отменено."
                release = null
            } catch (_: Exception) {
                ensureActive()
                message = "Не удалось скачать или проверить APK. Попробуйте ещё раз."
            } finally { busy = false }
        }
    }

    fun install() {
        val file = ready ?: return
        try {
            check(file.isFile)
            val uri = FileProvider.getUriForFile(app, app.packageName + ".updates", file)
            app.startActivity(Intent(Intent.ACTION_VIEW).setDataAndType(uri, "application/vnd.android.package-archive")
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK))
            visible = false
        } catch (_: Exception) {
            ready = null
            message = "Установщик не открылся. Повторите загрузку."
        }
    }
}

@Composable
fun UpdateDialog(model: MangaModel) {
    val u = model.updates
    val context = LocalContext.current
    LaunchedEffect(u) { u.check(false) }
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) {
        if (context.packageManager.canRequestPackageInstalls()) u.install()
        else model.issue = "Установка обновлений не разрешена"
    }
    if (!u.visible) return
    AlertDialog(onDismissRequest = { u.visible = false }, title = { Text("RustyManga ${u.installed.versionName}") },
        text = {
            Column {
                Text(u.message)
                if (u.busy) LinearProgressIndicator()
                if (u.ready != null && !context.packageManager.canRequestPackageInstalls())
                    Caption("Разрешите установку из RustyManga в настройках Android. Затем подтвердите обновление.", lines = 5)
                Text("Проверять при запуске")
                Switch(u.auto, u::automatic)
            }
        }, confirmButton = {
            when {
                u.busy -> Unit
                u.ready != null -> TextButton({
                    if (context.packageManager.canRequestPackageInstalls()) u.install()
                    else runCatching { permission.launch(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                        Uri.parse("package:${context.packageName}"))) }.onFailure { model.issue = "Откройте настройки установки вручную" }
                }) { Text("Установить") }
                u.release != null -> TextButton(u::download) { Text("Скачать") }
                else -> TextButton({ u.check(true) }) { Text("Проверить") }
            }
        }, dismissButton = { TextButton({ u.visible = false }) { Text("Закрыть") } })
}
