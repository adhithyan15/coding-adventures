package androidx.compose.ui.draw

import androidx.compose.ui.Modifier
import androidx.compose.foundation.shape.RoundedCornerShape

fun Modifier.clip(shape: RoundedCornerShape): Modifier = this
fun Modifier.alpha(value: Float): Modifier = copy(opacity = value)
