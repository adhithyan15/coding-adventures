// ============================================================================
// Sha1Test.java — Unit tests for Sha1 (FIPS 180-4 / RFC 3174 vectors)
// ============================================================================

package com.codingadventures.sha1;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.HashSet;
import java.util.Set;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

public final class Sha1Test {

    private Sha1Test() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    private static byte[] a(String s) {
        return s.getBytes(StandardCharsets.UTF_8);
    }

    private static void check(boolean condition, String message) {
        if (!condition) {
            throw new BootstrapAssertionError(message);
        }
    }

    static void register(Suite suite) {

        // ── Known-answer vectors ─────────────────────────────────────────────

        suite.add("sha1/vectors", ctx -> {
            expect(Sha1.hexString(a(""))).toBe("da39a3ee5e6b4b0d3255bfef95601890afd80709");
            expect(Sha1.hexString(a("abc"))).toBe("a9993e364706816aba3e25717850c26c9cd0d89d");
            String msg = "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
            expect(msg.length()).toBe(56);
            expect(Sha1.hexString(a(msg))).toBe("84983e441c3bd26ebaae4aa1f95129e5e54670f1");
            return Verdict.PASS;
        });

        suite.add("sha1/million_a", ctx -> {
            byte[] data = new byte[1_000_000];
            Arrays.fill(data, (byte) 'a');
            expect(Sha1.hexString(data)).toBe("34aa973cd4c4daa4f61eeb2bdbad27316534016f");
            return Verdict.PASS;
        });

        // ── Output format ────────────────────────────────────────────────────

        suite.add("sha1/digest_is_20_bytes", ctx -> {
            expect(Sha1.sum1(a("")).length).toBe(20);
            expect(Sha1.sum1(a("hello world")).length).toBe(20);
            expect(Sha1.sum1(new byte[1000]).length).toBe(20);
            return Verdict.PASS;
        });

        suite.add("sha1/hex_is_40_lowercase_chars", ctx -> {
            String h = Sha1.hexString(a("abc"));
            expect(h.length()).toBe(40);
            expect(h.matches("[0-9a-f]{40}")).toBeTrue();
            return Verdict.PASS;
        });

        // ── Properties ───────────────────────────────────────────────────────

        suite.add("sha1/deterministic", ctx -> {
            expect(Sha1.sum1(a("hello"))).toEqual(Sha1.sum1(a("hello")));
            return Verdict.PASS;
        });

        suite.add("sha1/avalanche", ctx -> {
            byte[] h1 = Sha1.sum1(a("hello"));
            byte[] h2 = Sha1.sum1(a("helo"));
            expect(h1).not().toEqual(h2);
            int bits = 0;
            for (int i = 0; i < 20; i++) bits += Integer.bitCount((h1[i] ^ h2[i]) & 0xff);
            check(bits > 30, "only " + bits + " bits differed");
            return Verdict.PASS;
        });

        suite.add("sha1/null_byte_differs_from_empty", ctx -> {
            expect(Sha1.sum1(new byte[]{0})).not().toEqual(Sha1.sum1(a("")));
            return Verdict.PASS;
        });

        suite.add("sha1/every_byte_value_hashes_distinctly", ctx -> {
            Set<String> seen = new HashSet<>();
            for (int i = 0; i <= 255; i++) seen.add(Sha1.hexString(new byte[]{(byte) i}));
            expect(seen.size()).toBe(256);
            return Verdict.PASS;
        });

        // ── Padding / block boundaries ───────────────────────────────────────

        suite.add("sha1/block_boundaries_produce_20_byte_digests", ctx -> {
            for (int n : new int[]{0, 55, 56, 63, 64, 127, 128}) {
                expect(Sha1.sum1(new byte[n]).length).toBe(20);
            }
            return Verdict.PASS;
        });

        suite.add("sha1/boundary_55_and_56_differ", ctx -> {
            expect(Sha1.sum1(new byte[55])).not().toEqual(Sha1.sum1(new byte[56]));
            return Verdict.PASS;
        });

        suite.add("sha1/all_boundary_sizes_distinct", ctx -> {
            Set<String> seen = new HashSet<>();
            for (int n : new int[]{0, 55, 56, 63, 64, 127, 128}) seen.add(Sha1.hexString(new byte[n]));
            expect(seen.size()).toBe(7);
            return Verdict.PASS;
        });

        // ── Streaming digest ─────────────────────────────────────────────────

        suite.add("sha1/streaming_single_write_matches_one_shot", ctx -> {
            Sha1.Digest h = new Sha1.Digest();
            h.update(a("abc"));
            expect(h.digest()).toEqual(Sha1.sum1(a("abc")));
            return Verdict.PASS;
        });

        suite.add("sha1/streaming_split_matches_one_shot", ctx -> {
            Sha1.Digest h = new Sha1.Digest();
            h.update(a("ab"));
            h.update(a("c"));
            expect(h.digest()).toEqual(Sha1.sum1(a("abc")));
            return Verdict.PASS;
        });

        suite.add("sha1/streaming_block_split_matches_one_shot", ctx -> {
            byte[] data = new byte[128];
            Sha1.Digest h = new Sha1.Digest();
            h.update(Arrays.copyOfRange(data, 0, 64));
            h.update(Arrays.copyOfRange(data, 64, 128));
            expect(h.digest()).toEqual(Sha1.sum1(data));
            return Verdict.PASS;
        });

        suite.add("sha1/streaming_byte_at_a_time_matches_one_shot", ctx -> {
            byte[] data = new byte[100];
            for (int i = 0; i < 100; i++) data[i] = (byte) i;
            Sha1.Digest h = new Sha1.Digest();
            for (byte b : data) h.update(new byte[]{b});
            expect(h.digest()).toEqual(Sha1.sum1(data));
            return Verdict.PASS;
        });

        suite.add("sha1/streaming_empty_matches_empty_one_shot", ctx -> {
            expect(new Sha1.Digest().digest()).toEqual(Sha1.sum1(a("")));
            return Verdict.PASS;
        });

        suite.add("sha1/streaming_digest_is_non_destructive", ctx -> {
            Sha1.Digest h = new Sha1.Digest();
            h.update(a("hello"));
            expect(h.digest()).toEqual(h.digest());
            h.update(a(" world"));
            expect(h.digest()).toEqual(Sha1.sum1(a("hello world")));
            return Verdict.PASS;
        });

        suite.add("sha1/streaming_hex_digest_matches", ctx -> {
            Sha1.Digest h = new Sha1.Digest();
            h.update(a("abc"));
            expect(h.hexDigest()).toBe("a9993e364706816aba3e25717850c26c9cd0d89d");
            return Verdict.PASS;
        });

        suite.add("sha1/streaming_copy_is_independent", ctx -> {
            Sha1.Digest h = new Sha1.Digest();
            h.update(a("ab"));
            Sha1.Digest h2 = h.copy();
            h2.update(a("c"));
            h.update(a("x"));
            expect(h2.digest()).toEqual(Sha1.sum1(a("abc")));
            expect(h.digest()).toEqual(Sha1.sum1(a("abx")));
            return Verdict.PASS;
        });

        suite.add("sha1/streaming_million_a_in_two_halves", ctx -> {
            byte[] data = new byte[1_000_000];
            Arrays.fill(data, (byte) 'a');
            Sha1.Digest h = new Sha1.Digest();
            h.update(Arrays.copyOfRange(data, 0, 500_000));
            h.update(Arrays.copyOfRange(data, 500_000, 1_000_000));
            expect(h.hexDigest()).toBe("34aa973cd4c4daa4f61eeb2bdbad27316534016f");
            return Verdict.PASS;
        });
    }
}
