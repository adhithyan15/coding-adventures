package com.codingadventures.ctcompare;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.Verdict;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.Suite;

/** The bit-returning equality variants (CT01): agree with the booleans, 0 or 1 only. */
/**
 * Cases run on test-bootstrap's L0 runner (no JUnit).
 */
public final class CtCompareBitTest {

    static void register(Suite suite) {
        add(suite, "ctEqBitAgreesOnEveryBytePair", CtCompareBitTest::ctEqBitAgreesOnEveryBytePair);
        add(suite, "lengthsAndEveryBitPosition", CtCompareBitTest::lengthsAndEveryBitPosition);
        add(suite, "ctEqU64Bit", CtCompareBitTest::ctEqU64Bit);
        add(suite, "equalityBitFeedsSelection", CtCompareBitTest::equalityBitFeedsSelection);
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

    /**
     * Element-wise array comparison (any array type, nested arrays included).
     * The bootstrap's deep equality covers byte[] only, so the arrays are
     * compared through their exact textual form; Double.toString round-trips,
     * so distinct values (including -0.0 and +0.0) stay distinct.
     */
    private static void arrayEquals(Object expected, Object actual) {
        expect(java.util.Arrays.deepToString(new Object[] {actual}))
            .toBe(java.util.Arrays.deepToString(new Object[] {expected}));
    }

    static void ctEqBitAgreesOnEveryBytePair() {
        for (int a = 0; a < 256; a++) {
            for (int b = 0; b < 256; b++) {
                byte[] left = {(byte) a};
                byte[] right = {(byte) b};
                int want = CtCompare.ctEq(left, right) ? 1 : 0;
                expect(CtCompare.ctEqBit(left, right)).toBe(want);
                expect(CtCompare.ctEqFixedBit(left, right)).toBe(want);
            }
        }
    }

    static void lengthsAndEveryBitPosition() {
        expect(CtCompare.ctEqBit(new byte[0], new byte[0])).toBe(1);
        expect(CtCompare.ctEqBit(new byte[] {1}, new byte[] {1, 2})).toBe(0);
        thrown(NullPointerException.class, () -> CtCompare.ctEqBit(null, new byte[0]));
        byte[] base = new byte[64];
        for (int i = 0; i < base.length; i++) {
            for (int bit = 0; bit < 8; bit++) {
                byte[] other = base.clone();
                other[i] ^= (byte) (1 << bit);
                expect(CtCompare.ctEqBit(base, other)).toBe(0);
            }
        }
    }

    static void ctEqU64Bit() {
        long[] values = {0L, 1L, 2L, Long.MIN_VALUE, Long.MAX_VALUE, -1L, 0x0123456789abcdefL};
        for (long x : values) {
            for (long y : values) {
                expect(CtCompare.ctEqU64Bit(x, y)).toBe(x == y ? 1 : 0);
            }
            for (int bit = 0; bit < 64; bit++) {
                expect(CtCompare.ctEqU64Bit(x, x ^ (1L << bit))).toBe(0);
            }
        }
    }

    static void equalityBitFeedsSelection() {
        byte[] a = "left".getBytes();
        byte[] b = "rite".getBytes();
        arrayEquals(a, CtCompare.ctSelectBytes(a, b, CtCompare.ctEqBit("k".getBytes(), "k".getBytes())));
        arrayEquals(b, CtCompare.ctSelectBytes(a, b, CtCompare.ctEqBit("k".getBytes(), "j".getBytes())));
        arrayEquals(a, CtCompare.ctSelectBytes(a, b, CtCompare.ctEqU64Bit(7L, 7L)));
    }
}
