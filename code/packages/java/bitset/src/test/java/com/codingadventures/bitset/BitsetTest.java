// ============================================================================
// BitsetTest.java — Unit Tests for Bitset
// ============================================================================
//
// Test strategy:
//   1. Constructors — Bitset(size), fromInteger, fromBinaryStr
//   2. Single-bit ops — set, clear, test, toggle with bounds checks
//   3. Auto-growth — set/toggle beyond current capacity
//   4. Bulk bitwise — and, or, xor, not, andNot (including different lengths)
//   5. Counting/query — popcount, any, all, none
//   6. Iteration — iterSetBits returns correct indices
//   7. Conversion — toInteger, toBinaryStr (roundtrip)
//   8. Clean-trailing-bits invariant — not().popcount() equals length-popcount
//   9. Equality — same bits/length, different capacity, different bits
//  10. Edge cases — empty bitset, length-0, large bit indices
// ============================================================================

package com.codingadventures.bitset;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.List;

public final class BitsetTest {

    private BitsetTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "constructorCreatesZeroFilledBitset", BitsetTest::constructorCreatesZeroFilledBitset);
        add(suite, "constructorSizeZeroCreatesEmpty", BitsetTest::constructorSizeZeroCreatesEmpty);
        add(suite, "capacityIsRoundedUpToMultipleOf64", BitsetTest::capacityIsRoundedUpToMultipleOf64);
        add(suite, "fromIntegerZeroProducesEmptyBitset", BitsetTest::fromIntegerZeroProducesEmptyBitset);
        add(suite, "fromIntegerFive", BitsetTest::fromIntegerFive);
        add(suite, "fromIntegerAllBitsSet", BitsetTest::fromIntegerAllBitsSet);
        add(suite, "fromBinaryStrEmpty", BitsetTest::fromBinaryStrEmpty);
        add(suite, "fromBinaryStr101", BitsetTest::fromBinaryStr101);
        add(suite, "fromBinaryStrAllZeros", BitsetTest::fromBinaryStrAllZeros);
        add(suite, "fromBinaryStrInvalidCharThrows", BitsetTest::fromBinaryStrInvalidCharThrows);

        add(suite, "setAndTest", BitsetTest::setAndTest);
        add(suite, "setIsIdempotent", BitsetTest::setIsIdempotent);
        add(suite, "clearBit", BitsetTest::clearBit);
        add(suite, "clearOutOfRangeIsNoOp", BitsetTest::clearOutOfRangeIsNoOp);
        add(suite, "testOutOfRangeReturnsFalse", BitsetTest::testOutOfRangeReturnsFalse);
        add(suite, "toggleFlipsBit", BitsetTest::toggleFlipsBit);

        add(suite, "setAutoGrows", BitsetTest::setAutoGrows);
        add(suite, "toggleAutoGrows", BitsetTest::toggleAutoGrows);

        add(suite, "andReturnsIntersection", BitsetTest::andReturnsIntersection);
        add(suite, "orReturnsUnion", BitsetTest::orReturnsUnion);
        add(suite, "xorReturnsSymmetricDifference", BitsetTest::xorReturnsSymmetricDifference);
        add(suite, "notFlipsAllBitsWithinLength", BitsetTest::notFlipsAllBitsWithinLength);
        add(suite, "notCleanTrailingBitsInvariant", BitsetTest::notCleanTrailingBitsInvariant);
        add(suite, "andNotReturnsSetDifference", BitsetTest::andNotReturnsSetDifference);
        add(suite, "bulkOpsDifferentLengths", BitsetTest::bulkOpsDifferentLengths);

        add(suite, "popcountCountsSetBits", BitsetTest::popcountCountsSetBits);
        add(suite, "popcountEmptyIsZero", BitsetTest::popcountEmptyIsZero);
        add(suite, "anyReturnsTrueWhenBitSet", BitsetTest::anyReturnsTrueWhenBitSet);
        add(suite, "allReturnsTrueWhenAllBitsSet", BitsetTest::allReturnsTrueWhenAllBitsSet);
        add(suite, "allReturnsFalseWhenSomeBitsUnset", BitsetTest::allReturnsFalseWhenSomeBitsUnset);
        add(suite, "allVacuousTruthForEmptyBitset", BitsetTest::allVacuousTruthForEmptyBitset);
        add(suite, "noneReturnsTrueWhenEmpty", BitsetTest::noneReturnsTrueWhenEmpty);
        add(suite, "noneReturnsFalseWhenBitSet", BitsetTest::noneReturnsFalseWhenBitSet);

        add(suite, "iterSetBitsReturnsCorrectIndices", BitsetTest::iterSetBitsReturnsCorrectIndices);
        add(suite, "iterSetBitsOnEmptyReturnsEmpty", BitsetTest::iterSetBitsOnEmptyReturnsEmpty);
        add(suite, "iterSetBitsAscendingOrder", BitsetTest::iterSetBitsAscendingOrder);

        add(suite, "toIntegerRoundtrip", BitsetTest::toIntegerRoundtrip);
        add(suite, "toIntegerThrowsWhenTooLarge", BitsetTest::toIntegerThrowsWhenTooLarge);
        add(suite, "toBinaryStrRoundtrip", BitsetTest::toBinaryStrRoundtrip);
        add(suite, "fromIntegerAndBinaryStrAgreement", BitsetTest::fromIntegerAndBinaryStrAgreement);

        add(suite, "equalBitsets", BitsetTest::equalBitsets);
        add(suite, "unequalByBits", BitsetTest::unequalByBits);
        add(suite, "unequalByLength", BitsetTest::unequalByLength);
        add(suite, "equalToSelf", BitsetTest::equalToSelf);

        add(suite, "toStringFormatting", BitsetTest::toStringFormatting);

        add(suite, "constructorNegativeSizeThrows", BitsetTest::constructorNegativeSizeThrows);
        add(suite, "constructorExceedsMaxBitsThrows", BitsetTest::constructorExceedsMaxBitsThrows);
        add(suite, "setNegativeIndexThrows", BitsetTest::setNegativeIndexThrows);
        add(suite, "toggleNegativeIndexThrows", BitsetTest::toggleNegativeIndexThrows);
        add(suite, "setExceedsMaxBitsThrows", BitsetTest::setExceedsMaxBitsThrows);
        add(suite, "clearNegativeIndexThrows", BitsetTest::clearNegativeIndexThrows);
        add(suite, "testNegativeIndexThrows", BitsetTest::testNegativeIndexThrows);
        add(suite, "fromBinaryStrInvalidCharMessageContainsCharAndIndex", BitsetTest::fromBinaryStrInvalidCharMessageContainsCharAndIndex);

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
    // 1. Constructors
    // =========================================================================

    static void constructorCreatesZeroFilledBitset() {
        Bitset bs = new Bitset(100);
        expect(bs.length()).toBe(100);
        expect(bs.popcount()).toBe(0);
        expect(bs.any()).toBeFalse();
    }

    static void constructorSizeZeroCreatesEmpty() {
        Bitset bs = new Bitset(0);
        expect(bs.length()).toBe(0);
        expect(bs.capacity()).toBe(0);
        expect(bs.popcount()).toBe(0);
    }

    static void capacityIsRoundedUpToMultipleOf64() {
        expect(new Bitset(1).capacity()).toBe(64);
        expect(new Bitset(64).capacity()).toBe(64);
        expect(new Bitset(65).capacity()).toBe(128);
        expect(new Bitset(200).capacity()).toBe(256);
    }

    static void fromIntegerZeroProducesEmptyBitset() {
        Bitset bs = Bitset.fromInteger(0L);
        expect(bs.length()).toBe(0);
        expect(bs.popcount()).toBe(0);
    }

    static void fromIntegerFive() {
        Bitset bs = Bitset.fromInteger(5L);
        expect(bs.length()).toBe(3);
        expect(bs.test(0)).toBeTrue();
        expect(bs.test(1)).toBeFalse();
        expect(bs.test(2)).toBeTrue();
        expect(bs.popcount()).toBe(2);
    }

    static void fromIntegerAllBitsSet() {
        Bitset bs = Bitset.fromInteger(-1L);
        expect(bs.length()).toBe(64);
        expect(bs.popcount()).toBe(64);
    }

    static void fromBinaryStrEmpty() {
        Bitset bs = Bitset.fromBinaryStr("");
        expect(bs.length()).toBe(0);
    }

    static void fromBinaryStr101() {
        Bitset bs = Bitset.fromBinaryStr("101");
        expect(bs.length()).toBe(3);
        expect(bs.test(0)).toBeTrue();
        expect(bs.test(1)).toBeFalse();
        expect(bs.test(2)).toBeTrue();
    }

    static void fromBinaryStrAllZeros() {
        Bitset bs = Bitset.fromBinaryStr("0000");
        expect(bs.length()).toBe(4);
        expect(bs.popcount()).toBe(0);
    }

    static void fromBinaryStrInvalidCharThrows() {
        expectThrown(() -> Bitset.fromBinaryStr("102")).toThrow(IllegalArgumentException.class);
        expectThrown(() -> Bitset.fromBinaryStr("abc")).toThrow(IllegalArgumentException.class);
    }

    // =========================================================================
    // 2. Single-bit operations
    // =========================================================================

    static void setAndTest() {
        Bitset bs = new Bitset(10);
        expect(bs.test(5)).toBeFalse();
        bs.set(5);
        expect(bs.test(5)).toBeTrue();
    }

    static void setIsIdempotent() {
        Bitset bs = new Bitset(10);
        bs.set(3);
        bs.set(3);
        expect(bs.popcount()).toBe(1);
    }

    static void clearBit() {
        Bitset bs = new Bitset(10);
        bs.set(5);
        expect(bs.test(5)).toBeTrue();
        bs.clear(5);
        expect(bs.test(5)).toBeFalse();
    }

    static void clearOutOfRangeIsNoOp() {
        Bitset bs = new Bitset(5);
        expectThrown(() -> bs.clear(100)).not().toThrow();
        expect(bs.length()).toBe(5);
    }

    static void testOutOfRangeReturnsFalse() {
        Bitset bs = new Bitset(5);
        expect(bs.test(100)).toBeFalse();
    }

    static void toggleFlipsBit() {
        Bitset bs = new Bitset(10);
        expect(bs.test(7)).toBeFalse();
        bs.toggle(7);
        expect(bs.test(7)).toBeTrue();
        bs.toggle(7);
        expect(bs.test(7)).toBeFalse();
    }

    // =========================================================================
    // 3. Auto-growth
    // =========================================================================

    static void setAutoGrows() {
        Bitset bs = new Bitset(5);
        expect(bs.length()).toBe(5);
        bs.set(200);
        expect(bs.length()).toBeGreaterThanOrEqual(201);
        expect(bs.test(200)).toBeTrue();
    }

    static void toggleAutoGrows() {
        Bitset bs = new Bitset(0);
        bs.toggle(128);
        expect(bs.length()).toBeGreaterThanOrEqual(129);
        expect(bs.test(128)).toBeTrue();
    }

    // =========================================================================
    // 4. Bulk bitwise operations
    // =========================================================================

    static void andReturnsIntersection() {
        Bitset a = Bitset.fromBinaryStr("1100");
        Bitset b = Bitset.fromBinaryStr("1010");
        Bitset result = a.and(b);
        expect(result.toBinaryStr()).toBe("1000");
    }

    static void orReturnsUnion() {
        Bitset a = Bitset.fromBinaryStr("1100");
        Bitset b = Bitset.fromBinaryStr("1010");
        Bitset result = a.or(b);
        expect(result.toBinaryStr()).toBe("1110");
    }

    static void xorReturnsSymmetricDifference() {
        Bitset a = Bitset.fromBinaryStr("1100");
        Bitset b = Bitset.fromBinaryStr("1010");
        Bitset result = a.xor(b);
        expect(result.toBinaryStr()).toBe("0110");
    }

    static void notFlipsAllBitsWithinLength() {
        Bitset a = Bitset.fromBinaryStr("101");
        Bitset result = a.not();
        expect(result.length()).toBe(3);
        expect(result.toBinaryStr()).toBe("010");
    }

    static void notCleanTrailingBitsInvariant() {
        Bitset bs = Bitset.fromBinaryStr("101");
        Bitset notBs = bs.not();
        expect(notBs.popcount()).toBe(1);
    }

    static void andNotReturnsSetDifference() {
        Bitset a = Bitset.fromBinaryStr("1100");
        Bitset b = Bitset.fromBinaryStr("1010");
        Bitset result = a.andNot(b);
        expect(result.toBinaryStr()).toBe("0100");
    }

    static void bulkOpsDifferentLengths() {
        Bitset a = Bitset.fromBinaryStr("11001010");
        Bitset b = Bitset.fromBinaryStr("1010");
        Bitset result = a.or(b);
        expect(result.length()).toBe(8);
    }

    // =========================================================================
    // 5. Counting and query operations
    // =========================================================================

    static void popcountCountsSetBits() {
        Bitset bs = Bitset.fromBinaryStr("10110101");
        expect(bs.popcount()).toBe(5);
    }

    static void popcountEmptyIsZero() {
        expect(new Bitset(0).popcount()).toBe(0);
        expect(new Bitset(100).popcount()).toBe(0);
    }

    static void anyReturnsTrueWhenBitSet() {
        Bitset bs = new Bitset(100);
        expect(bs.any()).toBeFalse();
        bs.set(50);
        expect(bs.any()).toBeTrue();
    }

    static void allReturnsTrueWhenAllBitsSet() {
        Bitset bs = Bitset.fromBinaryStr("111");
        expect(bs.all()).toBeTrue();
    }

    static void allReturnsFalseWhenSomeBitsUnset() {
        Bitset bs = Bitset.fromBinaryStr("101");
        expect(bs.all()).toBeFalse();
    }

    static void allVacuousTruthForEmptyBitset() {
        expect(new Bitset(0).all()).toBeTrue();
    }

    static void noneReturnsTrueWhenEmpty() {
        expect(new Bitset(10).none()).toBeTrue();
    }

    static void noneReturnsFalseWhenBitSet() {
        Bitset bs = new Bitset(10);
        bs.set(5);
        expect(bs.none()).toBeFalse();
    }

    // =========================================================================
    // 6. Iteration
    // =========================================================================

    static void iterSetBitsReturnsCorrectIndices() {
        Bitset bs = Bitset.fromInteger(5L);
        List<Integer> bits = bs.iterSetBits();
        expect(bits).toBe(List.of(0, 2));
    }

    static void iterSetBitsOnEmptyReturnsEmpty() {
        expect(new Bitset(0).iterSetBits().isEmpty()).toBeTrue();
        expect(new Bitset(100).iterSetBits().isEmpty()).toBeTrue();
    }

    static void iterSetBitsAscendingOrder() {
        Bitset bs = new Bitset(70);
        bs.set(0);
        bs.set(63);
        bs.set(64);
        bs.set(69);
        List<Integer> bits = bs.iterSetBits();
        expect(bits).toBe(List.of(0, 63, 64, 69));
    }

    // =========================================================================
    // 7. Conversion
    // =========================================================================

    static void toIntegerRoundtrip() {
        for (long v : new long[]{0L, 1L, 5L, 42L, 0x7FFFFFFFFFFFFFFFL}) {
            Bitset bs = Bitset.fromInteger(v);
            expect(bs.toInteger()).toBe(v);
        }
    }

    static void toIntegerThrowsWhenTooLarge() {
        Bitset bs = new Bitset(128);
        bs.set(100);
        expectThrown(bs::toInteger).toThrow(ArithmeticException.class);
    }

    static void toBinaryStrRoundtrip() {
        String[] cases = {"", "0", "1", "101", "11001010", "0000"};
        for (String s : cases) {
            expect(Bitset.fromBinaryStr(s).toBinaryStr()).toBe(s);
        }
    }

    static void fromIntegerAndBinaryStrAgreement() {
        Bitset fromInt = Bitset.fromInteger(5L);
        Bitset fromStr = Bitset.fromBinaryStr("101");
        expect(fromInt.toBinaryStr()).toBe(fromStr.toBinaryStr());
        expect(fromInt.length()).toBe(fromStr.length());
        expect(fromInt).toBe(fromStr);
    }

    // =========================================================================
    // 8. Equality
    // =========================================================================

    static void equalBitsets() {
        Bitset a = Bitset.fromBinaryStr("1010");
        Bitset b = Bitset.fromBinaryStr("1010");
        expect(a).toBe(b);
        expect(a.hashCode()).toBe(b.hashCode());
    }

    static void unequalByBits() {
        Bitset a = Bitset.fromBinaryStr("1010");
        Bitset b = Bitset.fromBinaryStr("1110");
        expect(a).not().toBe(b);
    }

    static void unequalByLength() {
        Bitset a = Bitset.fromBinaryStr("0101");
        Bitset b = Bitset.fromBinaryStr("101");
        expect(a).not().toBe(b);
    }

    static void equalToSelf() {
        Bitset bs = Bitset.fromBinaryStr("1010");
        expect(bs).toBe(bs);
    }

    // =========================================================================
    // 9. toString
    // =========================================================================

    static void toStringFormatting() {
        expect(Bitset.fromBinaryStr("").toString()).toBe("Bitset()");
        expect(Bitset.fromBinaryStr("101").toString()).toBe("Bitset(101)");
    }

    // =========================================================================
    // 10. Security — Input Validation
    // =========================================================================

    static void constructorNegativeSizeThrows() {
        expectThrown(() -> new Bitset(-1)).toThrow(IllegalArgumentException.class);
        expectThrown(() -> new Bitset(Integer.MIN_VALUE)).toThrow(IllegalArgumentException.class);
    }

    static void constructorExceedsMaxBitsThrows() {
        expectThrown(() -> new Bitset(Bitset.MAX_BITS + 1)).toThrow(IllegalArgumentException.class);
        expectThrown(() -> new Bitset(Integer.MAX_VALUE)).toThrow(IllegalArgumentException.class);
    }

    static void setNegativeIndexThrows() {
        Bitset bs = new Bitset(10);
        expectThrown(() -> bs.set(-1)).toThrow(IllegalArgumentException.class);
    }

    static void toggleNegativeIndexThrows() {
        Bitset bs = new Bitset(10);
        expectThrown(() -> bs.toggle(-1)).toThrow(IllegalArgumentException.class);
    }

    static void setExceedsMaxBitsThrows() {
        Bitset bs = new Bitset(10);
        expectThrown(() -> bs.set(Bitset.MAX_BITS)).toThrow(IllegalArgumentException.class);
        expectThrown(() -> bs.set(Integer.MAX_VALUE)).toThrow(IllegalArgumentException.class);
    }

    static void clearNegativeIndexThrows() {
        Bitset bs = new Bitset(10);
        expectThrown(() -> bs.clear(-1)).toThrow(IllegalArgumentException.class);
    }

    static void testNegativeIndexThrows() {
        Bitset bs = new Bitset(10);
        expectThrown(() -> bs.test(-1)).toThrow(IllegalArgumentException.class);
    }

    static void fromBinaryStrInvalidCharMessageContainsCharAndIndex() {
        expectThrown(() -> Bitset.fromBinaryStr("01X01")).toThrow(IllegalArgumentException.class);
        expectThrown(() -> Bitset.fromBinaryStr("01X01")).toThrow("'X'");
        expectThrown(() -> Bitset.fromBinaryStr("01X01")).toThrow("2");
    }
}
