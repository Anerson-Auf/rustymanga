package dev.rustymanga

import androidx.activity.compose.BackHandler
import androidx.activity.compose.LocalActivity
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.*
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.*

private val GroupShape = RoundedCornerShape(18.dp)
private val Rule = Color(0xff2b2e37)

@Composable
internal fun SettingsScreen(m: MangaModel, onSites: () -> Unit, onSync: () -> Unit, close: () -> Unit) {
    BackHandler(onBack = close)
    Column(Modifier.fillMaxSize(), horizontalAlignment = Alignment.CenterHorizontally) {
        Row(Modifier.widthIn(max = 580.dp).fillMaxWidth().padding(horizontal = 4.dp).heightIn(min = 56.dp),
            verticalAlignment = Alignment.CenterVertically) {
            Tool(tr(R.string.back), close) { Icon(Icons.AutoMirrored.Filled.ArrowBack, null) }
            Text(tr(R.string.settings), Modifier.weight(1f), fontSize = 23.sp, fontWeight = FontWeight.Bold)
        }
        Column(Modifier.widthIn(max = 580.dp).fillMaxWidth().verticalScroll(rememberScrollState())
            .padding(start = 16.dp, end = 16.dp, top = 6.dp, bottom = 24.dp)) {
            ModeCard(m.readingMode, m::setReadingMode)
            SettingsGroup(tr(R.string.reader_controls)) {
                PreferenceSwitch(Glyph.Volume, tr(R.string.volume_keys_help), m.volumeKeys) {
                    m.volumeKeys = it
                    m.library.toggle("volume", it)
                }
                Separator()
                PreferenceSwitch(Glyph.Spoilers, tr(R.string.hide_spoilers), m.spoilers) {
                    m.spoilers = it
                    m.library.toggle("spoilers", it)
                }
                Separator()
                GesturePicker(m.defaultGestures) { it?.let(m::chooseGestures) }
            }
            SettingsGroup(tr(R.string.app_preferences)) {
                LanguageRow()
                Separator()
                PreferenceLink(Glyph.Profile, tr(R.string.sign_in_to_sites), onSites)
                Separator()
                PreferenceLink(Glyph.Sync, tr(R.string.sync), onSync)
                Separator()
                PreferenceLink(Glyph.Download, tr(R.string.updates), { m.updates.check(true) }, m.updates.installed.versionName)
            }
            SettingsGroup(tr(R.string.network_storage)) {
                PreferenceSwitch(Glyph.Data, tr(R.string.data_saver), m.economy) {
                    m.economy = it
                    m.library.toggle("economy", it)
                    m.shelf?.let { shelf -> schedule(m.mangaApp, shelf) }
                }
                Separator()
                var clean by remember { mutableStateOf(m.library.enabled("clean")) }
                PreferenceSwitch(Glyph.Clean, tr(R.string.delete_finished_downloads), clean) {
                    clean = it
                    m.library.toggle("clean", it)
                }
            }
        }
    }
}

@Composable
private fun ModeCard(mode: ReadingMode, change: (ReadingMode) -> Unit) {
    Column(Modifier.fillMaxWidth().background(
        Brush.linearGradient(listOf(Color(0xff202a3f), Color(0xff1a1e27))), GroupShape)
        .border(1.dp, Color(0xff303b51), GroupShape).padding(14.dp)) {
        Text(tr(R.string.default_reading_mode), Modifier.semantics { heading() },
            fontSize = 16.sp, lineHeight = 21.sp, fontWeight = FontWeight.SemiBold)
        BoxWithConstraints(Modifier.padding(vertical = 12.dp).fillMaxWidth().selectableGroup()) {
            if (maxWidth < 232.dp * LocalDensity.current.fontScale) {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    ReadingMode.entries.forEach { option ->
                        ModeOption(option, mode, change, Modifier.fillMaxWidth(), stacked = true)
                    }
                }
            } else {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    ReadingMode.entries.forEach { option ->
                        ModeOption(option, mode, change, Modifier.weight(1f), stacked = false)
                    }
                }
            }
        }
        Text(tr(when (mode) {
            ReadingMode.Auto -> R.string.auto_mode_help
            ReadingMode.Pages -> R.string.pages_mode_help
            ReadingMode.Strip -> R.string.strip_mode_help
        }), color = Color(0xffbfcbe2), fontSize = 13.sp, lineHeight = 18.sp)
    }
}

@Composable
private fun ModeOption(option: ReadingMode, mode: ReadingMode, change: (ReadingMode) -> Unit, modifier: Modifier, stacked: Boolean) {
    val selected = option == mode
    val (glyph, name) = when (option) {
        ReadingMode.Auto -> Glyph.AutoMode to R.string.auto_mode
        ReadingMode.Pages -> Glyph.PageMode to R.string.pages
        ReadingMode.Strip -> Glyph.ScrollMode to R.string.scroll
    }
    val surface by animateColorAsState(if (selected) Color(0xff294578) else Color(0xff151923), tween(140))
    val ink = if (selected) Color.White else Muted
    Box(modifier.clip(Shape).background(surface)
        .border(1.dp, if (selected) Link else Color.Transparent, Shape)
        .selectable(selected, role = Role.RadioButton) { change(option) }
        .testTag("mode-${option.name}"), contentAlignment = Alignment.Center) {
        if (stacked) {
            Row(Modifier.fillMaxWidth().heightIn(min = 48.dp).padding(horizontal = 12.dp, vertical = 6.dp),
                verticalAlignment = Alignment.CenterVertically) {
                Symbol(glyph, ink)
                Text(tr(name), Modifier.weight(1f).padding(horizontal = 10.dp), fontSize = 15.sp,
                    fontWeight = FontWeight.SemiBold, color = ink)
                if (selected) Icon(Icons.Default.Check, null, tint = Link)
            }
        } else {
            Column(Modifier.padding(vertical = 10.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                Symbol(glyph, ink)
                Spacer(Modifier.height(6.dp))
                Text(tr(name), fontSize = 13.sp, lineHeight = 17.sp, color = ink, fontWeight = FontWeight.SemiBold)
            }
            if (selected) Icon(Icons.Default.Check, null, Modifier.align(Alignment.TopEnd)
                .padding(5.dp).size(14.dp).background(Link, CircleShape).padding(1.dp), tint = Bg)
        }
    }
}

@Composable
private fun SettingsGroup(title: String, content: @Composable ColumnScope.() -> Unit) {
    Text(title, Modifier.padding(start = 4.dp, top = 18.dp, bottom = 8.dp).semantics { heading() },
        fontWeight = FontWeight.SemiBold, fontSize = 14.sp, color = Link)
    Column(Modifier.fillMaxWidth().clip(GroupShape).background(Panel), content = content)
}

@Composable
private fun Separator() = HorizontalDivider(Modifier.padding(start = 50.dp), thickness = 0.5.dp, color = Rule)

@Composable
private fun PreferenceRow(glyph: Glyph, label: String, modifier: Modifier, trailing: @Composable () -> Unit) {
    Row(modifier.fillMaxWidth().heightIn(min = 51.dp).padding(horizontal = 14.dp, vertical = 9.dp),
        verticalAlignment = Alignment.CenterVertically) {
        Symbol(glyph, Muted)
        Text(label, Modifier.padding(start = 13.dp, end = 8.dp).weight(1f), fontSize = 15.sp, lineHeight = 20.sp)
        trailing()
    }
}

@Composable
private fun PreferenceLink(glyph: Glyph, label: String, click: () -> Unit, detail: String? = null) {
    PreferenceRow(glyph, label, Modifier.clickable(role = Role.Button, onClick = click)) {
        if (detail != null) Text(detail, color = Muted, fontSize = 14.sp)
        Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, null, Modifier.size(21.dp), tint = Muted)
    }
}

@Composable
private fun PreferenceSwitch(glyph: Glyph, label: String, checked: Boolean, change: (Boolean) -> Unit) {
    PreferenceRow(glyph, label, Modifier.toggleable(checked, role = Role.Switch, onValueChange = change)) {
        val travel by animateFloatAsState(if (checked) 16f else 0f, tween(140))
        val track by animateColorAsState(if (checked) Accent else Color(0xff474c5a), tween(140))
        Box(Modifier.size(42.dp, 26.dp).background(track, CircleShape).padding(3.dp)) {
            Box(Modifier.offset(x = travel.dp).size(20.dp).background(Color.White, CircleShape))
        }
    }
}

@Composable
internal fun GesturePicker(selected: GestureMode?, appDefault: GestureMode? = null, choose: (GestureMode?) -> Unit) {
    var expanded by rememberSaveable { mutableStateOf(false) }
    val perTitle = appDefault != null
    val inset = if (perTitle) 10.dp else 50.dp
    Row(Modifier.fillMaxWidth().clip(Shape).background(if (perTitle) Bg else Color.Transparent)
        .clickable(role = Role.Button) { expanded = !expanded }
        .heightIn(min = 51.dp).padding(horizontal = if (perTitle) 10.dp else 14.dp, vertical = 9.dp),
        verticalAlignment = Alignment.CenterVertically) {
        if (!perTitle) {
            Symbol(Glyph.Touch, Muted)
            Spacer(Modifier.width(13.dp))
        }
        Column(Modifier.weight(1f).padding(end = 6.dp)) {
            Text(tr(R.string.gesture_controls), fontSize = 15.sp, lineHeight = 20.sp)
            if (!expanded) {
                val label = selected?.let { tr(it.label) }
                    ?: tr(R.string.inherited_gestures, tr(requireNotNull(appDefault).label))
                Text(label, fontSize = 13.sp, lineHeight = 18.sp, color = Link)
            }
        }
        Icon(if (expanded) Icons.Default.KeyboardArrowUp else Icons.Default.KeyboardArrowDown, null, tint = Muted)
    }
    if (expanded) {
        BackHandler { expanded = false }
        Column(Modifier.selectableGroup().background(Bg.copy(alpha = .4f))) {
            val choices = if (perTitle) listOf(null) + GestureMode.entries else GestureMode.entries
            choices.forEach { option ->
                val active = option == selected
                Row(Modifier.fillMaxWidth().selectable(active, role = Role.RadioButton) {
                    expanded = false
                    choose(option)
                }.heightIn(min = 54.dp).padding(start = inset, end = 14.dp, top = 9.dp, bottom = 9.dp),
                    verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f).padding(end = 8.dp)) {
                        Text(tr(option?.label ?: R.string.follow_app), fontSize = 15.sp, lineHeight = 19.sp,
                            color = if (active) Link else TextMain, fontWeight = FontWeight.Medium)
                        Text(tr(option?.hint ?: requireNotNull(appDefault).label),
                            color = Muted, fontSize = 13.sp, lineHeight = 18.sp)
                    }
                    if (active) Icon(Icons.Default.Check, null, tint = Link)
                }
            }
        }
    }
}

@Composable
private fun LanguageRow() {
    val activity = LocalActivity.current as? MainActivity ?: return
    var selected by remember(activity) { mutableStateOf(Languages.selected(activity)) }
    var expanded by remember { mutableStateOf(false) }
    val options = mapOf("" to tr(R.string.system_default), "en" to "English", "ru" to "Русский")
    PreferenceRow(Glyph.Language, tr(R.string.language),
        Modifier.testTag("language").clickable(role = Role.Button) { expanded = !expanded }) {
        if (!expanded) Text(options.getValue(selected), Modifier.widthIn(max = 130.dp), color = Link,
            textAlign = androidx.compose.ui.text.style.TextAlign.End, fontSize = 14.sp)
        Icon(if (expanded) Icons.Default.KeyboardArrowUp else Icons.Default.KeyboardArrowDown,
            null, Modifier.size(21.dp), tint = Muted)
    }
    if (expanded) {
        BackHandler { expanded = false }
        Column(Modifier.selectableGroup().background(Bg.copy(alpha = .4f))) {
            options.forEach { (tag, label) ->
                Row(Modifier.fillMaxWidth().selectable(selected == tag, role = Role.RadioButton) {
                    expanded = false
                    selected = tag
                    Languages.select(activity, tag)
                }.heightIn(min = 48.dp).padding(start = 50.dp, end = 14.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(label, Modifier.weight(1f), fontSize = 15.sp, color = if (selected == tag) Link else TextMain)
                    if (selected == tag) Icon(Icons.Default.Check, null, tint = Link)
                }
            }
        }
    }
}
