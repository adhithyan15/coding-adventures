package com.codingadventures.hyperloglog;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

public final class HyperLogLogTest {

    private HyperLogLogTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        test(suite, "startsEmpty", HyperLogLogTest::startsEmpty);
        test(suite, "ignoresDuplicatesAndGrowsForUniqueValues", HyperLogLogTest::ignoresDuplicatesAndGrowsForUniqueValues);
        test(suite, "mergesSketchesWithSamePrecision", HyperLogLogTest::mergesSketchesWithSamePrecision);
        test(suite, "rejectsPrecisionMismatches", HyperLogLogTest::rejectsPrecisionMismatches);
        test(suite, "exposesHelperMath", HyperLogLogTest::exposesHelperMath);
        test(suite, "supportsConstructionCloningAndRepresentation", HyperLogLogTest::supportsConstructionCloningAndRepresentation);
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

    private static void startsEmpty() {
        HyperLogLog hll = new HyperLogLog();
        expect(hll.count()).toBe(0);
        expect(hll.len()).toBe(0);
    }

    private static void ignoresDuplicatesAndGrowsForUniqueValues() {
        HyperLogLog hll = new HyperLogLog();
        for (int index = 0; index < 1_000; index++) {
            hll.add("same");
        }
        expect(hll.count()).toBeLessThan(10L);

        HyperLogLog spread = new HyperLogLog();
        for (int index = 0; index < 1_000; index++) {
            spread.add("item-" + index);
        }
        expect(spread.count()).toBeGreaterThanOrEqual(800L);
        expect(spread.count()).toBeLessThanOrEqual(1_200L);
    }

    private static void mergesSketchesWithSamePrecision() {
        HyperLogLog left = new HyperLogLog(10);
        HyperLogLog right = new HyperLogLog(10);
        for (int index = 0; index < 200; index++) {
            left.add("left-" + index);
            right.add("right-" + index);
        }

        HyperLogLog merged = left.merge(right);
        expect(merged.count()).toBeGreaterThanOrEqual(left.count());
        expect(merged.count()).toBeGreaterThanOrEqual(right.count());
    }

    private static void rejectsPrecisionMismatches() {
        HyperLogLog left = new HyperLogLog(10);
        HyperLogLog right = new HyperLogLog(14);
        expect(left.tryMerge(right)).toBeNull();
        expectThrown(() -> left.merge(right)).toThrow(HyperLogLogError.class);
    }

    private static void exposesHelperMath() {
        expect(HyperLogLog.memoryBytes(14)).toBe(12_288);
        expect(HyperLogLog.optimalPrecision(0.01)).toBe(14);
        expect(HyperLogLog.errorRateForPrecision(14)).toBeGreaterThan(0.008);
    }

    private static void supportsConstructionCloningAndRepresentation() {
        expectThrown(() -> new HyperLogLog(2)).toThrow(HyperLogLogError.class);
        expect(HyperLogLog.tryWithPrecision(99)).toBeNull();

        HyperLogLog first = HyperLogLog.withPrecision(8);
        first.addBytes(new byte[]{1, 2, 3});
        first.add(true).add(123).add("sample");

        HyperLogLog clone = first.copy();

        expect(first).toBe(clone);
        expect(first.hashCode()).toBe(clone.hashCode());
        expect(first.precision()).toBe(8);
        expect(first.numRegisters()).toBe(256);
        expect(first.toString()).toContain("precision=8");
    }
}
