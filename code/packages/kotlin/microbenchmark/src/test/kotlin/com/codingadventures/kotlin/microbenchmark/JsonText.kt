package com.codingadventures.kotlin.microbenchmark

/**
 * Serializes a native projection (nested maps, lists, strings, numbers,
 * booleans and null) to compact JSON text, so a test can re-parse it with the
 * in-repo json-value package ([Node.parse]) and compare it with a fixture, or
 * hash / scan the text for leaked payload.
 */
internal object JsonText {
    fun toJson(value: Any?): String = StringBuilder().also { append(it, value) }.toString()

    private fun append(out: StringBuilder, value: Any?) {
        when (value) {
            null -> out.append("null")
            is String -> {
                out.append('"')
                for (c in value) {
                    when {
                        c == '"' || c == '\\' -> out.append('\\').append(c)
                        c == '\b' -> out.append("\\b")
                        c == '\u000C' -> out.append("\\f")
                        c == '\n' -> out.append("\\n")
                        c == '\r' -> out.append("\\r")
                        c == '\t' -> out.append("\\t")
                        c < ' ' -> out.append(String.format("\\u%04X", c.code))
                        else -> out.append(c)
                    }
                }
                out.append('"')
            }
            is Map<*, *> -> {
                out.append('{')
                var first = true
                for ((key, item) in value) {
                    if (!first) out.append(',')
                    first = false
                    append(out, key.toString())
                    out.append(':')
                    append(out, item)
                }
                out.append('}')
            }
            is Iterable<*> -> {
                out.append('[')
                var first = true
                for (item in value) {
                    if (!first) out.append(',')
                    first = false
                    append(out, item)
                }
                out.append(']')
            }
            is Number -> out.append(value)
            is Boolean -> out.append(value)
            else -> throw IllegalArgumentException("unsupported JSON value: ${value.javaClass}")
        }
    }
}
