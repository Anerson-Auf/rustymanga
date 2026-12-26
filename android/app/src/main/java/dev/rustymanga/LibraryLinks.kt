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
            status = "Неверный QR. Выберите код нужного типа на ПК."
            return
        }
        code = value
        server = isAccount
        pending = (if (server) "Сервер" else "Компьютер") + " · $address"
    }

    fun clear() { pending = null; code = null }

    fun sync() {
        if (busy) return
        val invite = code
        val isAccount = server
        clear()
        busy = true
        status = "Синхронизация…"
        scope.launch {
            try {
                val r = withContext(Dispatchers.IO) { app.core.synchronize(invite, isAccount) }
                paired = r.paired
                account = r.account
                publish(withContext(Dispatchers.IO) { app.core.shelf() })
                status = when {
                    r.directOk && r.serverOk -> "Синхронизировано с ПК и сервером"
                    r.account && !r.serverOk -> (if (r.directOk) "ПК обновлён. " else "") + "Сервер недоступен. Повторите позже."
                    r.serverOk -> if (r.paired) "Сервер обновлён. ПК недоступен." else "Синхронизировано с сервером"
                    r.directOk -> "Синхронизировано с ПК"
                    else -> "ПК недоступен. Проверьте Wi-Fi и откройте RustyManga на ПК."
                }
            } catch (_: Exception) {
                ensureActive()
                status = "Обмен прерван. Повторите подключение."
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
                status = "Связь отключена. Библиотека сохранена."
            } catch (_: Exception) { ensureActive(); status = "Не удалось отключить" }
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
            .setBarcodeImageEnabled(false).setOrientationLocked(false).setPrompt("Наведите камеру на QR RustyManga"))
    }
    val dismiss = { links.clear(); close() }
    AlertDialog(onDismissRequest = dismiss, title = { Text("Синхронизация") }, text = {
        Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            if (links.pending != null) {
                Text(links.pending!!)
                Caption("Подключайте только своё устройство. Оно получит историю, закладки, папки и подписки.", lines = 6)
                TextButton(links::sync) { Text("Подключить") }
                TextButton(links::clear) { Text("Отмена") }
            } else {
                Caption("На ПК откройте «Источники» и покажите QR. Оба устройства должны быть в одной сети.", lines = 5)
                for (server in listOf(false, true)) {
                    val connected = if (server) links.account else links.paired
                    Text((if (server) "Аккаунт" else "Компьютер") + if (connected) " · подключён" else "")
                    Row {
                        TextButton({ scan(server) }, enabled = !links.busy) { Text(if (connected) "Новый QR" else "Сканировать QR") }
                        if (connected) TextButton({ forget = server }, enabled = !links.busy) { Text("Отключить") }
                    }
                    HorizontalDivider()
                }
                Caption("Обмен при запуске и после чтения. При конфликте приоритет у сервера.", lines = 5)
                if (links.busy) LinearProgressIndicator()
                if (links.status.isNotEmpty()) Text(links.status, color = Link)
            }
        }
    }, confirmButton = {
        if (links.pending == null && (links.paired || links.account))
            TextButton(links::sync, enabled = !links.busy) { Text("Обновить") }
    }, dismissButton = { TextButton(dismiss) { Text("Закрыть") } })
    forget?.let { server -> AlertDialog(onDismissRequest = { forget = null },
        title = { Text(if (server) "Выйти из аккаунта?" else "Отключить ПК?") },
        text = { Text("Для повторного подключения понадобится QR.") },
        confirmButton = { TextButton({ forget = null; links.disconnect(server) }) { Text("Отключить") } },
        dismissButton = { TextButton({ forget = null }) { Text("Отмена") } }) }
}
