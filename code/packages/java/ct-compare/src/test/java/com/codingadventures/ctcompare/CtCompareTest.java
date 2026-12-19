package com.codingadventures.ctcompare;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

/**
 * Cases run on test-bootstrap's L0 runner (no JUnit).
 */
public final class CtCompareTest {

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        CtCompareBitTest.register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    static void register(Suite suite) {
        add(suite, "ctEqMatchesByteEquality", CtCompareTest::ctEqMatchesByteEquality);
        add(suite, "ctEqDetectsEverySingleBitPosition", CtCompareTest::ctEqDetectsEverySingleBitPosition);
        add(suite, "ctEqFixedIsDynamicAlias", CtCompareTest::ctEqFixedIsDynamicAlias);
        add(suite, "ctSelectBytesChoosesWithoutMutatingInputs", CtCompareTest::ctSelectBytesChoosesWithoutMutatingInputs);
        add(suite, "ctEqU64HandlesEdges", CtCompareTest::ctEqU64HandlesEdges);
        add(suite, "ctSelectBytesRejectsChoiceOtherThanZeroOrOne", CtCompareTest::ctSelectBytesRejectsChoiceOtherThanZeroOrOne);
        add(suite, "ctSelectBytesReturnsAFreshCopy", CtCompareTest::ctSelectBytesReturnsAFreshCopy);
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

    static void ctEqMatchesByteEquality() {
        expect(CtCompare.ctEq("abcdef".getBytes(), "abcdef".getBytes())).toBeTrue();
        expect(CtCompare.ctEq(new byte[0], new byte[0])).toBeTrue();
        expect(CtCompare.ctEq("abcdef".getBytes(), "abcdeg".getBytes())).toBeFalse();
        expect(CtCompare.ctEq("abcdef".getBytes(), "bbcdef".getBytes())).toBeFalse();
        expect(CtCompare.ctEq("abc".getBytes(), "abcd".getBytes())).toBeFalse();
    }

    static void ctEqDetectsEverySingleBitPosition() {
        byte[] baseline = new byte[32];
        java.util.Arrays.fill(baseline, (byte) 0x42);
        for (int index = 0; index < baseline.length; index++) {
            for (int bit = 0; bit < 8; bit++) {
                byte[] flipped = baseline.clone();
                flipped[index] ^= (byte) (1 << bit);
                expect(CtCompare.ctEq(baseline, flipped)).toBeFalse();
            }
        }
    }

    static void ctEqFixedIsDynamicAlias() {
        expect(CtCompare.ctEqFixed(new byte[16], new byte[16])).toBeTrue();
        byte[] different = new byte[16];
        different[15] = 1;
        expect(CtCompare.ctEqFixed(new byte[16], different)).toBeFalse();
    }

    static void ctSelectBytesChoosesWithoutMutatingInputs() {
        byte[] left = new byte[256];
        byte[] right = new byte[256];
        for (int i = 0; i < 256; i++) {
            left[i] = (byte) i;
            right[i] = (byte) (255 - i);
        }

        arrayEquals(left, CtCompare.ctSelectBytes(left, right, 1));
        arrayEquals(right, CtCompare.ctSelectBytes(left, right, 0));
        arrayEquals(new byte[0], CtCompare.ctSelectBytes(new byte[0], new byte[0], 1));
        thrown(IllegalArgumentException.class, () -> CtCompare.ctSelectBytes(new byte[1], new byte[2], 1));
    }

    static void ctEqU64HandlesEdges() {
        expect(CtCompare.ctEqU64(0L, 0L)).toBeTrue();
        expect(CtCompare.ctEqU64(-1L, -1L)).toBeTrue();
        expect(CtCompare.ctEqU64(0L, Long.MIN_VALUE)).toBeFalse();

        long baseline = 0x1234_5678_9ABC_DEF0L;
        for (int bit = 0; bit < 64; bit++) {
            expect(CtCompare.ctEqU64(baseline, baseline ^ (1L << bit))).toBeFalse();
        }
    }

    static void ctSelectBytesRejectsChoiceOtherThanZeroOrOne() {
        for (int bad : new int[] {2, -1, 3, 255, Integer.MIN_VALUE}) {
            thrown(IllegalArgumentException.class, () -> CtCompare.ctSelectBytes(new byte[] {1}, new byte[] {2}, bad));
        }
    }

    static void ctSelectBytesReturnsAFreshCopy() {
        byte[] left = {1, 2, 3};
        byte[] picked = CtCompare.ctSelectBytes(left, new byte[] {4, 5, 6}, 1);
        left[0] = 99;
        arrayEquals(new byte[] {1, 2, 3}, picked);
    }
}
