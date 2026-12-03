// ============================================================================
// Sha256Test.java — Unit tests for Sha256 (FIPS 180-4 vectors + properties)
// ============================================================================

package com.codingadventures.sha256;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.HashSet;
import java.util.Set;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

public final class Sha256Test {

    private Sha256Test() {}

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

        // ── FIPS 180-4 known-answer vectors ──────────────────────────────────

        suite.add("sha256/fips_empty_string", ctx -> {
            expect(Sha256.sha256Hex(a("")))
                .toBe("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
            return Verdict.PASS;
        });

        suite.add("sha256/fips_abc", ctx -> {
            expect(Sha256.sha256Hex(a("abc")))
                .toBe("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
            return Verdict.PASS;
        });

        suite.add("sha256/fips_448_bit_message", ctx -> {
            String msg = "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
            expect(msg.length()).toBe(56);
            expect(Sha256.sha256Hex(a(msg)))
                .toBe("248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1");
            return Verdict.PASS;
        });

        suite.add("sha256/fips_million_a", ctx -> {
            byte[] data = new byte[1_000_000];
            Arrays.fill(data, (byte) 'a');
            expect(Sha256.sha256Hex(data))
                .toBe("cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
            return Verdict.PASS;
        });

        // ── Output format ────────────────────────────────────────────────────

        suite.add("sha256/digest_is_32_bytes", ctx -> {
            expect(Sha256.sha256(a("")).length).toBe(32);
            expect(Sha256.sha256(a("hello world")).length).toBe(32);
            expect(Sha256.sha256(new byte[1000]).length).toBe(32);
            return Verdict.PASS;
        });

        suite.add("sha256/hex_is_64_lowercase_chars", ctx -> {
            String h = Sha256.sha256Hex(a("abc"));
            expect(h.length()).toBe(64);
            expect(h.matches("[0-9a-f]{64}")).toBeTrue();
            return Verdict.PASS;
        });

        // ── Properties ───────────────────────────────────────────────────────

        suite.add("sha256/deterministic", ctx -> {
            expect(Sha256.sha256(a("hello"))).toEqual(Sha256.sha256(a("hello")));
            return Verdict.PASS;
        });

        suite.add("sha256/avalanche", ctx -> {
            byte[] h1 = Sha256.sha256(a("hello"));
            byte[] h2 = Sha256.sha256(a("helo"));
            expect(h1).not().toEqual(h2);
            int bits = 0;
            for (int i = 0; i < 32; i++) {
                bits += Integer.bitCount((h1[i] ^ h2[i]) & 0xff);
            }
            check(bits > 40, "only " + bits + " bits differed");
            return Verdict.PASS;
        });

        suite.add("sha256/null_byte_differs_from_empty", ctx -> {
            expect(Sha256.sha256(new byte[]{0})).not().toEqual(Sha256.sha256(a("")));
            return Verdict.PASS;
        });

        suite.add("sha256/every_byte_value_hashes_distinctly", ctx -> {
            Set<String> seen = new HashSet<>();
            for (int i = 0; i <= 255; i++) {
                seen.add(Sha256.sha256Hex(new byte[]{(byte) i}));
            }
            expect(seen.size()).toBe(256);
            return Verdict.PASS;
        });

        // ── Padding / block boundaries ───────────────────────────────────────

        suite.add("sha256/block_boundaries_produce_32_byte_digests", ctx -> {
            for (int n : new int[]{55, 56, 63, 64, 127, 128}) {
                expect(Sha256.sha256(new byte[n]).length).toBe(32);
            }
            return Verdict.PASS;
        });

        suite.add("sha256/boundary_55_and_56_differ", ctx -> {
            expect(Sha256.sha256(new byte[55])).not().toEqual(Sha256.sha256(new byte[56]));
            return Verdict.PASS;
        });

        suite.add("sha256/all_boundary_sizes_distinct", ctx -> {
            Set<String> seen = new HashSet<>();
            for (int n : new int[]{55, 56, 63, 64, 127, 128}) {
                seen.add(Sha256.sha256Hex(new byte[n]));
            }
            expect(seen.size()).toBe(6);
            return Verdict.PASS;
        });

        // ── Streaming hasher ─────────────────────────────────────────────────

        suite.add("sha256/streaming_single_write_matches_one_shot", ctx -> {
            Sha256.Hasher h = new Sha256.Hasher();
            h.update(a("abc"));
            expect(h.digest()).toEqual(Sha256.sha256(a("abc")));
            return Verdict.PASS;
        });

        suite.add("sha256/streaming_split_matches_one_shot", ctx -> {
            Sha256.Hasher h = new Sha256.Hasher();
            h.update(a("ab"));
            h.update(a("c"));
            expect(h.digest()).toEqual(Sha256.sha256(a("abc")));
            return Verdict.PASS;
        });

        suite.add("sha256/streaming_block_split_matches_one_shot", ctx -> {
            byte[] data = new byte[128];
            Sha256.Hasher h = new Sha256.Hasher();
            h.update(Arrays.copyOfRange(data, 0, 64));
            h.update(Arrays.copyOfRange(data, 64, 128));
            expect(h.digest()).toEqual(Sha256.sha256(data));
            return Verdict.PASS;
        });

        suite.add("sha256/streaming_byte_at_a_time_matches_one_shot", ctx -> {
            byte[] data = new byte[100];
            for (int i = 0; i < 100; i++) data[i] = (byte) i;
            Sha256.Hasher h = new Sha256.Hasher();
            for (byte b : data) h.update(new byte[]{b});
            expect(h.digest()).toEqual(Sha256.sha256(data));
            return Verdict.PASS;
        });

        suite.add("sha256/streaming_empty_matches_empty_one_shot", ctx -> {
            expect(new Sha256.Hasher().digest()).toEqual(Sha256.sha256(a("")));
            return Verdict.PASS;
        });

        suite.add("sha256/streaming_digest_is_non_destructive", ctx -> {
            Sha256.Hasher h = new Sha256.Hasher();
            h.update(a("abc"));
            expect(h.digest()).toEqual(h.digest());
            h.update(a("d"));
            expect(h.digest()).toEqual(Sha256.sha256(a("abcd")));
            return Verdict.PASS;
        });

        suite.add("sha256/streaming_hex_digest_matches", ctx -> {
            Sha256.Hasher h = new Sha256.Hasher();
            h.update(a("abc"));
            expect(h.hexDigest()).toBe(Sha256.sha256Hex(a("abc")));
            return Verdict.PASS;
        });

        suite.add("sha256/streaming_copy_is_independent", ctx -> {
            Sha256.Hasher h = new Sha256.Hasher();
            h.update(a("ab"));
            Sha256.Hasher h2 = h.copy();
            h2.update(a("c"));
            h.update(a("x"));
            expect(h2.digest()).toEqual(Sha256.sha256(a("abc")));
            expect(h.digest()).toEqual(Sha256.sha256(a("abx")));
            return Verdict.PASS;
        });

        suite.add("sha256/streaming_million_a_in_two_halves", ctx -> {
            byte[] data = new byte[1_000_000];
            Arrays.fill(data, (byte) 'a');
            Sha256.Hasher h = new Sha256.Hasher();
            h.update(Arrays.copyOfRange(data, 0, 500_000));
            h.update(Arrays.copyOfRange(data, 500_000, 1_000_000));
            expect(h.hexDigest())
                .toBe("cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
            return Verdict.PASS;
        });
    }
}
