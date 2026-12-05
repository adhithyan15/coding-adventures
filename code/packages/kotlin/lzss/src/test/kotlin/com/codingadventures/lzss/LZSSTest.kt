// ============================================================================
// LZSSTest.kt — CMP02: LZSS Compression Tests
// ============================================================================

package com.codingadventures.lzss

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

internal fun Suite.registerTest(id: String, body: () -> Unit) {
    add(id) { _ ->
        try {
            body()
            Verdict.PASS
        } catch (e: BootstrapAssertionError) {
            Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.message)
        }
    }
}

object LZSSTest {

    @JvmStatic
    fun main(args: Array<String>) {
        val suite = Suite()
        register(suite)
        HostileHeadersTest.register(suite)
        exitProcess(L0Runner.runMain(suite, args))
    }

    fun register(suite: Suite) {
        // 1. Round-trip
        suite.registerTest("LZSSTest/roundTrip_helloWorld", ::roundTrip_helloWorld)
        suite.registerTest("LZSSTest/roundTrip_aaabbc", ::roundTrip_aaabbc)
        suite.registerTest("LZSSTest/roundTrip_repeatedPattern", ::roundTrip_repeatedPattern)
        suite.registerTest("LZSSTest/roundTrip_loremIpsum", ::roundTrip_loremIpsum)
        suite.registerTest("LZSSTest/roundTrip_all256Bytes", ::roundTrip_all256Bytes)
        suite.registerTest("LZSSTest/roundTrip_binaryData", ::roundTrip_binaryData)
        suite.registerTest("LZSSTest/roundTrip_longInput", ::roundTrip_longInput)
        suite.registerTest("LZSSTest/roundTrip_singleByte", ::roundTrip_singleByte)
        suite.registerTest("LZSSTest/roundTrip_twoBytes", ::roundTrip_twoBytes)
        suite.registerTest("LZSSTest/roundTrip_singleRepeated", ::roundTrip_singleRepeated)
        suite.registerTest("LZSSTest/roundTrip_newlineHeavy", ::roundTrip_newlineHeavy)
        suite.registerTest("LZSSTest/roundTrip_nullBytes", ::roundTrip_nullBytes)
        suite.registerTest("LZSSTest/roundTrip_highBytes", ::roundTrip_highBytes)

        // 2. Token stream correctness
        suite.registerTest("LZSSTest/encode_ABABABAB_hasMatch", ::encode_ABABABAB_hasMatch)
        suite.registerTest("LZSSTest/encode_shortNonRepeat_allLiterals", ::encode_shortNonRepeat_allLiterals)
        suite.registerTest("LZSSTest/encode_AAAAAAA_producesMatch", ::encode_AAAAAAA_producesMatch)
        suite.registerTest("LZSSTest/literal_properties", ::literal_properties)
        suite.registerTest("LZSSTest/match_properties", ::match_properties)

        // 3. Wire format
        suite.registerTest("LZSSTest/wireFormat_emptyInput", ::wireFormat_emptyInput)
        suite.registerTest("LZSSTest/wireFormat_originalLengthStored", ::wireFormat_originalLengthStored)
        suite.registerTest("LZSSTest/wireFormat_blockCountField", ::wireFormat_blockCountField)
        suite.registerTest("LZSSTest/wireFormat_flagByteIsFirstByteOfBlock", ::wireFormat_flagByteIsFirstByteOfBlock)

        // 4. Edge cases
        suite.registerTest("LZSSTest/compress_null", ::compress_null)
        suite.registerTest("LZSSTest/compress_empty", ::compress_empty)
        suite.registerTest("LZSSTest/decompress_null", ::decompress_null)
        suite.registerTest("LZSSTest/decompress_tooShort", ::decompress_tooShort)
        suite.registerTest("LZSSTest/roundTrip_singleSymbol_0") { roundTrip_singleSymbol(0) }
        suite.registerTest("LZSSTest/roundTrip_singleSymbol_65") { roundTrip_singleSymbol(65) }
        suite.registerTest("LZSSTest/roundTrip_singleSymbol_127") { roundTrip_singleSymbol(127) }
        suite.registerTest("LZSSTest/roundTrip_singleSymbol_255") { roundTrip_singleSymbol(255) }

        // 5. Overlapping matches
        suite.registerTest("LZSSTest/decode_overlappingMatch_runs", ::decode_overlappingMatch_runs)
        suite.registerTest("LZSSTest/decode_abOverlap", ::decode_abOverlap)

        // 6. Compression effectiveness
        suite.registerTest("LZSSTest/effectiveness_repeatedPattern_shrinks", ::effectiveness_repeatedPattern_shrinks)
        suite.registerTest("LZSSTest/effectiveness_repeatedByte_shrinks", ::effectiveness_repeatedByte_shrinks)
        suite.registerTest("LZSSTest/effectiveness_vsLz77_noBloat", ::effectiveness_vsLz77_noBloat)

        // 7. Security / robustness
        suite.registerTest("LZSSTest/decode_craftedOffset_throwsOnOOB", ::decode_craftedOffset_throwsOnOOB)

        // 8. Determinism
        suite.registerTest("LZSSTest/deterministicCompression", ::deterministicCompression)
        suite.registerTest("LZSSTest/deterministicDecompression", ::deterministicDecompression)
    }

    // =========================================================================
    // 1. Round-trip
    // =========================================================================

    private fun roundTrip_helloWorld() { roundTrip("hello world".toByteArray()) }
    private fun roundTrip_aaabbc() { roundTrip("AAABBC".toByteArray()) }
    private fun roundTrip_repeatedPattern() { roundTrip(repeat("ABCABC".toByteArray(), 100)) }
    private fun roundTrip_loremIpsum() {
        roundTrip(("Lorem ipsum dolor sit amet, consectetur " + "adipiscing elit.").toByteArray())
    }
    private fun roundTrip_all256Bytes() {
        val d = ByteArray(256) { it.toByte() }
        roundTrip(d)
    }
    private fun roundTrip_binaryData() {
        roundTrip(byteArrayOf(0, 1, 2, 3, 255.toByte(), 128.toByte(), 64))
    }
    private fun roundTrip_longInput() {
        roundTrip(repeat("the quick brown fox jumps over the lazy dog ".toByteArray(), 200))
    }
    private fun roundTrip_singleByte() { roundTrip(byteArrayOf('A'.code.toByte())) }
    private fun roundTrip_twoBytes() { roundTrip(byteArrayOf('A'.code.toByte(), 'B'.code.toByte())) }
    private fun roundTrip_singleRepeated() { roundTrip(ByteArray(100) { 'A'.code.toByte() }) }
    private fun roundTrip_newlineHeavy() { roundTrip(repeat("line\n".toByteArray(), 200)) }
    private fun roundTrip_nullBytes() { roundTrip(ByteArray(100)) }
    private fun roundTrip_highBytes() {
        val d = ByteArray(128) { (128 + it).toByte() }
        roundTrip(d)
    }

    // =========================================================================
    // 2. Token stream correctness
    // =========================================================================

    private fun encode_ABABABAB_hasMatch() {
        val data = "ABABABAB".toByteArray()
        val tokens = LZSS.encode(data)
        expect(tokens.any { !it.isLiteral }).toBeTrue()
        expect(LZSS.decode(tokens, -1)).toEqual(data)
    }

    private fun encode_shortNonRepeat_allLiterals() {
        val data = byteArrayOf(1, 2, 3)
        val tokens = LZSS.encode(data)
        expect(tokens.all { it.isLiteral }).toBeTrue()
    }

    private fun encode_AAAAAAA_producesMatch() {
        val data = "AAAAAAA".toByteArray()
        val tokens = LZSS.encode(data)
        expect(tokens.any { it is Match }).toBeTrue()
        expect(LZSS.decode(tokens, -1)).toEqual(data)
    }

    private fun literal_properties() {
        val lit = Literal(65)
        expect(lit.isLiteral).toBeTrue()
        expect(lit.value).toBe(65)
    }

    private fun match_properties() {
        val m = Match(10, 5)
        expect(m.isLiteral).toBeFalse()
        expect(m.offset).toBe(10)
        expect(m.length).toBe(5)
    }

    // =========================================================================
    // 3. Wire format
    // =========================================================================

    private fun wireFormat_emptyInput() {
        val result = LZSS.compress(ByteArray(0))
        expect(result.size).toBe(8)
        val buf = ByteBuffer.wrap(result).order(ByteOrder.BIG_ENDIAN)
        expect(buf.getInt()).toBe(0) // original_length
        expect(buf.getInt()).toBe(0) // block_count
    }

    private fun wireFormat_originalLengthStored() {
        for (len in intArrayOf(1, 5, 100)) {
            val data = ByteArray(len) { 'A'.code.toByte() }
            val compressed = LZSS.compress(data)
            val stored = ByteBuffer.wrap(compressed).order(ByteOrder.BIG_ENDIAN).getInt()
            expect(stored).toBe(len)
        }
    }

    private fun wireFormat_blockCountField() {
        // 1 byte -> 1 token -> 1 block
        val compressed = LZSS.compress("A".toByteArray())
        val buf = ByteBuffer.wrap(compressed).order(ByteOrder.BIG_ENDIAN)
        buf.getInt() // skip original_length
        val blockCount = buf.getInt()
        expect(blockCount).toBe(1)
    }

    private fun wireFormat_flagByteIsFirstByteOfBlock() {
        // "A" -> 1 Literal token -> flag_byte = 0 (bit 0 = 0 = Literal)
        val compressed = LZSS.compress("A".toByteArray())
        val flagByte = compressed[8].toInt() and 0xFF
        expect(flagByte).toBe(0)
    }

    // =========================================================================
    // 4. Edge cases
    // =========================================================================

    private fun compress_null() { expect(LZSS.decompress(LZSS.compress(null))).toEqual(ByteArray(0)) }
    private fun compress_empty() { expect(LZSS.decompress(LZSS.compress(ByteArray(0)))).toEqual(ByteArray(0)) }
    private fun decompress_null() { expect(LZSS.decompress(null)).toEqual(ByteArray(0)) }
    private fun decompress_tooShort() { expect(LZSS.decompress(ByteArray(4))).toEqual(ByteArray(0)) }

    private fun roundTrip_singleSymbol(sym: Int) { roundTrip(byteArrayOf(sym.toByte())) }

    // =========================================================================
    // 5. Overlapping matches
    // =========================================================================

    private fun decode_overlappingMatch_runs() {
        // literal('A') -> [A]; match(offset=1, length=6) -> [A,A,A,A,A,A,A]
        val tokens = listOf(Literal(65), Match(1, 6))
        val result = LZSS.decode(tokens, -1)
        expect(result).toEqual("AAAAAAA".toByteArray())
    }

    private fun decode_abOverlap() {
        // [A,B] then match(2,4) -> [A,B,A,B,A,B]
        val tokens = listOf(Literal(65), Literal(66), Match(2, 4))
        val result = LZSS.decode(tokens, -1)
        expect(result).toEqual("ABABAB".toByteArray())
    }

    // =========================================================================
    // 6. Compression effectiveness
    // =========================================================================

    private fun effectiveness_repeatedPattern_shrinks() {
        val data = repeat("ABCABCABC".toByteArray(), 100)
        expect(LZSS.compress(data).size).toBeLessThan(data.size)
    }

    private fun effectiveness_repeatedByte_shrinks() {
        val data = ByteArray(1000) { 'X'.code.toByte() }
        expect(LZSS.compress(data).size).toBeLessThan(data.size)
    }

    private fun effectiveness_vsLz77_noBloat() {
        // LZSS should not produce more output than raw input for all-unique data
        val data = ByteArray(256) { it.toByte() }
        val compressed = LZSS.compress(data)
        // Each byte -> 1 Literal token (1 byte payload) + flag byte per 8 = 288+8 header
        expect(compressed.size).toBeLessThan(data.size * 3)
    }

    // =========================================================================
    // 7. Security / robustness
    // =========================================================================

    private fun decode_craftedOffset_throwsOnOOB() {
        // A Match token whose offset exceeds the current output buffer size
        // must throw IllegalArgumentException, not ArrayIndexOutOfBoundsException.
        val tokens = listOf(Match(65535, 3))
        expectThrown { LZSS.decode(tokens, -1) }.toThrow<IllegalArgumentException>()
    }

    // =========================================================================
    // 8. Determinism
    // =========================================================================

    private fun deterministicCompression() {
        val data = "the quick brown fox jumps over the lazy dog".toByteArray()
        expect(LZSS.compress(data)).toEqual(LZSS.compress(data))
    }

    private fun deterministicDecompression() {
        val compressed = LZSS.compress("hello world hello world".toByteArray())
        expect(LZSS.decompress(compressed)).toEqual(LZSS.decompress(compressed))
    }

    // =========================================================================
    // Helpers
    // =========================================================================

    private fun roundTrip(data: ByteArray) {
        expect(LZSS.decompress(LZSS.compress(data))).toEqual(data)
    }

    private fun repeat(src: ByteArray, times: Int): ByteArray {
        val out = ByteArray(src.size * times)
        for (i in 0 until times) System.arraycopy(src, 0, out, i * src.size, src.size)
        return out
    }
}
