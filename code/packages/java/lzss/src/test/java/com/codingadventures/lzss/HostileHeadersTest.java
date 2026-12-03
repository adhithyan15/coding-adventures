package com.codingadventures.lzss;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Suite;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.time.Duration;
import java.util.Arrays;
import java.util.Random;
import java.util.concurrent.atomic.AtomicReference;
import java.util.function.Supplier;

/**
 * Security regression tests: hostile headers must not drive work or memory.
 *
 * <p>Each case is a few bytes of input whose header claims an enormous count or
 * length.  An implementation that sized an allocation or loop from the claim
 * (or copied the whole output per byte) would exhaust memory or run for
 * minutes; these tests run each case under a preemptive timeout.  They also
 * round-trip every input of length &lt;= 2 and a seeded random sample.
 */
final class HostileHeadersTest {

    private static final Duration LIMIT = Duration.ofSeconds(20);

    static void register(Suite suite) {
        LZSSTest.addCheck(suite, "hostileHeaders/maxHeaderOnly", HostileHeadersTest::maxHeaderOnly);
        LZSSTest.addCheck(suite, "hostileHeaders/maxLengthOneLiteral", HostileHeadersTest::maxLengthOneLiteral);
        LZSSTest.addCheck(
                suite,
                "hostileHeaders/blockCountLargerThanRemainingBytes",
                HostileHeadersTest::blockCountLargerThanRemainingBytes);
        LZSSTest.addCheck(
                suite,
                "hostileHeaders/lengthInconsistentWithTokens",
                HostileHeadersTest::lengthInconsistentWithTokens);
        LZSSTest.addCheck(
                suite,
                "hostileHeaders/invalidMatchOffsetsAreRejectedNotCrashed",
                HostileHeadersTest::invalidMatchOffsetsAreRejectedNotCrashed);
        LZSSTest.addCheck(
                suite,
                "hostileHeaders/longOverlappingMatchesDecodeInLinearTime",
                HostileHeadersTest::longOverlappingMatchesDecodeInLinearTime);
        LZSSTest.addCheck(
                suite,
                "hostileHeaders/roundTripEveryInputUpToLength2",
                HostileHeadersTest::roundTripEveryInputUpToLength2);
        LZSSTest.addCheck(
                suite,
                "hostileHeaders/roundTripSeededRandomInputs",
                HostileHeadersTest::roundTripSeededRandomInputs);
    }

    private static byte[] bytes(int... v) {
        byte[] b = new byte[v.length];
        for (int i = 0; i < v.length; i++) b[i] = (byte) v[i];
        return b;
    }

    private static byte[] cat(byte[]... parts) {
        int n = 0;
        for (byte[] p : parts) n += p.length;
        ByteBuffer buf = ByteBuffer.allocate(n);
        for (byte[] p : parts) buf.put(p);
        return buf.array();
    }

    private static byte[] u32(long v) {
        return bytes((int) (v >>> 24) & 255, (int) (v >>> 16) & 255, (int) (v >>> 8) & 255, (int) v & 255);
    }

    private static byte[] str(String s) {
        return s.getBytes(StandardCharsets.ISO_8859_1);
    }

    /** Run {@code body} with a timeout; malformed input may throw IllegalArgumentException. */
    private static byte[] quick(Supplier<byte[]> body) {
        AtomicReference<byte[]> result = new AtomicReference<>();
        AtomicReference<Throwable> error = new AtomicReference<>();
        Thread worker =
                new Thread(
                        () -> {
                            try {
                                result.set(body.get());
                            } catch (IllegalArgumentException e) {
                                result.set(null); // rejected cleanly
                            } catch (Throwable t) {
                                error.set(t);
                            }
                        });
        worker.setDaemon(true);
        worker.start();
        try {
            worker.join(LIMIT.toMillis());
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            throw new BootstrapAssertionError("interrupted waiting for bounded execution");
        }
        if (worker.isAlive()) {
            worker.interrupt();
            throw new BootstrapAssertionError("execution exceeded timeout of " + LIMIT);
        }
        if (error.get() != null) {
            if (error.get() instanceof BootstrapAssertionError bae) {
                throw bae;
            }
            if (error.get() instanceof RuntimeException re) {
                throw re;
            }
            throw new RuntimeException(error.get());
        }
        return result.get();
    }

    private static byte[] hdr(long len, long blocks) {
        return cat(u32(len), u32(blocks));
    }

    static void maxHeaderOnly() {
        byte[] d = new byte[8];
        Arrays.fill(d, (byte) 0xFF);
        expect(quick(() -> LZSS.decompress(d)).length).toBe(0);
    }

    static void maxLengthOneLiteral() {
        expect(quick(() -> LZSS.decompress(cat(hdr(0x7FFFFFFFL, 1), bytes(0, 120))))).toEqual(str("x"));
        expect(quick(() -> LZSS.decompress(cat(hdr(0xFFFFFFFFL, 1), bytes(0, 120))))).toEqual(str("x"));
    }

    static void blockCountLargerThanRemainingBytes() {
        expect(quick(() -> LZSS.decompress(cat(hdr(2, 0xFFFFFFFFL), bytes(0, 104, 105)))))
                .toEqual(str("hi"));
    }

    static void lengthInconsistentWithTokens() {
        expect(LZSS.decompress(cat(hdr(1, 1), bytes(0, 104, 105)))).toEqual(str("h"));
    }

    static void invalidMatchOffsetsAreRejectedNotCrashed() {
        expect(quick(() -> LZSS.decompress(cat(hdr(100, 1), bytes(1, 0, 0, 5))))).toBeNull();
        expect(quick(() -> LZSS.decompress(cat(hdr(100, 1), bytes(1, 255, 255, 255))))).toBeNull();
    }

    static void longOverlappingMatchesDecodeInLinearTime() {
        byte[] d = new byte[2_000_000];
        Arrays.fill(d, (byte) 'A');
        byte[] c = LZSS.compress(d);
        expect(quick(() -> LZSS.decompress(c))).toEqual(d);
    }

    static void roundTripEveryInputUpToLength2() {
        byte[][] inputs = new byte[1 + 256 + 65536][];
        int k = 0;
        inputs[k++] = new byte[0];
        for (int a = 0; a < 256; a++) {
            inputs[k++] = bytes(a);
            for (int b = 0; b < 256; b++) inputs[k++] = bytes(a, b);
        }
        for (byte[] d : inputs) {
            expect(LZSS.decompress(LZSS.compress(d))).toEqual(d);
        }
    }

    static void roundTripSeededRandomInputs() {
        Random rng = new Random(0x5EED);
        int[] alphabets = {2, 4, 16, 256};
        for (int i = 0; i < 300; i++) {
            byte[] d = new byte[3 + rng.nextInt(597)];
            for (int j = 0; j < d.length; j++) d[j] = (byte) rng.nextInt(alphabets[i % 4]);
            expect(LZSS.decompress(LZSS.compress(d))).toEqual(d);
        }
    }
}
