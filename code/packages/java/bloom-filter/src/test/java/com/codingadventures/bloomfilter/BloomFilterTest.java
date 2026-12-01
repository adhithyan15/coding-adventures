// ============================================================================
// BloomFilterTest.java — Unit Tests for BloomFilter
// ============================================================================
//
// Tests cover:
//   1. Construction (auto-sized and explicit)
//   2. No false negatives — added elements are always found
//   3. Probably-absent items can return false (no false negative guarantee)
//   4. Statistics (bitCount, hashCount, fillRatio, estimatedFPR)
//   5. isOverCapacity
//   6. Static utilities (optimalM, optimalK, capacityForMemory)
//   7. toString format
//   8. Edge cases (large number of elements, different types)
//   9. Input validation (IllegalArgumentException guards)
// ============================================================================

package com.codingadventures.bloomfilter;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.HashSet;
import java.util.Set;

public final class BloomFilterTest {

    private BloomFilterTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "constructorSizesFilter", BloomFilterTest::constructorSizesFilter);
        add(suite, "explicitConstructorSetsParams", BloomFilterTest::explicitConstructorSetsParams);
        add(suite, "optimalParamsFor1PercentFPR", BloomFilterTest::optimalParamsFor1PercentFPR);

        add(suite, "addedElementIsAlwaysFound", BloomFilterTest::addedElementIsAlwaysFound);
        add(suite, "addedElementsAreAlwaysFound", BloomFilterTest::addedElementsAreAlwaysFound);
        add(suite, "zeroFalseNegativesForManyElements", BloomFilterTest::zeroFalseNegativesForManyElements);
        add(suite, "emptyFilterContainsNothing", BloomFilterTest::emptyFilterContainsNothing);

        add(suite, "falsePositiveRateWithinBounds", BloomFilterTest::falsePositiveRateWithinBounds);

        add(suite, "bitsSetIncreasesOnAdd", BloomFilterTest::bitsSetIncreasesOnAdd);
        add(suite, "fillRatioIsZeroForEmptyFilter", BloomFilterTest::fillRatioIsZeroForEmptyFilter);
        add(suite, "fillRatioIncreasesAfterAdds", BloomFilterTest::fillRatioIncreasesAfterAdds);
        add(suite, "estimatedFPRIsZeroForEmptyFilter", BloomFilterTest::estimatedFPRIsZeroForEmptyFilter);
        add(suite, "estimatedFPRRisesAsFillIncreases", BloomFilterTest::estimatedFPRRisesAsFillIncreases);
        add(suite, "sizeBytesMatchesBitCount", BloomFilterTest::sizeBytesMatchesBitCount);

        add(suite, "notOverCapacityWhenEmpty", BloomFilterTest::notOverCapacityWhenEmpty);
        add(suite, "notOverCapacityAtExpectedLoad", BloomFilterTest::notOverCapacityAtExpectedLoad);
        add(suite, "isOverCapacityWhenExceeded", BloomFilterTest::isOverCapacityWhenExceeded);
        add(suite, "explicitFilterNeverOverCapacity", BloomFilterTest::explicitFilterNeverOverCapacity);

        add(suite, "optimalMGrowsWithN", BloomFilterTest::optimalMGrowsWithN);
        add(suite, "optimalMGrowsWithDecreasingFPR", BloomFilterTest::optimalMGrowsWithDecreasingFPR);
        add(suite, "optimalKReturnsAtLeastOne", BloomFilterTest::optimalKReturnsAtLeastOne);
        add(suite, "capacityForMemoryIsPositive", BloomFilterTest::capacityForMemoryIsPositive);
        add(suite, "capacityForMemoryGrowsWithMemory", BloomFilterTest::capacityForMemoryGrowsWithMemory);

        add(suite, "toStringContainsKeyFields", BloomFilterTest::toStringContainsKeyFields);
        add(suite, "worksWithIntegers", BloomFilterTest::worksWithIntegers);
        add(suite, "worksWithLong", BloomFilterTest::worksWithLong);

        add(suite, "constructorRejectsZeroExpectedItems", BloomFilterTest::constructorRejectsZeroExpectedItems);
        add(suite, "constructorRejectsNegativeExpectedItems", BloomFilterTest::constructorRejectsNegativeExpectedItems);
        add(suite, "constructorRejectsZeroFPR", BloomFilterTest::constructorRejectsZeroFPR);
        add(suite, "constructorRejectsOneFPR", BloomFilterTest::constructorRejectsOneFPR);
        add(suite, "constructorRejectsNegativeFPR", BloomFilterTest::constructorRejectsNegativeFPR);
        add(suite, "explicitConstructorRejectsZeroBits", BloomFilterTest::explicitConstructorRejectsZeroBits);
        add(suite, "explicitConstructorRejectsZeroHashFunctions", BloomFilterTest::explicitConstructorRejectsZeroHashFunctions);
        add(suite, "optimalMRejectsZeroN", BloomFilterTest::optimalMRejectsZeroN);
        add(suite, "optimalMRejectsInvalidP", BloomFilterTest::optimalMRejectsInvalidP);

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

    // =========================================================================
    // 1. Construction
    // =========================================================================

    static void constructorSizesFilter() {
        BloomFilter<String> bf = new BloomFilter<>(1000, 0.01);
        expect(bf.bitCount()).toBeGreaterThan(0);
        expect(bf.hashCount()).toBeGreaterThanOrEqual(1);
        expect(bf.bitsSet()).toBe(0);
        expect(bf.size()).toBe(0);
    }

    static void explicitConstructorSetsParams() {
        BloomFilter<String> bf = new BloomFilter<>(1000, 5, true);
        expect(bf.bitCount()).toBe(1000);
        expect(bf.hashCount()).toBe(5);
    }

    static void optimalParamsFor1PercentFPR() {
        BloomFilter<String> bf = new BloomFilter<>(1000, 0.01);
        expect(bf.bitCount()).toBeGreaterThan(8000);
        expect(bf.hashCount()).toBeGreaterThanOrEqual(5);
    }

    // =========================================================================
    // 2. Zero false negatives
    // =========================================================================

    static void addedElementIsAlwaysFound() {
        BloomFilter<String> bf = new BloomFilter<>(1000, 0.01);
        bf.add("hello");
        expect(bf.contains("hello")).toBeTrue();
    }

    static void addedElementsAreAlwaysFound() {
        BloomFilter<String> bf = new BloomFilter<>(1000, 0.01);
        String[] words = {"apple", "banana", "cherry", "date", "elderberry"};
        for (String w : words) bf.add(w);
        for (String w : words) {
            expect(bf.contains(w)).toBeTrue();
        }
    }

    static void zeroFalseNegativesForManyElements() {
        BloomFilter<String> bf = new BloomFilter<>(1000, 0.01);
        for (int i = 0; i < 500; i++) {
            bf.add("element-" + i);
        }
        for (int i = 0; i < 500; i++) {
            expect(bf.contains("element-" + i)).toBeTrue();
        }
    }

    static void emptyFilterContainsNothing() {
        BloomFilter<String> bf = new BloomFilter<>(1000, 0.01);
        expect(bf.contains("absolutely-not-added")).toBeFalse();
    }

    // =========================================================================
    // 3. False positive rate stays within expected bounds
    // =========================================================================

    static void falsePositiveRateWithinBounds() {
        int n = 1000;
        BloomFilter<String> bf = new BloomFilter<>(n, 0.01);

        Set<String> added = new HashSet<>();
        for (int i = 0; i < n; i++) {
            String s = "member:" + i;
            bf.add(s);
            added.add(s);
        }

        int falsePositives = 0;
        int probes = 10_000;
        for (int i = 0; i < probes; i++) {
            String s = "nonmember:" + i;
            if (!added.contains(s) && bf.contains(s)) {
                falsePositives++;
            }
        }

        double actualFPR = (double) falsePositives / probes;
        expect(actualFPR).toBeLessThanOrEqual(0.05);
    }

    // =========================================================================
    // 4. Statistics
    // =========================================================================

    static void bitsSetIncreasesOnAdd() {
        BloomFilter<String> bf = new BloomFilter<>(10_000, 0.01);
        expect(bf.bitsSet()).toBe(0);
        bf.add("first");
        expect(bf.bitsSet()).toBeGreaterThan(0);
    }

    static void fillRatioIsZeroForEmptyFilter() {
        BloomFilter<String> bf = new BloomFilter<>(1000, 0.01);
        expect(bf.fillRatio()).toBe(0.0);
    }

    static void fillRatioIncreasesAfterAdds() {
        BloomFilter<String> bf = new BloomFilter<>(1000, 0.01);
        bf.add("a");
        expect(bf.fillRatio()).toBeGreaterThan(0.0);
        expect(bf.fillRatio()).toBeLessThan(1.0);
    }

    static void estimatedFPRIsZeroForEmptyFilter() {
        BloomFilter<String> bf = new BloomFilter<>(1000, 0.01);
        expect(bf.estimatedFalsePositiveRate()).toBe(0.0);
    }

    static void estimatedFPRRisesAsFillIncreases() {
        BloomFilter<String> bf = new BloomFilter<>(100, 0.01);
        for (int i = 0; i < 500; i++) bf.add("x" + i);
        expect(bf.estimatedFalsePositiveRate()).toBeGreaterThan(0.0);
    }

    static void sizeBytesMatchesBitCount() {
        BloomFilter<String> bf = new BloomFilter<>(1000, 0.01);
        expect(bf.sizeBytes() * 8).toBeGreaterThanOrEqual(bf.bitCount());
    }

    // =========================================================================
    // 5. isOverCapacity
    // =========================================================================

    static void notOverCapacityWhenEmpty() {
        BloomFilter<String> bf = new BloomFilter<>(100, 0.01);
        expect(bf.isOverCapacity()).toBeFalse();
    }

    static void notOverCapacityAtExpectedLoad() {
        BloomFilter<String> bf = new BloomFilter<>(100, 0.01);
        for (int i = 0; i < 100; i++) bf.add("e" + i);
        expect(bf.isOverCapacity()).toBeFalse();
    }

    static void isOverCapacityWhenExceeded() {
        BloomFilter<String> bf = new BloomFilter<>(10, 0.01);
        for (int i = 0; i < 11; i++) bf.add("e" + i);
        expect(bf.isOverCapacity()).toBeTrue();
    }

    static void explicitFilterNeverOverCapacity() {
        BloomFilter<String> bf = new BloomFilter<>(100, 5, true);
        for (int i = 0; i < 1000; i++) bf.add("e" + i);
        expect(bf.isOverCapacity()).toBeFalse();
    }

    // =========================================================================
    // 6. Static utilities
    // =========================================================================

    static void optimalMGrowsWithN() {
        long m100  = BloomFilter.optimalM(100,   0.01);
        long m1000 = BloomFilter.optimalM(1000,  0.01);
        expect(m1000).toBeGreaterThan(m100);
    }

    static void optimalMGrowsWithDecreasingFPR() {
        long m1pct   = BloomFilter.optimalM(1000, 0.01);
        long m01pct  = BloomFilter.optimalM(1000, 0.001);
        expect(m01pct).toBeGreaterThan(m1pct);
    }

    static void optimalKReturnsAtLeastOne() {
        expect(BloomFilter.optimalK(100, 1000)).toBeGreaterThanOrEqual(1);
    }

    static void capacityForMemoryIsPositive() {
        long cap = BloomFilter.capacityForMemory(1_000_000, 0.01);
        expect(cap).toBeGreaterThan(0);
    }

    static void capacityForMemoryGrowsWithMemory() {
        long c1 = BloomFilter.capacityForMemory(100_000, 0.01);
        long c2 = BloomFilter.capacityForMemory(200_000, 0.01);
        expect(c2).toBeGreaterThan(c1);
    }

    // =========================================================================
    // 7. toString
    // =========================================================================

    static void toStringContainsKeyFields() {
        BloomFilter<String> bf = new BloomFilter<>(100, 0.01);
        bf.add("a");
        String s = bf.toString();
        expect(s).toContain("BloomFilter");
        expect(s).toContain("m=");
        expect(s).toContain("k=");
    }

    // =========================================================================
    // 8. Different element types
    // =========================================================================

    static void worksWithIntegers() {
        BloomFilter<Integer> bf = new BloomFilter<>(1000, 0.01);
        bf.add(42);
        bf.add(100);
        expect(bf.contains(42)).toBeTrue();
        expect(bf.contains(100)).toBeTrue();
    }

    static void worksWithLong() {
        BloomFilter<Long> bf = new BloomFilter<>(1000, 0.01);
        bf.add(1_000_000_000_000L);
        expect(bf.contains(1_000_000_000_000L)).toBeTrue();
    }

    // =========================================================================
    // 9. Input validation
    // =========================================================================

    static void constructorRejectsZeroExpectedItems() {
        expectThrown(() -> new BloomFilter<>(0, 0.01)).toThrow(IllegalArgumentException.class);
    }

    static void constructorRejectsNegativeExpectedItems() {
        expectThrown(() -> new BloomFilter<>(-1, 0.01)).toThrow(IllegalArgumentException.class);
    }

    static void constructorRejectsZeroFPR() {
        expectThrown(() -> new BloomFilter<>(1000, 0.0)).toThrow(IllegalArgumentException.class);
    }

    static void constructorRejectsOneFPR() {
        expectThrown(() -> new BloomFilter<>(1000, 1.0)).toThrow(IllegalArgumentException.class);
    }

    static void constructorRejectsNegativeFPR() {
        expectThrown(() -> new BloomFilter<>(1000, -0.01)).toThrow(IllegalArgumentException.class);
    }

    static void explicitConstructorRejectsZeroBits() {
        expectThrown(() -> new BloomFilter<>(0, 5, true)).toThrow(IllegalArgumentException.class);
    }

    static void explicitConstructorRejectsZeroHashFunctions() {
        expectThrown(() -> new BloomFilter<>(100, 0, true)).toThrow(IllegalArgumentException.class);
    }

    static void optimalMRejectsZeroN() {
        expectThrown(() -> BloomFilter.optimalM(0, 0.01)).toThrow(IllegalArgumentException.class);
    }

    static void optimalMRejectsInvalidP() {
        expectThrown(() -> BloomFilter.optimalM(1000, 0.0)).toThrow(IllegalArgumentException.class);
        expectThrown(() -> BloomFilter.optimalM(1000, 1.1)).toThrow(IllegalArgumentException.class);
    }
}
