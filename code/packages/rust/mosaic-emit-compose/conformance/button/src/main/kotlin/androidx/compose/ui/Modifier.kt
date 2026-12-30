package androidx.compose.ui

class Alignment

open class Modifier(
    val accessibleName: String? = null,
    val identifier: String? = null,
    val padding: Int? = null,
    val opacity: Float = 1f,
) {
    companion object : Modifier()

    fun copy(
        accessibleName: String? = this.accessibleName,
        identifier: String? = this.identifier,
        padding: Int? = this.padding,
        opacity: Float = this.opacity,
    ): Modifier = Modifier(accessibleName, identifier, padding, opacity)
}
