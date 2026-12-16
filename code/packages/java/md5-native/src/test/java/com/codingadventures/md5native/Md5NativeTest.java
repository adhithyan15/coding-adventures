package com.codingadventures.md5native;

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

public final class Md5NativeTest {

    private Md5NativeTest() {}

    @FunctionalInterface
    private interface Body {
        void run() throws Exception;
    }

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "rfcVectors", Md5NativeTest::rfcVectors);
        add(suite, "bytes0To255", Md5NativeTest::bytes0To255);
        add(suite, "digestIs16Bytes", Md5NativeTest::digestIs16Bytes);
        add(suite, "blockBoundariesDistinct", Md5NativeTest::blockBoundariesDistinct);
        add(suite, "streamingMatchesOneShot", Md5NativeTest::streamingMatchesOneShot);
        add(suite, "streamingByteAtATime", Md5NativeTest::streamingByteAtATime);
        add(suite, "streamingEmptyAndNonDestructive", Md5NativeTest::streamingEmptyAndNonDestructive);
        add(suite, "copyIsIndependent", Md5NativeTest::copyIsIndependent);
        add(suite, "usingClosedThrows", Md5NativeTest::usingClosedThrows);
        System.exit(L0Runner.runMain(suite, args));
    }

    private static void add(Suite suite, String id, Body body) {
        suite.add(id, ctx -> {
            try {
                body.run();
                return Verdict.PASS;
            } catch (BootstrapAssertionError e) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
            } catch (Exception e) {
                return Verdict.fail(FailureIds.PANIC, e.toString());
            }
        });
    }

    private static byte[] a(String s) {
        return s.getBytes(StandardCharsets.UTF_8);
    }

    /** JUnit's assertArrayEquals(expected, actual) for byte arrays. */
    private static void expectBytes(byte[] expected, byte[] actual) {
        expect(Arrays.toString(actual)).toBe(Arrays.toString(expected));
    }

    static void rfcVectors() throws Exception {
        expect(Md5Native.hexString(a(""))).toBe("d41d8cd98f00b204e9800998ecf8427e");
        expect(Md5Native.hexString(a("a"))).toBe("0cc175b9c0f1b6a831c399e269772661");
        expect(Md5Native.hexString(a("abc"))).toBe("900150983cd24fb0d6963f7d28e17f72");
        expect(Md5Native.hexString(a("message digest"))).toBe("f96b697d7cb7938d525a2f31aaf161d0");
    }

    static void bytes0To255() throws Exception {
        byte[] data = new byte[256];
        for (int i = 0; i < 256; i++) data[i] = (byte) i;
        expect(Md5Native.hexString(data)).toBe("e2c865db4162bed963bfaa9ef6ac18f0");
    }

    static void digestIs16Bytes() throws Exception {
        expect(Md5Native.sumMd5(a("")).length).toBe(16);
        expect(Md5Native.sumMd5(a("hello world")).length).toBe(16);
    }

    static void blockBoundariesDistinct() throws Exception {
        Set<String> seen = new HashSet<>();
        for (int n : new int[]{0, 55, 56, 63, 64, 127, 128}) {
            seen.add(Md5Native.hexString(new byte[n]));
        }
        expect(seen.size()).toBe(7);
    }

    static void streamingMatchesOneShot() throws Exception {
        try (Md5Native.Digest h = new Md5Native.Digest()) {
            h.update(a("ab"));
            h.update(a("c"));
            expectBytes(Md5Native.sumMd5(a("abc")), h.digest());
        }
    }

    static void streamingByteAtATime() throws Exception {
        byte[] data = new byte[100];
        for (int i = 0; i < 100; i++) data[i] = (byte) i;
        try (Md5Native.Digest h = new Md5Native.Digest()) {
            for (byte b : data) h.update(new byte[]{b});
            expectBytes(Md5Native.sumMd5(data), h.digest());
        }
    }

    static void streamingEmptyAndNonDestructive() throws Exception {
        try (Md5Native.Digest e = new Md5Native.Digest()) {
            expectBytes(Md5Native.sumMd5(a("")), e.digest());
        }
        try (Md5Native.Digest h = new Md5Native.Digest()) {
            h.update(a("abc"));
            expectBytes(h.digest(), h.digest());
            h.update(a("d"));
            expectBytes(Md5Native.sumMd5(a("abcd")), h.digest());
        }
    }

    static void copyIsIndependent() throws Exception {
        try (Md5Native.Digest h = new Md5Native.Digest()) {
            h.update(a("ab"));
            try (Md5Native.Digest h2 = h.copy()) {
                h2.update(a("c"));
                h.update(a("x"));
                expectBytes(Md5Native.sumMd5(a("abc")), h2.digest());
                expectBytes(Md5Native.sumMd5(a("abx")), h.digest());
            }
        }
    }

    static void usingClosedThrows() throws Exception {
        Md5Native.Digest h = new Md5Native.Digest();
        h.update(a("abc"));
        h.close();
        expectThrown(() -> h.update(a("x"))).toThrow(IllegalStateException.class);
        expectThrown(h::digest).toThrow(IllegalStateException.class);
        h.close();
    }
}
