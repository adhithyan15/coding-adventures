package androidx.compose.ui.unit

data class Dp(val value: Int)
data class TextUnit(val value: Int)
class IntOffset
class IntRect
class IntSize
enum class LayoutDirection { Ltr, Rtl }

val Int.dp: Dp get() = Dp(this)
val Int.sp: TextUnit get() = TextUnit(this)
val Int.em: TextUnit get() = TextUnit(this)
