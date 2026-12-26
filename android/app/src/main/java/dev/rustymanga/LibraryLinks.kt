package dev.rustymanga

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions
import kotlinx.coroutines.*
import uniffi.rustymanga_mobile.Shelf

class LibraryLinks(private val app: MangaApp, private val scope: CoroutineScope, val publish: (Shelf) -> Unit) {
    var paired by mutableStateOf(false)
    var account by mutableStateOf(false)
    var busy by mutableStateOf(false)
    var status by mutableStateOf("")
    var pending by mutableStateOf<String?>(null)
    private var code: String? = null
    private var server = false
    private var retry: Job? = null

    fun start() {
        scope.launch {
            refresh()
            if (paired || account) sync()
        }
    }

    private suspend fun refresh() {
        paired = withContext(Dispatchers.IO) { app.core.connected(false) }
        account = withContext(Dispatchers.IO) { app.core.connected(true) }
    }

    fun afterReading() {
        if (!account && !paired) return
        retry?.cancel()
        retry = scope.launch { delay(1200); sync() }
    }

    fun scan(value: String, isAccount: Boolean) {
        clear()
        val address = runCatching { app.core.linkAddress(value, isAccount) }.getOrNull()
        if (address == null) {
            status = tr(R.string.bad_qr)
            return
        }
        code = value
        server = isAccount
        pending = (if (server) tr(R.string.server) else tr(R.string.computer)) + " · $address"
    }

    fun clear() { pending = null; code = null }

    fun sync() {
        if (busy) return
        val invite = code
        val isAccount = server
        clear()
        busy = true
        status = tr(R.string.syncing)
        scope.launch {
            try {
                val r = withContext(Dispatchers.IO) { app.core.synchronize(invite, isAccount) }
                paired = r.paired
                account = r.account
                publish(withContext(Dispatchers.IO) { app.core.shelf() })
                status = when {
                    r.directOk && r.serverOk -> tr(R.string.synced_with_pc_and_server)
                    r.account && !r.serverOk -> (if (r.directOk) tr(R.string.pc_updated) else "") + tr(R.string.server_down)
                    r.serverOk -> if (r.paired) tr(R.string.pc_unavailable) else tr(R.string.synced_with_server)
                    r.directOk -> tr(R.string.synced_with_pc)
                    else -> tr(R.string.sync_help)
                }
            } catch (_: Exception) {
                ensureActive()
                status = tr(R.string.sync_error)
                refresh()
            } finally { busy = false }
        }
    }

    fun disconnect(isAccount: Boolean) {
        if (busy) return
        busy = true
        scope.launch {
            try {
                withContext(Dispatchers.IO) { app.core.disconnect(isAccount) }
                refresh()
                status = tr(R.string.disconnected)
            } catch (_: Exception) { ensureActive(); status = tr(R.string.could_not_disconnect) }
            finally { busy = false }
        }
    }
}

@Composable
fun LinkDialog(links: LibraryLinks, close: () -> Unit) {
    var account by rememberSaveable { mutableStateOf(false) }
    var forget by remember { mutableStateOf<Boolean?>(null) }
    val scanner = rememberLauncherForActivityResult(ScanContract()) {
        it.contents?.let { code -> links.scan(code, account) }
    }
    fun scan(server: Boolean) {
        account = server
        scanner.launch(ScanOptions().setDesiredBarcodeFormats(ScanOptions.QR_CODE).setBeepEnabled(false)
            .setBarcodeImageEnabled(false).setOrientationLocked(false).setPrompt(tr(R.string.scan_the_rustymanga_qr_code)))
    }
    val dismiss = { links.clear(); close() }
    AlertDialog(onDismissRequest = dismiss, title = { Text(tr(R.string.sync)) }, text = {
        Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            if (links.pending != null) {
                Text(links.pending!!)
                Caption(tr(R.string.pair_warning), lines = 6)
                TextButton(links::sync) { Text(tr(R.string.connect)) }
                TextButton(links::clear) { Text(tr(R.string.cancel)) }
            } else {
                Caption(tr(R.string.qr_instructions), lines = 5)
                for (server in listOf(false, true)) {
                    val connected = if (server) links.account else links.paired
                    Text((if (server) tr(R.string.account) else tr(R.string.computer)) + if (connected) tr(R.string.paired_suffix) else "")
                    Row {
                        TextButton({ scan(server) }, enabled = !links.busy) { Text(if (connected) tr(R.string.new_qr_code) else tr(R.string.scan_qr_code)) }
                        if (connected) TextButton({ forget = server }, enabled = !links.busy) { Text(tr(R.string.disconnect)) }
                    }
                    HorizontalDivider()
                }
                Caption(tr(R.string.sync_strategy), lines = 5)
                if (links.busy) LinearProgressIndicator()
                if (links.status.isNotEmpty()) Text(links.status, color = Link)
            }
        }
    }, confirmButton = {
        if (links.pending == null && (links.paired || links.account))
            TextButton(links::sync, enabled = !links.busy) { Text(tr(R.string.refresh)) }
    }, dismissButton = { TextButton(dismiss) { Text(tr(R.string.close)) } })
    forget?.let { server -> AlertDialog(onDismissRequest = { forget = null },
        title = { Text(if (server) tr(R.string.sign_out) else tr(R.string.disconnect_pc_confirm)) },
        text = { Text(tr(R.string.reconnect_notice)) },
        confirmButton = { TextButton({ forget = null; links.disconnect(server) }) { Text(tr(R.string.disconnect)) } },
        dismissButton = { TextButton({ forget = null }) { Text(tr(R.string.cancel)) } }) }
}
