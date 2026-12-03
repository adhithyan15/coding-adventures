// ============================================================================
// Md5Test.java — Unit tests for Md5 (RFC 1321 vectors + properties)
// ============================================================================

package com.codingadventures.md5;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.HashSet;
import java.util.Set;

final class Md5Test {

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    static void register(Suite suite) {
        addCheck(suite, "md5/rfc1321Vectors", Md5Test::rfc1321Vectors);
        addCheck(suite, "md5/littleEndianByteOrderOfA", Md5Test::littleEndianByteOrderOfA);
        addCheck(suite, "md5/bytes0To255KnownDigest", Md5Test::bytes0To255KnownDigest);
        addCheck(suite, "md5/digestIs16Bytes", Md5Test::digestIs16Bytes);
        addCheck(suite, "md5/hexIs32LowercaseChars", Md5Test::hexIs32LowercaseChars);
        addCheck(suite, "md5/deterministic", Md5Test::deterministic);
        addCheck(suite, "md5/avalanche", Md5Test::avalanche);
        addCheck(suite, "md5/nullByteDiffersFromEmpty", Md5Test::nullByteDiffersFromEmpty);
        addCheck(suite, "md5/everyByteValueHashesDistinctly", Md5Test::everyByteValueHashesDistinctly);
        addCheck(suite, "md5/blockBoundariesProduce16ByteDigests", Md5Test::blockBoundariesProduce16ByteDigests);
        addCheck(suite, "md5/boundary55And56Differ", Md5Test::boundary55And56Differ);
        addCheck(suite, "md5/allBoundarySizesDistinct", Md5Test::allBoundarySizesDistinct);
        addCheck(suite, "md5/streamingSingleWriteMatchesOneShot", Md5Test::streamingSingleWriteMatchesOneShot);
        addCheck(suite, "md5/streamingSplitMatchesOneShot", Md5Test::streamingSplitMatchesOneShot);
        addCheck(suite, "md5/streamingBlockSplitMatchesOneShot", Md5Test::streamingBlockSplitMatchesOneShot);
        addCheck(suite, "md5/streamingByteAtATimeMatchesOneShot", Md5Test::streamingByteAtATimeMatchesOneShot);
        addCheck(suite, "md5/streamingEmptyMatchesEmptyOneShot", Md5Test::streamingEmptyMatchesEmptyOneShot);
        addCheck(suite, "md5/streamingDigestIsNonDestructive", Md5Test::streamingDigestIsNonDestructive);
        addCheck(suite, "md5/streamingHexDigestMatches", Md5Test::streamingHexDigestMatches);
        addCheck(suite, "md5/streamingCopyIsIndependent", Md5Test::streamingCopyIsIndependent);
        addCheck(suite, "md5/streamingMillionAInTwoHalves", Md5Test::streamingMillionAInTwoHalves);
    }

    private static void addCheck(Suite suite, String id, Runnable body) {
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

    private static byte[] a(String s) {
        return s.getBytes(StandardCharsets.UTF_8);
    }

    // ── RFC 1321 Appendix A.5 known-answer vectors ───────────────────────────

    static void rfc1321Vectors() {
        expect(Md5.hexString(a(""))).toBe("d41d8cd98f00b204e9800998ecf8427e");
        expect(Md5.hexString(a("a"))).toBe("0cc175b9c0f1b6a831c399e269772661");
        expect(Md5.hexString(a("abc"))).toBe("900150983cd24fb0d6963f7d28e17f72");
        expect(Md5.hexString(a("message digest"))).toBe("f96b697d7cb7938d525a2f31aaf161d0");
        expect(Md5.hexString(a("abcdefghijklmnopqrstuvwxyz")))
                .toBe("c3fcd3d76192e4007dfb496cca67e13b");
        expect(Md5.hexString(a("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789")))
                .toBe("d174ab98d277d9f5a5611c2c9f419d9f");
        expect(Md5.hexString(a(
                "12345678901234567890123456789012345678901234567890123456789012345678901234567890")))
                .toBe("57edf4a22be3c955ac49da2e2107b67a");
    }

    // ── Little-endian byte order ──────────────────────────────────────────────

    static void littleEndianByteOrderOfA() {
        byte[] d = Md5.sumMd5(a("a"));
        expect(d[0] & 0xff).toBe(0x0c);
        expect(d[1] & 0xff).toBe(0xc1);
        expect(d[2] & 0xff).toBe(0x75);
        expect(d[3] & 0xff).toBe(0xb9);
    }

    static void bytes0To255KnownDigest() {
        byte[] data = new byte[256];
        for (int i = 0; i < 256; i++) data[i] = (byte) i;
        expect(Md5.hexString(data)).toBe("e2c865db4162bed963bfaa9ef6ac18f0");
    }

    // ── Output format ────────────────────────────────────────────────────────

    static void digestIs16Bytes() {
        expect(Md5.sumMd5(a("")).length).toBe(16);
        expect(Md5.sumMd5(a("hello world")).length).toBe(16);
        expect(Md5.sumMd5(new byte[1000]).length).toBe(16);
    }

    static void hexIs32LowercaseChars() {
        String h = Md5.hexString(a("abc"));
        expect(h.length()).toBe(32);
        expect(h.matches("[0-9a-f]{32}")).toBeTrue();
    }

    // ── Properties ───────────────────────────────────────────────────────────

    static void deterministic() {
        expect(Md5.sumMd5(a("hello"))).toEqual(Md5.sumMd5(a("hello")));
    }

    static void avalanche() {
        byte[] h1 = Md5.sumMd5(a("hello"));
        byte[] h2 = Md5.sumMd5(a("helo"));
        expect(Arrays.equals(h1, h2)).toBeFalse();
        int bits = 0;
        for (int i = 0; i < 16; i++) bits += Integer.bitCount((h1[i] ^ h2[i]) & 0xff);
        expect(bits).toBeGreaterThan(20);
    }

    static void nullByteDiffersFromEmpty() {
        expect(Arrays.equals(Md5.sumMd5(new byte[]{0}), Md5.sumMd5(a("")))).toBeFalse();
    }

    static void everyByteValueHashesDistinctly() {
        Set<String> seen = new HashSet<>();
        for (int i = 0; i <= 255; i++) seen.add(Md5.hexString(new byte[]{(byte) i}));
        expect(seen.size()).toBe(256);
    }

    // ── Padding / block boundaries ───────────────────────────────────────────

    static void blockBoundariesProduce16ByteDigests() {
        for (int n : new int[]{0, 55, 56, 63, 64, 127, 128}) {
            expect(Md5.sumMd5(new byte[n]).length).toBe(16);
        }
    }

    static void boundary55And56Differ() {
        expect(Arrays.equals(Md5.sumMd5(new byte[55]), Md5.sumMd5(new byte[56]))).toBeFalse();
    }

    static void allBoundarySizesDistinct() {
        Set<String> seen = new HashSet<>();
        for (int n : new int[]{0, 55, 56, 63, 64, 127, 128}) seen.add(Md5.hexString(new byte[n]));
        expect(seen.size()).toBe(7);
    }

    // ── Streaming digest ─────────────────────────────────────────────────────

    static void streamingSingleWriteMatchesOneShot() {
        Md5.Digest h = new Md5.Digest();
        h.update(a("abc"));
        expect(h.digest()).toEqual(Md5.sumMd5(a("abc")));
    }

    static void streamingSplitMatchesOneShot() {
        Md5.Digest h = new Md5.Digest();
        h.update(a("ab"));
        h.update(a("c"));
        expect(h.digest()).toEqual(Md5.sumMd5(a("abc")));
    }

    static void streamingBlockSplitMatchesOneShot() {
        byte[] data = new byte[128];
        Md5.Digest h = new Md5.Digest();
        h.update(Arrays.copyOfRange(data, 0, 64));
        h.update(Arrays.copyOfRange(data, 64, 128));
        expect(h.digest()).toEqual(Md5.sumMd5(data));
    }

    static void streamingByteAtATimeMatchesOneShot() {
        byte[] data = new byte[100];
        for (int i = 0; i < 100; i++) data[i] = (byte) i;
        Md5.Digest h = new Md5.Digest();
        for (byte b : data) h.update(new byte[]{b});
        expect(h.digest()).toEqual(Md5.sumMd5(data));
    }

    static void streamingEmptyMatchesEmptyOneShot() {
        expect(new Md5.Digest().digest()).toEqual(Md5.sumMd5(a("")));
    }

    static void streamingDigestIsNonDestructive() {
        Md5.Digest h = new Md5.Digest();
        h.update(a("hello"));
        expect(h.digest()).toEqual(h.digest());
        h.update(a(" world"));
        expect(h.digest()).toEqual(Md5.sumMd5(a("hello world")));
    }

    static void streamingHexDigestMatches() {
        Md5.Digest h = new Md5.Digest();
        h.update(a("abc"));
        expect(h.hexDigest()).toBe("900150983cd24fb0d6963f7d28e17f72");
    }

    static void streamingCopyIsIndependent() {
        Md5.Digest h = new Md5.Digest();
        h.update(a("ab"));
        Md5.Digest h2 = h.copy();
        h2.update(a("c"));
        h.update(a("x"));
        expect(h2.digest()).toEqual(Md5.sumMd5(a("abc")));
        expect(h.digest()).toEqual(Md5.sumMd5(a("abx")));
    }

    static void streamingMillionAInTwoHalves() {
        byte[] data = new byte[1_000_000];
        Arrays.fill(data, (byte) 'a');
        Md5.Digest h = new Md5.Digest();
        h.update(Arrays.copyOfRange(data, 0, 500_000));
        h.update(Arrays.copyOfRange(data, 500_000, 1_000_000));
        expect(h.digest()).toEqual(Md5.sumMd5(data));
    }
}
