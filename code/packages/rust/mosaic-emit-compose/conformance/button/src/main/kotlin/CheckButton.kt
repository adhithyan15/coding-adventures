import androidx.compose.material.MissingButton
import androidx.compose.material.recordButton
import java.io.File
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

fun main() {
    val stories = Json.parseToJsonElement(File("Button.stories.json").readText())
        .jsonObject.getValue("stories").jsonArray
    val measurements = mapOf("sm" to (13 to 6), "md" to (14 to 8), "lg" to (18 to 12))
    val checked = mutableSetOf<String>()
    for (story in stories) {
        val name = story.jsonObject.getValue("name").jsonPrimitive.content
        val fixtures = story.jsonObject.getValue("fixtures").jsonObject
        val label = fixtures.getValue("label").jsonPrimitive.content
        val size = fixtures.getValue("size").jsonPrimitive.content
        val variant = fixtures.getValue("variant").jsonPrimitive.content
        val disabled = fixtures["disabled"]?.jsonPrimitive?.boolean ?: false
        val actions = mutableListOf<String>()
        val button = recordButton {
            Button(label, variant, size, disabled) { actions.add(it.mosaicName) }
        }

        val (font, padding) = measurements.getValue(size)
        check(button.role == "button" && button.accessibleName == label) { "$name lost its Button semantics" }
        check(button.label == label) { "$name lost its visible label" }
        check(button.identifier == "button") { "$name lost its platform identifier" }
        check(button.enabled == !disabled) { "$name lowered the wrong disabled state" }
        check(button.fontSize == font && button.padding == padding) { "$name lowered the wrong size" }
        check(button.opacity == if (disabled) 0.4f else 1f) { "$name lowered the wrong opacity" }
        check(button.activate() == !disabled) { "$name was not activated as expected" }
        check(actions == if (disabled) emptyList() else listOf("onClick")) { "$name dispatched incorrectly" }
        checked.add(name)
    }
    check(checked.containsAll(listOf("Primary", "Disabled", "Size sm", "Size md", "Size lg")))
    check(runCatching { recordButton {} }.exceptionOrNull() is MissingButton)
    println("Checked ${checked.size} generated Compose Button stories and a missing-control fault")
}
