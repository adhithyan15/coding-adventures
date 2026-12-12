// Historical Web profiles in Kotlin/JVM.
//
// The wire codec works on octets; the HTML builder works on valid UTF-16
// strings. The document arena uses indexes instead of recursive child values.
package com.codingadventures.historicalwebkt

import java.nio.charset.StandardCharsets
import java.util.ArrayList
import java.util.Collections
import java.util.Objects

/** Stable classifications for malformed values in the early Web profiles. */
enum class HistoricalWebErrorKind {
    INVALID_ADDRESS,
    INVALID_REQUEST,
    INVALID_RESPONSE,
    INVALID_UNICODE,
}

/** A profile failure with a source-relative byte or UTF-16 code-unit offset. */
class HistoricalWebException(
    val kind: HistoricalWebErrorKind,
    val offset: Int?,
    message: String,
) : IllegalArgumentException(message) {
    private companion object {
        private const val serialVersionUID = 1L
    }
}

enum class HtmlNodeKind {
    TEXT,
    ELEMENT,
}

/** Immutable record in the flat arena. A link value of -1 means absent. */
data class HtmlNode(
    val kind: HtmlNodeKind,
    val parentIndex: Int,
    val firstChildIndex: Int,
    val nextSiblingIndex: Int,
    val tag: String,
    val text: String,
    val firstAttributeIndex: Int,
    val attributeCount: Int,
)

/** Null value means the recognized attribute was present without a value. */
data class HtmlAttribute(val name: String, val value: String?)

/** Immutable defensive snapshots of the parser's flat node and attribute arenas. */
class HtmlDocument internal constructor(
    nodes: List<HtmlNode>,
    attributes: List<HtmlAttribute>,
    val rootCount: Int,
) {
    val nodes: List<HtmlNode> = Collections.unmodifiableList(ArrayList(nodes))
    val attributes: List<HtmlAttribute> = Collections.unmodifiableList(ArrayList(attributes))

    val firstRoot: Int
        get() = if (nodes.isEmpty()) -1 else 0

    val nodeCount: Int
        get() = nodes.size

    val attributeCount: Int
        get() = attributes.size

    fun nodeAt(index: Int): HtmlNode = nodes[index]

    fun attributeAt(index: Int): HtmlAttribute = attributes[index]
}

/** In-memory codecs for the CERN 1991 HTTP/0.9 profile. */
object Http09 {
    private const val PREFIX_LENGTH = 4
    private const val CRLF_LENGTH = 2

    /** Encodes a printable-ASCII address as `GET SP address CRLF`. */
    fun encodeRequest(address: ByteArray): ByteArray {
        Objects.requireNonNull(address, "address")
        if (address.isEmpty()) {
            throw HistoricalWebException(
                HistoricalWebErrorKind.INVALID_ADDRESS,
                null,
                "HTTP/0.9 address must not be empty.",
            )
        }

        for (index in address.indices) {
            val octet = address[index].toInt() and 0xff
            if (octet !in 0x21..0x7e) {
                throw HistoricalWebException(
                    HistoricalWebErrorKind.INVALID_ADDRESS,
                    index,
                    "HTTP/0.9 address must contain printable ASCII bytes.",
                )
            }
        }

        // Check each output boundary before allocation and subsequent copies.
        val addressEnd = Math.addExact(PREFIX_LENGTH, address.size)
        val requestLength = Math.addExact(addressEnd, CRLF_LENGTH)
        val request = ByteArray(requestLength)
        request[0] = 'G'.code.toByte()
        request[1] = 'E'.code.toByte()
        request[2] = 'T'.code.toByte()
        request[3] = ' '.code.toByte()
        System.arraycopy(address, 0, request, PREFIX_LENGTH, address.size)
        request[addressEnd] = '\r'.code.toByte()
        request[addressEnd + 1] = '\n'.code.toByte()
        return request
    }

    /** Parses one request and returns a fresh copy of its address bytes. */
    fun parseRequest(request: ByteArray): ByteArray {
        Objects.requireNonNull(request, "request")
        val compared = minOf(request.size, PREFIX_LENGTH)
        for (index in 0 until compared) {
            if (request[index] != prefixByte(index)) {
                throw invalidRequest(index)
            }
        }
        if (request.size < PREFIX_LENGTH) {
            throw invalidRequest(request.size)
        }

        val framedEnd = when {
            request.size >= 2 && request[request.size - 2] == '\r'.code.toByte() && request.last() == '\n'.code.toByte() -> request.size - 2
            request.isNotEmpty() && request.last() == '\n'.code.toByte() -> request.size - 1
            else -> throw invalidRequest(request.size)
        }
        if (framedEnd <= PREFIX_LENGTH) {
            throw invalidRequest(PREFIX_LENGTH)
        }

        val addressLength = framedEnd - PREFIX_LENGTH
        for (index in 0 until addressLength) {
            val octet = request[PREFIX_LENGTH + index].toInt() and 0xff
            if (octet !in 0x21..0x7e) {
                throw invalidRequest(PREFIX_LENGTH + index)
            }
        }
        return request.copyOfRange(PREFIX_LENGTH, framedEnd)
    }

    /** Decodes ASCII bytes without line-ending or body rewriting. */
    fun decodeResponse(body: ByteArray): String {
        Objects.requireNonNull(body, "body")
        for (index in body.indices) {
            val octet = body[index].toInt() and 0xff
            if (octet > 0x7f) {
                throw HistoricalWebException(
                    HistoricalWebErrorKind.INVALID_RESPONSE,
                    index,
                    "HTTP/0.9 response body must contain ASCII bytes.",
                )
            }
        }
        return if (body.isEmpty()) "" else String(body, StandardCharsets.US_ASCII)
    }

    private fun prefixByte(index: Int): Byte = when (index) {
        0 -> 'G'.code.toByte()
        1 -> 'E'.code.toByte()
        2 -> 'T'.code.toByte()
        else -> ' '.code.toByte()
    }

    private fun invalidRequest(offset: Int) = HistoricalWebException(
        HistoricalWebErrorKind.INVALID_REQUEST,
        offset,
        "Malformed HTTP/0.9 request.",
    )
}

/** Parser for the archived November 1992 HTML Tags vocabulary. */
object HtmlTags1992 {
    private const val NO_INDEX = -1
    private val tagNames = arrayOf(
        "", "title", "address", "a", "h1", "h2", "h3", "h4", "h5", "h6",
        "ul", "menu", "dir", "li", "dl", "dt", "dd", "p", "isindex",
        "xmp", "listing", "plaintext",
    )
    private val entityNames = arrayOf("&lt;", "&gt;", "&amp;")
    private val entityValues = charArrayOf('<', '>', '&')

    /** Parses a valid Unicode scalar string; Java callers may not pass null. */
    fun parse(source: String): HtmlDocument {
        Objects.requireNonNull(source, "source")
        validateUnicode(source)
        return Parser(normalizeCrLf(source)).run()
    }

    private fun validateUnicode(source: String) {
        var index = 0
        while (index < source.length) {
            val current = source[index]
            when {
                current.isHighSurrogate() -> {
                    if (index + 1 >= source.length || !source[index + 1].isLowSurrogate()) {
                        throw invalidUnicode(index, "HTML source contains an unpaired high surrogate.")
                    }
                    index += 2
                }
                current.isLowSurrogate() -> throw invalidUnicode(index, "HTML source contains an unpaired low surrogate.")
                else -> index++
            }
        }
    }

    private fun invalidUnicode(offset: Int, message: String) = HistoricalWebException(
        HistoricalWebErrorKind.INVALID_UNICODE,
        offset,
        message,
    )

    private fun normalizeCrLf(source: String): String {
        if (!source.contains("\r\n")) return source
        val normalized = StringBuilder(source.length)
        var index = 0
        while (index < source.length) {
            if (source[index] == '\r' && index + 1 < source.length && source[index + 1] == '\n') {
                normalized.append('\n')
                index += 2
            } else {
                normalized.append(source[index])
                index++
            }
        }
        return normalized.toString()
    }

    private enum class Tag {
        UNKNOWN,
        TITLE,
        ADDRESS,
        ANCHOR,
        H1,
        H2,
        H3,
        H4,
        H5,
        H6,
        UL,
        MENU,
        DIR,
        LI,
        DL,
        DT,
        DD,
        PARAGRAPH,
        ISINDEX,
        XMP,
        LISTING,
        PLAINTEXT,
    }

    private data class ParsedTag(
        val tag: Tag,
        val closing: Boolean,
        val attributesStart: Int,
        val attributesLength: Int,
        val end: Int,
    )

    private data class ParsedAttribute(val name: String, val value: String?, val next: Int)

    private data class SourceRange(val start: Int, val end: Int)

    private class NodeMeta(
        val previousOpen: Int,
        val stackSlot: Int,
        val tag: Tag,
        var lastChild: Int = NO_INDEX,
    )

    private class Parser(private val source: String) {
        private val nodes = ArrayList<HtmlNode>()
        private val attributes = ArrayList<HtmlAttribute>()
        private val metadata = ArrayList<NodeMeta>()
        private val openStack = ArrayList<Int>()
        private val latestOpen = IntArray(Tag.entries.size) { NO_INDEX }
        private val pendingText = StringBuilder()
        private var rootCount = 0
        private var lastRoot = NO_INDEX
        private var rawTag = Tag.UNKNOWN

        fun run(): HtmlDocument {
            var cursor = 0
            while (cursor < source.length) {
                if (rawTag != Tag.UNKNOWN) {
                    if (rawTag == Tag.PLAINTEXT) {
                        appendText(cursor, source.length, decodeEntities = false)
                        break
                    }
                    val rawEnd = findRawEnd(cursor, rawTag)
                    if (rawEnd == null) {
                        appendText(cursor, source.length, decodeEntities = false)
                        break
                    }
                    appendText(cursor, rawEnd.start, decodeEntities = false)
                    cursor = rawEnd.end
                    val endedTag = rawTag
                    rawTag = Tag.UNKNOWN
                    handleTag(endedTag, closing = true, 0, 0)
                    continue
                }

                val start = source.indexOf('<', cursor)
                if (start < 0) {
                    appendText(cursor, source.length, decodeEntities = true)
                    break
                }
                if (start > cursor) {
                    appendText(cursor, start, decodeEntities = true)
                }
                if (source.startsWith("<!--", start)) {
                    val end = source.indexOf("-->", start + 4)
                    if (end < 0) break
                    cursor = end + 3
                    continue
                }

                val parsed = tryParseTag(source, start)
                if (parsed == null) {
                    appendText(start, start + 1, decodeEntities = true)
                    cursor = start + 1
                    continue
                }
                cursor = parsed.end
                if (parsed.tag == Tag.UNKNOWN || (parsed.closing && isEmpty(parsed.tag))) continue

                handleTag(parsed.tag, parsed.closing, parsed.attributesStart, parsed.attributesLength)
                if (!parsed.closing && parsed.tag == Tag.PLAINTEXT) {
                    rawTag = Tag.PLAINTEXT
                } else if (!parsed.closing && (parsed.tag == Tag.XMP || parsed.tag == Tag.LISTING)) {
                    rawTag = parsed.tag
                }
            }

            flushText()
            return HtmlDocument(nodes, attributes, rootCount)
        }

        private fun isEmpty(tag: Tag) = tag == Tag.PARAGRAPH || tag == Tag.ISINDEX

        private fun isHeading(tag: Tag) = tag.ordinal in Tag.H1.ordinal..Tag.H6.ordinal

        private fun isAsciiAlpha(value: Char) = value in 'A'..'Z' || value in 'a'..'z'

        private fun isNameCharacter(value: Char) = isAsciiAlpha(value) || value in '0'..'9' || value == '-'

        private fun isTagSpace(value: Char) = value == ' ' || value == '\t' || value == '\n' || value == '\r' || value == '\u000c'

        private fun lowerAscii(value: Char) = if (value in 'A'..'Z') (value.code + ('a' - 'A')).toChar() else value

        private fun equalsAsciiIgnoreCase(candidate: String, start: Int, needle: String): Boolean {
            if (start < 0 || needle.length > candidate.length - start) return false
            for (index in needle.indices) {
                if (lowerAscii(candidate[start + index]) != needle[index]) return false
            }
            return true
        }

        private fun identifyTag(candidate: String, start: Int, length: Int): Tag {
            for (index in 1 until tagNames.size) {
                val name = tagNames[index]
                if (name.length == length && equalsAsciiIgnoreCase(candidate, start, name)) {
                    return Tag.entries[index]
                }
            }
            return Tag.UNKNOWN
        }

        private fun tryParseTag(candidate: String, start: Int): ParsedTag? {
            var cursor = start + 1
            val closing = cursor < candidate.length && candidate[cursor] == '/'
            if (closing) cursor++
            if (cursor >= candidate.length || !isAsciiAlpha(candidate[cursor])) return null

            val nameStart = cursor++
            while (cursor < candidate.length && isNameCharacter(candidate[cursor])) cursor++
            val tag = identifyTag(candidate, nameStart, cursor - nameStart)
            if (cursor >= candidate.length || candidate[cursor] == '<') return null
            if (candidate[cursor] == '>') {
                return ParsedTag(tag, closing, cursor, 0, cursor + 1)
            }
            if (!isTagSpace(candidate[cursor])) return null

            val attributesStart = cursor
            while (cursor < candidate.length) {
                val current = candidate[cursor]
                when {
                    current == '>' -> return ParsedTag(tag, closing, attributesStart, cursor - attributesStart, cursor + 1)
                    current == '<' -> return null
                    current == '\'' || current == '"' -> {
                        val quote = current
                        cursor++
                        while (cursor < candidate.length && candidate[cursor] != quote && candidate[cursor] != '<') cursor++
                        if (cursor >= candidate.length || candidate[cursor] != quote) return null
                        cursor++
                    }
                    else -> cursor++
                }
            }
            return null
        }

        /** All coordinates in this attribute scanner are absolute source positions. */
        private fun tryParseAttribute(start: Int, limit: Int, position: Int): ParsedAttribute? {
            var cursor = position
            while (cursor < limit && isTagSpace(source[cursor])) cursor++
            if (cursor == position || cursor >= limit || !isAsciiAlpha(source[cursor])) return null

            val nameStart = cursor++
            while (cursor < limit && isNameCharacter(source[cursor])) cursor++
            val name = source.substring(nameStart, cursor)
            val valueStart = cursor
            while (cursor < limit && isTagSpace(source[cursor])) cursor++
            if (cursor >= limit || source[cursor] != '=') return ParsedAttribute(name, null, valueStart)
            cursor++
            while (cursor < limit && isTagSpace(source[cursor])) cursor++
            if (cursor >= limit) return ParsedAttribute(name, null, valueStart)

            val current = source[cursor]
            if (current == '\'' || current == '"') {
                val quote = current
                val quotedValueStart = ++cursor
                while (cursor < limit && source[cursor] != quote) cursor++
                if (cursor >= limit) return null
                return ParsedAttribute(name, source.substring(quotedValueStart, cursor), cursor + 1)
            }

            val unquotedStart = cursor
            while (cursor < limit && !isTagSpace(source[cursor]) && source[cursor] !in "\"'=<>") cursor++
            if (cursor == unquotedStart) return ParsedAttribute(name, null, valueStart)
            return ParsedAttribute(name, source.substring(unquotedStart, cursor), cursor)
        }

        private fun appendText(start: Int, finish: Int, decodeEntities: Boolean) {
            if (start >= finish) return
            if (!decodeEntities) {
                // StringBuilder.append(CharSequence, start, end) uses an exclusive end.
                pendingText.append(source, start, finish)
                return
            }
            appendDecoded(pendingText, source, start, finish)
        }

        private fun appendDecoded(destination: StringBuilder, text: String, start: Int, finish: Int) {
            var cursor = start
            while (cursor < finish) {
                var matched = false
                if (text[cursor] == '&') {
                    for (entity in entityNames.indices) {
                        val name = entityNames[entity]
                        if (name.length <= finish - cursor && text.startsWith(name, cursor)) {
                            destination.append(entityValues[entity])
                            cursor += name.length
                            matched = true
                            break
                        }
                    }
                }
                if (!matched) {
                    destination.append(text[cursor])
                    cursor++
                }
            }
        }

        private fun flushText() {
            if (pendingText.isEmpty()) return
            val parent = if (openStack.isEmpty()) NO_INDEX else openStack.last()
            val node = HtmlNode(
                HtmlNodeKind.TEXT,
                parent,
                NO_INDEX,
                NO_INDEX,
                "",
                pendingText.toString(),
                NO_INDEX,
                0,
            )
            appendNode(node, Tag.UNKNOWN)
            pendingText.setLength(0)
        }

        private fun appendNode(node: HtmlNode, tag: Tag): Int {
            val index = nodes.size
            val parent = node.parentIndex
            nodes.add(node)
            metadata.add(NodeMeta(latestOpen[tag.ordinal], openStack.size, tag))
            if (parent != NO_INDEX) {
                val parentNode = nodes[parent]
                if (parentNode.firstChildIndex == NO_INDEX) {
                    nodes[parent] = parentNode.copy(firstChildIndex = index)
                } else {
                    val previousIndex = metadata[parent].lastChild
                    nodes[previousIndex] = nodes[previousIndex].copy(nextSiblingIndex = index)
                }
                metadata[parent].lastChild = index
            } else {
                if (lastRoot != NO_INDEX) nodes[lastRoot] = nodes[lastRoot].copy(nextSiblingIndex = index)
                lastRoot = index
                rootCount++
            }
            if (tag != Tag.UNKNOWN && !isEmpty(tag)) latestOpen[tag.ordinal] = index
            return index
        }

        private fun matching(tag: Tag, vararg boundaries: Tag): Int {
            val candidate = latestOpen[tag.ordinal]
            if (candidate == NO_INDEX) return NO_INDEX
            var newestBoundary = NO_INDEX
            for (boundary in boundaries) {
                val boundaryNode = latestOpen[boundary.ordinal]
                if (boundaryNode != NO_INDEX &&
                    (newestBoundary == NO_INDEX || metadata[boundaryNode].stackSlot > metadata[newestBoundary].stackSlot)
                ) {
                    newestBoundary = boundaryNode
                }
            }
            if (newestBoundary != NO_INDEX && metadata[candidate].stackSlot <= metadata[newestBoundary].stackSlot) {
                return NO_INDEX
            }
            return metadata[candidate].stackSlot
        }

        private fun closeTo(stackSlot: Int) {
            while (openStack.size > stackSlot) {
                val index = openStack.removeAt(openStack.lastIndex)
                latestOpen[metadata[index].tag.ordinal] = metadata[index].previousOpen
            }
        }

        private fun parseAnchorAttributes(start: Int, length: Int): List<HtmlAttribute> {
            val parsedAttributes = ArrayList<HtmlAttribute>()
            val seen = BooleanArray(3)
            var cursor = start
            val finish = Math.addExact(start, length)
            while (cursor < finish) {
                val parsed = tryParseAttribute(start, finish, cursor) ?: break
                val slot = attributeSlot(parsed.name)
                if (slot >= 0 && !seen[slot]) {
                    seen[slot] = true
                    val name = when (slot) {
                        0 -> "href"
                        1 -> "name"
                        else -> "type"
                    }
                    val value = parsed.value?.let { decodeAttribute(it) }
                    parsedAttributes.add(HtmlAttribute(name, value))
                }
                if (parsed.next <= cursor) break
                cursor = parsed.next
            }
            return parsedAttributes
        }

        private fun attributeSlot(name: String): Int = when {
            equalsAsciiName(name, "href") -> 0
            equalsAsciiName(name, "name") -> 1
            equalsAsciiName(name, "type") -> 2
            else -> -1
        }

        private fun equalsAsciiName(left: String, right: String): Boolean {
            if (left.length != right.length) return false
            for (index in left.indices) if (lowerAscii(left[index]) != right[index]) return false
            return true
        }

        private fun decodeAttribute(value: String): String {
            val decoded = StringBuilder(value.length)
            appendDecoded(decoded, value, 0, value.length)
            return decoded.toString()
        }

        private fun findRawEnd(cursor: Int, tag: Tag): SourceRange? {
            val needle = "</${tagNames[tag.ordinal]}>"
            var search = cursor
            while (true) {
                val start = source.indexOf("</", search)
                if (start < 0) return null
                if (needle.length <= source.length - start && equalsAsciiIgnoreCase(source, start, needle)) {
                    return SourceRange(start, start + needle.length)
                }
                search = start + 2
            }
        }

        private fun handleTag(tag: Tag, closing: Boolean, attributesStart: Int, attributesLength: Int) {
            var closeSlot = NO_INDEX
            if (closing) {
                closeSlot = matching(tag)
            } else if (tag == Tag.LI) {
                closeSlot = matching(Tag.LI, Tag.UL, Tag.MENU, Tag.DIR)
            } else if (tag == Tag.DT || tag == Tag.DD) {
                val term = matching(Tag.DT, Tag.DL)
                val definition = matching(Tag.DD, Tag.DL)
                closeSlot = when {
                    term == NO_INDEX -> definition
                    definition == NO_INDEX -> term
                    else -> maxOf(term, definition)
                }
            } else if (isHeading(tag)) {
                for (heading in Tag.H1.ordinal..Tag.H6.ordinal) {
                    val candidate = matching(Tag.entries[heading])
                    if (candidate != NO_INDEX && (closeSlot == NO_INDEX || candidate > closeSlot)) closeSlot = candidate
                }
            }
            if (closing && closeSlot == NO_INDEX) return

            flushText()
            if (closeSlot != NO_INDEX) closeTo(closeSlot)
            if (closing) return

            val parent = if (openStack.isEmpty()) NO_INDEX else openStack.last()
            val parsedAttributes = if (tag == Tag.ANCHOR) parseAnchorAttributes(attributesStart, attributesLength) else emptyList()
            val firstAttribute = if (parsedAttributes.isEmpty()) NO_INDEX else attributes.size
            attributes.addAll(parsedAttributes)
            val node = HtmlNode(
                HtmlNodeKind.ELEMENT,
                parent,
                NO_INDEX,
                NO_INDEX,
                tagNames[tag.ordinal],
                "",
                firstAttribute,
                parsedAttributes.size,
            )
            val index = appendNode(node, if (isEmpty(tag)) Tag.UNKNOWN else tag)
            if (!isEmpty(tag)) openStack.add(index)
        }
    }
}
