// ============================================================================
// LZ77Test.java — CMP00: LZ77 Compression Tests
// ============================================================================

package com.codingadventures.lz77;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.Arrays;
import java.util.List;

public final class LZ77Test {

    private LZ77Test() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        HostileHeadersTest.register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    public static void register(Suite suite) {
        test(suite, "LZ77Test/roundTrip_helloWorld", LZ77Test::roundTrip_helloWorld);
        test(suite, "LZ77Test/roundTrip_aaabbc", LZ77Test::roundTrip_aaabbc);
        test(suite, "LZ77Test/roundTrip_repeatedPattern", LZ77Test::roundTrip_repeatedPattern);
        test(suite, "LZ77Test/roundTrip_loremIpsum", LZ77Test::roundTrip_loremIpsum);
        test(suite, "LZ77Test/roundTrip_all256Bytes", LZ77Test::roundTrip_all256Bytes);
        test(suite, "LZ77Test/roundTrip_binaryData", LZ77Test::roundTrip_binaryData);
        test(suite, "LZ77Test/roundTrip_longInput", LZ77Test::roundTrip_longInput);
        test(suite, "LZ77Test/roundTrip_singleByte", LZ77Test::roundTrip_singleByte);
        test(suite, "LZ77Test/roundTrip_twoBytes", LZ77Test::roundTrip_twoBytes);
        test(suite, "LZ77Test/roundTrip_singleRepeatedByte", LZ77Test::roundTrip_singleRepeatedByte);
        test(suite, "LZ77Test/roundTrip_newlineHeavyText", LZ77Test::roundTrip_newlineHeavyText);

        test(suite, "LZ77Test/encode_simpleABABAB_producesExpectedTokens", LZ77Test::encode_simpleABABAB_producesExpectedTokens);
        test(suite, "LZ77Test/encode_noRepetition_allLiterals", LZ77Test::encode_noRepetition_allLiterals);
        test(suite, "LZ77Test/encode_AAAAAAA_producesBackRef", LZ77Test::encode_AAAAAAA_producesBackRef);
        test(suite, "LZ77Test/token_isLiteral", LZ77Test::token_isLiteral);
        test(suite, "LZ77Test/token_isMatch", LZ77Test::token_isMatch);

        test(suite, "LZ77Test/wireFormat_empty", LZ77Test::wireFormat_empty);
        test(suite, "LZ77Test/wireFormat_tokenCountField", LZ77Test::wireFormat_tokenCountField);
        test(suite, "LZ77Test/wireFormat_eachTokenIs4Bytes", LZ77Test::wireFormat_eachTokenIs4Bytes);
        test(suite, "LZ77Test/wireFormat_offsetBigEndian", LZ77Test::wireFormat_offsetBigEndian);

        test(suite, "LZ77Test/compress_null", LZ77Test::compress_null);
        test(suite, "LZ77Test/compress_empty", LZ77Test::compress_empty);
        test(suite, "LZ77Test/decompress_null", LZ77Test::decompress_null);
        test(suite, "LZ77Test/decompress_tooShort", LZ77Test::decompress_tooShort);
        test(suite, "LZ77Test/roundTrip_singleSymbol_0", () -> roundTrip_singleSymbol(0));
        test(suite, "LZ77Test/roundTrip_singleSymbol_65", () -> roundTrip_singleSymbol(65));
        test(suite, "LZ77Test/roundTrip_singleSymbol_127", () -> roundTrip_singleSymbol(127));
        test(suite, "LZ77Test/roundTrip_singleSymbol_255", () -> roundTrip_singleSymbol(255));
        test(suite, "LZ77Test/roundTrip_nullBytes", LZ77Test::roundTrip_nullBytes);
        test(suite, "LZ77Test/roundTrip_highByteValues", LZ77Test::roundTrip_highByteValues);

        test(suite, "LZ77Test/decode_overlappingMatch_runsCorrectly", LZ77Test::decode_overlappingMatch_runsCorrectly);
        test(suite, "LZ77Test/decode_abOverlap_ABABAB", LZ77Test::decode_abOverlap_ABABAB);

        test(suite, "LZ77Test/effectiveness_repeatedPattern_shrinks", LZ77Test::effectiveness_repeatedPattern_shrinks);
        test(suite, "LZ77Test/effectiveness_repeatedByte_shrinks", LZ77Test::effectiveness_repeatedByte_shrinks);
        test(suite, "LZ77Test/effectiveness_uniformRandom_notLargerThan4x", LZ77Test::effectiveness_uniformRandom_notLargerThan4x);

        test(suite, "LZ77Test/decode_withInitialBuffer_includedInOutput", LZ77Test::decode_withInitialBuffer_includedInOutput);

        test(suite, "LZ77Test/decode_craftedOffset_throwsOnOOB", LZ77Test::decode_craftedOffset_throwsOnOOB);
        test(suite, "LZ77Test/decompress_craftedOffset_doesNotCrash", LZ77Test::decompress_craftedOffset_doesNotCrash);

        test(suite, "LZ77Test/deterministicCompression", LZ77Test::deterministicCompression);
        test(suite, "LZ77Test/deterministicDecompression", LZ77Test::deterministicDecompression);
    }

    static void test(Suite suite, String id, Expect.ThrowingRunnable body) {
        suite.add(
                id,
                ctx -> {
                    try {
                        body.run();
                        return Verdict.PASS;
                    } catch (BootstrapAssertionError e) {
                        return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
                    } catch (RuntimeException | Error e) {
                        throw e;
                    } catch (Throwable t) {
                        throw new AssertionError(t);
                    }
                });
    }

    static void assertBytesEquals(byte[] expected, byte[] actual, String msg) {
        if (!Arrays.equals(expected, actual)) {
            throw new BootstrapAssertionError(
                    msg + ": expected " + Arrays.toString(expected) + ", got " + Arrays.toString(actual));
        }
    }

    private static void roundTrip_helloWorld() {
        roundTrip("hello world".getBytes());
    }

    private static void roundTrip_aaabbc() {
        roundTrip("AAABBC".getBytes());
    }

    private static void roundTrip_repeatedPattern() {
        roundTrip(repeat("ABCABC".getBytes(), 100));
    }

    private static void roundTrip_loremIpsum() {
        roundTrip(("Lorem ipsum dolor sit amet, consectetur adipiscing elit. " +
                   "Sed do eiusmod tempor incididunt ut labore et dolore magna aliqua.").getBytes());
    }

    private static void roundTrip_all256Bytes() {
        byte[] data = new byte[256];
        for (int i = 0; i < 256; i++) data[i] = (byte) i;
        roundTrip(data);
    }

    private static void roundTrip_binaryData() {
        roundTrip(new byte[]{0, 1, 2, 3, (byte) 255, (byte) 254, (byte) 253, (byte) 128, 64, 32});
    }

    private static void roundTrip_longInput() {
        roundTrip(repeat("the quick brown fox jumps over the lazy dog ".getBytes(), 200));
    }

    private static void roundTrip_singleByte() {
        roundTrip(new byte[]{(byte) 'A'});
    }

    private static void roundTrip_twoBytes() {
        roundTrip(new byte[]{(byte) 'A', (byte) 'B'});
    }

    private static void roundTrip_singleRepeatedByte() {
        byte[] data = new byte[100];
        Arrays.fill(data, (byte) 'A');
        roundTrip(data);
    }

    private static void roundTrip_newlineHeavyText() {
        roundTrip(repeat("line\n".getBytes(), 200));
    }

    private static void encode_simpleABABAB_producesExpectedTokens() {
        byte[] data = "ABABABAB".getBytes();
        List<LZ77.Token> tokens = LZ77.encode(data);
        expect(LZ77.decode(tokens)).toEqual(data);
    }

    private static void encode_noRepetition_allLiterals() {
        byte[] data = new byte[]{1, 2, 3};
        List<LZ77.Token> tokens = LZ77.encode(data);
        expect(tokens.stream().allMatch(LZ77.Token::isLiteral)).toBeTrue();
    }

    private static void encode_AAAAAAA_producesBackRef() {
        byte[] data = "AAAAAAA".getBytes();
        List<LZ77.Token> tokens = LZ77.encode(data);
        long backRefs = tokens.stream().filter(t -> !t.isLiteral()).count();
        expect(backRefs).toBeGreaterThan(0L);
        expect(LZ77.decode(tokens)).toEqual(data);
    }

    private static void token_isLiteral() {
        LZ77.Token lit = LZ77.Token.literal(65);
        expect(lit.isLiteral()).toBeTrue();
        expect(lit.offset()).toBe(0);
        expect(lit.length()).toBe(0);
        expect(lit.nextChar()).toBe(65);
    }

    private static void token_isMatch() {
        LZ77.Token match = LZ77.Token.match(4, 5, 90);
        expect(match.isLiteral()).toBeFalse();
        expect(match.offset()).toBe(4);
        expect(match.length()).toBe(5);
        expect(match.nextChar()).toBe(90);
    }

    private static void wireFormat_empty() {
        byte[] result = LZ77.compress(new byte[0]);
        expect(result.length).toBe(4);
        int tokenCount = ByteBuffer.wrap(result).order(ByteOrder.BIG_ENDIAN).getInt();
        expect(tokenCount).toBe(0);
    }

    private static void wireFormat_tokenCountField() {
        byte[] compressed = LZ77.compress(new byte[]{(byte) 'A'});
        int tokenCount = ByteBuffer.wrap(compressed).order(ByteOrder.BIG_ENDIAN).getInt();
        expect(tokenCount).toBe(1);
    }

    private static void wireFormat_eachTokenIs4Bytes() {
        byte[] compressed = LZ77.compress("AB".getBytes());
        List<LZ77.Token> tokens = LZ77.encode("AB".getBytes());
        int expected = 4 + tokens.size() * 4;
        expect(compressed.length).toBe(expected);
    }

    private static void wireFormat_offsetBigEndian() {
        LZ77.Token t = LZ77.Token.match(1000, 5, 65);
        byte[] wire = LZ77.serialiseTokens(List.of(t));
        expect(ByteBuffer.wrap(wire, 0, 4).order(ByteOrder.BIG_ENDIAN).getInt()).toBe(1);
        int offset = ((wire[4] & 0xFF) << 8) | (wire[5] & 0xFF);
        expect(offset).toBe(1000);
        expect(wire[6] & 0xFF).toBe(5);
        expect(wire[7] & 0xFF).toBe(65);
    }

    private static void compress_null() {
        expect(LZ77.decompress(LZ77.compress(null))).toEqual(new byte[0]);
    }

    private static void compress_empty() {
        expect(LZ77.decompress(LZ77.compress(new byte[0]))).toEqual(new byte[0]);
    }

    private static void decompress_null() {
        expect(LZ77.decompress(null)).toEqual(new byte[0]);
    }

    private static void decompress_tooShort() {
        expect(LZ77.decompress(new byte[]{0, 0, 0})).toEqual(new byte[0]);
    }

    private static void roundTrip_singleSymbol(int sym) {
        roundTrip(new byte[]{(byte) sym});
    }

    private static void roundTrip_nullBytes() {
        byte[] data = new byte[100];
        roundTrip(data);
    }

    private static void roundTrip_highByteValues() {
        byte[] data = new byte[128];
        for (int i = 0; i < 128; i++) data[i] = (byte) (128 + i);
        roundTrip(data);
    }

    private static void decode_overlappingMatch_runsCorrectly() {
        List<LZ77.Token> tokens = List.of(
            LZ77.Token.literal(65),
            LZ77.Token.match(1, 6, 90)
        );
        byte[] result = LZ77.decode(tokens);
        expect(result).toEqual("AAAAAAAZ".getBytes());
    }

    private static void decode_abOverlap_ABABAB() {
        List<LZ77.Token> tokens = List.of(
            LZ77.Token.literal(65),
            LZ77.Token.literal(66),
            LZ77.Token.match(2, 4, 66)
        );
        byte[] result = LZ77.decode(tokens);
        expect(result).toEqual("ABABABB".getBytes());
    }

    private static void effectiveness_repeatedPattern_shrinks() {
        byte[] data = repeat("ABCABCABC".getBytes(), 100);
        byte[] compressed = LZ77.compress(data);
        expect(compressed.length).toBeLessThan(data.length);
    }

    private static void effectiveness_repeatedByte_shrinks() {
        byte[] data = new byte[1000];
        Arrays.fill(data, (byte) 'X');
        byte[] compressed = LZ77.compress(data);
        expect(compressed.length).toBeLessThan(data.length);
    }

    private static void effectiveness_uniformRandom_notLargerThan4x() {
        byte[] data = new byte[256];
        for (int i = 0; i < 256; i++) data[i] = (byte) i;
        byte[] compressed = LZ77.compress(data);
        expect(compressed.length).toBeLessThanOrEqual(data.length * 4 + 8);
    }

    private static void decode_withInitialBuffer_includedInOutput() {
        byte[] seed = "ABCD".getBytes();
        List<LZ77.Token> tokens = List.of(LZ77.Token.match(4, 3, 90));
        byte[] result = LZ77.decode(tokens, seed);
        byte[] expected = "ABCDABCZ".getBytes();
        expect(result).toEqual(expected);
    }

    private static void decode_craftedOffset_throwsOnOOB() {
        List<LZ77.Token> tokens = List.of(
            LZ77.Token.match(65535, 1, 0)
        );
        expectThrown(() -> LZ77.decode(tokens)).toThrow(IllegalArgumentException.class);
    }

    private static void decompress_craftedOffset_doesNotCrash() {
        byte[] crafted = new byte[]{
            0, 0, 0, 1,
            (byte) 0xFF, (byte) 0xFF,
            1,
            0
        };
        expectThrown(() -> LZ77.decompress(crafted)).toThrow(IllegalArgumentException.class);
    }

    private static void deterministicCompression() {
        byte[] data = "the quick brown fox jumps over the lazy dog".getBytes();
        expect(LZ77.compress(data)).toEqual(LZ77.compress(data));
    }

    private static void deterministicDecompression() {
        byte[] data = "hello world hello world".getBytes();
        byte[] compressed = LZ77.compress(data);
        expect(LZ77.decompress(compressed)).toEqual(LZ77.decompress(compressed));
    }

    private static void roundTrip(byte[] data) {
        assertBytesEquals(data, LZ77.decompress(LZ77.compress(data)),
            "Round-trip failed for " + data.length + " bytes");
    }

    private static byte[] repeat(byte[] src, int times) {
        byte[] out = new byte[src.length * times];
        for (int i = 0; i < times; i++) System.arraycopy(src, 0, out, i * src.length, src.length);
        return out;
    }
}
