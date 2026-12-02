package com.codingadventures.lz77;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Suite;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.time.Duration;
import java.util.Arrays;
import java.util.Random;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.TimeoutException;
import java.util.function.Supplier;

/**
 * Security regression tests: hostile headers must not drive work or memory.
 *
 * <p>Each case is a few bytes of input whose header claims an enormous count or
 * length. An implementation that sized an allocation or loop from the claim
 * (or copied the whole output per byte) would exhaust memory or run for
 * minutes; these tests run each case under a preemptive timeout. They also
 * round-trip every input of length &lt;= 2 and a seeded random sample.
 */
public final class HostileHeadersTest {

    private static final Duration LIMIT = Duration.ofSeconds(20);

    private HostileHeadersTest() {}

    public static void register(Suite suite) {
        LZ77Test.test(suite, "HostileHeadersTest/maxCountHeaderOnly", HostileHeadersTest::maxCountHeaderOnly);
        LZ77Test.test(suite, "HostileHeadersTest/countLargerThanRemainingBytesYieldsPresentTokens", HostileHeadersTest::countLargerThanRemainingBytesYieldsPresentTokens);
        LZ77Test.test(suite, "HostileHeadersTest/countSmallerThanRemainingBytesStopsAtCount", HostileHeadersTest::countSmallerThanRemainingBytesStopsAtCount);
        LZ77Test.test(suite, "HostileHeadersTest/invalidOffsetsAreRejectedNotCrashed", HostileHeadersTest::invalidOffsetsAreRejectedNotCrashed);
        LZ77Test.test(suite, "HostileHeadersTest/longOverlappingMatchesDecodeInLinearTime", HostileHeadersTest::longOverlappingMatchesDecodeInLinearTime);
        LZ77Test.test(suite, "HostileHeadersTest/roundTripEveryInputUpToLength2", HostileHeadersTest::roundTripEveryInputUpToLength2);
        LZ77Test.test(suite, "HostileHeadersTest/roundTripSeededRandomInputs", HostileHeadersTest::roundTripSeededRandomInputs);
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

    private static byte[] str(String s) {
        return s.getBytes(StandardCharsets.ISO_8859_1);
    }

    /** Run {@code body} with a preemptive timeout; malformed input may throw IllegalArgumentException. */
    private static byte[] quick(Supplier<byte[]> body) {
        ExecutorService executor = Executors.newSingleThreadExecutor();
        Future<byte[]> future = executor.submit(() -> {
            try {
                return body.get();
            } catch (IllegalArgumentException e) {
                return null;
            }
        });
        try {
            return future.get(LIMIT.toMillis(), TimeUnit.MILLISECONDS);
        } catch (TimeoutException e) {
            future.cancel(true);
            throw new BootstrapAssertionError("execution exceeded timeout of " + LIMIT);
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            throw new BootstrapAssertionError("interrupted while awaiting result");
        } catch (ExecutionException e) {
            Throwable cause = e.getCause();
            if (cause instanceof RuntimeException re) {
                throw re;
            }
            if (cause instanceof Error err) {
                throw err;
            }
            throw new AssertionError(cause);
        } finally {
            executor.shutdownNow();
        }
    }

    private static void maxCountHeaderOnly() {
        expect(quick(() -> LZ77.decompress(bytes(255, 255, 255, 255))).length).toBe(0);
    }

    private static void countLargerThanRemainingBytesYieldsPresentTokens() {
        byte[] d = bytes(255, 255, 255, 255, 0, 0, 0, 104, 0, 0, 0, 105);
        expect(quick(() -> LZ77.decompress(d))).toEqual(str("hi"));
        expect(LZ77.decompress(cat(d, bytes(0, 0, 0)))).toEqual(str("hi"));
    }

    private static void countSmallerThanRemainingBytesStopsAtCount() {
        expect(LZ77.decompress(bytes(0, 0, 0, 1, 0, 0, 0, 104, 0, 0, 0, 105))).toEqual(str("h"));
    }

    private static void invalidOffsetsAreRejectedNotCrashed() {
        expect(quick(() -> LZ77.decompress(bytes(0, 0, 0, 1, 0, 5, 3, 120)))).toBeNull();
        expect(quick(() -> LZ77.decompress(bytes(0, 0, 0, 1, 0, 0, 3, 120)))).toBeNull();
    }

    private static void longOverlappingMatchesDecodeInLinearTime() {
        byte[] d = new byte[2_000_000];
        Arrays.fill(d, (byte) 'A');
        byte[] c = LZ77.compress(d);
        byte[] decoded = quick(() -> LZ77.decompress(c));
        if (!Arrays.equals(d, decoded)) {
            throw new BootstrapAssertionError("long overlapping match decode mismatch");
        }
    }

    private static void roundTripEveryInputUpToLength2() {
        byte[][] inputs = new byte[1 + 256 + 65536][];
        int k = 0;
        inputs[k++] = new byte[0];
        for (int a = 0; a < 256; a++) {
            inputs[k++] = bytes(a);
            for (int b = 0; b < 256; b++) inputs[k++] = bytes(a, b);
        }
        for (byte[] d : inputs) {
            byte[] out = LZ77.decompress(LZ77.compress(d));
            if (!Arrays.equals(d, out)) {
                throw new BootstrapAssertionError("round-trip mismatch for " + Arrays.toString(d));
            }
        }
    }

    private static void roundTripSeededRandomInputs() {
        Random rng = new Random(0x5EED);
        int[] alphabets = {2, 4, 16, 256};
        for (int i = 0; i < 300; i++) {
            byte[] d = new byte[3 + rng.nextInt(597)];
            for (int j = 0; j < d.length; j++) d[j] = (byte) rng.nextInt(alphabets[i % 4]);
            byte[] out = LZ77.decompress(LZ77.compress(d));
            if (!Arrays.equals(d, out)) {
                throw new BootstrapAssertionError("random round-trip mismatch at i=" + i);
            }
        }
    }
}
