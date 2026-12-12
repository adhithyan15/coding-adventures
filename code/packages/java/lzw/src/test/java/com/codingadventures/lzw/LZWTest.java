// ============================================================================
// LZWTest.java — CMP03: LZW Compression Tests
// ============================================================================

package com.codingadventures.lzw;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.Arrays;
import java.util.List;

final class LZWTest {

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        HostileHeadersTest.register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    static void register(Suite suite) {
        addCheck(suite, "lzw/roundTrip_helloWorld", LZWTest::roundTrip_helloWorld);
        addCheck(suite, "lzw/roundTrip_helloHello", LZWTest::roundTrip_helloHello);
        addCheck(suite, "lzw/roundTrip_aaabbc", LZWTest::roundTrip_aaabbc);
        addCheck(suite, "lzw/roundTrip_repeatedPattern", LZWTest::roundTrip_repeatedPattern);
        addCheck(suite, "lzw/roundTrip_loremIpsum", LZWTest::roundTrip_loremIpsum);
        addCheck(suite, "lzw/roundTrip_all256Bytes", LZWTest::roundTrip_all256Bytes);
        addCheck(suite, "lzw/roundTrip_binaryData", LZWTest::roundTrip_binaryData);
        addCheck(suite, "lzw/roundTrip_longInput", LZWTest::roundTrip_longInput);
        addCheck(suite, "lzw/roundTrip_singleByte", LZWTest::roundTrip_singleByte);
        addCheck(suite, "lzw/roundTrip_twoBytes", LZWTest::roundTrip_twoBytes);
        addCheck(suite, "lzw/roundTrip_singleRepeated", LZWTest::roundTrip_singleRepeated);
        addCheck(suite, "lzw/roundTrip_newlineHeavy", LZWTest::roundTrip_newlineHeavy);
        addCheck(suite, "lzw/roundTrip_nullBytes", LZWTest::roundTrip_nullBytes);
        addCheck(suite, "lzw/roundTrip_highBytes", LZWTest::roundTrip_highBytes);
        for (int sym : new int[] {0, 65, 127, 255}) {
            addCheck(suite, "lzw/roundTrip_singleSymbol_" + sym, () -> roundTrip_singleSymbol(sym));
        }
        addCheck(suite, "lzw/codes_startWithClearCode", LZWTest::codes_startWithClearCode);
        addCheck(suite, "lzw/codes_endWithStopCode", LZWTest::codes_endWithStopCode);
        addCheck(suite, "lzw/codes_repeatedInput_hasCodesAbove257", LZWTest::codes_repeatedInput_hasCodesAbove257);
        addCheck(suite, "lzw/codes_singleByte_roundTrips", LZWTest::codes_singleByte_roundTrips);
        addCheck(suite, "lzw/wireFormat_originalLengthStoredInHeader", LZWTest::wireFormat_originalLengthStoredInHeader);
        addCheck(suite, "lzw/wireFormat_headerIs4Bytes", LZWTest::wireFormat_headerIs4Bytes);
        addCheck(suite, "lzw/wireFormat_emptyInput_producesHeaderOnly", LZWTest::wireFormat_emptyInput_producesHeaderOnly);
        addCheck(suite, "lzw/compress_null", LZWTest::compress_null);
        addCheck(suite, "lzw/compress_empty", LZWTest::compress_empty);
        addCheck(suite, "lzw/decompress_null", LZWTest::decompress_null);
        addCheck(suite, "lzw/decompress_tooShort", LZWTest::decompress_tooShort);
        addCheck(suite, "lzw/trickyToken_aaaa", LZWTest::trickyToken_aaaa);
        addCheck(suite, "lzw/trickyToken_longRun", LZWTest::trickyToken_longRun);
        addCheck(suite, "lzw/trickyToken_ababab", LZWTest::trickyToken_ababab);
        addCheck(suite, "lzw/bitWriter_bitReader_roundTrip", LZWTest::bitWriter_bitReader_roundTrip);
        addCheck(suite, "lzw/bitWriter_singleBit", LZWTest::bitWriter_singleBit);
        addCheck(suite, "lzw/bitWriter_exactlyOneByte", LZWTest::bitWriter_exactlyOneByte);
        addCheck(suite, "lzw/effectiveness_repeatedPattern_shrinks", LZWTest::effectiveness_repeatedPattern_shrinks);
        addCheck(suite, "lzw/effectiveness_repeatedByte_shrinks", LZWTest::effectiveness_repeatedByte_shrinks);
        addCheck(suite, "lzw/decodeCodes_outputLimit_throwsWhenExceeded", LZWTest::decodeCodes_outputLimit_throwsWhenExceeded);
        addCheck(suite, "lzw/decodeCodes_invalidCode_throwsIllegalArgument", LZWTest::decodeCodes_invalidCode_throwsIllegalArgument);
        addCheck(suite, "lzw/deterministicCompression", LZWTest::deterministicCompression);
        addCheck(suite, "lzw/deterministicDecompression", LZWTest::deterministicDecompression);
    }

    static void addCheck(Suite suite, String id, Runnable body) {
        suite.add(
                id,
                ctx -> {
                    try {
                        body.run();
                        return Verdict.PASS;
                    } catch (BootstrapAssertionError e) {
                        return Verdict.fail(
                                FailureIds.NOT_DEEP_EQUAL,
                                e.getMessage() == null ? "assertion failed" : e.getMessage());
                    }
                });
    }

    // =========================================================================
    // 1. Round-trip
    // =========================================================================

    static void roundTrip_helloWorld()      { roundTrip("hello world".getBytes()); }
    static void roundTrip_helloHello()      { roundTrip("hello hello hello".getBytes()); }
    static void roundTrip_aaabbc()          { roundTrip("AAABBC".getBytes()); }
    static void roundTrip_repeatedPattern() { roundTrip(repeat("ABCABC".getBytes(), 100)); }
    static void roundTrip_loremIpsum()      {
        roundTrip(("Lorem ipsum dolor sit amet, consectetur adipiscing elit.").getBytes()); }
    static void roundTrip_all256Bytes()     {
        byte[] d = new byte[256]; for (int i=0;i<256;i++) d[i]=(byte)i; roundTrip(d); }
    static void roundTrip_binaryData()      {
        roundTrip(new byte[]{0,1,2,3,(byte)255,(byte)128,64}); }
    static void roundTrip_longInput()       {
        roundTrip(repeat("the quick brown fox jumps over the lazy dog ".getBytes(), 200)); }
    static void roundTrip_singleByte()      { roundTrip(new byte[]{(byte)'A'}); }
    static void roundTrip_twoBytes()        { roundTrip(new byte[]{(byte)'A',(byte)'B'}); }
    static void roundTrip_singleRepeated()  {
        byte[] d=new byte[100]; Arrays.fill(d,(byte)'A'); roundTrip(d); }
    static void roundTrip_newlineHeavy()    { roundTrip(repeat("line\n".getBytes(), 200)); }
    static void roundTrip_nullBytes()       { roundTrip(new byte[100]); }
    static void roundTrip_highBytes()       {
        byte[] d=new byte[128]; for(int i=0;i<128;i++) d[i]=(byte)(128+i); roundTrip(d); }

    static void roundTrip_singleSymbol(int sym)   { roundTrip(new byte[]{(byte) sym}); }

    // =========================================================================
    // 2. Code stream structure
    // =========================================================================

    static void codes_startWithClearCode() {
        List<Integer> codes = LZW.encodeCodes("hello".getBytes());
        expect(codes.get(0)).toBe(LZW.CLEAR_CODE);
    }

    static void codes_endWithStopCode() {
        List<Integer> codes = LZW.encodeCodes("hello".getBytes());
        expect(codes.get(codes.size() - 1)).toBe(LZW.STOP_CODE);
    }

    static void codes_repeatedInput_hasCodesAbove257() {
        // A repeated pattern must produce at least one multi-byte dictionary entry.
        List<Integer> codes = LZW.encodeCodes("ABABABABAB".getBytes());
        expect(codes.stream().anyMatch(c -> c >= LZW.INITIAL_NEXT_CODE)).toBeTrue();
    }

    static void codes_singleByte_roundTrips() {
        List<Integer> codes = LZW.encodeCodes(new byte[]{'X'});
        byte[] result = LZW.decodeCodes(codes);
        expect(result).toEqual(new byte[]{'X'});
    }

    // =========================================================================
    // 3. Wire format
    // =========================================================================

    static void wireFormat_originalLengthStoredInHeader() {
        for (int len : new int[]{1, 5, 100}) {
            byte[] data = new byte[len]; Arrays.fill(data, (byte)'A');
            byte[] compressed = LZW.compress(data);
            int stored = ByteBuffer.wrap(compressed).order(ByteOrder.BIG_ENDIAN).getInt();
            expect(stored).toBe(len);
        }
    }

    static void wireFormat_headerIs4Bytes() {
        // Minimum: 4-byte header + at least one bit-packed byte
        byte[] compressed = LZW.compress("A".getBytes());
        expect(compressed.length).toBeGreaterThan(4);
    }

    static void wireFormat_emptyInput_producesHeaderOnly() {
        byte[] compressed = LZW.compress(new byte[0]);
        // Header (4B) + CLEAR_CODE (9b) + STOP_CODE (9b) = 18 bits = 3 bytes bit-packed
        // Total should be 7 bytes
        expect(compressed.length).toBeGreaterThanOrEqual(4);
        int stored = ByteBuffer.wrap(compressed).order(ByteOrder.BIG_ENDIAN).getInt();
        expect(stored).toBe(0);
    }

    // =========================================================================
    // 4. Edge cases
    // =========================================================================

    static void compress_null()       { expect(LZW.decompress(LZW.compress(null))).toEqual(new byte[0]); }
    static void compress_empty()      { expect(LZW.decompress(LZW.compress(new byte[0]))).toEqual(new byte[0]); }
    static void decompress_null()     { expect(LZW.decompress(null)).toEqual(new byte[0]); }
    static void decompress_tooShort() { expect(LZW.decompress(new byte[2])).toEqual(new byte[0]); }

    // =========================================================================
    // 5. Tricky token (code == next_code)
    // =========================================================================

    static void trickyToken_aaaa() {
        roundTrip("AAAA".getBytes());
    }

    static void trickyToken_longRun() {
        byte[] data = new byte[200]; Arrays.fill(data, (byte)'Z');
        roundTrip(data);
    }

    static void trickyToken_ababab() {
        roundTrip(repeat("AB".getBytes(), 50));
    }

    // =========================================================================
    // 6. Bit I/O round-trip
    // =========================================================================

    static void bitWriter_bitReader_roundTrip() {
        LZW.BitWriter w = new LZW.BitWriter();
        w.write(421, 9);
        w.write(258, 9);
        w.write(1023, 10);
        w.flush();
        byte[] packed = w.toByteArray();

        LZW.BitReader r = new LZW.BitReader(packed, 0);
        expect(r.read(9)).toBe(421);
        expect(r.read(9)).toBe(258);
        expect(r.read(10)).toBe(1023);
    }

    static void bitWriter_singleBit() {
        LZW.BitWriter w = new LZW.BitWriter();
        w.write(1, 1);
        w.flush();
        byte[] packed = w.toByteArray();
        expect(packed[0] & 0xFF).toBe(1);
    }

    static void bitWriter_exactlyOneByte() {
        LZW.BitWriter w = new LZW.BitWriter();
        w.write(0b10110101, 8);
        w.flush();
        byte[] packed = w.toByteArray();
        expect(packed.length).toBe(1);
        expect(packed[0] & 0xFF).toBe(0b10110101);
    }

    // =========================================================================
    // 7. Compression effectiveness
    // =========================================================================

    static void effectiveness_repeatedPattern_shrinks() {
        byte[] data = repeat("ABCABCABC".getBytes(), 100);
        expect(LZW.compress(data).length).toBeLessThan(data.length);
    }

    static void effectiveness_repeatedByte_shrinks() {
        byte[] data = new byte[1000]; Arrays.fill(data, (byte)'X');
        expect(LZW.compress(data).length).toBeLessThan(data.length);
    }

    // =========================================================================
    // 8. Security / robustness
    // =========================================================================

    static void decodeCodes_outputLimit_throwsWhenExceeded() {
        byte[] data = repeat("ABCDEFGH".getBytes(), 100);
        List<Integer> codes = LZW.encodeCodes(data);
        expectThrown(() -> LZW.decodeCodes(codes, 1)).toThrow(IllegalArgumentException.class);
    }

    static void decodeCodes_invalidCode_throwsIllegalArgument() {
        List<Integer> codes = List.of(LZW.CLEAR_CODE, 65 /* 'A' */, 9999);
        expectThrown(() -> LZW.decodeCodes(codes)).toThrow(IllegalArgumentException.class);
    }

    // =========================================================================
    // 9. Determinism
    // =========================================================================

    static void deterministicCompression() {
        byte[] data = "the quick brown fox jumps over the lazy dog".getBytes();
        expect(LZW.compress(data)).toEqual(LZW.compress(data));
    }

    static void deterministicDecompression() {
        byte[] compressed = LZW.compress("hello world hello world".getBytes());
        expect(LZW.decompress(compressed)).toEqual(LZW.decompress(compressed));
    }

    // =========================================================================
    // Helpers
    // =========================================================================

    private static void roundTrip(byte[] data) {
        expect(LZW.decompress(LZW.compress(data))).toEqual(data);
    }

    private static byte[] repeat(byte[] src, int times) {
        byte[] out = new byte[src.length * times];
        for (int i = 0; i < times; i++) System.arraycopy(src, 0, out, i*src.length, src.length);
        return out;
    }
}
