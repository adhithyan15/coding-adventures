package com.codingadventures.historicalwebkt

import java.util.Base64

/** Optional JSON-lines bridge used only by tests/parity_audit.py. */
private fun quote(out: StringBuilder, value: String) {
    out.append('"')
    for (char in value) {
        when (char) {
            '"' -> out.append("\\\"")
            '\\' -> out.append("\\\\")
            '\b' -> out.append("\\b")
            '\u000c' -> out.append("\\f")
            '\n' -> out.append("\\n")
            '\r' -> out.append("\\r")
            '\t' -> out.append("\\t")
            else -> if (char.code < 0x20) out.append("\\u%04x".format(char.code)) else out.append(char)
        }
    }
    out.append('"')
}

private fun appendNode(out: StringBuilder, document: HtmlDocument, index: Int) {
    val node = document.nodeAt(index)
    if (node.kind == HtmlNodeKind.TEXT) {
        quote(out, node.text)
        return
    }
    out.append("{\"tag\":")
    quote(out, node.tag)
    out.append(",\"attributes\":{")
    repeat(node.attributeCount) { offset ->
        if (offset > 0) out.append(',')
        val attribute = document.attributeAt(node.firstAttributeIndex + offset)
        quote(out, attribute.name)
        out.append(':')
        attribute.value?.let { quote(out, it) } ?: out.append("null")
    }
    out.append("},\"children\":[")
    var child = node.firstChildIndex
    var first = true
    while (child >= 0) {
        if (!first) out.append(',')
        first = false
        appendNode(out, document, child)
        child = document.nodeAt(child).nextSiblingIndex
    }
    out.append("]}")
}

fun main() {
    generateSequence(::readLine).forEach { line ->
        val source = String(Base64.getDecoder().decode(line), Charsets.UTF_8)
        val document = HtmlTags1992.parse(source)
        val out = StringBuilder("[")
        var root = if (document.rootCount == 0) -1 else document.firstRoot
        var first = true
        while (root >= 0) {
            if (!first) out.append(',')
            first = false
            appendNode(out, document, root)
            root = document.nodeAt(root).nextSiblingIndex
        }
        println(out.append(']'))
    }
}
