package com.codingadventures.canonicalcbor

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import com.fasterxml.jackson.databind.ObjectMapper
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.nio.file.Files
import java.nio.file.Path
import java.util.HexFormat
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    val t = PortableConformanceTest()

    add(suite, "exact_portable_bytes_match_shared_oracle", t::exactPortableBytesMatchSharedOracle)
    add(suite, "unsigned_maximum_uses_all_eight_argument_bytes", t::unsignedMaximumUsesAllEightArgumentBytes)
    add(suite, "errors_never_reflect_payload_bytes", t::errorsNeverReflectPayloadBytes)
    add(suite, "public_values_defend_bytes_and_checked_append_publishes_atomically", t::publicValuesDefendBytesAndCheckedAppendPublishesAtomically)
    add(suite, "text_rejects_unpaired_surrogates_without_replacement_encoding", t::textRejectsUnpairedSurrogatesWithoutReplacementEncoding)
    add(suite, "oversized_utf8_is_rejected_before_publishing", t::oversizedUtf8IsRejectedBeforePublishing)

    exitProcess(L0Runner.runMain(suite, args))
}

private fun add(suite: Suite, id: String, body: () -> Unit) {
    suite.add(id) {
        try {
            body()
            Verdict.Pass
        } catch (e: BootstrapAssertionError) {
            Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, e.message)
        }
    }
}

private inline fun <reified E : Throwable> expectThrows(context: String = "", action: () -> Unit): E {
    try {
        action()
    } catch (caught: Throwable) {
        if (caught is E) {
            return caught
        }
        val prefix = if (context.isEmpty()) "" else "$context: "
        throw BootstrapAssertionError("${prefix}expected ${E::class.java.name}, got ${caught::class.java.name}")
    }
    val prefix = if (context.isEmpty()) "" else "$context: "
    throw BootstrapAssertionError("${prefix}expected ${E::class.java.name}, but action returned normally")
}

/** Executes every language-neutral CBR01 vector against the Kotlin lane. */
class PortableConformanceTest {
    fun exactPortableBytesMatchSharedOracle() {
        val root = json.readTree(Files.readString(findFixture()))
        expect(root.path("schema_version").asInt()).toBe(1)
        expect(root.path("profile").asText()).toBe("rfc8949-section-4.2.3-length-first")
        expect(root.path("limits").path("max_nesting_depth").asInt()).toBe(CanonicalCbor.MAX_NESTING_DEPTH)
        expect(root.path("limits").path("max_encoded_bytes").asInt()).toBe(CanonicalCbor.MAX_ENCODED_BYTES)
        expect(root.path("cases").size()).toBe(55)

        for (testCase in root.path("cases")) {
            val id = testCase.path("id").asText()
            val operation = testCase.path("operation").asText()
            val input = testCase.path("input").asText()
            val expected = testCase.path("expected").asText()
            when (operation) {
                "round-trip" -> expect(CanonicalCbor.encodeChecked(CanonicalCbor.decode(fromHex(input)))).toEqual(fromHex(expected))
                "decode-error" -> {
                    val wire = if (input.startsWith("nested-array-wire:"))
                        nestedArrayWire(input.substringAfterLast(':').toInt()) else fromHex(input)
                    assertError(expected, id) { CanonicalCbor.decode(wire) }
                }
                "encode-map" -> expect(CanonicalCbor.encodeChecked(mapValue(input))).toEqual(fromHex(expected))
                "generated-round-trip" -> expect(CanonicalCbor.encodeChecked(generatedValue(input))).toEqual(generatedWire(expected))
                "encode-error" -> {
                    val value = if (input == "duplicate-map-key")
                        mapValue("6161=00;6161=01") else generatedValue(input)
                    assertError(expected, id) { CanonicalCbor.encodeChecked(value) }
                    val destination = ByteArrayOutputStream().apply { write(0xaa) }
                    assertError(expected, id) { CanonicalCbor.encodeIntoChecked(value, destination) }
                    expect(destination.toByteArray()).toEqual(byteArrayOf(0xaa.toByte()))
                }
                else -> error("$id: unknown operation")
            }
        }
    }

    fun unsignedMaximumUsesAllEightArgumentBytes() {
        val value = CborValue.Unsigned(ULong.MAX_VALUE)
        expect(CanonicalCbor.encodeChecked(value)).toEqual(fromHex("1bffffffffffffffff"))
        expect(CanonicalCbor.decode(fromHex("1bffffffffffffffff"))).toBe(value)
    }

    fun errorsNeverReflectPayloadBytes() {
        val error = expectThrows<CborException> { CanonicalCbor.decode(fromHex("63e298")) }
        expect(error.id).toBe("length-too-large")
        val msg = error.message ?: ""
        expect(msg.startsWith("canonical-cbor:")).toBeTrue()
        expect(msg.contains("e298")).toBeFalse()
    }

    fun publicValuesDefendBytesAndCheckedAppendPublishesAtomically() {
        val source = byteArrayOf(1, 2, 3)
        val value = CborValue.Bytes(source)
        source[0] = 9
        expect(value.value).toEqual(byteArrayOf(1, 2, 3))
        expect(value).toBe(CborValue.Bytes(byteArrayOf(1, 2, 3)))
        expect(value.hashCode()).toBe(CborValue.Bytes(byteArrayOf(1, 2, 3)).hashCode())
        expect(value.toString()).toBe("Bytes(length=3)")
        expect(CborValue.Array(CborValue.Null)).toBe(CborValue.Array(listOf(CborValue.Null)))

        val destination = ByteArrayOutputStream().apply { write(0xaa) }
        CanonicalCbor.encodeIntoChecked(CborValue.Unsigned(24u), destination)
        expect(destination.toByteArray()).toEqual(fromHex("aa1818"))
        expectThrown { CborException("unknown-id") }.toThrow<IllegalArgumentException>()
    }

    fun textRejectsUnpairedSurrogatesWithoutReplacementEncoding() {
        expectThrown { CborValue.Text("\ud800") }.toThrow<IllegalArgumentException>()
        expectThrown { CborValue.Text("\udc00") }.toThrow<IllegalArgumentException>()
        expect(CanonicalCbor.encodeChecked(CborValue.Text("\ud83d\ude00"))).toEqual(fromHex("64f09f9880"))
    }

    fun oversizedUtf8IsRejectedBeforePublishing() {
        val value = CborValue.Text("\u0800".repeat(400_000))
        assertError("encode-too-large", "large-text") { CanonicalCbor.encodeChecked(value) }
        val destination = ByteArrayOutputStream().apply { write(0xaa) }
        assertError("encode-too-large", "large-text-append") {
            CanonicalCbor.encodeIntoChecked(value, destination)
        }
        expect(destination.toByteArray()).toEqual(byteArrayOf(0xaa.toByte()))
    }

    private fun assertError(id: String, caseId: String, action: () -> Unit) {
        val error = expectThrows<CborException>(caseId) { action() }
        expect(error.id).toBe(id)
        expect((error.message ?: "").startsWith("canonical-cbor:")).toBeTrue()
    }

    private fun mapValue(specification: String): CborValue.Map = CborValue.Map(
        specification.split(';').map { fragment ->
            val (key, value) = fragment.split('=', limit = 2)
            CborValue.MapEntry(CanonicalCbor.decode(fromHex(key)), CanonicalCbor.decode(fromHex(value)))
        }
    )

    private fun generatedValue(specification: String): CborValue {
        if (specification.startsWith("nested-array:")) {
            var value: CborValue = CborValue.Null
            repeat(specification.substringAfterLast(':').toInt()) {
                value = CborValue.Array(listOf(value))
            }
            return value
        }
        val parts = specification.split(':')
        return CborValue.Bytes(ByteArray(parts[1].toInt()) { fromHex(parts[2])[0] })
    }

    private fun generatedWire(specification: String): ByteArray {
        if (specification.startsWith("wire:nested-array:")) {
            return nestedArrayWire(specification.substringAfterLast(':').toInt())
        }
        val parts = specification.split(':')
        val length = parts[2].toInt()
        val output = ByteArrayOutputStream(length + 9)
        when {
            length <= 23 -> output.write(0x40 or length)
            length <= 0xff -> { output.write(0x58); output.write(length) }
            length <= 0xffff -> { output.write(0x59); output.write(length ushr 8); output.write(length) }
            else -> {
                output.write(0x5a); output.write(length ushr 24); output.write(length ushr 16)
                output.write(length ushr 8); output.write(length)
            }
        }
        val repeated = fromHex(parts[3])[0]
        repeat(length) { output.write(repeated.toInt()) }
        return output.toByteArray()
    }

    private fun nestedArrayWire(depth: Int): ByteArray = ByteArray(depth + 1) { index ->
        if (index == depth) 0xf6.toByte() else 0x81.toByte()
    }

    companion object {
        private val json = ObjectMapper()
        private val hex = HexFormat.of()

        private fun fromHex(value: String): ByteArray = hex.parseHex(value)

        private fun findFixture(): Path {
            var directory: Path? = Path.of("").toAbsolutePath()
            while (directory != null) {
                val candidate = directory.resolve("code/specs/fixtures/canonical-cbor-v1/cases.json")
                if (Files.isRegularFile(candidate)) return candidate
                directory = directory.parent
            }
            throw IOException("canonical-cbor-v1 fixture not found")
        }
    }
}
