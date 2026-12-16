// ============================================================================
// HuffmanCompressionTest.java — CMP04: Huffman Lossless Compression Tests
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
// Wire format recap (CMP04):
//   Bytes 0–3:    original_length  (big-endian uint32)
//   Bytes 4–7:    symbol_count     (big-endian uint32)
//   Bytes 8–8+2N: code-lengths table — N × 2 bytes:
//                   [0] symbol value (uint8)
//                   [1] code length  (uint8)
//                 Sorted by (code_length, symbol_value) ascending.
//   Bytes 8+2N+:  bit stream, LSB-first, zero-padded to byte boundary.
//
// ============================================================================

package com.codingadventures.huffmancompression;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.Arrays;

/**
 * Unit tests for {@link HuffmanCompression}.
 */
/**
 * Cases run on test-bootstrap's L0 runner (no JUnit).
 */
public final class HuffmanCompressionTest {

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    static void register(Suite suite) {
        add(suite, "roundTrip_simpleAAABBC", HuffmanCompressionTest::roundTrip_simpleAAABBC);
        add(suite, "roundTrip_helloWorld", HuffmanCompressionTest::roundTrip_helloWorld);
        add(suite, "roundTrip_all256ByteValues", HuffmanCompressionTest::roundTrip_all256ByteValues);
        add(suite, "roundTrip_all256BytesRepeated", HuffmanCompressionTest::roundTrip_all256BytesRepeated);
        add(suite, "roundTrip_singleByte", HuffmanCompressionTest::roundTrip_singleByte);
        add(suite, "roundTrip_twoBytes", HuffmanCompressionTest::roundTrip_twoBytes);
        add(suite, "roundTrip_loremIpsum", HuffmanCompressionTest::roundTrip_loremIpsum);
        add(suite, "roundTrip_binaryData", HuffmanCompressionTest::roundTrip_binaryData);
        add(suite, "roundTrip_repeatedPattern", HuffmanCompressionTest::roundTrip_repeatedPattern);
        add(suite, "roundTrip_singleRepeatedByte", HuffmanCompressionTest::roundTrip_singleRepeatedByte);
        add(suite, "roundTrip_twoSymbolInput", HuffmanCompressionTest::roundTrip_twoSymbolInput);
        add(suite, "roundTrip_newlineHeavyText", HuffmanCompressionTest::roundTrip_newlineHeavyText);
        add(suite, "roundTrip_longInput", HuffmanCompressionTest::roundTrip_longInput);
        add(suite, "wireFormat_emptyInput", HuffmanCompressionTest::wireFormat_emptyInput);
        add(suite, "wireFormat_nullInput", HuffmanCompressionTest::wireFormat_nullInput);
        add(suite, "wireFormat_aaabbc_exactBytes", HuffmanCompressionTest::wireFormat_aaabbc_exactBytes);
        add(suite, "wireFormat_symbolCountField", HuffmanCompressionTest::wireFormat_symbolCountField);
        add(suite, "wireFormat_codeLengthsTableSorted", HuffmanCompressionTest::wireFormat_codeLengthsTableSorted);
        add(suite, "wireFormat_bitStreamStartsAfterTable", HuffmanCompressionTest::wireFormat_bitStreamStartsAfterTable);
        add(suite, "wireFormat_singleByteInput", HuffmanCompressionTest::wireFormat_singleByteInput);
        add(suite, "edgeCase_emptyCompress", HuffmanCompressionTest::edgeCase_emptyCompress);
        add(suite, "edgeCase_emptyDecompress", HuffmanCompressionTest::edgeCase_emptyDecompress);
        add(suite, "edgeCase_decompressEmptyBytes", HuffmanCompressionTest::edgeCase_decompressEmptyBytes);
        add(suite, "edgeCase_decompressShortHeader", HuffmanCompressionTest::edgeCase_decompressShortHeader);
        add(suite, "edgeCase_decompressNullReturnsEmpty", HuffmanCompressionTest::edgeCase_decompressNullReturnsEmpty);
        add(suite, "edgeCase_singleSymbolEncodesToOneBit", HuffmanCompressionTest::edgeCase_singleSymbolEncodesToOneBit);
        add(suite, "edgeCase_nullBytes", HuffmanCompressionTest::edgeCase_nullBytes);
        add(suite, "edgeCase_twoSymbolsEqualFrequency", HuffmanCompressionTest::edgeCase_twoSymbolsEqualFrequency);
        add(suite, "edgeCase_allByteValuesSingleOccurrence", HuffmanCompressionTest::edgeCase_allByteValuesSingleOccurrence);
        add(suite, "edgeCase_highByteValues", HuffmanCompressionTest::edgeCase_highByteValues);
        add(suite, "effectiveness_compressibleInputShrinks", HuffmanCompressionTest::effectiveness_compressibleInputShrinks);
        add(suite, "effectiveness_repeatedByte_compressesWell", HuffmanCompressionTest::effectiveness_repeatedByte_compressesWell);
        add(suite, "effectiveness_uniformDistributionLargerThanOriginal", HuffmanCompressionTest::effectiveness_uniformDistributionLargerThanOriginal);
        add(suite, "idempotent_deterministicCompression", HuffmanCompressionTest::idempotent_deterministicCompression);
        add(suite, "idempotent_deterministicDecompression", HuffmanCompressionTest::idempotent_deterministicDecompression);
        add(suite, "idempotent_compressTwiceSameResult", HuffmanCompressionTest::idempotent_compressTwiceSameResult);
        add(suite, "error_bitStreamExhausted_throwsIllegalArgument", HuffmanCompressionTest::error_bitStreamExhausted_throwsIllegalArgument);
        add(suite, "hostileHugeLengthGapRejected", HuffmanCompressionTest::hostileHugeLengthGapRejected);
        add(suite, "hostileZeroLengthRejected", HuffmanCompressionTest::hostileZeroLengthRejected);
        add(suite, "hostileOversubscribedRejected", HuffmanCompressionTest::hostileOversubscribedRejected);
        add(suite, "hostileUnsortedRejected", HuffmanCompressionTest::hostileUnsortedRejected);
        add(suite, "hostileSymbolCountOver256Rejected", HuffmanCompressionTest::hostileSymbolCountOver256Rejected);
        add(suite, "hostileDuplicateSymbolRejected", HuffmanCompressionTest::hostileDuplicateSymbolRejected);
        add(suite, "hostileDeclaredLengthU32MaxRejected", HuffmanCompressionTest::hostileDeclaredLengthU32MaxRejected);
        add(suite, "hostileTruncatedTableRejected", HuffmanCompressionTest::hostileTruncatedTableRejected);
        add(suite, "hostileUnmatchedBitsFailFast", HuffmanCompressionTest::hostileUnmatchedBitsFailFast);
        add(suite, "largeRoundTripIsLinear", HuffmanCompressionTest::largeRoundTripIsLinear);
        // Former JUnit @ParameterizedTest/@ValueSource cases: one case per value.
        for (int length : new int[] {1, 5, 100, 1000}) {
            add(suite, "wireFormat_originalLengthField_" + length,
                () -> wireFormat_originalLengthField(length));
        }
        for (int sym : new int[] {0, 65, 127, 255}) {
            add(suite, "edgeCase_singleSymbolRoundTrip_" + sym,
                () -> edgeCase_singleSymbolRoundTrip(sym));
        }
    }

    private static void add(Suite suite, String id, Expect.ThrowingRunnable body) {
        suite.add(id, ctx -> {
            try {
                body.run();
                return Verdict.PASS;
            } catch (BootstrapAssertionError e) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
            } catch (Throwable t) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "unexpected " + t);
            }
        });
    }

    /** Asserts the action throws {@code type} (or a subtype) and returns the exception. */
    private static <T extends Throwable> T thrown(Class<T> type, Expect.ThrowingRunnable action) {
        try {
            action.run();
        } catch (Throwable t) {
            expect(t).toBeInstanceOf(type);
            return type.cast(t);
        }
        throw new BootstrapAssertionError("expected " + type.getName() + " but nothing was thrown");
    }

    /**
     * Element-wise array comparison (any array type, nested arrays included).
     * The bootstrap's deep equality covers byte[] only, so the arrays are
     * compared through their exact textual form; Double.toString round-trips,
     * so distinct values (including -0.0 and +0.0) stay distinct.
     */
    private static void arrayEquals(Object expected, Object actual) {
        expect(java.util.Arrays.deepToString(new Object[] {actual}))
            .toBe(java.util.Arrays.deepToString(new Object[] {expected}));
    }

    // =========================================================================
    // 1. Round-trip tests
    // =========================================================================

    /** compress(data) → decompress → original for a variety of inputs. */

    static void roundTrip_simpleAAABBC() {
        byte[] data = "AAABBC".getBytes();
        arrayEquals(data, HuffmanCompression.decompress(HuffmanCompression.compress(data)));
    }

    static void roundTrip_helloWorld() {
        byte[] data = "hello world".getBytes();
        arrayEquals(data, HuffmanCompression.decompress(HuffmanCompression.compress(data)));
    }

    static void roundTrip_all256ByteValues() {
        byte[] data = new byte[256];
        for (int i = 0; i < 256; i++) data[i] = (byte) i;
        arrayEquals(data, HuffmanCompression.decompress(HuffmanCompression.compress(data)));
    }

    static void roundTrip_all256BytesRepeated() {
        byte[] base = new byte[256];
        for (int i = 0; i < 256; i++) base[i] = (byte) i;
        byte[] data = repeatBytes(base, 10);
        arrayEquals(data, HuffmanCompression.decompress(HuffmanCompression.compress(data)));
    }

    static void roundTrip_singleByte() {
        byte[] data = new byte[]{(byte) 'X'};
        arrayEquals(data, HuffmanCompression.decompress(HuffmanCompression.compress(data)));
    }

    static void roundTrip_twoBytes() {
        byte[] data = new byte[]{(byte) 'A', (byte) 'B'};
        arrayEquals(data, HuffmanCompression.decompress(HuffmanCompression.compress(data)));
    }

    static void roundTrip_loremIpsum() {
        byte[] data = (
            "Lorem ipsum dolor sit amet, consectetur adipiscing elit. " +
            "Sed do eiusmod tempor incididunt ut labore et dolore magna aliqua."
        ).getBytes();
        arrayEquals(data, HuffmanCompression.decompress(HuffmanCompression.compress(data)));
    }

    static void roundTrip_binaryData() {
        byte[] data = new byte[]{0, 1, 2, 3, (byte)255, (byte)254, (byte)253, (byte)128, 64, 32};
        arrayEquals(data, HuffmanCompression.decompress(HuffmanCompression.compress(data)));
    }

    static void roundTrip_repeatedPattern() {
        byte[] pattern = "ABCABC".getBytes();
        byte[] data = repeatBytes(pattern, 100);
        arrayEquals(data, HuffmanCompression.decompress(HuffmanCompression.compress(data)));
    }

    static void roundTrip_singleRepeatedByte() {
        byte[] data = new byte[100];
        Arrays.fill(data, (byte) 'A');
        arrayEquals(data, HuffmanCompression.decompress(HuffmanCompression.compress(data)));
    }

    static void roundTrip_twoSymbolInput() {
        byte[] data = repeatBytes(new byte[]{'A', 'B'}, 50);
        arrayEquals(data, HuffmanCompression.decompress(HuffmanCompression.compress(data)));
    }

    static void roundTrip_newlineHeavyText() {
        byte[] data = repeatBytes("line\n".getBytes(), 200);
        arrayEquals(data, HuffmanCompression.decompress(HuffmanCompression.compress(data)));
    }

    static void roundTrip_longInput() {
        byte[] data = repeatBytes("the quick brown fox jumps over the lazy dog ".getBytes(), 500);
        arrayEquals(data, HuffmanCompression.decompress(HuffmanCompression.compress(data)));
    }

    // =========================================================================
    // 2. Wire format verification
    // =========================================================================

    /** Verify the exact byte layout of the CMP04 wire format. */

    static void wireFormat_emptyInput() {
        // compress(b'') must produce exactly an 8-byte header.
        byte[] result = HuffmanCompression.compress(new byte[0]);
        expect(result.length).toBe(8);
        ByteBuffer buf = ByteBuffer.wrap(result).order(ByteOrder.BIG_ENDIAN);
        expect(buf.getInt()).toBe(0);
        expect(buf.getInt()).toBe(0);
    }

    static void wireFormat_nullInput() {
        // compress(null) must behave same as empty.
        byte[] result = HuffmanCompression.compress(null);
        expect(result.length).toBe(8);
        ByteBuffer buf = ByteBuffer.wrap(result).order(ByteOrder.BIG_ENDIAN);
        expect(buf.getInt()).toBe(0);
        expect(buf.getInt()).toBe(0);
    }

    /**
     * Verify the exact wire-format bytes for b"AAABBC".
     *
     * <pre>
     * Frequencies: A=3, B=2, C=1
     * Canonical table: A→"0" (len=1), B→"10" (len=2), C→"11" (len=2)
     * Lengths sorted by (length, symbol): [(65,1), (66,2), (67,2)]
     *
     * Header:
     *   00 00 00 06   original_length = 6
     *   00 00 00 03   symbol_count = 3
     * Code-lengths table:
     *   41 01         symbol='A'(65), length=1
     *   42 02         symbol='B'(66), length=2
     *   43 02         symbol='C'(67), length=2
     * Bit stream:
     *   A→"0", A→"0", A→"0", B→"10", B→"10", C→"11"
     *   Concatenated: "000101011" (9 bits)
     *   Packed LSB-first:
     *     Byte 0: bits 0..7 → 0b10101000 = 0xA8
     *     Byte 1: bit  8    → 0b00000001 = 0x01
     * Total: 4+4+6+2 = 16 bytes
     * </pre>
     */
    static void wireFormat_aaabbc_exactBytes() {
        byte[] result = HuffmanCompression.compress("AAABBC".getBytes());

        // Header
        ByteBuffer buf = ByteBuffer.wrap(result).order(ByteOrder.BIG_ENDIAN);
        expect(buf.getInt()).toBe(6);
        expect(buf.getInt()).toBe(3);

        // Code-lengths table
        expect(result[8]  & 0xFF).toBe(65);
        expect(result[9]  & 0xFF).toBe(1);
        expect(result[10] & 0xFF).toBe(66);
        expect(result[11] & 0xFF).toBe(2);
        expect(result[12] & 0xFF).toBe(67);
        expect(result[13] & 0xFF).toBe(2);

        // Bit stream
        expect(result[14] & 0xFF).toBe(0xA8);
        expect(result[15] & 0xFF).toBe(0x01);

        expect(result.length).toBe(16);
    }

    static void wireFormat_originalLengthField(int length) {
        byte[] data = new byte[length];
        Arrays.fill(data, (byte) 'A');
        byte[] compressed = HuffmanCompression.compress(data);
        ByteBuffer buf = ByteBuffer.wrap(compressed).order(ByteOrder.BIG_ENDIAN);
        expect(buf.getInt()).toBe(length);
    }

    static void wireFormat_symbolCountField() {
        // 1 distinct byte
        expect(symbolCountOf(HuffmanCompression.compress("A".getBytes()))).toBe(1);
        // 2 distinct bytes
        expect(symbolCountOf(HuffmanCompression.compress("AB".getBytes()))).toBe(2);
        // 3 distinct bytes
        expect(symbolCountOf(HuffmanCompression.compress("ABC".getBytes()))).toBe(3);
        // All 256 distinct bytes
        byte[] all256 = new byte[256];
        for (int i = 0; i < 256; i++) all256[i] = (byte) i;
        expect(symbolCountOf(HuffmanCompression.compress(all256))).toBe(256);
    }

    static void wireFormat_codeLengthsTableSorted() {
        // Wire format entries must be sorted by (code_length, symbol).
        byte[] result = HuffmanCompression.compress("AAABBC".getBytes());
        int symbolCount = symbolCountOf(result);
        int prev_len = 0, prev_sym = -1;
        for (int i = 0; i < symbolCount; i++) {
            int sym = result[8 + 2 * i] & 0xFF;
            int len = result[8 + 2 * i + 1] & 0xFF;
            expect(len > prev_len || (len == prev_len && sym > prev_sym)).toBeTrue();
            prev_len = len;
            prev_sym = sym;
        }
    }

    static void wireFormat_bitStreamStartsAfterTable() {
        // Bit stream must begin at offset 8 + 2*symbol_count.
        byte[] result = HuffmanCompression.compress("AAABBC".getBytes());
        int symbolCount = symbolCountOf(result);
        int bitsOffset = 8 + 2 * symbolCount;
        expect(result.length > bitsOffset).toBeTrue();
    }

    static void wireFormat_singleByteInput() {
        // Single byte input: symbol='A'(65), length=1, bit stream = [0x00].
        byte[] result = HuffmanCompression.compress("A".getBytes());
        ByteBuffer buf = ByteBuffer.wrap(result).order(ByteOrder.BIG_ENDIAN);
        expect(buf.getInt()).toBe(1);
        expect(buf.getInt()).toBe(1);
        // Code-lengths table: (65, 1)
        expect(result[8] & 0xFF).toBe(65);
        expect(result[9] & 0xFF).toBe(1);
        // Bit stream: "0" packed → 0x00
        expect(result[10] & 0xFF).toBe(0x00);
        expect(result.length).toBe(11);
    }

    // =========================================================================
    // 3. Edge cases
    // =========================================================================

    static void edgeCase_emptyCompress() {
        byte[] expected = ByteBuffer.allocate(8).order(ByteOrder.BIG_ENDIAN)
            .putInt(0).putInt(0).array();
        arrayEquals(expected, HuffmanCompression.compress(new byte[0]));
    }

    static void edgeCase_emptyDecompress() {
        arrayEquals(new byte[0], HuffmanCompression.decompress(HuffmanCompression.compress(new byte[0])));
    }

    static void edgeCase_decompressEmptyBytes() {
        // Decompressing raw b'' should return b'' gracefully.
        arrayEquals(new byte[0], HuffmanCompression.decompress(new byte[0]));
    }

    static void edgeCase_decompressShortHeader() {
        // Headers shorter than 8 bytes return b''.
        arrayEquals(new byte[0], HuffmanCompression.decompress(new byte[]{0, 0, 0, 0}));
    }

    static void edgeCase_decompressNullReturnsEmpty() {
        arrayEquals(new byte[0], HuffmanCompression.decompress(null));
    }

    static void edgeCase_singleSymbolRoundTrip(int sym) {
        byte[] data = new byte[50];
        Arrays.fill(data, (byte) sym);
        arrayEquals(data, HuffmanCompression.decompress(HuffmanCompression.compress(data)));
    }

    static void edgeCase_singleSymbolEncodesToOneBit() {
        // With one distinct symbol, each occurrence uses exactly 1 bit.
        byte[] data = new byte[8];
        Arrays.fill(data, (byte) 'A');
        byte[] result = HuffmanCompression.compress(data);
        int symbolCount = symbolCountOf(result);
        expect(symbolCount).toBe(1);
        // 8 bits → 1 byte bit stream
        int bitsOffset = 8 + 2 * symbolCount;
        expect(result.length).toBe(bitsOffset + 1);
    }

    static void edgeCase_nullBytes() {
        byte[] data = new byte[100]; // all zeros
        arrayEquals(data, HuffmanCompression.decompress(HuffmanCompression.compress(data)));
    }

    static void edgeCase_twoSymbolsEqualFrequency() {
        byte[] data = repeatBytes(new byte[]{'A', 'B'}, 100);
        arrayEquals(data, HuffmanCompression.decompress(HuffmanCompression.compress(data)));
    }

    static void edgeCase_allByteValuesSingleOccurrence() {
        byte[] data = new byte[256];
        for (int i = 0; i < 256; i++) data[i] = (byte) i;
        arrayEquals(data, HuffmanCompression.decompress(HuffmanCompression.compress(data)));
    }

    static void edgeCase_highByteValues() {
        // Bytes 128–255 (signed in Java) must round-trip correctly.
        byte[] data = new byte[128];
        for (int i = 0; i < 128; i++) data[i] = (byte) (128 + i);
        arrayEquals(data, HuffmanCompression.decompress(HuffmanCompression.compress(data)));
    }

    // =========================================================================
    // 4. Compression effectiveness
    // =========================================================================

    static void effectiveness_compressibleInputShrinks() {
        // 'A' × 900 + 'B' × 100 should compress to fewer bytes than the original.
        byte[] data = new byte[1000];
        Arrays.fill(data, 0, 900, (byte) 'A');
        Arrays.fill(data, 900, 1000, (byte) 'B');
        byte[] compressed = HuffmanCompression.compress(data);
        expect(compressed.length < data.length).toBeTrue();
    }

    static void effectiveness_repeatedByte_compressesWell() {
        byte[] data = new byte[1000];
        Arrays.fill(data, (byte) 'X');
        byte[] compressed = HuffmanCompression.compress(data);
        // 1000 bits = 125 bytes of bit stream + ~11 bytes overhead ≪ 1000 raw bytes.
        expect(compressed.length < data.length).toBeTrue();
    }

    static void effectiveness_uniformDistributionLargerThanOriginal() {
        // All 256 symbols once — overhead dominates small inputs.
        byte[] data = new byte[256];
        for (int i = 0; i < 256; i++) data[i] = (byte) i;
        byte[] compressed = HuffmanCompression.compress(data);
        expect(compressed.length > data.length).toBeTrue();
    }

    // =========================================================================
    // 5. Idempotency / determinism
    // =========================================================================

    static void idempotent_deterministicCompression() {
        byte[] data = "the quick brown fox jumps over the lazy dog".getBytes();
        arrayEquals(HuffmanCompression.compress(data), HuffmanCompression.compress(data));
    }

    static void idempotent_deterministicDecompression() {
        byte[] data = "hello world".getBytes();
        byte[] compressed = HuffmanCompression.compress(data);
        arrayEquals(HuffmanCompression.decompress(compressed), HuffmanCompression.decompress(compressed));
    }

    static void idempotent_compressTwiceSameResult() {
        byte[] data = repeatBytes("ABCABCABC".getBytes(), 10);
        arrayEquals(HuffmanCompression.compress(data), HuffmanCompression.compress(data));
    }

    // =========================================================================
    // 6. Error handling
    // =========================================================================

    static void error_bitStreamExhausted_throwsIllegalArgument() {
        // Craft a header claiming originalLength=100 but supply only 1 symbol + 1 bit byte.
        // Decompress must throw rather than silently corrupt.
        ByteBuffer buf = ByteBuffer.allocate(11).order(ByteOrder.BIG_ENDIAN);
        buf.putInt(100);  // original_length = 100
        buf.putInt(1);    // symbol_count = 1
        buf.put((byte) 65);  // symbol = 'A'
        buf.put((byte) 1);   // code_length = 1
        buf.put((byte) 0);   // 1 byte of bit stream (8 bits → 8 symbols, need 100)
        byte[] truncated = buf.array();

        thrown(IllegalArgumentException.class, () -> HuffmanCompression.decompress(truncated));
    }

    // =========================================================================
    // Private helpers
    // =========================================================================

    /** Extract the symbol_count field (bytes 4–7, big-endian) from a CMP04 blob. */
    private static int symbolCountOf(byte[] compressed) {
        return ByteBuffer.wrap(compressed, 4, 4).order(ByteOrder.BIG_ENDIAN).getInt();
    }

    /** Repeat {@code src} {@code times} times into a new array. */
    private static byte[] repeatBytes(byte[] src, int times) {
        byte[] out = new byte[src.length * times];
        for (int i = 0; i < times; i++) System.arraycopy(src, 0, out, i * src.length, src.length);
        return out;
    }

    // =========================================================================
    // Hostile input (SEC-003): the code-lengths table is attacker-controlled.
    // =========================================================================

    private static byte[] hostile(int[][] entries, long orig, byte[] payload) {
        ByteBuffer b = ByteBuffer.allocate(8 + entries.length * 2 + payload.length)
            .order(ByteOrder.BIG_ENDIAN);
        b.putInt((int) orig).putInt(entries.length);
        for (int[] e : entries) {
            b.put((byte) e[0]).put((byte) e[1]);
        }
        b.put(payload);
        return b.array();
    }

    private static byte[] filled(int n, int v) {
        byte[] a = new byte[n];
        Arrays.fill(a, (byte) v);
        return a;
    }

    static void hostileHugeLengthGapRejected() {
        thrown(IllegalArgumentException.class, () ->
            HuffmanCompression.decompress(hostile(new int[][]{{0, 1}, {1, 255}}, 4, filled(8, 0xFF))));
    }

    static void hostileZeroLengthRejected() {
        thrown(IllegalArgumentException.class, () ->
            HuffmanCompression.decompress(hostile(new int[][]{{0, 0}}, 1, filled(1, 0))));
    }

    static void hostileOversubscribedRejected() {
        thrown(IllegalArgumentException.class, () ->
            HuffmanCompression.decompress(hostile(new int[][]{{0, 1}, {1, 1}, {2, 1}}, 1, filled(1, 0))));
    }

    static void hostileUnsortedRejected() {
        thrown(IllegalArgumentException.class, () ->
            HuffmanCompression.decompress(hostile(new int[][]{{0, 2}, {1, 1}}, 1, filled(1, 0))));
    }

    static void hostileSymbolCountOver256Rejected() {
        int[][] entries = new int[257][];
        for (int i = 0; i < 257; i++) entries[i] = new int[]{i % 256, 9};
        thrown(IllegalArgumentException.class, () ->
            HuffmanCompression.decompress(hostile(entries, 1, filled(1, 0))));
    }

    static void hostileDuplicateSymbolRejected() {
        thrown(IllegalArgumentException.class, () ->
            HuffmanCompression.decompress(hostile(new int[][]{{0, 1}, {0, 1}}, 1, filled(1, 0))));
    }

    static void hostileDeclaredLengthU32MaxRejected() {
        thrown(IllegalArgumentException.class, () ->
            HuffmanCompression.decompress(hostile(new int[][]{{0, 1}, {1, 1}}, 0xFFFFFFFFL, filled(4, 0))));
    }

    static void hostileTruncatedTableRejected() {
        byte[] d = ByteBuffer.allocate(10).order(ByteOrder.BIG_ENDIAN)
            .putInt(1).putInt(5).put((byte) 0).put((byte) 1).array();
        thrown(IllegalArgumentException.class, () -> HuffmanCompression.decompress(d));
    }

    static void hostileUnmatchedBitsFailFast() {
        thrown(IllegalArgumentException.class, () ->
            HuffmanCompression.decompress(hostile(new int[][]{{0, 1}}, 8, filled(100_000, 0xFF))));
    }

    static void largeRoundTripIsLinear() {
        byte[] data = new byte[400_000];
        for (int i = 0; i < data.length; i++) data[i] = (byte) (i % 7);
        arrayEquals(data, HuffmanCompression.decompress(HuffmanCompression.compress(data)));
    }
}
