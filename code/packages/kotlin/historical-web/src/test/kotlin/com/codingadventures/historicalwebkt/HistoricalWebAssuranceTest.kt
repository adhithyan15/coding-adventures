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
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import kotlin.system.exitProcess

/** Public API conformance, with independent byte and flat-arena invariants. */

// This suite runs on test-bootstrap's L0 runner (suite.add cases, expect matchers).

private fun ascii(value: String): ByteArray = value.toByteArray(StandardCharsets.US_ASCII)

private fun decodeHex(value: String): ByteArray {
    if (value.length % 2 != 0) throw BootstrapAssertionError("odd fixture hex: $value")
    val result = ByteArray(value.length / 2)
    for (index in result.indices) {
        val high = value[index * 2].digitToIntOrNull(16) ?: throw BootstrapAssertionError("invalid fixture hex: $value")
        val low = value[index * 2 + 1].digitToIntOrNull(16) ?: throw BootstrapAssertionError("invalid fixture hex: $value")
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
                ?: throw BootstrapAssertionError("fixture root must be an object")
        }
        directory = directory.parent
    }
    throw BootstrapAssertionError("cannot locate canonical historical-web-v1 fixture")
}

private fun required(map: Map<*, *>, key: String): Any? {
    if (!map.containsKey(key)) throw BootstrapAssertionError("fixture property missing: $key")
    return map[key]
}

private fun objectValue(value: Any?, where: String): Map<*, *> = value as? Map<*, *> ?: throw BootstrapAssertionError("expected fixture object at $where")

private fun arrayValue(value: Any?, where: String): List<*> = value as? List<*> ?: throw BootstrapAssertionError("expected fixture list at $where")

private fun stringValue(value: Any?, where: String): String = value as? String ?: throw BootstrapAssertionError("expected fixture string at $where")

private fun assertTree(document: HtmlDocument, expectedRoots: List<*>) {
    expect(document.rootCount).toBe(expectedRoots.size)
    expect(document.firstRoot).toBe(if (expectedRoots.isEmpty()) -1 else 0)
    var root = if (document.rootCount == 0) -1 else document.firstRoot
    for (expected in expectedRoots) {
        expect(root >= 0).toBeTrue()
        assertNode(document, expected, root)
        root = document.nodeAt(root).nextSiblingIndex
    }
    expect(root).toBe(-1)
}

private fun assertNode(document: HtmlDocument, expected: Any?, index: Int) {
    val actual = document.nodeAt(index)
    if (expected is String) {
        expect(actual.kind).toBe(HtmlNodeKind.TEXT)
        expect(actual.text).toBe(expected)
        expect(actual.firstChildIndex).toBe(-1)
        expect(actual.attributeCount).toBe(0)
        return
    }
    val element = objectValue(expected, "tree element")
    expect(actual.kind).toBe(HtmlNodeKind.ELEMENT)
    expect(actual.tag).toBe(stringValue(required(element, "tag"), "tag"))
    val expectedAttributes = objectValue(required(element, "attributes"), "attributes")
    expect(actual.attributeCount).toBe(expectedAttributes.size)
    if (actual.attributeCount == 0) expect(actual.firstAttributeIndex).toBe(-1)
    var attributeIndex = actual.firstAttributeIndex
    for ((name, value) in expectedAttributes) {
        val actualAttribute = document.attributeAt(attributeIndex++)
        expect(actualAttribute.name).toBe(name)
        expect(actualAttribute.value).toBe(value)
    }
    val expectedChildren = arrayValue(required(element, "children"), "children")
    var child = actual.firstChildIndex
    for (expectedChild in expectedChildren) {
        expect(child >= 0).toBeTrue()
        assertNode(document, expectedChild, child)
        child = document.nodeAt(child).nextSiblingIndex
    }
    expect(child).toBe(-1)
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

fun buildSuite(): Suite {
    val suite = Suite()

    suite.add("historical-web/sharedHttpHtmlAndExchangeFixturesReplayExactly") {
        val root = fixtureRoot()
        val http = objectValue(required(root, "http-0.9"), "http-0.9")
        val requests = arrayValue(required(http, "requests"), "requests")
        expect(requests.isNotEmpty()).toBeTrue()
        for (raw in requests) {
            val request = objectValue(raw, "request")
            val address = stringValue(required(request, "address"), "address").toByteArray(StandardCharsets.US_ASCII)
            val fixtureWire = decodeHex(stringValue(required(request, "wire_hex"), "wire_hex"))
            val canonical = ascii("GET ") + address + byteArrayOf('\r'.code.toByte(), '\n'.code.toByte())
            expect((Http09.encodeRequest(address)).toList()).toBe(canonical.toList())
            expect((Http09.parseRequest(fixtureWire)).toList()).toBe(address.toList())
        }
        val invalidAddresses = arrayValue(required(http, "invalid_addresses"), "invalid_addresses")
        val invalidRequests = arrayValue(required(http, "invalid_request_hex"), "invalid_request_hex")
        val responses = arrayValue(required(http, "responses"), "responses")
        val invalidResponses = arrayValue(required(http, "invalid_response_hex"), "invalid_response_hex")
        expect(invalidAddresses.isNotEmpty() && invalidRequests.isNotEmpty() && responses.isNotEmpty() && invalidResponses.isNotEmpty()).toBeTrue()
        for (raw in invalidAddresses) {
            val error = try {
                Http09.encodeRequest(stringValue(raw, "invalid address").toByteArray(StandardCharsets.UTF_8))
                throw BootstrapAssertionError("expected HistoricalWebException to be thrown")
            } catch (caught: HistoricalWebException) {
                caught
            }
            expect(error.kind).toBe(HistoricalWebErrorKind.INVALID_ADDRESS)
        }
        for (raw in invalidRequests) {
            val error = try {
                Http09.parseRequest(decodeHex(stringValue(raw, "invalid request")))
                throw BootstrapAssertionError("expected HistoricalWebException to be thrown")
            } catch (caught: HistoricalWebException) {
                caught
            }
            expect(error.kind).toBe(HistoricalWebErrorKind.INVALID_REQUEST)
        }
        for (raw in responses) {
            val response = objectValue(raw, "response")
            val expected = stringValue(required(response, "body"), "body")
            expect(Http09.decodeResponse(decodeHex(stringValue(required(response, "wire_hex"), "wire_hex")))).toBe(expected)
        }
        for (raw in invalidResponses) {
            val error = try {
                Http09.decodeResponse(decodeHex(stringValue(raw, "invalid response")))
                throw BootstrapAssertionError("expected HistoricalWebException to be thrown")
            } catch (caught: HistoricalWebException) {
                caught
            }
            expect(error.kind).toBe(HistoricalWebErrorKind.INVALID_RESPONSE)
        }

        val htmlCases = arrayValue(required(root, "html-tags-1992"), "html-tags-1992")
        expect(htmlCases.isNotEmpty()).toBeTrue()
        for (raw in htmlCases) {
            val html = objectValue(raw, "html case")
            val document = HtmlTags1992.parse(stringValue(required(html, "source"), "source"))
            expect(validArena(document)).toBeTrue()
            assertTree(document, arrayValue(required(html, "tree"), "tree"))
        }
        val exchanges = arrayValue(required(root, "exchanges"), "exchanges")
        expect(exchanges.isNotEmpty()).toBeTrue()
        for (raw in exchanges) {
            val exchange = objectValue(raw, "exchange")
            val address = stringValue(required(exchange, "address"), "address").toByteArray(StandardCharsets.US_ASCII)
            expect((Http09.parseRequest(decodeHex(stringValue(required(exchange, "request_hex"), "request_hex")))).toList()).toBe(address.toList())
            val body = Http09.decodeResponse(decodeHex(stringValue(required(exchange, "response_hex"), "response_hex")))
            assertTree(HtmlTags1992.parse(body), arrayValue(required(exchange, "tree"), "tree"))
        }
        Verdict.Pass
    }

    suite.add("historical-web/allUtf16CodeUnitsAdmitExactlyWhenNotIsolatedSurrogates") {
        for (value in 0..0xffff) {
            val unit = value.toChar()
            val input = String(charArrayOf(unit))
            if (Character.isSurrogate(unit)) {
                val error = try {
                    HtmlTags1992.parse(input)
                    throw BootstrapAssertionError("expected HistoricalWebException to be thrown")
                } catch (caught: HistoricalWebException) {
                    caught
                }
                expect(error.kind).toBe(HistoricalWebErrorKind.INVALID_UNICODE)
                expect(error.offset).toBe(0)
            } else {
                val parsed = HtmlTags1992.parse(input)
                expect(parsed.rootCount).toBe(1)
                expect(parsed.nodeAt(parsed.firstRoot).text).toBe(input)
            }
        }
        expect(HtmlTags1992.parse("\u0000😀").nodeAt(0).text).toBe("\u0000😀")
        Verdict.Pass
    }

    suite.add("historical-web/allResponseOctetsCheckUnsignedAsciiAdmission") {
        for (value in 0..255) {
            val bytes = byteArrayOf(value.toByte())
            if (value <= 0x7f) {
                expect(Http09.decodeResponse(bytes)).toBe(value.toChar().toString())
            } else {
                val error = try {
                    Http09.decodeResponse(bytes)
                    throw BootstrapAssertionError("expected HistoricalWebException to be thrown")
                } catch (caught: HistoricalWebException) {
                    caught
                }
                expect(error.kind).toBe(HistoricalWebErrorKind.INVALID_RESPONSE)
                expect(error.offset).toBe(0)
            }
        }
        Verdict.Pass
    }

    suite.add("historical-web/exhaustiveRequestPayloadAndTerminatorPairsMatchCompleteWireOracle") {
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
                        expect(expected).toBeNotNull()
                        expected!!  // smart-cast to non-null, as assertNotNull did
                        expect(actual.toList()).toBe(expected.toList())
                    } catch (error: HistoricalWebException) {
                        expect(expected).toBeNull()
                        expect(error.kind).toBe(HistoricalWebErrorKind.INVALID_REQUEST)
                    }
                    checked++
                }
            }
        }
        expect(checked).toBe(131586)
        Verdict.Pass
    }

    suite.add("historical-web/seededPropertiesCoverArbitraryWiresAndGuaranteedValidAddresses") {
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
        Verdict.Pass
    }

    suite.add("historical-web/deterministicFuzzUsesFullWireHttpOracleAndSemanticArenaEdges") {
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
        expect(report.isClean).toBeTrue()
        expect(report.iterations).toBe(2500)
        expect(report.coverageTier).toBe(CoverageTier.CALLER_REPORTED)
        Verdict.Pass
    }

    suite.add("historical-web/htmlCollectionsCannotBeMutatedThroughJvmMutableListCasts") {
        val document = HtmlTags1992.parse("<A HREF=x>body</A>")
        val mutableNodes = document.nodes as MutableList<HtmlNode>
        val mutableAttributes = document.attributes as MutableList<HtmlAttribute>
        expectThrown { mutableNodes[0] = mutableNodes[0].copy(text = "changed") }.toThrow<UnsupportedOperationException>()
        expectThrown { mutableNodes.add(mutableNodes[0]) }.toThrow<UnsupportedOperationException>()
        expectThrown { mutableAttributes.clear() }.toThrow<UnsupportedOperationException>()
        expectThrown { document.nodeAt(-1) }.toThrow<IndexOutOfBoundsException>()
        expectThrown { document.attributeAt(document.attributeCount) }.toThrow<IndexOutOfBoundsException>()
        Verdict.Pass
    }

    suite.add("historical-web/ownershipAnchorRawTextScopesAndDeepMalformedEndsStayValid") {
        val source = "\u0000😀prefix<TITLE>head</TITLE>suffix<A NAME HREF=/index NAME='' TYPE=x HREF=/ignored>left<!-- c --><unknown>right</A>"
        val document = HtmlTags1992.parse(source)
        expect(validArena(document)).toBeTrue()
        expect(document.nodeAt(document.firstRoot).text).toBe("\u0000😀prefix")
        val anchor = document.nodes.first { it.kind == HtmlNodeKind.ELEMENT && it.tag == "a" }
        expect(anchor.attributeCount).toBe(3)
        expect(document.attributeAt(anchor.firstAttributeIndex).value).toBeNull()
        expect(document.attributeAt(anchor.firstAttributeIndex + 1).value).toBe("/index")
        expect(document.attributeAt(anchor.firstAttributeIndex + 2).value).toBe("x")
        expect(document.nodeAt(anchor.firstChildIndex).text).toBe("leftright")

        val raw = HtmlTags1992.parse("<TITLE>pre</TITLE>prefix<XMP>é😀</XMP>tail<LISTING>水</LISTING>end<PLAINTEXT>🛰")
        expect(validArena(raw)).toBeTrue()
        for ((tag, text) in listOf("xmp" to "é😀", "listing" to "水", "plaintext" to "🛰")) {
            val element = raw.nodes.first { it.kind == HtmlNodeKind.ELEMENT && it.tag == tag }
            expect(raw.nodeAt(element.firstChildIndex).text).toBe(text)
            expect(raw.nodeAt(element.firstChildIndex).nextSiblingIndex).toBe(-1)
        }

        val depth = 12000
        val deepSource = "<ADDRESS>".repeat(depth) + "x</A></A>" + "</ADDRESS>".repeat(depth)
        val deep = HtmlTags1992.parse(deepSource)
        expect(deep.nodeCount).toBe(depth + 1)
        expect(validArena(deep)).toBeTrue()
        expect(deep.nodeAt(deep.nodeCount - 1).text).toBe("x")

        val scopes = HtmlTags1992.parse("<UL><LI>outer<MENU><LI>inner</MENU><LI>next</UL><DL><DT>a<DL><DD>b<DT>c</DL><DD>d</DL>")
        expect(validArena(scopes)).toBeTrue()
        expect(scopes.nodes.count { it.kind == HtmlNodeKind.ELEMENT && it.tag in setOf("li", "dt", "dd") }).toBe(7)
        Verdict.Pass
    }

    suite.add("historical-web/exactDiagnosticsResponseBytesAndDefensiveByteSnapshots") {
        val invalidAddress = try {
            Http09.encodeRequest(byteArrayOf())
            throw BootstrapAssertionError("expected HistoricalWebException to be thrown")
        } catch (caught: HistoricalWebException) {
            caught
        }
        expect(invalidAddress.kind).toBe(HistoricalWebErrorKind.INVALID_ADDRESS)
        expect(invalidAddress.offset).toBeNull()
        val mismatch = try {
            Http09.parseRequest(ascii("GEt /x\n"))
            throw BootstrapAssertionError("expected HistoricalWebException to be thrown")
        } catch (caught: HistoricalWebException) {
            caught
        }
        expect(mismatch.offset).toBe(2)
        val short = try {
            Http09.parseRequest(ascii("GE"))
            throw BootstrapAssertionError("expected HistoricalWebException to be thrown")
        } catch (caught: HistoricalWebException) {
            caught
        }
        expect(short.offset).toBe(2)
        expect(Http09.decodeResponse(byteArrayOf(65, 0))).toBe("A\u0000")

        val address = ascii("/snapshot")
        val encoded = Http09.encodeRequest(address)
        address[0] = '!'.code.toByte()
        expect(encoded.toList()).toBe((ascii("GET /snapshot\r\n")).toList())
        val wire = ascii("GET /copy\n")
        val parsed = Http09.parseRequest(wire)
        wire[4] = '!'.code.toByte()
        expect(parsed.toList()).toBe((ascii("/copy")).toList())
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
