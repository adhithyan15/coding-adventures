package androidx.compose.foundation

import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.Dp

@RequiresOptIn
annotation class ExperimentalFoundationApi

class BasicTooltipBox
fun rememberBasicTooltipState(): Unit = Unit
fun Modifier.background(color: Color): Modifier = this
fun Modifier.border(width: Dp, color: Color, shape: RoundedCornerShape): Modifier = this
fun Modifier.focusable(): Modifier = this
