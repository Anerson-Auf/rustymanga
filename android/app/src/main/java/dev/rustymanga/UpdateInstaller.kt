package dev.rustymanga

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.os.Build
import androidx.annotation.RequiresApi
import androidx.core.content.FileProvider
import java.io.File
import kotlinx.coroutines.*

internal fun installerIntent(context: Context, file: File): Intent {
    val uri = FileProvider.getUriForFile(context, context.packageName + ".updates", file)
    return Intent(Intent.ACTION_VIEW).setDataAndType(uri, "application/vnd.android.package-archive")
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        .putExtra(Intent.EXTRA_RETURN_RESULT, true)
}

@RequiresApi(31)
internal suspend fun installSession(context: Context, file: File, automatic: Boolean) {
    val installer = context.packageManager.packageInstaller
    val prefs = context.getSharedPreferences("updates", 0)
    val previous = prefs.getInt("session", -1)
    if (previous != -1) runCatching { installer.abandonSession(previous) }
    val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
        setAppPackageName(context.packageName)
        setSize(file.length())
        setRequireUserAction(if (automatic) PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED
            else PackageInstaller.SessionParams.USER_ACTION_REQUIRED)
    }
    val id = installer.createSession(params)
    try {
        installer.openSession(id).use { session ->
            session.openWrite("base.apk", 0, file.length()).use { stream ->
                file.inputStream().use { it.copyTo(stream, 65536) }
                session.fsync(stream)
            }
            currentCoroutineContext().ensureActive()
            val status = PendingIntent.getBroadcast(context, id, Intent(context, InstallResult::class.java),
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_MUTABLE)
            check(prefs.edit().putInt("session", id).commit())
            session.commit(status.intentSender)
        }
    } catch (e: Exception) {
        runCatching { installer.abandonSession(id) }
        prefs.edit().remove("session").apply()
        throw e
    }
}

class InstallResult : BroadcastReceiver() {
    @Suppress("DEPRECATION")
    override fun onReceive(context: Context, intent: Intent) {
        val prefs = context.getSharedPreferences("updates", 0)
        val session = intent.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, -1)
        if (session < 0 || session != prefs.getInt("session", -1)) return
        val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
        val confirmation = intent.getParcelableExtra<Intent>(Intent.EXTRA_INTENT)
        if (status != PackageInstaller.STATUS_PENDING_USER_ACTION) prefs.edit().remove("session").apply()
        (context.applicationContext as MangaApp).updates.result(status, confirmation)
    }
}
