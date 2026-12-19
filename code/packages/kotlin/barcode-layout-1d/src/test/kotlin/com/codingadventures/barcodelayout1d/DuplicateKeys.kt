package com.codingadventures.barcodelayout1d

/**
 * Rejects JSON text in which one object repeats a member name.
 *
 * A lenient reader silently keeps the last duplicate, so a conformance fixture
 * could say two different things and still pass; the corpus loader therefore
 * scans the raw text first. This is a lexical scan only (it does not validate
 * the document): it tracks string tokens and object/array nesting and compares
 * the decoded text of every key within the same object.
 */
internal object DuplicateKeys {
    /** Throws [IllegalArgumentException] if any object repeats a key. */
    fun reject(text: String) {
        // One entry per open container: a key set for an object, null for an array.
        val open = ArrayList<MutableSet<String>?>()
        var expectKey = false
        var i = 0
        while (i < text.length) {
            when (text[i]) {
                '"' -> {
                    val start = i + 1
                    i = start
                    while (i < text.length && text[i] != '"') {
                        i += if (text[i] == '\\') 2 else 1
                    }
                    if (i >= text.length) return // unterminated string: the real parser reports it
                    val keys = open.lastOrNull()
                    if (expectKey && keys != null &&
                        !keys.add(Node.parse(text.substring(start - 1, i + 1)).asText())
                    ) {
                        throw IllegalArgumentException("duplicate key")
                    }
                    expectKey = false
                }
                '{' -> {
                    open.add(HashSet())
                    expectKey = true
                }
                '[' -> {
                    open.add(null)
                    expectKey = false
                }
                '}', ']' -> {
                    if (open.isNotEmpty()) open.removeAt(open.size - 1)
                    expectKey = false
                }
                ',' -> expectKey = open.isNotEmpty() && open.last() != null
                else -> {}
            }
            i++
        }
    }
}
