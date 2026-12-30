package androidx.compose.ui.semantics

import androidx.compose.ui.Modifier

class SemanticsReceiver {
    internal var description: String = ""
}

var SemanticsReceiver.contentDescription: String
    get() = description
    set(value) { description = value }

fun Modifier.semantics(block: SemanticsReceiver.() -> Unit): Modifier {
    val semantics = SemanticsReceiver().apply(block)
    return copy(accessibleName = semantics.contentDescription)
}
