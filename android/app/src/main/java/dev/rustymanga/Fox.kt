package dev.rustymanga

import android.animation.ValueAnimator
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.*
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.*
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.semantics.*
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.delay

private fun outline(svg: String) = PathParser().parsePathString(svg).toPath()
private val tail = outline("M45 31 Q25 35 17 20 Q12 11 1 15 Q8 2 24 9 C34 13 28 24 46 20 Z")
private val tip = outline("M2 14 Q9 4 22 9 L17 11 L21 13 L14 13 L16 16 Q10 12 2 14")
private val back = outline("M32 32 Q31 17 53 20 Q69 23 73 14 L78 31 Q70 43 50 35 Q44 34 39 38 Z")
private val face = outline("M66 23 L64 3 Q72 6 76 12 L84 11 L91 2 L91 21 L98 25 Q94 34 81 34 L68 39 L70 32 L61 33 Z")
private val fur = outline("M68 9 L74 15 L69 20 Z M85 14 L89 7 L89 17 Z M77 17 L81 13 L80 21 Z M67 24 L78 26 L71 28 Z M72 30 L81 29 L75 33 Z")
private val legs = listOf(
    "M37 27 L45 31 L29 40 L14 41 Q12 38 21 37 Z M65 30 L75 29 L85 36 L97 37 Q100 41 94 41 L81 41 Z",
    "M37 27 L46 33 L30 39 L39 44 Q39 48 32 47 L20 39 Z M65 32 L75 28 L83 41 L91 44 Q91 47 83 46 Z",
    "M35 30 L43 27 L46 39 L57 44 Q57 48 50 47 L38 43 Z M67 28 L76 32 L60 42 L69 44 Q69 47 62 47 L51 43 Z",
    "M35 28 L42 30 L30 41 L23 42 Q21 39 27 38 Z M64 32 L75 29 L72 39 L81 39 Q84 43 77 43 L65 43 Z"
).map(::outline)
private val ink = Color(0xff102363)
private val snow = Color(0xfff5f7ff)
private val cobalt = Color(0xff446aff)

@Composable
fun RunningFox(label: String = tr(R.string.loading), modifier: Modifier = Modifier) {
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val pose = remember { mutableIntStateOf(0) }
    LaunchedEffect(lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            if (ValueAnimator.areAnimatorsEnabled()) {
                while (true) {
                    delay(115)
                    pose.intValue = (pose.intValue + 1) % 4
                }
            }
        }
    }
    Column(modifier.padding(12.dp).semantics(mergeDescendants = true) {
        progressBarRangeInfo = ProgressBarRangeInfo.Indeterminate
    }, horizontalAlignment = Alignment.CenterHorizontally) {
        Canvas(Modifier.size(88.dp, 48.dp)) {
            val i = pose.intValue
            scale(size.width / 102, size.height / 56, pivot = androidx.compose.ui.geometry.Offset.Zero) {
                translate(if (i == 0) 3f else 0f, if (i == 2) 6f else 2f) {
                    rotate((i - 2) * 4f, androidx.compose.ui.geometry.Offset(42f, 27f)) {
                        drawPath(tail, snow)
                        drawPath(tip, cobalt)
                    }
                    drawPath(legs[(i + 1) % 4], Color(0xff9cb1ff))
                    drawPath(back, snow)
                    drawPath(legs[i], snow)
                    drawPath(face, snow)
                    drawPath(fur, cobalt)
                    drawLine(ink, androidx.compose.ui.geometry.Offset(81f, 22f),
                        androidx.compose.ui.geometry.Offset(88f, 24f), 2.4f)
                    drawCircle(ink, 2.3f, androidx.compose.ui.geometry.Offset(96f, 26f))
                }
            }
        }
        Text(label, color = Muted, fontSize = 13.sp)
    }
}
