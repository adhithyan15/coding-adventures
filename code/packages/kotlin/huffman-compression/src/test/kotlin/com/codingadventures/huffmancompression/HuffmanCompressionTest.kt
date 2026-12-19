// ============================================================================
// HuffmanCompressionTest.kt — CMP04: Huffman Lossless Compression Tests
// ============================================================================
//
// Test organisation
// -----------------
//  1. Round-trip tests (compress → decompress = original)
//  2. Wire format verification (exact byte layout per the CMP04 spec)
//  3. Edge cases (empty, single byte, single repeated symbol, null bytes)
//  4. Compression effectiveness (compressible data shrinks)
//  5. Idempotency (same input → same output every time)
//  6. Error handling (malformed / truncated input)
//
// ============================================================================

package com.codingadventures.huffmancompression

import java.nio.ByteBuffer
import java.nio.ByteOrder
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

// This suite runs on test-bootstrap's L0 runner (suite.add cases, expect matchers).

// =========================================================================
// Hostile input (SEC-003): the code-lengths table is attacker-controlled
// =========================================================================
private fun hostile(entries: List<Pair<Int, Int>>, original: Long, payload: ByteArray): ByteArray {
    val b = ByteBuffer.allocate(8 + entries.size * 2 + payload.size).order(ByteOrder.BIG_ENDIAN)
    b.putInt(original.toInt()).putInt(entries.size)
    for ((s, l) in entries) b.put(s.toByte()).put(l.toByte())
    b.put(payload)
    return b.array()
}

private fun filled(n: Int, v: Int) = ByteArray(n) { v.toByte() }

// =========================================================================
// Private helpers
// =========================================================================
private fun compress(data: ByteArray?) = HuffmanCompression.compress(data)

private fun decompress(data: ByteArray?) = HuffmanCompression.decompress(data)

private fun symbolCountOf(compressed: ByteArray): Int = ByteBuffer.wrap(compressed, 4, 4).order(ByteOrder.BIG_ENDIAN).getInt()

fun buildSuite(): Suite {
    val suite = Suite()

    // =========================================================================
    // 1. Round-trip tests
    // =========================================================================
    suite.add("huffman-compression/roundTrip_simpleAAABBC") {
        val data = "AAABBC".toByteArray()
        expect((decompress(compress(data))).toList()).toBe(data.toList())
        Verdict.Pass
    }

    suite.add("huffman-compression/roundTrip_helloWorld") {
        val data = "hello world".toByteArray()
        expect((decompress(compress(data))).toList()).toBe(data.toList())
        Verdict.Pass
    }

    suite.add("huffman-compression/roundTrip_all256ByteValues") {
        val data = ByteArray(256) { it.toByte() }
        expect((decompress(compress(data))).toList()).toBe(data.toList())
        Verdict.Pass
    }

    suite.add("huffman-compression/roundTrip_all256BytesRepeated") {
        val data = ByteArray(256 * 10) { (it % 256).toByte() }
        expect((decompress(compress(data))).toList()).toBe(data.toList())
        Verdict.Pass
    }

    suite.add("huffman-compression/roundTrip_singleByte") {
        val data = byteArrayOf('X'.code.toByte())
        expect((decompress(compress(data))).toList()).toBe(data.toList())
        Verdict.Pass
    }

    suite.add("huffman-compression/roundTrip_twoBytes") {
        val data = byteArrayOf('A'.code.toByte(), 'B'.code.toByte())
        expect((decompress(compress(data))).toList()).toBe(data.toList())
        Verdict.Pass
    }

    suite.add("huffman-compression/roundTrip_loremIpsum") {
        val data = ("Lorem ipsum dolor sit amet, consectetur adipiscing elit. " +
                    "Sed do eiusmod tempor incididunt ut labore et dolore magna aliqua.").toByteArray()
        expect((decompress(compress(data))).toList()).toBe(data.toList())
        Verdict.Pass
    }

    suite.add("huffman-compression/roundTrip_binaryData") {
        val data = byteArrayOf(0, 1, 2, 3, 255.toByte(), 254.toByte(), 253.toByte(), 128.toByte(), 64, 32)
        expect((decompress(compress(data))).toList()).toBe(data.toList())
        Verdict.Pass
    }

    suite.add("huffman-compression/roundTrip_repeatedPattern") {
        val data = "ABCABC".toByteArray().let { p -> ByteArray(p.size * 100) { i -> p[i % p.size] } }
        expect((decompress(compress(data))).toList()).toBe(data.toList())
        Verdict.Pass
    }

    suite.add("huffman-compression/roundTrip_singleRepeatedByte") {
        val data = ByteArray(100) { 'A'.code.toByte() }
        expect((decompress(compress(data))).toList()).toBe(data.toList())
        Verdict.Pass
    }

    suite.add("huffman-compression/roundTrip_twoSymbolInput") {
        val data = ByteArray(100) { if (it % 2 == 0) 'A'.code.toByte() else 'B'.code.toByte() }
        expect((decompress(compress(data))).toList()).toBe(data.toList())
        Verdict.Pass
    }

    suite.add("huffman-compression/roundTrip_newlineHeavyText") {
        val data = "line\n".toByteArray().let { p -> ByteArray(p.size * 200) { i -> p[i % p.size] } }
        expect((decompress(compress(data))).toList()).toBe(data.toList())
        Verdict.Pass
    }

    suite.add("huffman-compression/roundTrip_longInput") {
        val pat = "the quick brown fox jumps over the lazy dog ".toByteArray()
        val data = ByteArray(pat.size * 500) { i -> pat[i % pat.size] }
        expect((decompress(compress(data))).toList()).toBe(data.toList())
        Verdict.Pass
    }

    // =========================================================================
    // 2. Wire format verification
    // =========================================================================
    suite.add("huffman-compression/wireFormat_emptyInput") {
        val result = compress(ByteArray(0))
        expect(result.size).toBe(8)
        val buf = ByteBuffer.wrap(result).order(ByteOrder.BIG_ENDIAN)
        expect(buf.getInt()).toBe(0)
        expect(buf.getInt()).toBe(0)
        Verdict.Pass
    }

    suite.add("huffman-compression/wireFormat_nullInput") {
        val result = compress(null)
        expect(result.size).toBe(8)
        val buf = ByteBuffer.wrap(result).order(ByteOrder.BIG_ENDIAN)
        expect(buf.getInt()).toBe(0)
        expect(buf.getInt()).toBe(0)
        Verdict.Pass
    }

    /**
     * Verify the exact wire-format bytes for "AAABBC".
     *
     * Frequencies: A=3, B=2, C=1
     * Canonical codes: A→"0" (len 1), B→"10" (len 2), C→"11" (len 2)
     *
     * Header:      00 00 00 06  00 00 00 03
     * Code table:  41 01  42 02  43 02
     * Bit stream:  "000101011" → 0xA8 0x01
     * Total:       16 bytes
     */
    suite.add("huffman-compression/wireFormat_aaabbc_exactBytes") {
        val result = compress("AAABBC".toByteArray())

        val buf = ByteBuffer.wrap(result).order(ByteOrder.BIG_ENDIAN)
        expect(buf.getInt()).toBe(6)
        expect(buf.getInt()).toBe(3)

        expect(result[8].toInt()  and 0xFF).toBe(65)
        expect(result[9].toInt()  and 0xFF).toBe(1)
        expect(result[10].toInt() and 0xFF).toBe(66)
        expect(result[11].toInt() and 0xFF).toBe(2)
        expect(result[12].toInt() and 0xFF).toBe(67)
        expect(result[13].toInt() and 0xFF).toBe(2)

        expect(result[14].toInt() and 0xFF).toBe(0xA8)
        expect(result[15].toInt() and 0xFF).toBe(0x01)

        expect(result.size).toBe(16)
        Verdict.Pass
    }

    listOf(
        listOf<Any>(1),
        listOf<Any>(5),
        listOf<Any>(100),
        listOf<Any>(1000),
    ).forEachIndexed { idx, row ->
        suite.add("huffman-compression/wireFormat_originalLengthField-$idx") {
            val length = row[0] as Int

            val data = ByteArray(length) { 'A'.code.toByte() }
            val compressed = compress(data)
            val stored = ByteBuffer.wrap(compressed).order(ByteOrder.BIG_ENDIAN).getInt()
            expect(stored).toBe(length)
            Verdict.Pass
        }
    }

    suite.add("huffman-compression/wireFormat_symbolCountField") {
        expect(symbolCountOf(compress("A".toByteArray()))).toBe(1)
        expect(symbolCountOf(compress("AB".toByteArray()))).toBe(2)
        expect(symbolCountOf(compress("ABC".toByteArray()))).toBe(3)
        val all256 = ByteArray(256) { it.toByte() }
        expect(symbolCountOf(compress(all256))).toBe(256)
        Verdict.Pass
    }

    suite.add("huffman-compression/wireFormat_codeLengthsTableSorted") {
        val result = compress("AAABBC".toByteArray())
        val n = symbolCountOf(result)
        var prevLen = 0; var prevSym = -1
        for (i in 0 until n) {
            val sym = result[8 + 2 * i].toInt() and 0xFF
            val len = result[8 + 2 * i + 1].toInt() and 0xFF
            expect(len > prevLen || (len == prevLen && sym > prevSym)).toBeTrue()
            prevLen = len; prevSym = sym
        }
        Verdict.Pass
    }

    suite.add("huffman-compression/wireFormat_bitStreamStartsAfterTable") {
        val result = compress("AAABBC".toByteArray())
        val n = symbolCountOf(result)
        val bitsOffset = 8 + 2 * n
        expect(result.size > bitsOffset).toBeTrue()
        Verdict.Pass
    }

    suite.add("huffman-compression/wireFormat_singleByteInput") {
        val result = compress("A".toByteArray())
        val buf = ByteBuffer.wrap(result).order(ByteOrder.BIG_ENDIAN)
        expect(buf.getInt()).toBe(1)
        expect(buf.getInt()).toBe(1)
        expect(result[8].toInt() and 0xFF).toBe(65)
        expect(result[9].toInt() and 0xFF).toBe(1)
        expect(result[10].toInt() and 0xFF).toBe(0x00)
        expect(result.size).toBe(11)
        Verdict.Pass
    }

    // =========================================================================
    // 3. Edge cases
    // =========================================================================
    suite.add("huffman-compression/edgeCase_emptyCompress") {
        val expected = ByteBuffer.allocate(8).order(ByteOrder.BIG_ENDIAN)
            .putInt(0).putInt(0).array()
        expect((compress(ByteArray(0))).toList()).toBe(expected.toList())
        Verdict.Pass
    }

    suite.add("huffman-compression/edgeCase_emptyDecompress") {
        expect((decompress(compress(ByteArray(0)))).toList()).toBe((ByteArray(0)).toList())
        Verdict.Pass
    }

    suite.add("huffman-compression/edgeCase_decompressEmptyBytes") {
        expect((decompress(ByteArray(0))).toList()).toBe((ByteArray(0)).toList())
        Verdict.Pass
    }

    suite.add("huffman-compression/edgeCase_decompressShortHeader") {
        expect((decompress(byteArrayOf(0, 0, 0, 0))).toList()).toBe((ByteArray(0)).toList())
        Verdict.Pass
    }

    suite.add("huffman-compression/edgeCase_decompressNullReturnsEmpty") {
        expect((decompress(null)).toList()).toBe((ByteArray(0)).toList())
        Verdict.Pass
    }

    listOf(
        listOf<Any>(0),
        listOf<Any>(65),
        listOf<Any>(127),
        listOf<Any>(255),
    ).forEachIndexed { idx, row ->
        suite.add("huffman-compression/edgeCase_singleSymbolRoundTrip-$idx") {
            val sym = row[0] as Int

            val data = ByteArray(50) { sym.toByte() }
            expect((decompress(compress(data))).toList()).toBe(data.toList())
            Verdict.Pass
        }
    }

    suite.add("huffman-compression/edgeCase_singleSymbolEncodesToOneBit") {
        val data = ByteArray(8) { 'A'.code.toByte() }
        val result = compress(data)
        val n = symbolCountOf(result)
        expect(n).toBe(1)
        // 8 bits → 1 byte bit stream
        val bitsOffset = 8 + 2 * n
        expect(result.size).toBe(bitsOffset + 1)
        Verdict.Pass
    }

    suite.add("huffman-compression/edgeCase_nullBytes") {
        val data = ByteArray(100) // all zeros
        expect((decompress(compress(data))).toList()).toBe(data.toList())
        Verdict.Pass
    }

    suite.add("huffman-compression/edgeCase_twoSymbolsEqualFrequency") {
        val data = ByteArray(200) { if (it % 2 == 0) 'A'.code.toByte() else 'B'.code.toByte() }
        expect((decompress(compress(data))).toList()).toBe(data.toList())
        Verdict.Pass
    }

    suite.add("huffman-compression/edgeCase_allByteValuesSingleOccurrence") {
        val data = ByteArray(256) { it.toByte() }
        expect((decompress(compress(data))).toList()).toBe(data.toList())
        Verdict.Pass
    }

    suite.add("huffman-compression/edgeCase_highByteValues") {
        val data = ByteArray(128) { (128 + it).toByte() }
        expect((decompress(compress(data))).toList()).toBe(data.toList())
        Verdict.Pass
    }

    // =========================================================================
    // 4. Compression effectiveness
    // =========================================================================
    suite.add("huffman-compression/effectiveness_compressibleInputShrinks") {
        val data = ByteArray(1000).also { d ->
            for (i in 0 until 900) d[i] = 'A'.code.toByte()
            for (i in 900 until 1000) d[i] = 'B'.code.toByte()
        }
        val compressed = compress(data)
        expect(compressed.size < data.size).toBeTrue()
        Verdict.Pass
    }

    suite.add("huffman-compression/effectiveness_repeatedByte_compressesWell") {
        val data = ByteArray(1000) { 'X'.code.toByte() }
        val compressed = compress(data)
        expect(compressed.size < data.size).toBeTrue()
        Verdict.Pass
    }

    suite.add("huffman-compression/effectiveness_uniformDistributionLargerThanOriginal") {
        val data = ByteArray(256) { it.toByte() }
        val compressed = compress(data)
        expect(compressed.size > data.size).toBeTrue()
        Verdict.Pass
    }

    // =========================================================================
    // 5. Idempotency / determinism
    // =========================================================================
    suite.add("huffman-compression/idempotent_deterministicCompression") {
        val data = "the quick brown fox jumps over the lazy dog".toByteArray()
        expect((compress(data)).toList()).toBe((compress(data)).toList())
        Verdict.Pass
    }

    suite.add("huffman-compression/idempotent_deterministicDecompression") {
        val data = "hello world".toByteArray()
        val compressed = compress(data)
        expect((decompress(compressed)).toList()).toBe((decompress(compressed)).toList())
        Verdict.Pass
    }

    suite.add("huffman-compression/idempotent_compressTwiceSameResult") {
        val pat = "ABCABCABC".toByteArray()
        val data = ByteArray(pat.size * 10) { i -> pat[i % pat.size] }
        expect((compress(data)).toList()).toBe((compress(data)).toList())
        Verdict.Pass
    }

    // =========================================================================
    // 6. Error handling
    // =========================================================================
    suite.add("huffman-compression/error_bitStreamExhausted_throwsIllegalArgument") {
        // Craft a header claiming originalLength=100 but supply only 1 bit byte.
        val buf = ByteBuffer.allocate(11).order(ByteOrder.BIG_ENDIAN)
        buf.putInt(100)      // original_length = 100
        buf.putInt(1)        // symbol_count = 1
        buf.put(65.toByte()) // symbol = 'A'
        buf.put(1.toByte())  // code_length = 1
        buf.put(0.toByte())  // 1 byte bit stream (only 8 bits → 8 symbols, need 100)
        val truncated = buf.array()

        expectThrown {
            decompress(truncated)
        }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    suite.add("huffman-compression/hostile_hugeLengthGapRejected") {
        expectThrown {
            decompress(hostile(listOf(0 to 1, 1 to 255), 4, filled(8, 0xFF)))
        }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    suite.add("huffman-compression/hostile_zeroLengthRejected") {
        expectThrown { decompress(hostile(listOf(0 to 0), 1, filled(1, 0))) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    suite.add("huffman-compression/hostile_oversubscribedRejected") {
        expectThrown {
            decompress(hostile(listOf(0 to 1, 1 to 1, 2 to 1), 1, filled(1, 0)))
        }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    suite.add("huffman-compression/hostile_unsortedRejected") {
        expectThrown {
            decompress(hostile(listOf(0 to 2, 1 to 1), 1, filled(1, 0)))
        }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    suite.add("huffman-compression/hostile_symbolCountOver256Rejected") {
        val entries = (0 until 257).map { (it % 256) to 9 }
        expectThrown { decompress(hostile(entries, 1, filled(1, 0))) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    suite.add("huffman-compression/hostile_duplicateSymbolRejected") {
        expectThrown {
            decompress(hostile(listOf(0 to 1, 0 to 1), 1, filled(1, 0)))
        }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    suite.add("huffman-compression/hostile_declaredLengthU32MaxRejected") {
        expectThrown {
            decompress(hostile(listOf(0 to 1, 1 to 1), 0xFFFFFFFFL, filled(4, 0)))
        }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    suite.add("huffman-compression/hostile_truncatedTableRejected") {
        val d = ByteBuffer.allocate(10).order(ByteOrder.BIG_ENDIAN)
            .putInt(1).putInt(5).put(0).put(1).array()
        expectThrown { decompress(d) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    suite.add("huffman-compression/hostile_unmatchedBitsFailFast") {
        expectThrown {
            decompress(hostile(listOf(0 to 1), 8, filled(100_000, 0xFF)))
        }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    suite.add("huffman-compression/largeRoundTripIsLinear") {
        val data = ByteArray(400_000) { (it % 7).toByte() }
        expect((decompress(compress(data))).toList()).toBe(data.toList())
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
