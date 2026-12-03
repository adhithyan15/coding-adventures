// ============================================================================
// FenwickTreeTest.java — Unit Tests for FenwickTree
// ============================================================================

package com.codingadventures.fenwicktree;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

public final class FenwickTreeTest {

    private FenwickTreeTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        test(suite, "constructEmpty", FenwickTreeTest::constructEmpty);
        test(suite, "constructFromArray", FenwickTreeTest::constructFromArray);
        test(suite, "constructFromArraySingleElement", FenwickTreeTest::constructFromArraySingleElement);
        test(suite, "constructRejectsEmptyArray", FenwickTreeTest::constructRejectsEmptyArray);
        test(suite, "constructRejectsZeroCapacity", FenwickTreeTest::constructRejectsZeroCapacity);
        test(suite, "updateAndPrefixSumSingle", FenwickTreeTest::updateAndPrefixSumSingle);
        test(suite, "updateMultiplePositions", FenwickTreeTest::updateMultiplePositions);
        test(suite, "updateNegativeDelta", FenwickTreeTest::updateNegativeDelta);
        test(suite, "updateAllPositions", FenwickTreeTest::updateAllPositions);
        test(suite, "prefixSumAtOne", FenwickTreeTest::prefixSumAtOne);
        test(suite, "rangeSumFullRange", FenwickTreeTest::rangeSumFullRange);
        test(suite, "rangeSumMiddle", FenwickTreeTest::rangeSumMiddle);
        test(suite, "rangeSumSingleElement", FenwickTreeTest::rangeSumSingleElement);
        test(suite, "rangeSumStartsAtOne", FenwickTreeTest::rangeSumStartsAtOne);
        test(suite, "rangeSumAfterUpdate", FenwickTreeTest::rangeSumAfterUpdate);
        test(suite, "updateRejectsOutOfRange", FenwickTreeTest::updateRejectsOutOfRange);
        test(suite, "prefixSumRejectsOutOfRange", FenwickTreeTest::prefixSumRejectsOutOfRange);
        test(suite, "rangeSumRejectsLGreaterThanR", FenwickTreeTest::rangeSumRejectsLGreaterThanR);
        test(suite, "singleElementTree", FenwickTreeTest::singleElementTree);
        test(suite, "largeNegativeValues", FenwickTreeTest::largeNegativeValues);
        test(suite, "largeDataset", FenwickTreeTest::largeDataset);
        System.exit(L0Runner.runMain(suite, args));
    }

    private static void test(Suite suite, String id, Expect.ThrowingRunnable body) {
        suite.add(
                id,
                ctx -> {
                    try {
                        body.run();
                        return Verdict.PASS;
                    } catch (BootstrapAssertionError e) {
                        return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
                    } catch (RuntimeException | Error e) {
                        throw e;
                    } catch (Throwable t) {
                        throw new AssertionError(t);
                    }
                });
    }

    // =========================================================================
    // 1. Construction
    // =========================================================================

    static void constructEmpty() {
        FenwickTree t = new FenwickTree(5);
        expect(t.capacity()).toBe(5);
        expect(t.prefixSum(5)).toBe(0L); // all zeros
    }

    static void constructFromArray() {
        // arr = [3, 2, -1, 6, 5]  (0-indexed)
        FenwickTree t = new FenwickTree(new long[]{3, 2, -1, 6, 5});
        expect(t.capacity()).toBe(5);
        expect(t.prefixSum(1)).toBe(3L);  // 3
        expect(t.prefixSum(2)).toBe(5L);  // 3+2
        expect(t.prefixSum(3)).toBe(4L);  // 3+2-1
        expect(t.prefixSum(4)).toBe(10L); // 3+2-1+6
        expect(t.prefixSum(5)).toBe(15L); // 3+2-1+6+5
    }

    static void constructFromArraySingleElement() {
        FenwickTree t = new FenwickTree(new long[]{42});
        expect(t.prefixSum(1)).toBe(42L);
    }

    static void constructRejectsEmptyArray() {
        expectThrown(() -> new FenwickTree(new long[]{})).toThrow(IllegalArgumentException.class);
        expectThrown(() -> new FenwickTree((long[]) null)).toThrow(IllegalArgumentException.class);
    }

    static void constructRejectsZeroCapacity() {
        expectThrown(() -> new FenwickTree(0)).toThrow(IllegalArgumentException.class);
        expectThrown(() -> new FenwickTree(-1)).toThrow(IllegalArgumentException.class);
    }

    // =========================================================================
    // 2. update / prefixSum — basic
    // =========================================================================

    static void updateAndPrefixSumSingle() {
        FenwickTree t = new FenwickTree(5);
        t.update(3, 10);
        expect(t.prefixSum(2)).toBe(0L);  // position 3 not yet reached
        expect(t.prefixSum(3)).toBe(10L);
        expect(t.prefixSum(5)).toBe(10L); // no other elements
    }

    static void updateMultiplePositions() {
        FenwickTree t = new FenwickTree(5);
        t.update(1, 3);
        t.update(2, 2);
        t.update(3, -1);
        t.update(4, 6);
        t.update(5, 5);

        expect(t.prefixSum(1)).toBe(3L);
        expect(t.prefixSum(2)).toBe(5L);
        expect(t.prefixSum(3)).toBe(4L);
        expect(t.prefixSum(4)).toBe(10L);
        expect(t.prefixSum(5)).toBe(15L);
    }

    static void updateNegativeDelta() {
        FenwickTree t = new FenwickTree(3);
        t.update(2, 10);
        t.update(2, -3);
        expect(t.prefixSum(2)).toBe(7L);
    }

    static void updateAllPositions() {
        // Fill array with values 1..n, then check running sum = n*(n+1)/2
        int n = 10;
        FenwickTree t = new FenwickTree(n);
        for (int i = 1; i <= n; i++) t.update(i, i);
        for (int i = 1; i <= n; i++) {
            long expected = (long) i * (i + 1) / 2;
            expect(t.prefixSum(i)).toBe(expected);
        }
    }

    static void prefixSumAtOne() {
        FenwickTree t = new FenwickTree(5);
        t.update(1, 7);
        expect(t.prefixSum(1)).toBe(7L);
    }

    // =========================================================================
    // 3. rangeSum
    // =========================================================================

    static void rangeSumFullRange() {
        FenwickTree t = new FenwickTree(new long[]{3, 2, -1, 6, 5});
        expect(t.rangeSum(1, 5)).toBe(15L);
    }

    static void rangeSumMiddle() {
        FenwickTree t = new FenwickTree(new long[]{3, 2, -1, 6, 5});
        // 2 + (-1) + 6 = 7
        expect(t.rangeSum(2, 4)).toBe(7L);
    }

    static void rangeSumSingleElement() {
        FenwickTree t = new FenwickTree(new long[]{3, 2, -1, 6, 5});
        expect(t.rangeSum(3, 3)).toBe(-1L);
        expect(t.rangeSum(4, 4)).toBe(6L);
    }

    static void rangeSumStartsAtOne() {
        FenwickTree t = new FenwickTree(new long[]{3, 2, -1, 6, 5});
        expect(t.rangeSum(1, 3)).toBe(4L);
    }

    static void rangeSumAfterUpdate() {
        FenwickTree t = new FenwickTree(new long[]{1, 2, 3, 4, 5});
        t.update(3, 10); // arr[3] becomes 13
        // rangeSum(2,4) = 2 + 13 + 4 = 19
        expect(t.rangeSum(2, 4)).toBe(19L);
    }

    // =========================================================================
    // 4. Edge cases and bounds
    // =========================================================================

    static void updateRejectsOutOfRange() {
        FenwickTree t = new FenwickTree(5);
        expectThrown(() -> t.update(0, 1)).toThrow(IllegalArgumentException.class);
        expectThrown(() -> t.update(6, 1)).toThrow(IllegalArgumentException.class);
    }

    static void prefixSumRejectsOutOfRange() {
        FenwickTree t = new FenwickTree(5);
        expectThrown(() -> t.prefixSum(0)).toThrow(IllegalArgumentException.class);
        expectThrown(() -> t.prefixSum(6)).toThrow(IllegalArgumentException.class);
    }

    static void rangeSumRejectsLGreaterThanR() {
        FenwickTree t = new FenwickTree(5);
        t.update(2, 1);
        t.update(3, 1);
        expectThrown(() -> t.rangeSum(3, 2)).toThrow(IllegalArgumentException.class);
    }

    static void singleElementTree() {
        FenwickTree t = new FenwickTree(1);
        t.update(1, 42);
        expect(t.prefixSum(1)).toBe(42L);
        expect(t.rangeSum(1, 1)).toBe(42L);
    }

    static void largeNegativeValues() {
        FenwickTree t = new FenwickTree(3);
        t.update(1, Long.MIN_VALUE / 2);
        t.update(2, Long.MIN_VALUE / 2);
        // Should not overflow since both halves of Long.MIN_VALUE fit in long
        expect(t.prefixSum(2)).toBe(Long.MIN_VALUE);
    }

    // =========================================================================
    // 5. Large dataset smoke test
    // =========================================================================

    static void largeDataset() {
        int n = 1000;
        FenwickTree t = new FenwickTree(n);
        for (int i = 1; i <= n; i++) t.update(i, i);
        // sum 1..n = n*(n+1)/2
        long expected = (long) n * (n + 1) / 2;
        expect(t.prefixSum(n)).toBe(expected);
        // rangeSum(500..1000) = sum(1..1000) - sum(1..499) = n*(n+1)/2 - 499*500/2
        long lo = 499L * 500 / 2;
        expect(t.rangeSum(500, n)).toBe(expected - lo);
    }
}
