package com.codingadventures.deflate;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

import java.io.ByteArrayOutputStream;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.List;
import java.util.zip.DataFormatException;
import java.util.zip.Inflater;

/**
 * Cases run on test-bootstrap's L0 runner (no JUnit).
 */
public final class DeflateTest {

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    static void register(Suite suite) {
        add(suite, "emitsTheExactEmptyAndFixedVectors", DeflateTest::emitsTheExactEmptyAndFixedVectors);
        add(suite, "roundTripsRepresentativeInputs", DeflateTest::roundTripsRepresentativeInputs);
        add(suite, "readsStoredFixedAndIndependentDynamicStreams", DeflateTest::readsStoredFixedAndIndependentDynamicStreams);
        add(suite, "selectsDynamicCodingWhenItWins", DeflateTest::selectsDynamicCodingWhenItWins);
        add(suite, "usesTheExactCandidateBitCostsForTheBlockDecision", DeflateTest::usesTheExactCandidateBitCostsForTheBlockDecision);
        add(suite, "rejectsTruncationTrailingBytesInvalidBlocksAndBombs", DeflateTest::rejectsTruncationTrailingBytesInvalidBlocksAndBombs);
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

    private static final String DYNAMIC_INPUT =
            "4141424142414142414141414143414142454241474144414141414341424241424141414241414241414342414242444241474141434142414243424441424242414345414241424248434141424141414141434141414441414244434441414144464141414141424141414142464242424241444344434141414241414141414141414141414442414141414143484141414141414341414542414241424744424141414342434141434743434343414241414141414246414548464141414141424443414243";
    private static final String DYNAMIC_STREAM =
            "4d8dd111c0200c4267031275ff890a36bd2bfa21bc0301fae45af2a3898d7a1d2f1b2e1b566808289603421dc7a3df4a0658ca4cad1b5ec4c5340cf445a39aeac137d1f99bfb02d181b6ac6971a1cf2c7b8c7a00";

    static void emitsTheExactEmptyAndFixedVectors() {
        expect(Deflate.compress(new byte[0])).toEqual(hex("0300"));
        expect(Deflate.compress(bytes("AAABBC"))).toEqual(hex("7374747472720600"));
    }

    static void roundTripsRepresentativeInputs() {
        byte[] allBytes = new byte[256];
        for (int index = 0; index < allBytes.length; index++) {
            allBytes[index] = (byte) index;
        }
        byte[] repetition = bytes("the quick brown fox jumps over the lazy dog ".repeat(80));

        for (byte[] input : List.of(
                new byte[0],
                bytes("A"),
                bytes("AAAAAAA"),
                bytes("AABCBBABC"),
                allBytes,
                repetition)) {
            byte[] compressed = Deflate.compress(input);
            expect(Deflate.decompress(compressed)).toEqual(input);
            expect(inflateWithJdk(compressed)).toEqual(input);
            expect(compressed[0] & 1).toBe(1);
            expect(firstBlockType(compressed) == 1 || firstBlockType(compressed) == 2).toBeTrue();
        }
        expect(Deflate.compress(repetition).length < repetition.length / 4).toBeTrue();
    }

    static void readsStoredFixedAndIndependentDynamicStreams() {
        expect(Deflate.inflate(hex("010300fcff666f6f"))).toEqual(bytes("foo"));
        expect(Deflate.inflate(hex("7374747472720600"))).toEqual(bytes("AAABBC"));
        expect(Deflate.inflate(hex(DYNAMIC_STREAM))).toEqual(hex(DYNAMIC_INPUT));
    }

    static void selectsDynamicCodingWhenItWins() {
        byte[] input = hex(DYNAMIC_INPUT);
        byte[] compressed = Deflate.compress(input);
        expect(firstBlockType(compressed)).toBe(2);
        expect(compressed.length < input.length).toBeTrue();
        expect(inflateWithJdk(compressed)).toEqual(input);
    }

    static void usesTheExactCandidateBitCostsForTheBlockDecision() {
        byte[] input = hex(DYNAMIC_INPUT);
        long[] costs = Deflate.candidateBitCosts(input);
        expect(costs[1] < costs[0]).toBeTrue();
        byte[] compressed = Deflate.compress(input);
        expect(firstBlockType(compressed)).toBe(2);
        expect((long) compressed.length).toBe((costs[1] + 7) / 8);
    }

    static void rejectsTruncationTrailingBytesInvalidBlocksAndBombs() {
        byte[] compressed = Deflate.compress(bytes("hello hello hello hello"));
        thrown(IllegalArgumentException.class, () -> Deflate.inflate(Arrays.copyOf(compressed, compressed.length - 1)));

        byte[] trailing = Arrays.copyOf(compressed, compressed.length + 1);
        thrown(IllegalArgumentException.class, () -> Deflate.inflate(trailing));
        thrown(IllegalArgumentException.class, () -> Deflate.inflate(hex("07")));

        byte[] bomb = Deflate.compress(bytes("A".repeat(1_000)));
        thrown(IllegalArgumentException.class, () -> Deflate.inflate(bomb, 999));
        thrown(IllegalArgumentException.class, () -> Deflate.inflate(bomb, -1));
    }

    private static int firstBlockType(byte[] compressed) {
        return (compressed[0] >>> 1) & 0x03;
    }

    private static byte[] inflateWithJdk(byte[] compressed) {
        Inflater inflater = new Inflater(true);
        inflater.setInput(compressed);
        ByteArrayOutputStream output = new ByteArrayOutputStream();
        byte[] buffer = new byte[256];
        try {
            while (!inflater.finished()) {
                int count = inflater.inflate(buffer);
                if (count == 0 && !inflater.finished()
                        && (inflater.needsInput() || inflater.needsDictionary())) {
                    throw new IllegalArgumentException("independent inflater stalled");
                }
                output.write(buffer, 0, count);
            }
            return output.toByteArray();
        } catch (DataFormatException exception) {
            throw new IllegalArgumentException("independent inflater rejected stream", exception);
        } finally {
            inflater.end();
        }
    }

    private static byte[] bytes(String value) {
        return value.getBytes(StandardCharsets.UTF_8);
    }

    private static byte[] hex(String value) {
        return java.util.HexFormat.of().parseHex(value);
    }
}
