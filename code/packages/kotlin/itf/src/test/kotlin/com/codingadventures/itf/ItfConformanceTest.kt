package com.codingadventures.itf

import com.codingadventures.testbootstrapkt.l0.Suite
import java.io.InputStream
import java.nio.ByteBuffer
import java.nio.charset.CodingErrorAction
import java.nio.charset.StandardCharsets
import java.nio.file.Files
import java.nio.file.Path
import java.security.MessageDigest
import java.util.HexFormat

/**
 * Standard conformance test suite reading the canonical barcode-symbologies-v1 cases.json fixture in Kotlin.
 */
class ItfConformanceTest {
    companion object {
        private const val MAX_FIXTURE_BYTES: Int = 131_072

        private fun sha256(value: String): String {
            val digest = MessageDigest.getInstance("SHA-256")
            val hash = digest.digest(value.toByteArray(StandardCharsets.UTF_8))
            return HexFormat.of().formatHex(hash)
        }

        private fun locateCasesFixture(): Path {
            val relativePath = Path.of("code", "specs", "fixtures", "barcode-symbologies-v1", "cases.json")
            var current: Path? = Path.of("").toAbsolutePath()
            while (current != null) {
                var candidate = current.resolve(relativePath)
                if (Files.isRegularFile(candidate)) {
                    return candidate
                }
                candidate = current.resolve("specs/fixtures/barcode-symbologies-v1/cases.json")
                if (Files.isRegularFile(candidate)) {
                    return candidate
                }
                current = current.parent
            }
            error("Could not find barcode-symbologies-v1 cases.json")
        }

        private fun loadCasesJson(): Node {
            val fixturePath = locateCasesFixture()
            val bytes: ByteArray
            Files.newInputStream(fixturePath).use { input: InputStream ->
                bytes = input.readNBytes(MAX_FIXTURE_BYTES + 1)
            }
            if (bytes.size > MAX_FIXTURE_BYTES) {
                error("Fixture exceeds max bounded byte limit: ${bytes.size}")
            }
            // A strict decode plus a duplicate-member scan stand in for the old
            // STRICT_DUPLICATE_DETECTION reader: a fixture may not say two things at once.
            val text = StandardCharsets.UTF_8.newDecoder()
                .onMalformedInput(CodingErrorAction.REPORT)
                .onUnmappableCharacter(CodingErrorAction.REPORT)
                .decode(ByteBuffer.wrap(bytes)).toString()
            DuplicateKeys.reject(text)
            return Node.parse(text)
        }

        private fun materializeInput(inputNode: Node): String {
            if (inputNode.has("text")) {
                return inputNode.get("text").asText()
            }
            val repeat = inputNode.get("repeat")
            val text = repeat.get("text").asText()
            val count = repeat.get("count").asInt()
            return text.repeat(count)
        }

        private fun computeRunLengths(modules: String): List<Int> {
            val runs = ArrayList<Int>()
            if (modules.isEmpty()) {
                return runs
            }
            var current = modules[0]
            var count = 1
            for (i in 1 until modules.length) {
                val ch = modules[i]
                if (ch == current) {
                    count++
                } else {
                    runs.add(count)
                    current = ch
                    count = 1
                }
            }
            runs.add(count)
            return runs
        }
    }

    /** The `>= 10 ITF cases` guard that used to run inside the dynamic-test factory. */
    fun testCanonicalItfCaseCount() {
        assertTrue(itfCases().size >= 10, "Expected at least 10 ITF conformance cases")
    }

    private fun itfCases(): List<Node> =
        loadCasesJson().get("cases").filter { it.path("symbology").asText() == "itf" }

    /** One TAP case per canonical ITF fixture row (the former dynamic tests). */
    fun registerCanonicalItfCases(suite: Suite) {
        for (testCase in itfCases()) {
            val id = testCase.get("id").asText()
            suite.test(id) {
                val input = materializeInput(testCase.get("input"))
                val expected = testCase.get("expected")

                if (expected.has("error")) {
                    val expectedError = expected.get("error").asText()
                    val ex = assertFailsWith<InvalidItfInputException> {
                        Itf.normalizeItf(input)
                    }
                    assertEquals(expectedError, ex.errorId)
                    return@test
                }

                val normalized = Itf.normalizeItf(input)
                val encodedPairs = Itf.encodeItf(input)

                val modulesBuilder = StringBuilder(ItfConstants.START_PATTERN)
                for (pair in encodedPairs) {
                    modulesBuilder.append(pair.binaryPattern)
                }
                modulesBuilder.append(ItfConstants.STOP_PATTERN)
                val modules = modulesBuilder.toString()

                val runs = computeRunLengths(modules)

                if (expected.has("normalized")) {
                    assertEquals(expected.get("normalized").asText(), normalized)
                    assertEquals(expected.get("modules").asText(), modules)

                    val expectedRuns = ArrayList<Int>()
                    for (runNode in expected.get("run_lengths")) {
                        expectedRuns.add(runNode.asInt())
                    }
                    assertEquals(expectedRuns, runs)
                } else {
                    assertEquals(expected.get("normalized_sha256").asText(), sha256(normalized))
                    assertEquals(expected.get("run_count").asInt(), runs.size)

                    val compactRuns = "[" + runs.joinToString(",") + "]"
                    assertEquals(expected.get("run_lengths_sha256").asText(), sha256(compactRuns))
                }

                assertEquals(expected.get("module_count").asInt(), modules.length)
                assertEquals(expected.get("module_sha256").asText(), sha256(modules))
            }
        }
    }
}
