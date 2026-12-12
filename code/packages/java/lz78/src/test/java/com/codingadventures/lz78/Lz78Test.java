package com.codingadventures.lz78;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.nio.charset.StandardCharsets;
import java.util.List;

final class Lz78Test {
    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        HostileHeadersTest.register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    static void register(Suite suite) {
        addCheck(suite, "lz78/matchesThePublishedTokenVectors", Lz78Test::matchesThePublishedTokenVectors);
        addCheck(
                suite,
                "lz78/roundTripsTextBinaryAndDictionaryBoundaries",
                Lz78Test::roundTripsTextBinaryAndDictionaryBoundaries);
        addCheck(
                suite,
                "lz78/serialisesTheExactBigEndianTeachingFormat",
                Lz78Test::serialisesTheExactBigEndianTeachingFormat);
        addCheck(
                suite,
                "lz78/rejectsMalformedOrNonCanonicalStreams",
                Lz78Test::rejectsMalformedOrNonCanonicalStreams);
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

    static void matchesThePublishedTokenVectors() {
        expect(Lz78.encode(bytes(""))).toBe(List.of());
        expect(Lz78.encode(bytes("A"))).toBe(List.of(new Token(0, 65)));
        expect(Lz78.encode(bytes("ABCDE")))
                .toBe(
                        List.of(
                                new Token(0, 65),
                                new Token(0, 66),
                                new Token(0, 67),
                                new Token(0, 68),
                                new Token(0, 69)));
        expect(Lz78.encode(bytes("AAAAAAA")))
                .toBe(
                        List.of(
                                new Token(0, 65),
                                new Token(1, 65),
                                new Token(2, 65),
                                new Token(1, 0)));
        expect(Lz78.encode(bytes("AABCBBABC")))
                .toBe(
                        List.of(
                                new Token(0, 65),
                                new Token(1, 66),
                                new Token(0, 67),
                                new Token(0, 66),
                                new Token(4, 65),
                                new Token(4, 67)));
        expect(Lz78.encode(bytes("ABABAB")))
                .toBe(List.of(new Token(0, 65), new Token(0, 66), new Token(1, 66), new Token(3, 0)));
    }

    static void roundTripsTextBinaryAndDictionaryBoundaries() {
        for (byte[] input :
                List.of(
                        bytes(""),
                        bytes("ABCDE"),
                        bytes("AAAAAAA"),
                        bytes("ABABABAB"),
                        bytes("hello world hello world"),
                        new byte[] {0, 0, 0, (byte) 255, (byte) 255, 0, 1, 2, 0, 1, 2})) {
            expect(Lz78.decompress(Lz78.compress(input))).toEqual(input);
        }

        List<Token> literals = Lz78.encode(bytes("AAAA"), 1);
        expect(literals.stream().allMatch(token -> token.dictionaryIndex() == 0)).toBeTrue();
        expect(Lz78.decode(literals, 4)).toEqual(bytes("AAAA"));
        expect(Lz78.decompress(Lz78.compress(bytes("AAAA"), 1))).toEqual(bytes("AAAA"));
    }

    static void serialisesTheExactBigEndianTeachingFormat() {
        byte[] wire = Lz78.serialize(List.of(new Token(0, 65), new Token(1, 66)), 3);
        expect(wire).toEqual(new byte[] {0, 0, 0, 3, 0, 0, 0, 2, 0, 0, 65, 0, 0, 1, 66, 0});

        EncodedTokens decoded = Lz78.deserialize(wire);
        expect(decoded.originalLength()).toBe(3);
        expect(decoded.tokens()).toBe(List.of(new Token(0, 65), new Token(1, 66)));
        expect(Lz78.compress(new byte[0])).toEqual(new byte[8]);
    }

    static void rejectsMalformedOrNonCanonicalStreams() {
        expectThrown(() -> Lz78.encode(bytes("x"), 0)).toThrow(IllegalArgumentException.class);
        expectThrown(() -> Lz78.encode(bytes("x"), 65_537)).toThrow(IllegalArgumentException.class);
        expectThrown(() -> new Token(0, 256)).toThrow(IllegalArgumentException.class);
        expectThrown(() -> new EncodedTokens(List.of(), -1)).toThrow(IllegalArgumentException.class);
        expectThrown(() -> Lz78.decode(List.of(), -1)).toThrow(IllegalArgumentException.class);
        expectThrown(() -> Lz78.decode(List.of(), 1, 0)).toThrow(IllegalArgumentException.class);
        expectThrown(() -> Lz78.decode(List.of(), 0, -1)).toThrow(IllegalArgumentException.class);
        expectThrown(() -> Lz78.decode(List.of(new Token(1, 65)), 1))
                .toThrow(IllegalArgumentException.class);
        expectThrown(() -> Lz78.decode(List.of(new Token(0, 65), new Token(1, 66)), 1))
                .toThrow(IllegalArgumentException.class);
        expectThrown(() -> Lz78.serialize(List.of(), -1)).toThrow(IllegalArgumentException.class);
        expectThrown(() -> Lz78.serialize(List.of(new Token(65_536, 0)), 0))
                .toThrow(IllegalArgumentException.class);
        expectThrown(() -> Lz78.deserialize(new byte[7])).toThrow(IllegalArgumentException.class);
        expectThrown(() -> Lz78.deserialize(new byte[] {(byte) 0x80, 0, 0, 0, 0, 0, 0, 0}))
                .toThrow(IllegalArgumentException.class);
        expectThrown(() -> Lz78.decompress(new byte[] {0x7f, -1, -1, -1, 0, 0, 0, 0}))
                .toThrow(IllegalArgumentException.class);

        byte[] truncated = {0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 65};
        expectThrown(() -> Lz78.deserialize(truncated)).toThrow(IllegalArgumentException.class);

        byte[] reserved = {0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 65, 1};
        expectThrown(() -> Lz78.deserialize(reserved)).toThrow(IllegalArgumentException.class);

        byte[] trailing = {0, 0, 0, 0, 0, 0, 0, 0, 99};
        expectThrown(() -> Lz78.deserialize(trailing)).toThrow(IllegalArgumentException.class);

        byte[] wrongLength = {0, 0, 0, 2, 0, 0, 0, 1, 0, 0, 65, 0};
        expectThrown(() -> Lz78.decompress(wrongLength)).toThrow(IllegalArgumentException.class);
    }

    private static byte[] bytes(String value) {
        return value.getBytes(StandardCharsets.UTF_8);
    }
}
