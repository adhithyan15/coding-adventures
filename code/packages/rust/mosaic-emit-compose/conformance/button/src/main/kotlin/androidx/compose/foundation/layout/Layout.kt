package androidx.compose.foundation.layout

import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.Dp

class Box
class Column
class Row
class Spacer
object Arrangement
interface RowScope

fun Modifier.padding(value: Dp): Modifier = copy(padding = value.value)
fun Modifier.fillMaxSize(): Modifier = this
fun Modifier.fillMaxWidth(): Modifier = this
fun Modifier.fillMaxHeight(): Modifier = this
fun Modifier.height(value: Dp): Modifier = this
fun Modifier.heightIn(value: Dp): Modifier = this
fun Modifier.width(value: Dp): Modifier = this
fun Modifier.widthIn(value: Dp): Modifier = this
