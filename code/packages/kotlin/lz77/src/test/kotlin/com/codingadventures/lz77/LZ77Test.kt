// ============================================================================
// LZ77Test.kt — CMP00: LZ77 Compression Tests
// ============================================================================

package com.codingadventures.lz77

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    LZ77Test().register(suite)
    HostileHeadersTest().register(suite)
    exitProcess(L0Runner.runMain(suite, args))
}

internal fun addTest(suite: Suite, id: String, body: () -> Unit) {
    suite.add(id) {
        try {
            body()
            Verdict.Pass
        } catch (e: BootstrapAssertionError) {
            Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, e.message)
        }
    }
}

class LZ77Test {

    fun register(suite: Suite) {
        addTest(suite, "roundTrip/helloWorld", ::roundTrip_helloWorld)
        addTest(suite, "roundTrip/aaabbc", ::roundTrip_aaabbc)
        addTest(suite, "roundTrip/repeatedPattern", ::roundTrip_repeatedPattern)
        addTest(suite, "roundTrip/loremIpsum", ::roundTrip_loremIpsum)
        addTest(suite, "roundTrip/all256Bytes", ::roundTrip_all256Bytes)
        addTest(suite, "roundTrip/binaryData", ::roundTrip_binaryData)
        addTest(suite, "roundTrip/longInput", ::roundTrip_longInput)
        addTest(suite, "roundTrip/singleByte", ::roundTrip_singleByte)
        addTest(suite, "roundTrip/twoBytes", ::roundTrip_twoBytes)
        addTest(suite, "roundTrip/singleRepeated", ::roundTrip_singleRepeated)
        addTest(suite, "roundTrip/newlineHeavy", ::roundTrip_newlineHeavy)
        addTest(suite, "roundTrip/nullBytes", ::roundTrip_nullBytes)

        addTest(suite, "tokens/encodeSimpleABABAB", ::encode_simpleABABAB)
        addTest(suite, "tokens/encodeNoRepetitionAllLiterals", ::encode_noRepetition_allLiterals)
        addTest(suite, "tokens/encodeAAAAAAAHasBackRef", ::encode_AAAAAAA_hasBackRef)
        addTest(suite, "tokens/tokenLiteral", ::token_literal)
        addTest(suite, "tokens/tokenMatch", ::token_match)

        addTest(suite, "wireFormat/empty", ::wireFormat_empty)
        addTest(suite, "wireFormat/tokenCountField", ::wireFormat_tokenCountField)
        addTest(suite, "wireFormat/offsetBigEndian", ::wireFormat_offsetBigEndian)

        addTest(suite, "edge/compressNull", ::compress_null)
        addTest(suite, "edge/compressEmpty", ::compress_empty)
        addTest(suite, "edge/decompressNull", ::decompress_null)
        addTest(suite, "edge/decompressTooShort", ::decompress_tooShort)
        for (sym in listOf(0, 65, 127, 255)) {
            addTest(suite, "edge/roundTripSingleSymbol_$sym") { roundTrip_singleSymbol(sym) }
        }
        addTest(suite, "edge/roundTripHighByteValues", ::roundTrip_highByteValues)

        addTest(suite, "overlap/decodeOverlappingMatchRuns", ::decode_overlappingMatch_runs)
        addTest(suite, "overlap/decodeAbOverlap", ::decode_abOverlap)

        addTest(suite, "effectiveness/repeatedPatternShrinks", ::effectiveness_repeatedPattern_shrinks)
        addTest(suite, "effectiveness/repeatedByteShrinks", ::effectiveness_repeatedByte_shrinks)

        addTest(suite, "streaming/decodeWithInitialBuffer", ::decode_withInitialBuffer)

        addTest(suite, "security/decodeCraftedOffsetThrowsOnOOB", ::decode_craftedOffset_throwsOnOOB)
        addTest(suite, "security/decompressCraftedOffsetDoesNotCrash", ::decompress_craftedOffset_doesNotCrash)

        addTest(suite, "determinism/compression", ::deterministicCompression)
        addTest(suite, "determinism/decompression", ::deterministicDecompression)
    }

    // =========================================================================
    // 1. Round-trip
    // =========================================================================

    fun roundTrip_helloWorld() = roundTrip("hello world".toByteArray())
    fun roundTrip_aaabbc() = roundTrip("AAABBC".toByteArray())
    fun roundTrip_repeatedPattern() = roundTrip(repeat("ABCABC".toByteArray(), 100))
    fun roundTrip_loremIpsum() = roundTrip(
        ("Lorem ipsum dolor sit amet, " +
            "consectetur adipiscing elit. Sed do eiusmod tempor.").toByteArray(),
    )
    fun roundTrip_all256Bytes() = roundTrip(ByteArray(256) { it.toByte() })
    fun roundTrip_binaryData() = roundTrip(
        byteArrayOf(0, 1, 2, 3, 255.toByte(), 254.toByte(), 253.toByte(), 128.toByte(), 64, 32),
    )
    fun roundTrip_longInput() = roundTrip(
        repeat("the quick brown fox jumps over the lazy dog ".toByteArray(), 200),
    )
    fun roundTrip_singleByte() = roundTrip(byteArrayOf('A'.code.toByte()))
    fun roundTrip_twoBytes() = roundTrip(byteArrayOf('A'.code.toByte(), 'B'.code.toByte()))
    fun roundTrip_singleRepeated() = roundTrip(ByteArray(100) { 'A'.code.toByte() })
    fun roundTrip_newlineHeavy() = roundTrip(repeat("line\n".toByteArray(), 200))
    fun roundTrip_nullBytes() = roundTrip(ByteArray(100))

    // =========================================================================
    // 2. Token stream correctness
    // =========================================================================

    fun encode_simpleABABAB() {
        val data = "ABABABAB".toByteArray()
        val tokens = LZ77.encode(data)
        expect(LZ77.decode(tokens)).toEqual(data)
    }

    fun encode_noRepetition_allLiterals() {
        val tokens = LZ77.encode(byteArrayOf(1, 2, 3))
        expect(tokens.all { it.isLiteral }).toBeTrue()
    }

    fun encode_AAAAAAA_hasBackRef() {
        val data = "AAAAAAA".toByteArray()
        val tokens = LZ77.encode(data)
        expect(tokens.any { !it.isLiteral }).toBeTrue()
        expect(LZ77.decode(tokens)).toEqual(data)
    }

    fun token_literal() {
        val t = Token.literal(65)
        expect(t.isLiteral).toBeTrue()
        expect(t.offset).toBe(0)
        expect(t.length).toBe(0)
        expect(t.nextChar).toBe(65)
    }

    fun token_match() {
        val t = Token.match(4, 5, 90)
        expect(t.isLiteral).toBeFalse()
        expect(t.offset).toBe(4)
        expect(t.length).toBe(5)
        expect(t.nextChar).toBe(90)
    }

    // =========================================================================
    // 3. Wire format
    // =========================================================================

    fun wireFormat_empty() {
        val result = LZ77.compress(ByteArray(0))
        expect(result.size).toBe(4)
        expect(ByteBuffer.wrap(result).order(ByteOrder.BIG_ENDIAN).getInt()).toBe(0)
    }

    fun wireFormat_tokenCountField() {
        val compressed = LZ77.compress(byteArrayOf('A'.code.toByte()))
        val tokenCount = ByteBuffer.wrap(compressed).order(ByteOrder.BIG_ENDIAN).getInt()
        expect(tokenCount).toBe(1)
    }

    fun wireFormat_offsetBigEndian() {
        val t = Token.match(1000, 5, 65)
        val wire = LZ77.serialiseTokens(listOf(t))
        expect(ByteBuffer.wrap(wire, 0, 4).order(ByteOrder.BIG_ENDIAN).getInt()).toBe(1)
        val offset = ((wire[4].toInt() and 0xFF) shl 8) or (wire[5].toInt() and 0xFF)
        expect(offset).toBe(1000)
        expect(wire[6].toInt() and 0xFF).toBe(5)
        expect(wire[7].toInt() and 0xFF).toBe(65)
    }

    // =========================================================================
    // 4. Edge cases
    // =========================================================================

    fun compress_null() = expect(LZ77.decompress(LZ77.compress(null))).toEqual(ByteArray(0))
    fun compress_empty() = expect(LZ77.decompress(LZ77.compress(ByteArray(0)))).toEqual(ByteArray(0))
    fun decompress_null() = expect(LZ77.decompress(null)).toEqual(ByteArray(0))
    fun decompress_tooShort() = expect(LZ77.decompress(byteArrayOf(0, 0, 0))).toEqual(ByteArray(0))

    fun roundTrip_singleSymbol(sym: Int) = roundTrip(byteArrayOf(sym.toByte()))

    fun roundTrip_highByteValues() = roundTrip(ByteArray(128) { (128 + it).toByte() })

    // =========================================================================
    // 5. Overlapping matches
    // =========================================================================

    fun decode_overlappingMatch_runs() {
        // literal('A'), match(offset=1, length=6, nextChar='Z') -> "AAAAAAAZ"
        val tokens = listOf(Token.literal(65), Token.match(1, 6, 90))
        expect(LZ77.decode(tokens)).toEqual("AAAAAAAZ".toByteArray())
    }

    fun decode_abOverlap() {
        // literal('A'), literal('B'), match(2, 4, 'B') -> "ABABABB"
        val tokens = listOf(
            Token.literal(65),
            Token.literal(66),
            Token.match(2, 4, 66),
        )
        expect(LZ77.decode(tokens)).toEqual("ABABABB".toByteArray())
    }

    // =========================================================================
    // 6. Compression effectiveness
    // =========================================================================

    fun effectiveness_repeatedPattern_shrinks() {
        val data = repeat("ABCABCABC".toByteArray(), 100)
        expect(LZ77.compress(data).size < data.size).toBeTrue()
    }

    fun effectiveness_repeatedByte_shrinks() {
        val data = ByteArray(1000) { 'X'.code.toByte() }
        expect(LZ77.compress(data).size < data.size).toBeTrue()
    }

    // =========================================================================
    // 7. Decode with initial buffer
    // =========================================================================

    fun decode_withInitialBuffer() {
        val seed = "ABCD".toByteArray()
        val tokens = listOf(Token.match(4, 3, 90)) // 'Z'
        val result = LZ77.decode(tokens, seed)
        expect(result).toEqual("ABCDABCZ".toByteArray())
    }

    // =========================================================================
    // 8. Security / robustness
    // =========================================================================

    fun decode_craftedOffset_throwsOnOOB() {
        // A Match token whose offset exceeds the current output buffer size
        // must throw IllegalArgumentException, not ArrayIndexOutOfBoundsException.
        val tokens = listOf(Token.match(65535, 1, 0))
        expectThrown { LZ77.decode(tokens) }.toThrow<IllegalArgumentException>()
    }

    fun decompress_craftedOffset_doesNotCrash() {
        val crafted = byteArrayOf(
            0, 0, 0, 1,                   // token_count = 1
            0xFF.toByte(), 0xFF.toByte(), // offset = 65535
            1,                            // length = 1
            0,                            // nextChar = 0
        )
        expectThrown { LZ77.decompress(crafted) }.toThrow<IllegalArgumentException>()
    }

    // =========================================================================
    // 9. Determinism
    // =========================================================================

    fun deterministicCompression() {
        val data = "the quick brown fox jumps over the lazy dog".toByteArray()
        expect(LZ77.compress(data)).toEqual(LZ77.compress(data))
    }

    fun deterministicDecompression() {
        val compressed = LZ77.compress("hello world hello world".toByteArray())
        expect(LZ77.decompress(compressed)).toEqual(LZ77.decompress(compressed))
    }

    // =========================================================================
    // Helpers
    // =========================================================================

    private fun roundTrip(data: ByteArray) =
        expect(LZ77.decompress(LZ77.compress(data))).toEqual(data)

    private fun repeat(src: ByteArray, times: Int): ByteArray {
        val out = ByteArray(src.size * times)
        repeat(times) { i -> src.copyInto(out, i * src.size) }
        return out
    }
}
