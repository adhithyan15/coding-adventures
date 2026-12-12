// ============================================================================
// LZWTest.kt — CMP03: LZW Compression Tests
// ============================================================================

package com.codingadventures.lzw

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

object LZWTest {

    @JvmStatic
    fun main(args: Array<String>) {
        val suite = Suite()
        register(suite)
        HostileHeadersTest.register(suite)
        exitProcess(L0Runner.runMain(suite, args))
    }

    fun register(suite: Suite) {
        // 1. Round-trip
        suite.registerTest("LZWTest/roundTrip_helloWorld", ::roundTrip_helloWorld)
        suite.registerTest("LZWTest/roundTrip_helloHello", ::roundTrip_helloHello)
        suite.registerTest("LZWTest/roundTrip_aaabbc", ::roundTrip_aaabbc)
        suite.registerTest("LZWTest/roundTrip_repeatedPattern", ::roundTrip_repeatedPattern)
        suite.registerTest("LZWTest/roundTrip_loremIpsum", ::roundTrip_loremIpsum)
        suite.registerTest("LZWTest/roundTrip_all256Bytes", ::roundTrip_all256Bytes)
        suite.registerTest("LZWTest/roundTrip_binaryData", ::roundTrip_binaryData)
        suite.registerTest("LZWTest/roundTrip_longInput", ::roundTrip_longInput)
        suite.registerTest("LZWTest/roundTrip_singleByte", ::roundTrip_singleByte)
        suite.registerTest("LZWTest/roundTrip_twoBytes", ::roundTrip_twoBytes)
        suite.registerTest("LZWTest/roundTrip_singleRepeated", ::roundTrip_singleRepeated)
        suite.registerTest("LZWTest/roundTrip_newlineHeavy", ::roundTrip_newlineHeavy)
        suite.registerTest("LZWTest/roundTrip_nullBytes", ::roundTrip_nullBytes)
        suite.registerTest("LZWTest/roundTrip_highBytes", ::roundTrip_highBytes)
        suite.registerTest("LZWTest/roundTrip_singleSymbol_0") { roundTrip_singleSymbol(0) }
        suite.registerTest("LZWTest/roundTrip_singleSymbol_65") { roundTrip_singleSymbol(65) }
        suite.registerTest("LZWTest/roundTrip_singleSymbol_127") { roundTrip_singleSymbol(127) }
        suite.registerTest("LZWTest/roundTrip_singleSymbol_255") { roundTrip_singleSymbol(255) }

        // 2. Code stream structure
        suite.registerTest("LZWTest/codes_startWithClearCode", ::codes_startWithClearCode)
        suite.registerTest("LZWTest/codes_endWithStopCode", ::codes_endWithStopCode)
        suite.registerTest("LZWTest/codes_repeatedInput_hasCodesAbove257", ::codes_repeatedInput_hasCodesAbove257)
        suite.registerTest("LZWTest/codes_singleByte_roundTrips", ::codes_singleByte_roundTrips)

        // 3. Wire format
        suite.registerTest("LZWTest/wireFormat_originalLengthStoredInHeader", ::wireFormat_originalLengthStoredInHeader)
        suite.registerTest("LZWTest/wireFormat_headerIs4Bytes", ::wireFormat_headerIs4Bytes)
        suite.registerTest("LZWTest/wireFormat_emptyInput_producesHeaderOnly", ::wireFormat_emptyInput_producesHeaderOnly)

        // 4. Edge cases
        suite.registerTest("LZWTest/compress_null", ::compress_null)
        suite.registerTest("LZWTest/compress_empty", ::compress_empty)
        suite.registerTest("LZWTest/decompress_null", ::decompress_null)
        suite.registerTest("LZWTest/decompress_tooShort", ::decompress_tooShort)

        // 5. Tricky token (code == next_code)
        suite.registerTest("LZWTest/trickyToken_aaaa", ::trickyToken_aaaa)
        suite.registerTest("LZWTest/trickyToken_longRun", ::trickyToken_longRun)
        suite.registerTest("LZWTest/trickyToken_ababab", ::trickyToken_ababab)

        // 6. Bit I/O round-trip
        suite.registerTest("LZWTest/bitWriter_bitReader_roundTrip", ::bitWriter_bitReader_roundTrip)
        suite.registerTest("LZWTest/bitWriter_singleBit", ::bitWriter_singleBit)
        suite.registerTest("LZWTest/bitWriter_exactlyOneByte", ::bitWriter_exactlyOneByte)

        // 7. Compression effectiveness
        suite.registerTest("LZWTest/effectiveness_repeatedPattern_shrinks", ::effectiveness_repeatedPattern_shrinks)
        suite.registerTest("LZWTest/effectiveness_repeatedByte_shrinks", ::effectiveness_repeatedByte_shrinks)

        // 8. Security / robustness
        suite.registerTest("LZWTest/decodeCodes_outputLimit_throwsWhenExceeded", ::decodeCodes_outputLimit_throwsWhenExceeded)
        suite.registerTest("LZWTest/decodeCodes_invalidCode_throwsIllegalArgument", ::decodeCodes_invalidCode_throwsIllegalArgument)

        // 9. Determinism
        suite.registerTest("LZWTest/deterministicCompression", ::deterministicCompression)
        suite.registerTest("LZWTest/deterministicDecompression", ::deterministicDecompression)
    }

    // =========================================================================
    // 1. Round-trip
    // =========================================================================

    private fun roundTrip_helloWorld() { roundTrip("hello world".toByteArray()) }
    private fun roundTrip_helloHello() { roundTrip("hello hello hello".toByteArray()) }
    private fun roundTrip_aaabbc() { roundTrip("AAABBC".toByteArray()) }
    private fun roundTrip_repeatedPattern() { roundTrip(repeat("ABCABC".toByteArray(), 100)) }
    private fun roundTrip_loremIpsum() {
        roundTrip("Lorem ipsum dolor sit amet, consectetur adipiscing elit.".toByteArray())
    }
    private fun roundTrip_all256Bytes() {
        roundTrip(ByteArray(256) { it.toByte() })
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
        roundTrip(ByteArray(128) { (128 + it).toByte() })
    }

    private fun roundTrip_singleSymbol(sym: Int) { roundTrip(byteArrayOf(sym.toByte())) }

    // =========================================================================
    // 2. Code stream structure
    // =========================================================================

    private fun codes_startWithClearCode() {
        val codes = LZW.encodeCodes("hello".toByteArray())
        expect(codes.first()).toBe(LZW.CLEAR_CODE)
    }

    private fun codes_endWithStopCode() {
        val codes = LZW.encodeCodes("hello".toByteArray())
        expect(codes.last()).toBe(LZW.STOP_CODE)
    }

    private fun codes_repeatedInput_hasCodesAbove257() {
        val codes = LZW.encodeCodes("ABABABABAB".toByteArray())
        expect(codes.any { it >= LZW.INITIAL_NEXT_CODE }).toBeTrue()
    }

    private fun codes_singleByte_roundTrips() {
        val codes = LZW.encodeCodes(byteArrayOf('X'.code.toByte()))
        val result = LZW.decodeCodes(codes)
        expect(result).toEqual(byteArrayOf('X'.code.toByte()))
    }

    // =========================================================================
    // 3. Wire format
    // =========================================================================

    private fun wireFormat_originalLengthStoredInHeader() {
        for (len in intArrayOf(1, 5, 100)) {
            val data = ByteArray(len) { 'A'.code.toByte() }
            val compressed = LZW.compress(data)
            val stored = ByteBuffer.wrap(compressed).order(ByteOrder.BIG_ENDIAN).getInt()
            expect(stored).toBe(len)
        }
    }

    private fun wireFormat_headerIs4Bytes() {
        val compressed = LZW.compress("A".toByteArray())
        expect(compressed.size).toBeGreaterThan(4)
    }

    private fun wireFormat_emptyInput_producesHeaderOnly() {
        val compressed = LZW.compress(ByteArray(0))
        expect(compressed.size).toBeGreaterThanOrEqual(4)
        val stored = ByteBuffer.wrap(compressed).order(ByteOrder.BIG_ENDIAN).getInt()
        expect(stored).toBe(0)
    }

    // =========================================================================
    // 4. Edge cases
    // =========================================================================

    private fun compress_null() { expect(LZW.decompress(LZW.compress(null))).toEqual(ByteArray(0)) }
    private fun compress_empty() { expect(LZW.decompress(LZW.compress(ByteArray(0)))).toEqual(ByteArray(0)) }
    private fun decompress_null() { expect(LZW.decompress(null)).toEqual(ByteArray(0)) }
    private fun decompress_tooShort() { expect(LZW.decompress(ByteArray(2))).toEqual(ByteArray(0)) }

    // =========================================================================
    // 5. Tricky token (code == next_code)
    // =========================================================================

    private fun trickyToken_aaaa() {
        roundTrip("AAAA".toByteArray())
    }

    private fun trickyToken_longRun() {
        val data = ByteArray(200) { 'Z'.code.toByte() }
        roundTrip(data)
    }

    private fun trickyToken_ababab() {
        roundTrip(repeat("AB".toByteArray(), 50))
    }

    // =========================================================================
    // 6. Bit I/O round-trip
    // =========================================================================

    private fun bitWriter_bitReader_roundTrip() {
        val w = LZW.BitWriter()
        w.write(421, 9)   // 9-bit code
        w.write(258, 9)   // another 9-bit code
        w.write(1023, 10) // 10-bit code
        w.flush()
        val packed = w.toByteArray()

        val r = LZW.BitReader(packed, 0)
        expect(r.read(9)).toBe(421)
        expect(r.read(9)).toBe(258)
        expect(r.read(10)).toBe(1023)
    }

    private fun bitWriter_singleBit() {
        val w = LZW.BitWriter()
        w.write(1, 1)
        w.flush()
        val packed = w.toByteArray()
        expect(packed[0].toInt() and 0xFF).toBe(1)
    }

    private fun bitWriter_exactlyOneByte() {
        val w = LZW.BitWriter()
        w.write(0b10110101, 8)
        w.flush()
        val packed = w.toByteArray()
        expect(packed.size).toBe(1)
        expect(packed[0].toInt() and 0xFF).toBe(0b10110101)
    }

    // =========================================================================
    // 7. Compression effectiveness
    // =========================================================================

    private fun effectiveness_repeatedPattern_shrinks() {
        val data = repeat("ABCABCABC".toByteArray(), 100)
        expect(LZW.compress(data).size).toBeLessThan(data.size)
    }

    private fun effectiveness_repeatedByte_shrinks() {
        val data = ByteArray(1000) { 'X'.code.toByte() }
        expect(LZW.compress(data).size).toBeLessThan(data.size)
    }

    // =========================================================================
    // 8. Security / robustness
    // =========================================================================

    private fun decodeCodes_outputLimit_throwsWhenExceeded() {
        val data = repeat("ABCDEFGH".toByteArray(), 100)
        val codes = LZW.encodeCodes(data)
        expectThrown { LZW.decodeCodes(codes, 1) }.toThrow<IllegalArgumentException>()
    }

    private fun decodeCodes_invalidCode_throwsIllegalArgument() {
        val codes = listOf(LZW.CLEAR_CODE, 65, 9999)
        expectThrown { LZW.decodeCodes(codes) }.toThrow<IllegalArgumentException>()
    }

    // =========================================================================
    // 9. Determinism
    // =========================================================================

    private fun deterministicCompression() {
        val data = "the quick brown fox jumps over the lazy dog".toByteArray()
        expect(LZW.compress(data)).toEqual(LZW.compress(data))
    }

    private fun deterministicDecompression() {
        val compressed = LZW.compress("hello world hello world".toByteArray())
        expect(LZW.decompress(compressed)).toEqual(LZW.decompress(compressed))
    }

    // =========================================================================
    // Helpers
    // =========================================================================

    private fun roundTrip(data: ByteArray) {
        expect(LZW.decompress(LZW.compress(data))).toEqual(data)
    }

    private fun repeat(src: ByteArray, times: Int): ByteArray {
        val out = ByteArray(src.size * times)
        for (i in 0 until times) System.arraycopy(src, 0, out, i * src.size, src.size)
        return out
    }
}
