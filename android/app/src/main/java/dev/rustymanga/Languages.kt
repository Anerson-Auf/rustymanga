package dev.rustymanga

import android.app.LocaleManager
import android.content.Context
import android.content.res.Configuration
import android.content.res.Resources
import android.os.Build
import android.os.LocaleList
import androidx.activity.compose.LocalActivity
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import java.util.Locale

internal object Languages {
    @Volatile lateinit var resources: Resources
        private set

    private fun prefs(context: Context) = context.getSharedPreferences("language", Context.MODE_PRIVATE)

    fun selected(context: Context): String = if (Build.VERSION.SDK_INT >= 33) {
        context.getSystemService(LocaleManager::class.java)?.applicationLocales?.let { if (it.isEmpty) "" else it[0]?.language }.orEmpty()
    } else prefs(context).getString("locale", "").orEmpty()

    fun forActivity(base: Context): Context {
        if (Build.VERSION.SDK_INT >= 33) return base
        val tag = selected(base)
        if (tag.isEmpty()) return base
        val config = Configuration(base.resources.configuration)
        config.setLocale(Locale.forLanguageTag(tag))
        return base.createConfigurationContext(config)
    }

    fun refresh(app: Context) {
        resources = forActivity(app).resources
    }

    fun select(activity: MainActivity, tag: String) {
        if (tag == selected(activity)) return
        if (Build.VERSION.SDK_INT >= 33) {
            activity.getSystemService(LocaleManager::class.java)?.applicationLocales = LocaleList.forLanguageTags(tag)
        } else {
            prefs(activity).edit().putString("locale", tag).apply()
            refresh(activity.application)
            activity.recreate()
        }
    }
}

internal fun tr(@StringRes id: Int) = Languages.resources.getString(id)
internal fun tr(@StringRes id: Int, vararg args: Any?) = Languages.resources.getString(id, *args)

@Composable
internal fun LanguagePicker() {
    val activity = LocalActivity.current as? MainActivity ?: return
    val options = remember { mapOf("en" to "English", "ru" to "Русский") }
    var selected by remember(activity) { mutableStateOf(Languages.selected(activity)) }
    Column {
        Text(tr(R.string.language), style = MaterialTheme.typography.labelMedium, color = Muted)
        Picker(tr(R.string.system_default), options[selected], options.values.toList(),
            Modifier.fillMaxWidth().testTag("language")) { label ->
            selected = options.entries.firstOrNull { it.value == label }?.key.orEmpty()
            Languages.select(activity, selected)
        }
    }
}

internal fun libraryLabel(value: String) = when (value) {
    "Все" -> tr(R.string.all)
    "История" -> tr(R.string.history)
    "Избранное" -> tr(R.string.favorites)
    "Закладки" -> tr(R.string.bookmarks)
    "Загрузки" -> tr(R.string.downloads)
    "Подписки" -> tr(R.string.following)
    "Без статуса" -> tr(R.string.no_status)
    "Читаю" -> tr(R.string.reading)
    "В планах" -> tr(R.string.plan_to_read)
    "Прочитано" -> tr(R.string.status_completed)
    "Отложено" -> tr(R.string.on_hold)
    "Брошено" -> tr(R.string.dropped)
    else -> value
}

internal fun kindLabel(value: String) = when (value) {
    "Манга" -> tr(R.string.manga)
    "Манхва" -> tr(R.string.manhwa)
    "Маньхуа" -> tr(R.string.manhua)
    "Новелла" -> tr(R.string.novel)
    else -> value
}

internal fun creditLabel(value: String) = when (value) {
    "Автор" -> tr(R.string.author)
    "Художник" -> tr(R.string.artist)
    "Автор и художник" -> tr(R.string.author_artist)
    "Издатель" -> tr(R.string.publisher)
    "Перевод" -> tr(R.string.translation_team)
    else -> value
}

private fun sourceLabel(value: String) = when (value) {
    "Ещё нет запросов" -> tr(R.string.no_requests)
    "Ошибка сети" -> tr(R.string.network_error)
    "Нужен вход" -> tr(R.string.login_required)
    "Платный доступ" -> tr(R.string.paid_access)
    "Доступ ограничен" -> tr(R.string.restricted)
    "Страница не найдена" -> tr(R.string.not_found)
    "Лимит запросов" -> tr(R.string.rate_limit)
    "Региональное ограничение" -> tr(R.string.region)
    "Сайт не отвечает" -> tr(R.string.site_down)
    "Есть связь" -> tr(R.string.connected)
    "Ошибка ответа" -> tr(R.string.response_error)
    "Есть связь через профиль" -> tr(R.string.connected_profile)
    "Сайт требует проверку в профиле" -> tr(R.string.profile_verification)
    else -> value
}

internal fun networkLabel(value: String): String {
    val separator = " · пауза "
    val label = sourceLabel(value.substringBefore(separator))
    val seconds = value.substringAfter(separator, "").removeSuffix(" с").toIntOrNull() ?: return label
    return tr(R.string.retry_seconds, label, seconds)
}
