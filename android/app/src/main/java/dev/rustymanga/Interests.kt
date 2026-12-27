package dev.rustymanga

import androidx.compose.foundation.*
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.grid.*
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Star
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.*
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.*
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.*
import kotlinx.coroutines.*
import uniffi.rustymanga_mobile.*

private val Gold = Color(0xffffc582)

@Composable
internal fun ScoreButton(score: Int?, rate: (Int?) -> Unit) {
    var open by rememberSaveable { mutableStateOf(false) }
    val label = score?.let { tr(R.string.star_rating, it) } ?: tr(R.string.score_action)
    TextButton({ open = true }, Modifier.semantics { contentDescription = label },
        contentPadding = PaddingValues(horizontal = 8.dp)) {
        Icon(Icons.Default.Star, null, tint = if (score == null) Muted else Gold, modifier = Modifier.size(19.dp))
        Spacer(Modifier.width(6.dp))
        Text(if (score == null) label else "$score / 10", color = if (score == null) Link else Gold)
    }
    if (!open) return
    AlertDialog(onDismissRequest = { open = false }, containerColor = Panel,
        title = { Heading(tr(R.string.score_title)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                for (start in listOf(1, 6)) Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    for (n in start until start + 5) {
                        val active = n == score
                        Box(Modifier.weight(1f).heightIn(min = 48.dp).clip(Shape)
                            .background(if (active) Gold else Bg)
                            .semantics { selected = active; contentDescription = tr(R.string.star_rating, n) }
                            .clickable(role = Role.Button) { open = false; if (!active) rate(n) },
                            contentAlignment = Alignment.Center) {
                            Text(n.toString(), color = if (active) Bg else TextMain, fontWeight = FontWeight.Bold)
                        }
                    }
                }
            }
        },
        dismissButton = {
            if (score != null) TextButton({ open = false; rate(null) }) { Text(tr(R.string.score_clear)) }
        },
        confirmButton = { TextButton({ open = false }) { Text(tr(R.string.cancel)) } })
}

internal class InterestState {
    var profile by mutableStateOf<InterestProfile?>(null)
        private set
    var items by mutableStateOf<List<Recommendation>>(emptyList())
        private set
    var checked by mutableStateOf<Shelf?>(null)
        private set
    var loading by mutableStateOf(false)
        private set
    var failed by mutableStateOf(false)
        private set
    var revision by mutableIntStateOf(0)
        private set
    private var cached: Recommendations? = null
    private var ratings = emptyMap<String, Int>()

    fun refresh() {
        cached = null
        revision++
    }

    suspend fun load(core: Mobile, shelf: Shelf) {
        loading = true
        failed = false
        try {
            val stats = withContext(Dispatchers.Default) { core.interests() }
            val scores = shelf.works.mapNotNull { w -> w.score?.let { w.title.key to it } }.toMap()
            if (stats != profile || ratings != scores) {
                cached = null
                items = emptyList()
            }
            profile = stats
            ratings = scores
            if (!stats.canSuggest) {
                checked = shelf
                return
            }
            val batch = cached ?: core.recommendations().also { cached = it }
            val visible = withContext(Dispatchers.Default) {
                val allowed = core.unreadInterests(batch.items.map { it.title })
                batch.items.filterIndexed { index, _ -> allowed[index] }
            }
            items = visible
            checked = shelf
            failed = batch.failed
        } catch (_: Exception) {
            currentCoroutineContext().ensureActive()
            items = emptyList()
            failed = true
            checked = shelf
        } finally {
            loading = false
        }
    }
}

@Composable
private fun Affinities(profile: InterestProfile) {
    var tags by rememberSaveable { mutableStateOf(profile.genres.isEmpty()) }
    var limit by rememberSaveable { mutableIntStateOf(3) }
    val showTags = profile.genres.isEmpty() || (tags && profile.tags.isNotEmpty())
    val entries = if (showTags) profile.tags else profile.genres
    Column(Modifier.fillMaxWidth().clip(Shape).background(Panel).padding(horizontal = 14.dp, vertical = 10.dp)) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Text(tr(R.string.interest_count, profile.rated), Modifier.weight(1f), fontWeight = FontWeight.Bold)
            Text(tr(R.string.interest_mean, profile.average), color = Gold, fontSize = 14.sp)
        }
        if (entries.isEmpty()) return@Column
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (profile.genres.isNotEmpty()) FilterChip(!showTags, { tags = false; limit = 3 }, { Text(tr(R.string.genres)) })
            if (profile.tags.isNotEmpty()) FilterChip(showTags, { tags = true; limit = 3 }, { Text(tr(R.string.tags)) })
        }
        Caption(tr(R.string.interest_columns), Modifier.align(Alignment.End), lines = 2)
        for (stat in entries.take(limit)) {
            Row(Modifier.padding(vertical = 5.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(stat.name, Modifier.weight(1f).padding(end = 8.dp), maxLines = 2, overflow = TextOverflow.Ellipsis)
                Text(tr(R.string.interest_score, stat.count, stat.liked, stat.average), fontSize = 14.sp,
                    color = if (stat.liked > 0) Link else Muted)
            }
        }
        if (entries.size > 3) Row(Modifier.align(Alignment.CenterHorizontally)) {
            if (limit > 3) TextButton({ limit = 3 }) { Text(tr(R.string.show_less)) }
            if (limit < entries.size) TextButton({ limit += 10 }) { Text(tr(R.string.show_more)) }
        }
    }
}

internal fun LazyGridScope.interestGrid(state: InterestState, shelf: Shelf, query: String, open: (Title) -> Unit) {
    val profile = state.profile
    val full: LazyGridItemSpanScope.() -> GridItemSpan = { GridItemSpan(maxLineSpan) }
    val fresh = state.checked == shelf
    if (profile != null && profile.rated > 0) {
        item(span = full) { Affinities(profile) }
        val missing = shelf.works.filter { it.needsRatingTerms }
        if (missing.isNotEmpty()) item(span = full) {
            Column {
                Caption(tr(R.string.interest_pending), lines = 3)
                androidx.compose.foundation.lazy.LazyRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    items(missing.size) { i ->
                        val w = missing[i]
                        AssistChip({ open(w.title) }, {
                            Text(w.title.name, Modifier.widthIn(max = 200.dp), maxLines = 1, overflow = TextOverflow.Ellipsis)
                        })
                    }
                }
            }
        }
    }
    if (state.failed) item(span = full) {
        if (state.items.isEmpty()) Retry(tr(R.string.recommendations_failed), state::refresh)
        else Row(verticalAlignment = Alignment.CenterVertically) {
            Caption(tr(R.string.interest_partial), Modifier.weight(1f), lines = 2)
            Tool(tr(R.string.retry), state::refresh) { Icon(Icons.Default.Refresh, null) }
        }
    }
    if (profile?.rated == 0) {
        item(span = full) { Caption(tr(R.string.interest_none), lines = 5) }
        return
    }
    if (profile != null && !profile.canSuggest) {
        if (shelf.works.none { it.needsRatingTerms && (it.score ?: 0) >= 8 }) item(span = full) {
            Caption(tr(R.string.interest_threshold), lines = 4)
        }
        return
    }
    if (profile == null && state.failed) return
    item(span = full) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Heading(tr(R.string.interest_new), Modifier.weight(1f))
            if (!state.loading && !state.failed) Tool(tr(R.string.refresh), state::refresh) { Icon(Icons.Default.Refresh, null) }
        }
    }
    if (state.loading || !fresh) item(span = full) { RunningFox(tr(R.string.loading)) }
    if (!fresh) return
    val matches = state.items.filter { rec -> query.isEmpty() || rec.title.names().any { it.contains(query, true) } }
    if (matches.isEmpty() && !state.loading && !state.failed) item(span = full) {
        Caption(tr(if (query.isEmpty()) R.string.interest_empty else R.string.no_matches), lines = 4)
    }
    items(matches, key = { "interest:" + it.title.key }) { rec ->
        Column {
            Tile(rec.title) { open(rec.title) }
            Caption(rec.reasons.joinToString(" · ") { if (it.tag) "#${it.name}" else it.name }, lines = 3)
        }
    }
}
