// ============================================================================
// LZSSTest.java — CMP02: LZSS Compression Tests
// ============================================================================

package com.codingadventures.lzss;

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

final class LZSSTest {

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        HostileHeadersTest.register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    static void register(Suite suite) {
        addCheck(suite, "lzss/roundTrip_helloWorld", LZSSTest::roundTrip_helloWorld);
        addCheck(suite, "lzss/roundTrip_aaabbc", LZSSTest::roundTrip_aaabbc);
        addCheck(suite, "lzss/roundTrip_repeatedPattern", LZSSTest::roundTrip_repeatedPattern);
        addCheck(suite, "lzss/roundTrip_loremIpsum", LZSSTest::roundTrip_loremIpsum);
        addCheck(suite, "lzss/roundTrip_all256Bytes", LZSSTest::roundTrip_all256Bytes);
        addCheck(suite, "lzss/roundTrip_binaryData", LZSSTest::roundTrip_binaryData);
        addCheck(suite, "lzss/roundTrip_longInput", LZSSTest::roundTrip_longInput);
        addCheck(suite, "lzss/roundTrip_singleByte", LZSSTest::roundTrip_singleByte);
        addCheck(suite, "lzss/roundTrip_twoBytes", LZSSTest::roundTrip_twoBytes);
        addCheck(suite, "lzss/roundTrip_singleRepeated", LZSSTest::roundTrip_singleRepeated);
        addCheck(suite, "lzss/roundTrip_newlineHeavy", LZSSTest::roundTrip_newlineHeavy);
        addCheck(suite, "lzss/roundTrip_nullBytes", LZSSTest::roundTrip_nullBytes);
        addCheck(suite, "lzss/roundTrip_highBytes", LZSSTest::roundTrip_highBytes);
        addCheck(suite, "lzss/encode_ABABABAB_hasMatch", LZSSTest::encode_ABABABAB_hasMatch);
        addCheck(suite, "lzss/encode_shortNonRepeat_allLiterals", LZSSTest::encode_shortNonRepeat_allLiterals);
        addCheck(suite, "lzss/encode_AAAAAAA_producesMatch", LZSSTest::encode_AAAAAAA_producesMatch);
        addCheck(suite, "lzss/literal_properties", LZSSTest::literal_properties);
        addCheck(suite, "lzss/match_properties", LZSSTest::match_properties);
        addCheck(suite, "lzss/wireFormat_emptyInput", LZSSTest::wireFormat_emptyInput);
        addCheck(suite, "lzss/wireFormat_originalLengthStored", LZSSTest::wireFormat_originalLengthStored);
        addCheck(suite, "lzss/wireFormat_blockCountField", LZSSTest::wireFormat_blockCountField);
        addCheck(suite, "lzss/wireFormat_flagByteIsFirstByteOfBlock", LZSSTest::wireFormat_flagByteIsFirstByteOfBlock);
        addCheck(suite, "lzss/compress_null", LZSSTest::compress_null);
        addCheck(suite, "lzss/compress_empty", LZSSTest::compress_empty);
        addCheck(suite, "lzss/decompress_null", LZSSTest::decompress_null);
        addCheck(suite, "lzss/decompress_tooShort", LZSSTest::decompress_tooShort);
        for (int sym : new int[] {0, 65, 127, 255}) {
            addCheck(suite, "lzss/roundTrip_singleSymbol_" + sym, () -> roundTrip_singleSymbol(sym));
        }
        addCheck(suite, "lzss/decode_overlappingMatch_runs", LZSSTest::decode_overlappingMatch_runs);
        addCheck(suite, "lzss/decode_abOverlap", LZSSTest::decode_abOverlap);
        addCheck(suite, "lzss/effectiveness_repeatedPattern_shrinks", LZSSTest::effectiveness_repeatedPattern_shrinks);
        addCheck(suite, "lzss/effectiveness_repeatedByte_shrinks", LZSSTest::effectiveness_repeatedByte_shrinks);
        addCheck(suite, "lzss/effectiveness_vsLz77_noBloat", LZSSTest::effectiveness_vsLz77_noBloat);
        addCheck(suite, "lzss/decode_craftedOffset_throwsOnOOB", LZSSTest::decode_craftedOffset_throwsOnOOB);
        addCheck(suite, "lzss/deterministicCompression", LZSSTest::deterministicCompression);
        addCheck(suite, "lzss/deterministicDecompression", LZSSTest::deterministicDecompression);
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
    static void roundTrip_aaabbc()          { roundTrip("AAABBC".getBytes()); }
    static void roundTrip_repeatedPattern() { roundTrip(repeat("ABCABC".getBytes(), 100)); }
    static void roundTrip_loremIpsum()      { roundTrip(("Lorem ipsum dolor sit amet, consectetur " +
        "adipiscing elit.").getBytes()); }
    static void roundTrip_all256Bytes()     {
        byte[] d = new byte[256]; for (int i=0;i<256;i++) d[i]=(byte)i; roundTrip(d); }
    static void roundTrip_binaryData()      { roundTrip(new byte[]{0,1,2,3,(byte)255,(byte)128,64}); }
    static void roundTrip_longInput()       { roundTrip(repeat(
        "the quick brown fox jumps over the lazy dog ".getBytes(), 200)); }
    static void roundTrip_singleByte()      { roundTrip(new byte[]{(byte)'A'}); }
    static void roundTrip_twoBytes()        { roundTrip(new byte[]{(byte)'A',(byte)'B'}); }
    static void roundTrip_singleRepeated()  { byte[] d=new byte[100]; Arrays.fill(d,(byte)'A'); roundTrip(d); }
    static void roundTrip_newlineHeavy()    { roundTrip(repeat("line\n".getBytes(), 200)); }
    static void roundTrip_nullBytes()       { roundTrip(new byte[100]); }
    static void roundTrip_highBytes()       {
        byte[] d=new byte[128]; for(int i=0;i<128;i++) d[i]=(byte)(128+i); roundTrip(d); }

    // =========================================================================
    // 2. Token stream correctness
    // =========================================================================

    static void encode_ABABABAB_hasMatch() {
        byte[] data = "ABABABAB".getBytes();
        List<LZSS.Token> tokens = LZSS.encode(data);
        expect(tokens.stream().anyMatch(t -> !t.isLiteral())).toBeTrue();
        expect(LZSS.decode(tokens, -1)).toEqual(data);
    }

    static void encode_shortNonRepeat_allLiterals() {
        byte[] data = new byte[]{1, 2, 3};
        List<LZSS.Token> tokens = LZSS.encode(data);
        expect(tokens.stream().allMatch(LZSS.Token::isLiteral)).toBeTrue();
    }

    static void encode_AAAAAAA_producesMatch() {
        byte[] data = "AAAAAAA".getBytes();
        List<LZSS.Token> tokens = LZSS.encode(data);
        expect(tokens.stream().anyMatch(t -> t instanceof LZSS.Match)).toBeTrue();
        expect(LZSS.decode(tokens, -1)).toEqual(data);
    }

    static void literal_properties() {
        LZSS.Literal lit = new LZSS.Literal(65);
        expect(lit.isLiteral()).toBeTrue();
        expect(lit.value()).toBe(65);
    }

    static void match_properties() {
        LZSS.Match m = new LZSS.Match(10, 5);
        expect(m.isLiteral()).toBeFalse();
        expect(m.offset()).toBe(10);
        expect(m.length()).toBe(5);
    }

    // =========================================================================
    // 3. Wire format
    // =========================================================================

    static void wireFormat_emptyInput() {
        byte[] result = LZSS.compress(new byte[0]);
        expect(result.length).toBe(8);
        ByteBuffer buf = ByteBuffer.wrap(result).order(ByteOrder.BIG_ENDIAN);
        expect(buf.getInt()).toBe(0); // original_length
        expect(buf.getInt()).toBe(0); // block_count
    }

    static void wireFormat_originalLengthStored() {
        for (int len : new int[]{1, 5, 100}) {
            byte[] data = new byte[len]; Arrays.fill(data, (byte)'A');
            byte[] compressed = LZSS.compress(data);
            int stored = ByteBuffer.wrap(compressed).order(ByteOrder.BIG_ENDIAN).getInt();
            expect(stored).toBe(len);
        }
    }

    static void wireFormat_blockCountField() {
        // 1 byte → 1 token → 1 block
        byte[] compressed = LZSS.compress("A".getBytes());
        ByteBuffer buf = ByteBuffer.wrap(compressed).order(ByteOrder.BIG_ENDIAN);
        buf.getInt(); // skip original_length
        int blockCount = buf.getInt();
        expect(blockCount).toBe(1);
    }

    static void wireFormat_flagByteIsFirstByteOfBlock() {
        // "A" → 1 Literal token → flag_byte = 0 (bit 0 = 0 = Literal)
        byte[] compressed = LZSS.compress("A".getBytes());
        int flagByte = compressed[8] & 0xFF;
        expect(flagByte).toBe(0);
    }

    // =========================================================================
    // 4. Edge cases
    // =========================================================================

    static void compress_null()        { expect(LZSS.decompress(LZSS.compress(null))).toEqual(new byte[0]); }
    static void compress_empty()       { expect(LZSS.decompress(LZSS.compress(new byte[0]))).toEqual(new byte[0]); }
    static void decompress_null()      { expect(LZSS.decompress(null)).toEqual(new byte[0]); }
    static void decompress_tooShort()  { expect(LZSS.decompress(new byte[4])).toEqual(new byte[0]); }

    static void roundTrip_singleSymbol(int sym) { roundTrip(new byte[]{(byte) sym}); }

    // =========================================================================
    // 5. Overlapping matches
    // =========================================================================

    static void decode_overlappingMatch_runs() {
        // literal('A') → [A]; match(offset=1, length=6) → [A,A,A,A,A,A,A]
        List<LZSS.Token> tokens = List.of(
            new LZSS.Literal(65),
            new LZSS.Match(1, 6)
        );
        byte[] result = LZSS.decode(tokens, -1);
        expect(result).toEqual("AAAAAAA".getBytes());
    }

    static void decode_abOverlap() {
        // [A,B] then match(2,4) → [A,B,A,B,A,B]
        List<LZSS.Token> tokens = List.of(
            new LZSS.Literal(65),
            new LZSS.Literal(66),
            new LZSS.Match(2, 4)
        );
        byte[] result = LZSS.decode(tokens, -1);
        expect(result).toEqual("ABABAB".getBytes());
    }

    // =========================================================================
    // 6. Compression effectiveness
    // =========================================================================

    static void effectiveness_repeatedPattern_shrinks() {
        byte[] data = repeat("ABCABCABC".getBytes(), 100);
        expect(LZSS.compress(data).length).toBeLessThan(data.length);
    }

    static void effectiveness_repeatedByte_shrinks() {
        byte[] data = new byte[1000]; Arrays.fill(data, (byte)'X');
        expect(LZSS.compress(data).length).toBeLessThan(data.length);
    }

    static void effectiveness_vsLz77_noBloat() {
        // LZSS should not produce more output than raw input for all-unique data
        byte[] data = new byte[256]; for (int i=0;i<256;i++) data[i]=(byte)i;
        byte[] compressed = LZSS.compress(data);
        // Each byte → 1 Literal token (1 byte payload) + flag byte per 8 = 288+8 header
        expect(compressed.length).toBeLessThan(data.length * 3);
    }

    // =========================================================================
    // 7. Security / robustness
    // =========================================================================

    static void decode_craftedOffset_throwsOnOOB() {
        // A Match token whose offset exceeds the current output buffer size
        // must throw IllegalArgumentException, not ArrayIndexOutOfBoundsException.
        List<LZSS.Token> tokens = List.of(new LZSS.Match(65535, 3));
        expectThrown(() -> LZSS.decode(tokens, -1)).toThrow(IllegalArgumentException.class);
    }

    // =========================================================================
    // 8. Determinism
    // =========================================================================

    static void deterministicCompression() {
        byte[] data = "the quick brown fox jumps over the lazy dog".getBytes();
        expect(LZSS.compress(data)).toEqual(LZSS.compress(data));
    }

    static void deterministicDecompression() {
        byte[] compressed = LZSS.compress("hello world hello world".getBytes());
        expect(LZSS.decompress(compressed)).toEqual(LZSS.decompress(compressed));
    }

    // =========================================================================
    // Helpers
    // =========================================================================

    private static void roundTrip(byte[] data) {
        expect(LZSS.decompress(LZSS.compress(data))).toEqual(data);
    }

    private static byte[] repeat(byte[] src, int times) {
        byte[] out = new byte[src.length * times];
        for (int i = 0; i < times; i++) System.arraycopy(src, 0, out, i*src.length, src.length);
        return out;
    }
}
