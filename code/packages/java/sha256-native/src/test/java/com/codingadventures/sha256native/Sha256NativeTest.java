package com.codingadventures.sha256native;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.HashSet;
import java.util.Set;

/**
 * Exercises the Rust SHA-256 through JNI, asserting FIPS 180-4 answers.
 *
 * <p>The suite runs on test-bootstrap's L0 runner (no JUnit). The native
 * library is required: a missing cdylib makes every case fail rather than skip.
 */
public final class Sha256NativeTest {

    private Sha256NativeTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "fipsVectors", Sha256NativeTest::fipsVectors);
        add(suite, "millionA", Sha256NativeTest::millionA);
        add(suite, "digestIs32Bytes", Sha256NativeTest::digestIs32Bytes);
        add(suite, "blockBoundariesDistinct", Sha256NativeTest::blockBoundariesDistinct);
        add(suite, "streamingMatchesOneShot", Sha256NativeTest::streamingMatchesOneShot);
        add(suite, "streamingByteAtATime", Sha256NativeTest::streamingByteAtATime);
        add(suite, "streamingEmptyAndNonDestructive", Sha256NativeTest::streamingEmptyAndNonDestructive);
        add(suite, "copyIsIndependent", Sha256NativeTest::copyIsIndependent);
        add(suite, "usingClosedHasherThrows", Sha256NativeTest::usingClosedHasherThrows);
        System.exit(L0Runner.runMain(suite, args));
    }

    private static void add(Suite suite, String id, Runnable body) {
        suite.add(id, ctx -> {
            try {
                body.run();
                return Verdict.PASS;
            } catch (BootstrapAssertionError e) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
            }
        });
    }

    private static byte[] a(String s) {
        return s.getBytes(StandardCharsets.UTF_8);
    }

    static void fipsVectors() {
        expect(Sha256Native.sha256Hex(a(""))).toBe("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        expect(Sha256Native.sha256Hex(a("abc"))).toBe("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        expect(Sha256Native.sha256Hex(a("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"))).toBe("248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1");
    }

    static void millionA() {
        byte[] data = new byte[1_000_000];
        Arrays.fill(data, (byte) 'a');
        expect(Sha256Native.sha256Hex(data)).toBe("cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
    }

    static void digestIs32Bytes() {
        expect(Sha256Native.sha256(a("")).length).toBe(32);
        expect(Sha256Native.sha256(a("hello world")).length).toBe(32);
    }

    static void blockBoundariesDistinct() {
        Set<String> seen = new HashSet<>();
        for (int n : new int[]{55, 56, 63, 64, 127, 128}) {
            byte[] d = Sha256Native.sha256(new byte[n]);
            expect(d.length).toBe(32);
            seen.add(Sha256Native.toHex(d));
        }
        expect(seen.size()).toBe(6);
    }

    static void streamingMatchesOneShot() {
        try (Sha256Native.Hasher h = new Sha256Native.Hasher()) {
            h.update(a("ab"));
            h.update(a("c"));
            expect(h.digest()).toEqual(Sha256Native.sha256(a("abc")));
        }
    }

    static void streamingByteAtATime() {
        byte[] data = new byte[100];
        for (int i = 0; i < 100; i++) data[i] = (byte) i;
        try (Sha256Native.Hasher h = new Sha256Native.Hasher()) {
            for (byte b : data) h.update(new byte[]{b});
            expect(h.digest()).toEqual(Sha256Native.sha256(data));
        }
    }

    static void streamingEmptyAndNonDestructive() {
        try (Sha256Native.Hasher e = new Sha256Native.Hasher()) {
            expect(e.digest()).toEqual(Sha256Native.sha256(a("")));
        }
        try (Sha256Native.Hasher h = new Sha256Native.Hasher()) {
            h.update(a("abc"));
            expect(h.digest()).toEqual(h.digest());
            h.update(a("d"));
            expect(h.digest()).toEqual(Sha256Native.sha256(a("abcd")));
        }
    }

    static void copyIsIndependent() {
        try (Sha256Native.Hasher h = new Sha256Native.Hasher()) {
            h.update(a("ab"));
            try (Sha256Native.Hasher h2 = h.copy()) {
                h2.update(a("c"));
                h.update(a("x"));
                expect(h2.digest()).toEqual(Sha256Native.sha256(a("abc")));
                expect(h.digest()).toEqual(Sha256Native.sha256(a("abx")));
            }
        }
    }

    static void usingClosedHasherThrows() {
        Sha256Native.Hasher h = new Sha256Native.Hasher();
        h.update(a("abc"));
        h.close();
        expectThrown(() -> h.update(a("x"))).toThrow(IllegalStateException.class);
        expectThrown(h::digest).toThrow(IllegalStateException.class);
        h.close(); // idempotent
    }
}
