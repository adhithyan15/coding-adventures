package codingadventures.unixhistory

import com.codingadventures.jsonvalue.JsonArray
import com.codingadventures.jsonvalue.JsonBool
import com.codingadventures.jsonvalue.JsonNull
import com.codingadventures.jsonvalue.JsonNumber
import com.codingadventures.jsonvalue.JsonObject
import com.codingadventures.jsonvalue.JsonString
import com.codingadventures.jsonvalue.JsonValue
import com.codingadventures.jsonvalue.JsonValues
import java.nio.file.Files
import java.nio.file.Path

/**
 * A read-only cursor over a JSON fixture decoded by the in-repo json-value
 * package, so the tests need no third-party JSON library.
 *
 * A missing key or out-of-range index yields an "absent" node (value == null)
 * whose scalar accessors return neutral defaults, so chained `path(...)` calls
 * never fail midway. Use [has] or [isMissingNode] to tell absent from present.
 * Iterating an array node yields its elements; iterating an object node yields
 * its values.
 */
internal class FixtureNode private constructor(private val value: JsonValue?) : Iterable<FixtureNode> {
    companion object {
        /** Reads and decodes the JSON document at [path]. */
        fun read(path: Path): FixtureNode = parse(Files.readString(path))

        /** Wraps a native value (maps, lists, strings, numbers, booleans, null) as a node. */
        fun fromNative(nativeValue: Any?): FixtureNode = FixtureNode(JsonValues.fromNative(nativeValue))

        /** Decodes JSON text. */
        fun parse(text: String): FixtureNode = FixtureNode(JsonValues.parse(text))

        private fun parseLong(text: String, fallback: Long = 0L): Long =
            text.trim().toLongOrNull() ?: fallback

        private fun parseDouble(text: String): Double = text.trim().toDoubleOrNull() ?: 0.0
    }

    /** The child under [key], or an absent node. */
    fun path(key: String): FixtureNode =
        if (value is JsonObject) FixtureNode(value.get(key)) else FixtureNode(null)

    /** The element at [index], or an absent node. */
    fun path(index: Int): FixtureNode {
        val elements = (value as? JsonArray)?.elements() ?: return FixtureNode(null)
        return if (index in elements.indices) FixtureNode(elements[index]) else FixtureNode(null)
    }

    /** The child under [key]; throws if there is none (a loud failure, like a null dereference). */
    operator fun get(key: String): FixtureNode =
        path(key).also { if (it.isMissingNode) throw NoSuchElementException("missing JSON member: $key") }

    /** The element at [index]; throws if there is none. */
    operator fun get(index: Int): FixtureNode =
        path(index).also { if (it.isMissingNode) throw NoSuchElementException("missing JSON element: $index") }

    /** The child under [key]; throws if there is none. */
    fun required(key: String): FixtureNode =
        path(key).takeUnless { it.isMissingNode }
            ?: throw IllegalArgumentException("missing required property: $key")

    /** Follows a JSON pointer such as `/expected/error_id`; absent when it does not resolve. */
    fun at(pointer: String): FixtureNode {
        var node = this
        for (part in pointer.split("/")) {
            if (part.isEmpty()) continue
            val key = part.replace("~1", "/").replace("~0", "~")
            node = if (node.isArray && key.all { it.isDigit() }) node.path(key.toInt()) else node.path(key)
        }
        return node
    }

    fun has(key: String): Boolean = value is JsonObject && value.pairs().containsKey(key)

    val isMissingNode: Boolean get() = value == null
    val isNull: Boolean get() = value is JsonNull
    val isArray: Boolean get() = value is JsonArray
    val isObject: Boolean get() = value is JsonObject
    val isContainerNode: Boolean get() = isArray || isObject
    val isTextual: Boolean get() = value is JsonString
    val isNumber: Boolean get() = value is JsonNumber
    val isBoolean: Boolean get() = value is JsonBool

    /** Array length, object member count, otherwise 0. */
    fun size(): Int = when (value) {
        is JsonArray -> value.elements().size
        is JsonObject -> value.pairs().size
        else -> 0
    }

    /** True for an empty array/object or any scalar. */
    fun isEmpty(): Boolean = size() == 0

    /** Member names of an object node, in document order. */
    fun fieldNames(): List<String> =
        if (value is JsonObject) value.pairs().keys.toList() else emptyList()

    /** Scalar text; `""` for an absent node, `"null"` for JSON null. */
    fun asText(): String = when (value) {
        null -> ""
        is JsonNull -> "null"
        is JsonString -> value.value()
        is JsonNumber -> value.value().toString()
        is JsonBool -> value.value().toString()
        else -> value.toString()
    }

    /** Scalar text, or [fallback] when the node is absent or JSON null. */
    fun asText(fallback: String): String = if (value == null || value is JsonNull) fallback else asText()

    /** The string value of a textual node; throws for any other node (a loud failure, like a null dereference). */
    fun textValue(): String =
        (value as? JsonString)?.value() ?: throw IllegalStateException("not a textual JSON node: $value")

    fun asLong(): Long = when (value) {
        is JsonNumber -> value.value().toLong()
        is JsonString -> parseLong(value.value())
        else -> 0L
    }

    /** Numeric value (or numeric text), or [fallback] when absent or not numeric. */
    fun asInt(fallback: Int): Int = when (value) {
        is JsonNumber -> value.value().toInt()
        is JsonString -> parseLong(value.value(), fallback.toLong()).toInt()
        else -> fallback
    }

    fun asInt(): Int = asLong().toInt()

    fun asDouble(): Double = when (value) {
        is JsonNumber -> value.doubleValue()
        is JsonString -> parseDouble(value.value())
        else -> 0.0
    }

    fun asBoolean(fallback: Boolean): Boolean = when (value) {
        is JsonBool -> value.value()
        is JsonString -> value.value() == "true" || (value.value() != "false" && fallback)
        else -> fallback
    }

    fun asBoolean(): Boolean = when (value) {
        is JsonBool -> value.value()
        is JsonString -> value.value() == "true"
        else -> false
    }

    /** The node as plain Kotlin values: maps, lists, strings, numbers, booleans and null. */
    fun toNative(): Any? = value?.let(JsonValues::toNative)

    fun intValue(): Int = asInt()

    fun longValue(): Long = asLong()

    fun doubleValue(): Double = asDouble()

    /** The members of an object node, in document order. */
    fun fields(): Iterator<Map.Entry<String, FixtureNode>> {
        val members = ArrayList<Map.Entry<String, FixtureNode>>()
        if (value is JsonObject) {
            for ((key, member) in value.pairs()) members.add(java.util.Map.entry(key, FixtureNode(member)))
        }
        return members.iterator()
    }

    /** The elements of an array node, or the values of an object node. */
    override fun iterator(): Iterator<FixtureNode> {
        val children = ArrayList<FixtureNode>()
        when (value) {
            is JsonArray -> for (element in value.elements()) children.add(FixtureNode(element))
            is JsonObject -> for (member in value.pairs().values) children.add(FixtureNode(member))
            else -> {}
        }
        return children.iterator()
    }

    override fun equals(other: Any?): Boolean = other is FixtureNode && value == other.value

    override fun hashCode(): Int = value.hashCode()

    override fun toString(): String = value.toString()
}
