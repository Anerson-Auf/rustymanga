package dev.rustymanga

import android.content.Intent
import android.net.Uri
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect

@Composable
internal fun UpdateNotice(u: AppUpdates) {
    val target = u.release ?: return
    Row(Modifier.fillMaxWidth().background(Panel, Shape).padding(start = 12.dp, end = 6.dp),
        verticalAlignment = Alignment.CenterVertically) {
        Text(if (u.ready != null) tr(R.string.version_ready, target.version) else
            tr(R.string.version_available, target.version, (target.size + 1048575) / 1048576),
            Modifier.weight(1f).padding(vertical = 8.dp), style = MaterialTheme.typography.bodyMedium)
        if (u.ready != null) TextButton(u::requestInstall, enabled = !u.installing) { Text(tr(R.string.install)) }
        else TextButton({ u.visible = true; u.download() }) { Text(tr(R.string.download)) }
    }
}

@Composable
fun UpdateDialog(model: MangaModel) {
    val u = model.updates
    val context = LocalContext.current
    var resumed by remember { mutableStateOf(false) }
    LifecycleResumeEffect(u) {
        resumed = true
        onPauseOrDispose { resumed = false }
    }
    LaunchedEffect(u) { u.check(false) }
    val permission = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) {
        if (context.packageManager.canRequestPackageInstalls()) u.requested = true
        else u.failed(R.string.updates_are_not_allowed)
    }
    val install = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { u.returned() }
    val available = model.title == null && model.reading == null && model.sitePage == null
    LaunchedEffect(u.requested, u.installer, resumed, available) {
        if (!resumed || !available) return@LaunchedEffect
        val intent = u.installer
        if (intent != null) {
            u.installer = null
            runCatching { install.launch(intent) }.onFailure { u.failed(R.string.installer_failed) }
        } else if (u.requested) {
            model.awaitProgress()
            u.requested = false
            if (context.packageManager.canRequestPackageInstalls()) u.install()
            else runCatching { permission.launch(Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                Uri.parse("package:${context.packageName}"))) }.onFailure { u.failed(R.string.manual_install) }
        }
    }
    if (!u.visible || !available) return
    AlertDialog(onDismissRequest = { if (!u.installing) u.visible = false },
        title = { Text("RustyManga ${u.installed.versionName}") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                if (u.message.isNotEmpty()) Text(u.message)
                if (u.busy || u.installing) LinearProgressIndicator(Modifier.fillMaxWidth())
                if (u.ready != null && !context.packageManager.canRequestPackageInstalls())
                    Caption(tr(R.string.install_help), lines = 5)
                HorizontalDivider()
                Toggle(tr(R.string.check_at_startup), u.auto, u::automatic)
                Toggle(tr(R.string.automatic_updates), u.autoDownload, u::automaticDownloads)
                Caption(tr(R.string.automatic_updates_help), lines = 6)
            }
        }, confirmButton = {
            when {
                u.busy || u.installing -> Unit
                u.ready != null -> TextButton(u::requestInstall) { Text(tr(R.string.install)) }
                u.release != null -> TextButton(u::download) { Text(tr(R.string.download)) }
                else -> TextButton({ u.check(true) }) { Text(tr(R.string.check)) }
            }
        }, dismissButton = {
            if (!u.installing) TextButton({ u.visible = false }) { Text(tr(R.string.close)) }
        })
}
