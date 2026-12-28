package dev.rustymanga

import android.app.Application
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.content.pm.PackageInstaller
import android.os.Build
import androidx.compose.runtime.*
import java.io.File
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.*
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import okhttp3.OkHttpClient

class AppUpdates(private val app: Application, private val scope: CoroutineScope,
    clientFactory: () -> OkHttpClient = { OkHttpClient.Builder().followSslRedirects(false).callTimeout(2, TimeUnit.MINUTES).build() }
) {
    val installed = app.packageManager.getPackageInfo(app.packageName, signingFlags)
    private val prefs = app.getSharedPreferences("updates", 0)
    private val store = UpdateStore(app, installed, clientFactory)
    private val operations = Mutex()
    var auto by mutableStateOf(prefs.getBoolean("auto", true))
        private set
    var autoDownload by mutableStateOf(prefs.getBoolean("autoDownload", false))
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
    var requested by mutableStateOf(false)
    var installer by mutableStateOf<Intent?>(null)
    var installing by mutableStateOf(false)
        private set
    private var waitingForSession = false
    private var restored = false

    fun automatic(on: Boolean) {
        auto = on
        prefs.edit().putBoolean("auto", on).apply()
    }

    fun automaticDownloads(on: Boolean) {
        autoDownload = on
        prefs.edit().putBoolean("autoDownload", on).apply()
        try {
            scheduleUpdates(app, on, initial = on)
        } catch (_: Exception) {
            autoDownload = false
            prefs.edit().putBoolean("autoDownload", false).apply()
            message = tr(R.string.update_schedule_failed)
        }
    }

    fun check(manual: Boolean) {
        if (manual) visible = true
        if (busy || installing) return
        val now = System.currentTimeMillis()
        val startup = auto && app.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE == 0 &&
            now - prefs.getLong("last", 0) !in 0 until UpdateInterval
        if (!manual && autoDownload) runCatching { scheduleUpdates(app, true) }
        scope.launch {
            refresh(manual || startup, false)
        }
    }

    internal suspend fun background(): Boolean = operations.withLock {
        if (!autoDownload || installing) return@withLock true
        val age = System.currentTimeMillis() - prefs.getLong("prepared", 0)
        if (age in 0 until UpdateInterval / 2 && restored) return@withLock true
        val success = perform(check = true, download = true)
        if (success) prefs.edit().putLong("prepared", System.currentTimeMillis()).apply()
        success
    }

    private suspend fun refresh(check: Boolean, download: Boolean) = operations.withLock {
        if (!installing) perform(check, download)
    }

    private suspend fun perform(check: Boolean, download: Boolean): Boolean {
        busy = true
        var checking = false
        try {
            if (!restored) {
                val cached = store.restore()
                if (cached != null) {
                    release = cached.first
                    ready = cached.second
                    message = tr(R.string.version_ready, cached.first.version)
                }
                restored = true
            }
            if (check) {
                checking = true
                message = tr(R.string.checking_github)
                val latest = store.latest()
                prefs.edit().putLong("last", System.currentTimeMillis()).apply()
                checking = false
                if (latest != release || ready?.isFile == false) ready = null
                release = latest
                message = when {
                    latest == null -> tr(R.string.you_have_the_latest_version)
                    ready != null -> tr(R.string.version_ready, latest.version)
                    else -> tr(R.string.version_available, latest.version, (latest.size + 1048575) / 1048576)
                }
            }
            val target = release
            if (download && target != null && ready == null) {
                message = tr(R.string.downloading_version, target.version)
                ready = store.prepare(target)
                message = tr(R.string.version_ready, target.version)
            }
            return true
        } catch (_: SecurityException) {
            message = tr(R.string.signer_mismatch)
            release = null
            return true
        } catch (_: Exception) {
            currentCoroutineContext().ensureActive()
            message = when {
                ready != null -> tr(R.string.version_ready, release!!.version)
                checking -> tr(R.string.could_not_check_releases_try_again)
                else -> tr(R.string.apk_failed)
            }
            return false
        } finally { busy = false }
    }

    fun download() {
        if (busy || installing || release == null) return
        scope.launch { refresh(check = false, download = true) }
    }

    fun requestInstall() {
        if (busy || installing || ready == null) return
        visible = true
        requested = true
    }

    fun install() {
        val target = release ?: return
        if (busy || installing || ready == null) return
        if (!app.packageManager.canRequestPackageInstalls()) {
            failed(R.string.updates_are_not_allowed)
            return
        }
        installing = true
        message = tr(R.string.applying_update)
        scope.launch {
            try {
                val cached = store.restore()
                if (cached == null || cached.first != target) {
                    ready = null
                    failed(R.string.apk_failed)
                    return@launch
                }
                if (Build.VERSION.SDK_INT >= 31) {
                    waitingForSession = true
                    try {
                        withContext(Dispatchers.IO) { installSession(app, cached.second, autoDownload) }
                        return@launch
                    } catch (_: Exception) {
                        ensureActive()
                        waitingForSession = false
                    }
                }
                installer = installerIntent(app, cached.second)
            } catch (_: Exception) {
                ensureActive()
                failed(R.string.installer_failed)
            }
        }
    }

    internal fun result(status: Int, confirmation: Intent?) {
        when (status) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                if (confirmation == null) failed(R.string.installer_failed)
                else {
                    waitingForSession = true
                    installing = true
                    installer = confirmation
                }
            }
            PackageInstaller.STATUS_SUCCESS -> {
                waitingForSession = false
                installing = false
                visible = false
                ready = null
                release = null
            }
            PackageInstaller.STATUS_FAILURE_ABORTED -> failed(R.string.update_declined)
            PackageInstaller.STATUS_FAILURE_BLOCKED -> failed(R.string.updates_are_not_allowed)
            PackageInstaller.STATUS_FAILURE_STORAGE -> failed(R.string.update_storage)
            else -> failed(R.string.installer_failed)
        }
    }

    internal fun returned() {
        if (!waitingForSession && installing) failed(R.string.update_declined)
    }

    internal fun failed(reason: Int) {
        waitingForSession = false
        installer = null
        installing = false
        requested = false
        message = tr(reason)
    }
}
