package dev.rustymanga

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.*
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.triStateToggleable
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.*
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.*
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import uniffi.rustymanga_mobile.CatalogChoice
import uniffi.rustymanga_mobile.CatalogTerm

private val choiceSaver = listSaver<List<CatalogChoice>, Any>(
    save = { choices -> choices.flatMap { listOf(it.term.name, it.term.tag, it.excluded) } },
    restore = { it.chunked(3).map { (name, tag, excluded) ->
        CatalogChoice(CatalogTerm(name as String, tag as Boolean), excluded as Boolean)
    } }
)

private val Minus = Color(0xffff9c93)

private fun List<CatalogChoice>.cycle(term: CatalogTerm): List<CatalogChoice> {
    val old = firstOrNull { it.term == term } ?: return this + CatalogChoice(term, false)
    return if (old.excluded) this - old else map { if (it == old) it.copy(excluded = true) else it }
}

@Composable
fun SelectedTerms(choices: List<CatalogChoice>, remove: (CatalogChoice) -> Unit) {
    LazyRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        items(choices) { choice ->
            val term = choice.term
            val color = if (choice.excluded) Minus else Link
            val prefix = if (choice.excluded) "−" else "✓"
            val kind = if (term.tag) tr(R.string.tag) else tr(R.string.genre)
            InputChip(true, { remove(choice) }, {
                Text("$prefix ${term.name}", Modifier.widthIn(max = 190.dp), color, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }, trailingIcon = { Icon(Icons.Default.Close, tr(R.string.remove_term, kind, term.name), Modifier.size(16.dp)) },
                colors = InputChipDefaults.inputChipColors(selectedContainerColor = color.copy(alpha = .14f)))
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun BookTerms(label: String, names: List<String>, choices: List<CatalogChoice>, tag: Boolean, pick: (CatalogTerm) -> Unit) {
    if (names.isEmpty()) return
    var expanded by rememberSaveable { mutableStateOf(false) }
    val sorted = remember(names, choices, tag) {
        val selected = choices.filter { it.term.tag == tag && !it.excluded }.map { it.term.name }
        names.distinct().sortedByDescending { name -> selected.any { name.equals(it, true) } }
    }
    val visible = if (expanded) sorted else sorted.take(3)
    FlowRow(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        Text(label, Modifier.align(Alignment.CenterVertically), color = Muted, fontSize = 13.sp)
        visible.forEach { name ->
            val term = CatalogTerm(name, tag)
            val match = choices.any { it.term == term && !it.excluded }
            Text(name, Modifier.align(Alignment.CenterVertically).clip(Shape).background(if (match) Color(0xff23365a) else Panel)
                .clickable(onClickLabel = tr(R.string.find_similar_titles)) { pick(term) }.padding(horizontal = 8.dp, vertical = 9.dp),
                color = if (match) Link else TextMain, lineHeight = 17.sp, fontSize = 13.sp)
        }
        if (sorted.size > 3) Text(if (expanded) tr(R.string.show_less) else "+${sorted.size - 3}",
            Modifier.align(Alignment.CenterVertically).clip(Shape).clickable { expanded = !expanded }.padding(9.dp), color = Link, fontSize = 13.sp)
    }
}

@Composable
fun Filters(m: MangaModel, close: () -> Unit) {
    var order by rememberSaveable { mutableIntStateOf(m.sort) }
    var hideRead by rememberSaveable { mutableStateOf(m.hideRead) }
    var hidden by rememberSaveable { mutableStateOf(m.hidden) }
    var choices by rememberSaveable(stateSaver = choiceSaver) { mutableStateOf(m.choices) }
    var tab by rememberSaveable { mutableIntStateOf(if (choices.firstOrNull()?.term?.tag == true) 1 else 0) }
    LaunchedEffect(m) { m.loadTerms() }
    Dialog(onDismissRequest = close, properties = DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        val typing = WindowInsets.ime.getBottom(LocalDensity.current) > 0
        Surface(Modifier.windowInsetsPadding(WindowInsets.safeDrawing).padding(if (typing) 4.dp else 12.dp).widthIn(max = 520.dp).fillMaxWidth().heightIn(max = 680.dp)
            .fillMaxHeight(.94f), shape = MaterialTheme.shapes.extraLarge, color = Bg) {
            Column(Modifier.padding(horizontal = 14.dp, vertical = 6.dp)) {
                val focus = LocalFocusManager.current
                if (!typing) Row(verticalAlignment = Alignment.CenterVertically) {
                    Heading(tr(R.string.filters), Modifier.weight(1f))
                    Tool(tr(R.string.close_filters), close) { Icon(Icons.Default.Close, null) }
                }
                if (!typing) Row(Modifier.fillMaxWidth().clip(Shape).background(Panel).padding(3.dp)) {
                    listOf(tr(R.string.genres), tr(R.string.tags), tr(R.string.general)).forEachIndexed { index, label ->
                        val count = if (index == 2) 0 else choices.count { it.term.tag == (index == 1) }
                        val active = tab == index
                        Box(Modifier.weight(1f).clip(Shape).background(if (active) Color(0xff23365a) else Panel)
                            .selectable(active, role = Role.Tab) { focus.clearFocus(); tab = index }
                            .heightIn(min = 42.dp), contentAlignment = Alignment.Center) {
                            Text(if (count == 0) label else "$label · $count", fontSize = 14.sp,
                                color = if (active) Link else Muted, fontWeight = if (active) FontWeight.Bold else FontWeight.Normal)
                        }
                    }
                }
                if (tab == 2) Column(Modifier.weight(1f).verticalScroll(rememberScrollState())) {
                    orders.forEachIndexed { index, label ->
                        Row(Modifier.fillMaxWidth().selectable(order == index, role = Role.RadioButton) { order = index }
                            .heightIn(min = 46.dp), verticalAlignment = Alignment.CenterVertically) {
                            RadioButton(order == index, null, Modifier.padding(horizontal = 12.dp))
                            Text(label)
                        }
                    }
                    Toggle(tr(R.string.hide_completed_titles), hideRead) { hideRead = it }
                    Caption(tr(R.string.hide_formats))
                    listOf("Манга","Манхва","Маньхуа","Новелла").forEach { label ->
                        Toggle(kindLabel(label), label in hidden) { hidden = if (it) hidden + label else hidden - label }
                    }
                } else Box(Modifier.weight(1f)) {
                    key(tab) {
                        TermList(tab == 1, m.catalogTerms, m.loadingTerms, m::loadTerms, choices, typing) {
                            choices = choices.cycle(it)
                            focus.clearFocus()
                        }
                    }
                }
                HorizontalDivider()
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically) {
                    TextButton({ order = 0; hidden = emptyList(); choices = emptyList(); hideRead = false }) {
                        Text(tr(R.string.reset))
                    }
                    Button({
                        m.hideRead = hideRead
                        m.library.toggle("hideRead", hideRead)
                        m.hidden = hidden
                        m.sort = order
                        m.choices = choices
                        close()
                        m.search()
                    }, contentPadding = PaddingValues(horizontal = 16.dp)) {
                        Text(if (choices.isEmpty()) tr(R.string.apply) else tr(R.string.apply_count, choices.size))
                    }
                }
            }
        }
    }
}

private fun String.searchKey() = lowercase().replace('ё', 'е').filterNot(Char::isWhitespace)

@Composable
private fun TermList(tags: Boolean, all: List<CatalogTerm>?, loading: Boolean, retry: () -> Unit,
                     choices: List<CatalogChoice>, typing: Boolean, cycle: (CatalogTerm) -> Unit) {
    if (loading || all == null) {
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { RunningFox() }
        return
    }
    if (all.isEmpty()) {
        Retry(tr(R.string.could_not_load_the_list), retry)
        return
    }
    var query by rememberSaveable { mutableStateOf("") }
    val selected = remember(choices) { choices.associate { it.term to it.excluded } }
    val initial = remember { selected.keys }
    val filtered = remember(query, all, tags) {
        val text = query.searchKey()
        all.filter { it.tag == tags && it.name.searchKey().contains(text) }
            .sortedByDescending { it in initial }
    }
    Column(Modifier.fillMaxSize()) {
        Row(Modifier.padding(top = 10.dp).fillMaxWidth().clip(Shape).background(Panel).heightIn(min = 46.dp),
            verticalAlignment = Alignment.CenterVertically) {
            Icon(Icons.Default.Search, null, Modifier.padding(horizontal = 10.dp), tint = Muted)
            BasicTextField(query, { query = it }, Modifier.weight(1f), singleLine = true,
                textStyle = MaterialTheme.typography.bodyLarge.copy(color = TextMain), cursorBrush = SolidColor(Link),
                decorationBox = { inner ->
                    Box { if (query.isEmpty()) Text(if (tags) tr(R.string.find_a_tag) else tr(R.string.find_a_genre), color = Muted); inner() }
                })
            if (query.isNotEmpty()) Tool(tr(R.string.clear_filter_search), { query = "" }) { Icon(Icons.Default.Close, null) }
        }
        if (!typing) Caption(tr(R.string.filter_help), Modifier.padding(vertical = 8.dp), 2)
        if (filtered.isEmpty()) Caption(tr(R.string.no_results))
        val grid = rememberLazyGridState()
        LaunchedEffect(query) { if (filtered.isNotEmpty()) grid.scrollToItem(0) }
        LazyVerticalGrid(GridCells.Adaptive(130.dp), state = grid, horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalArrangement = Arrangement.spacedBy(3.dp)) {
            items(filtered, key = { it.name }) { term ->
                val excluded = selected[term]
                val state = when (excluded) {
                    null -> ToggleableState.Off
                    false -> ToggleableState.On
                    true -> ToggleableState.Indeterminate
                }
                val color = if (excluded == true) Minus else Link
                Row(Modifier.fillMaxWidth().clip(Shape)
                    .background(if (excluded == null) Color.Transparent else color.copy(alpha = .12f))
                    .semantics { stateDescription = when (excluded) { null -> tr(R.string.no_filter); false -> tr(R.string.included); true -> tr(R.string.excluded) } }
                    .triStateToggleable(state, role = Role.Checkbox) { cycle(term) }
                    .heightIn(min = 48.dp).padding(horizontal = 6.dp, vertical = 6.dp),
                    verticalAlignment = Alignment.CenterVertically) {
                    TriStateCheckbox(state, null, colors = CheckboxDefaults.colors(checkedColor = color, uncheckedColor = Muted, checkmarkColor = Bg))
                    Text(term.name, Modifier.padding(start = 7.dp), color = if (excluded == null) TextMain else color,
                        fontSize = 14.sp, lineHeight = 18.sp)
                }
            }
        }
    }
}
