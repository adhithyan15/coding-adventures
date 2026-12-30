package androidx.compose.material

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.TextUnit

// The generated file imports these names unconditionally. Only Button and
// Text participate in this headless test surface.
class Checkbox
class RadioButton
class Slider
class Surface
class TextField

data class ButtonColors(val background: Color, val disabledBackground: Color)

object ButtonDefaults {
    fun buttonColors(backgroundColor: Color, disabledBackgroundColor: Color): ButtonColors =
        ButtonColors(backgroundColor, disabledBackgroundColor)
}

data class RecordedButton(
    val label: String,
    val accessibleName: String,
    val enabled: Boolean,
    val identifier: String?,
    val padding: Int?,
    val opacity: Float,
    val fontSize: Int,
    private val action: () -> Unit,
) {
    val role = "button"

    fun activate(): Boolean {
        if (!enabled) return false
        action()
        return true
    }
}

class MissingButton : IllegalStateException("Compose did not mount a platform Button")

private data class RecordedText(val label: String, val fontSize: Int)

private class Composition {
    var button: RecordedButton? = null
    var text: RecordedText? = null
}

private val activeComposition = ThreadLocal<Composition>()

fun recordButton(render: () -> Unit): RecordedButton {
    check(activeComposition.get() == null) { "The fake does not nest capture sessions" }
    val capture = Composition()
    activeComposition.set(capture)
    try {
        render()
        return capture.button ?: throw MissingButton()
    } finally {
        activeComposition.remove()
    }
}

@Composable
fun Button(
    onClick: () -> Unit,
    enabled: Boolean,
    colors: ButtonColors,
    elevation: Nothing?,
    modifier: Modifier,
    content: @Composable () -> Unit,
) {
    val capture = checkNotNull(activeComposition.get())
    check(capture.button == null) { "Expected exactly one platform Button" }
    capture.text = null
    content()
    val label = checkNotNull(capture.text) { "Expected a platform Text label" }
    capture.button = RecordedButton(
        label.label, modifier.accessibleName ?: label.label, enabled, modifier.identifier,
        modifier.padding, modifier.opacity,
        label.fontSize, onClick,
    )
}

@Composable
fun Text(text: String, color: Color, fontSize: TextUnit, fontWeight: FontWeight) {
    checkNotNull(activeComposition.get()).text = RecordedText(text, fontSize.value)
}
