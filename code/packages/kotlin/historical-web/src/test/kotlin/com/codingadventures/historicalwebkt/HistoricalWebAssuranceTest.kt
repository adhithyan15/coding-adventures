package com.codingadventures.historicalwebkt

import com.codingadventures.testbootstrap.corpusjson.StrictJson
import com.codingadventures.testbootstrapkt.CoverageTier
import com.codingadventures.testbootstrapkt.FuzzOptions
import com.codingadventures.testbootstrapkt.Gen
import com.codingadventures.testbootstrapkt.Options
import com.codingadventures.testbootstrapkt.bytes
import com.codingadventures.testbootstrapkt.checkProperty
import com.codingadventures.testbootstrapkt.runCampaign
import java.nio.charset.StandardCharsets
import java.nio.file.Files
import java.nio.file.Path
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlin.test.fail

/** Public API conformance, with independent byte and flat-arena invariants. */
class HistoricalWebAssuranceTest {
    private fun ascii(value: String): ByteArray = value.toByteArray(StandardCharsets.US_ASCII)

    private fun decodeHex(value: String): ByteArray {
        if (value.length % 2 != 0) fail("odd fixture hex: $value")
        val result = ByteArray(value.length / 2)
        for (index in result.indices) {
            val high = value[index * 2].digitToIntOrNull(16) ?: fail("invalid fixture hex: $value")
            val low = value[index * 2 + 1].digitToIntOrNull(16) ?: fail("invalid fixture hex: $value")
            result[index] = ((high shl 4) or low).toByte()
        }
        return result
    }

    private fun fixtureRoot(): Map<*, *> {
        var directory: Path? = Path.of(System.getProperty("user.dir")).toAbsolutePath()
        while (directory != null) {
            val candidate = directory.resolve("code/specs/fixtures/historical-web-v1/vectors.json")
            if (Files.isRegularFile(candidate)) {
                return StrictJson.parse(Files.readAllBytes(candidate)) as? Map<*, *>
                    ?: fail("fixture root must be an object")
            }
            directory = directory.parent
        }
        fail("cannot locate canonical historical-web-v1 fixture")
    }

    private fun required(map: Map<*, *>, key: String): Any? {
        if (!map.containsKey(key)) fail("fixture property missing: $key")
        return map[key]
    }

    private fun objectValue(value: Any?, where: String): Map<*, *> =
        value as? Map<*, *> ?: fail("expected fixture object at $where")

    private fun arrayValue(value: Any?, where: String): List<*> =
        value as? List<*> ?: fail("expected fixture list at $where")

    private fun stringValue(value: Any?, where: String): String =
        value as? String ?: fail("expected fixture string at $where")

    private fun assertTree(document: HtmlDocument, expectedRoots: List<*>) {
        assertEquals(expectedRoots.size, document.rootCount)
        assertEquals(if (expectedRoots.isEmpty()) -1 else 0, document.firstRoot)
        var root = if (document.rootCount == 0) -1 else document.firstRoot
        for (expected in expectedRoots) {
            assertTrue(root >= 0)
            assertNode(document, expected, root)
            root = document.nodeAt(root).nextSiblingIndex
        }
        assertEquals(-1, root)
    }

    private fun assertNode(document: HtmlDocument, expected: Any?, index: Int) {
        val actual = document.nodeAt(index)
        if (expected is String) {
            assertEquals(HtmlNodeKind.TEXT, actual.kind)
            assertEquals(expected, actual.text)
            assertEquals(-1, actual.firstChildIndex)
            assertEquals(0, actual.attributeCount)
            return
        }
        val element = objectValue(expected, "tree element")
        assertEquals(HtmlNodeKind.ELEMENT, actual.kind)
        assertEquals(stringValue(required(element, "tag"), "tag"), actual.tag)
        val expectedAttributes = objectValue(required(element, "attributes"), "attributes")
        assertEquals(expectedAttributes.size, actual.attributeCount)
        if (actual.attributeCount == 0) assertEquals(-1, actual.firstAttributeIndex)
        var attributeIndex = actual.firstAttributeIndex
        for ((name, value) in expectedAttributes) {
            val actualAttribute = document.attributeAt(attributeIndex++)
            assertEquals(name, actualAttribute.name)
            assertEquals(value, actualAttribute.value)
        }
        val expectedChildren = arrayValue(required(element, "children"), "children")
        var child = actual.firstChildIndex
        for (expectedChild in expectedChildren) {
            assertTrue(child >= 0)
            assertNode(document, expectedChild, child)
            child = document.nodeAt(child).nextSiblingIndex
        }
        assertEquals(-1, child)
    }

    private fun validArena(document: HtmlDocument): Boolean {
        val count = document.nodeCount
        if (document.nodes.size != count || document.attributes.size != document.attributeCount) return false
        if (count == 0) {
            if (document.rootCount != 0 || document.firstRoot != -1) return false
        } else if (document.firstRoot != 0) return false
        for (index in 0 until count) {
            val node = document.nodeAt(index)
            if (node.parentIndex != -1 && node.parentIndex !in 0 until index) return false
            if (node.firstChildIndex != -1 && node.firstChildIndex !in (index + 1) until count) return false
            if (node.nextSiblingIndex != -1 && node.nextSiblingIndex !in (index + 1) until count) return false
            if (node.attributeCount == 0 && node.firstAttributeIndex != -1) return false
            if (node.attributeCount > 0 && node.firstAttributeIndex < 0) return false
            if (node.firstAttributeIndex >= 0 && node.firstAttributeIndex + node.attributeCount > document.attributeCount) return false
            var child = node.firstChildIndex
            while (child >= 0) {
                if (child >= count || document.nodeAt(child).parentIndex != index) return false
                child = document.nodeAt(child).nextSiblingIndex
            }
        }
        return true
    }

    /** Complete-wire oracle preserves CR according to which terminal frame was consumed. */
    private fun httpOracle(wire: ByteArray): ByteArray? {
        if (wire.size < 4 || wire[0] != 'G'.code.toByte() || wire[1] != 'E'.code.toByte()
            || wire[2] != 'T'.code.toByte() || wire[3] != ' '.code.toByte()
        ) return null
        val end = when {
            wire.size >= 6 && wire[wire.lastIndex - 1] == '\r'.code.toByte() && wire.last() == '\n'.code.toByte() -> wire.size - 2
            wire.size >= 5 && wire.last() == '\n'.code.toByte() -> {
                val beforeLf = wire.size - 1
                if (beforeLf > 4 && wire[beforeLf - 1] == '\r'.code.toByte()) beforeLf - 1 else beforeLf
            }
            else -> -1
        }
        if (end <= 4) return null
        val address = wire.copyOfRange(4, end)
        return address.takeIf { bytes -> bytes.all { it.toUByte().toInt() in 0x21..0x7e } }
    }

    private fun hex(value: ByteArray): String = value.joinToString("") { "%02x".format(it.toUByte().toInt()) }

    @Test
    fun sharedHttpHtmlAndExchangeFixturesReplayExactly() {
        val root = fixtureRoot()
        val http = objectValue(required(root, "http-0.9"), "http-0.9")
        val requests = arrayValue(required(http, "requests"), "requests")
        assertTrue(requests.isNotEmpty())
        for (raw in requests) {
            val request = objectValue(raw, "request")
            val address = stringValue(required(request, "address"), "address").toByteArray(StandardCharsets.US_ASCII)
            val fixtureWire = decodeHex(stringValue(required(request, "wire_hex"), "wire_hex"))
            val canonical = ascii("GET ") + address + byteArrayOf('\r'.code.toByte(), '\n'.code.toByte())
            assertContentEquals(canonical, Http09.encodeRequest(address))
            assertContentEquals(address, Http09.parseRequest(fixtureWire))
        }
        val invalidAddresses = arrayValue(required(http, "invalid_addresses"), "invalid_addresses")
        val invalidRequests = arrayValue(required(http, "invalid_request_hex"), "invalid_request_hex")
        val responses = arrayValue(required(http, "responses"), "responses")
        val invalidResponses = arrayValue(required(http, "invalid_response_hex"), "invalid_response_hex")
        assertTrue(invalidAddresses.isNotEmpty() && invalidRequests.isNotEmpty() && responses.isNotEmpty() && invalidResponses.isNotEmpty())
        for (raw in invalidAddresses) {
            val error = kotlin.test.assertFailsWith<HistoricalWebException> {
                Http09.encodeRequest(stringValue(raw, "invalid address").toByteArray(StandardCharsets.UTF_8))
            }
            assertEquals(HistoricalWebErrorKind.INVALID_ADDRESS, error.kind)
        }
        for (raw in invalidRequests) {
            val error = kotlin.test.assertFailsWith<HistoricalWebException> {
                Http09.parseRequest(decodeHex(stringValue(raw, "invalid request")))
            }
            assertEquals(HistoricalWebErrorKind.INVALID_REQUEST, error.kind)
        }
        for (raw in responses) {
            val response = objectValue(raw, "response")
            val expected = stringValue(required(response, "body"), "body")
            assertEquals(expected, Http09.decodeResponse(decodeHex(stringValue(required(response, "wire_hex"), "wire_hex"))))
        }
        for (raw in invalidResponses) {
            val error = kotlin.test.assertFailsWith<HistoricalWebException> {
                Http09.decodeResponse(decodeHex(stringValue(raw, "invalid response")))
            }
            assertEquals(HistoricalWebErrorKind.INVALID_RESPONSE, error.kind)
        }

        val htmlCases = arrayValue(required(root, "html-tags-1992"), "html-tags-1992")
        assertTrue(htmlCases.isNotEmpty())
        for (raw in htmlCases) {
            val html = objectValue(raw, "html case")
            val document = HtmlTags1992.parse(stringValue(required(html, "source"), "source"))
            assertTrue(validArena(document), "arena invalid in ${required(html, "id")}")
            assertTree(document, arrayValue(required(html, "tree"), "tree"))
        }
        val exchanges = arrayValue(required(root, "exchanges"), "exchanges")
        assertTrue(exchanges.isNotEmpty())
        for (raw in exchanges) {
            val exchange = objectValue(raw, "exchange")
            val address = stringValue(required(exchange, "address"), "address").toByteArray(StandardCharsets.US_ASCII)
            assertContentEquals(address, Http09.parseRequest(decodeHex(stringValue(required(exchange, "request_hex"), "request_hex"))))
            val body = Http09.decodeResponse(decodeHex(stringValue(required(exchange, "response_hex"), "response_hex")))
            assertTree(HtmlTags1992.parse(body), arrayValue(required(exchange, "tree"), "tree"))
        }
    }

    @Test
    fun allUtf16CodeUnitsAdmitExactlyWhenNotIsolatedSurrogates() {
        for (value in 0..0xffff) {
            val unit = value.toChar()
            val input = String(charArrayOf(unit))
            if (Character.isSurrogate(unit)) {
                val error = kotlin.test.assertFailsWith<HistoricalWebException> { HtmlTags1992.parse(input) }
                assertEquals(HistoricalWebErrorKind.INVALID_UNICODE, error.kind)
                assertEquals(0, error.offset)
            } else {
                val parsed = HtmlTags1992.parse(input)
                assertEquals(1, parsed.rootCount)
                assertEquals(input, parsed.nodeAt(parsed.firstRoot).text)
            }
        }
        assertEquals("\u0000😀", HtmlTags1992.parse("\u0000😀").nodeAt(0).text)
    }

    @Test
    fun allResponseOctetsCheckUnsignedAsciiAdmission() {
        for (value in 0..255) {
            val bytes = byteArrayOf(value.toByte())
            if (value <= 0x7f) {
                assertEquals(value.toChar().toString(), Http09.decodeResponse(bytes))
            } else {
                val error = kotlin.test.assertFailsWith<HistoricalWebException> { Http09.decodeResponse(bytes) }
                assertEquals(HistoricalWebErrorKind.INVALID_RESPONSE, error.kind)
                assertEquals(0, error.offset)
            }
        }
    }

    @Test
    fun exhaustiveRequestPayloadAndTerminatorPairsMatchCompleteWireOracle() {
        var checked = 0
        for (length in 0..2) {
            val wordCount = 1 shl (8 * length)
            for (word in 0 until wordCount) {
                val payload = ByteArray(length) { (word ushr (it * 8)).toByte() }
                val endings = listOf(byteArrayOf('\n'.code.toByte()), byteArrayOf('\r'.code.toByte(), '\n'.code.toByte()))
                for (ending in endings) {
                    val wire = ascii("GET ") + payload + ending
                    val expected = httpOracle(wire)
                    try {
                        val actual = Http09.parseRequest(wire)
                        assertNotNull(expected, "unexpected accept ${hex(wire)}")
                        assertContentEquals(expected, actual)
                    } catch (error: HistoricalWebException) {
                        assertNull(expected, "unexpected rejection ${hex(wire)}")
                        assertEquals(HistoricalWebErrorKind.INVALID_REQUEST, error.kind)
                    }
                    checked++
                }
            }
        }
        assertEquals(131586, checked)
    }

    @Test
    fun seededPropertiesCoverArbitraryWiresAndGuaranteedValidAddresses() {
        val arbitrary = checkProperty(
            0x48454211uL,
            bytes(0, 48),
            Options(numTests = 500),
        ) { input ->
            val expected = httpOracle(input)
            try {
                val parsed = Http09.parseRequest(input)
                expected != null && expected.contentEquals(parsed) && Http09.parseRequest(Http09.encodeRequest(parsed)).contentEquals(parsed)
            } catch (error: HistoricalWebException) {
                expected == null && error.kind == HistoricalWebErrorKind.INVALID_REQUEST
            }
        }
        arbitrary.assertPassed()

        val addresses: Gen<ByteArray> = bytes(1, 64).map { source ->
            ByteArray(source.size) { (0x21 + source[it].toUByte().toInt() % 94).toByte() }
        }
        checkProperty(0x48454213uL, addresses, Options(numTests = 400)) { address ->
            Http09.parseRequest(Http09.encodeRequest(address)).contentEquals(address)
        }.assertPassed()
    }

    @Test
    fun deterministicFuzzUsesFullWireHttpOracleAndSemanticArenaEdges() {
        val seeds = listOf(
            ascii("GET /x\r\n"),
            ascii("<UL><LI>a<LI>b</UL>"),
            ascii("<A HREF=x>t</A>"),
            "<XMP>é</XMP>".toByteArray(StandardCharsets.UTF_8),
            ascii("<"),
        )
        val report = runCampaign(
            seeds,
            FuzzOptions(maxIterations = 2500, seed = 0x48454212uL, maxInputLen = 512),
        ) { data, handle ->
            val expected = httpOracle(data)
            try {
                val actual = Http09.parseRequest(data)
                handle.edge("http:accepted")
                if (expected == null || !expected.contentEquals(actual)) error("HTTP oracle disagreement")
            } catch (exception: HistoricalWebException) {
                handle.edge("http:rejected")
                if (expected != null || exception.kind != HistoricalWebErrorKind.INVALID_REQUEST) throw exception
            }
            val document = HtmlTags1992.parse(data.toString(StandardCharsets.ISO_8859_1))
            handle.edge(if (document.rootCount == 0) "html:empty" else "html:root")
            if (document.attributeCount > 0) handle.edge("html:attributes")
            if (document.nodeCount > document.rootCount) handle.edge("html:children")
            check(validArena(document)) { "invalid arena" }
        }
        assertTrue(report.isClean, report.toString())
        assertEquals(2500, report.iterations)
        assertEquals(CoverageTier.CALLER_REPORTED, report.coverageTier)
    }

    @Test
    fun htmlCollectionsCannotBeMutatedThroughJvmMutableListCasts() {
        val document = HtmlTags1992.parse("<A HREF=x>body</A>")
        val mutableNodes = document.nodes as MutableList<HtmlNode>
        val mutableAttributes = document.attributes as MutableList<HtmlAttribute>
        assertFailsWith<UnsupportedOperationException> { mutableNodes[0] = mutableNodes[0].copy(text = "changed") }
        assertFailsWith<UnsupportedOperationException> { mutableNodes.add(mutableNodes[0]) }
        assertFailsWith<UnsupportedOperationException> { mutableAttributes.clear() }
        assertFailsWith<IndexOutOfBoundsException> { document.nodeAt(-1) }
        assertFailsWith<IndexOutOfBoundsException> { document.attributeAt(document.attributeCount) }
    }

    @Test
    fun ownershipAnchorRawTextScopesAndDeepMalformedEndsStayValid() {
        val source = "\u0000😀prefix<TITLE>head</TITLE>suffix<A NAME HREF=/index NAME='' TYPE=x HREF=/ignored>left<!-- c --><unknown>right</A>"
        val document = HtmlTags1992.parse(source)
        assertTrue(validArena(document))
        assertEquals("\u0000😀prefix", document.nodeAt(document.firstRoot).text)
        val anchor = document.nodes.first { it.kind == HtmlNodeKind.ELEMENT && it.tag == "a" }
        assertEquals(3, anchor.attributeCount)
        assertNull(document.attributeAt(anchor.firstAttributeIndex).value)
        assertEquals("/index", document.attributeAt(anchor.firstAttributeIndex + 1).value)
        assertEquals("x", document.attributeAt(anchor.firstAttributeIndex + 2).value)
        assertEquals("leftright", document.nodeAt(anchor.firstChildIndex).text)

        val raw = HtmlTags1992.parse("<TITLE>pre</TITLE>prefix<XMP>é😀</XMP>tail<LISTING>水</LISTING>end<PLAINTEXT>🛰")
        assertTrue(validArena(raw))
        for ((tag, text) in listOf("xmp" to "é😀", "listing" to "水", "plaintext" to "🛰")) {
            val element = raw.nodes.first { it.kind == HtmlNodeKind.ELEMENT && it.tag == tag }
            assertEquals(text, raw.nodeAt(element.firstChildIndex).text)
            assertEquals(-1, raw.nodeAt(element.firstChildIndex).nextSiblingIndex)
        }

        val depth = 12000
        val deepSource = "<ADDRESS>".repeat(depth) + "x</A></A>" + "</ADDRESS>".repeat(depth)
        val deep = HtmlTags1992.parse(deepSource)
        assertEquals(depth + 1, deep.nodeCount)
        assertTrue(validArena(deep))
        assertEquals("x", deep.nodeAt(deep.nodeCount - 1).text)

        val scopes = HtmlTags1992.parse("<UL><LI>outer<MENU><LI>inner</MENU><LI>next</UL><DL><DT>a<DL><DD>b<DT>c</DL><DD>d</DL>")
        assertTrue(validArena(scopes))
        assertEquals(7, scopes.nodes.count { it.kind == HtmlNodeKind.ELEMENT && it.tag in setOf("li", "dt", "dd") })
    }

    @Test
    fun exactDiagnosticsResponseBytesAndDefensiveByteSnapshots() {
        val invalidAddress = kotlin.test.assertFailsWith<HistoricalWebException> { Http09.encodeRequest(byteArrayOf()) }
        assertEquals(HistoricalWebErrorKind.INVALID_ADDRESS, invalidAddress.kind)
        assertNull(invalidAddress.offset)
        val mismatch = kotlin.test.assertFailsWith<HistoricalWebException> { Http09.parseRequest(ascii("GEt /x\n")) }
        assertEquals(2, mismatch.offset)
        val short = kotlin.test.assertFailsWith<HistoricalWebException> { Http09.parseRequest(ascii("GE")) }
        assertEquals(2, short.offset)
        assertEquals("A\u0000", Http09.decodeResponse(byteArrayOf(65, 0)))

        val address = ascii("/snapshot")
        val encoded = Http09.encodeRequest(address)
        address[0] = '!'.code.toByte()
        assertContentEquals(ascii("GET /snapshot\r\n"), encoded)
        val wire = ascii("GET /copy\n")
        val parsed = Http09.parseRequest(wire)
        wire[4] = '!'.code.toByte()
        assertContentEquals(ascii("/copy"), parsed)
    }
}
