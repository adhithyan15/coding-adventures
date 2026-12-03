// ============================================================================
// BitsetTest.kt — Unit Tests for Bitset
// ============================================================================
//
// Test strategy mirrors the Java implementation with idiomatic Kotlin style.
// Tests cover: constructors, single-bit ops, auto-growth, bulk bitwise ops,
// clean-trailing-bits invariant, counting/query, iteration, conversion
// roundtrips, equality, and edge cases.
// ============================================================================

package com.codingadventures.bitset

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

fun buildSuite(): Suite {
    val suite = Suite()

    // =========================================================================
    // 1. Constructors and Factory Methods
    // =========================================================================

    suite.add("constructors/zero-filled") {
        val bs = Bitset(100)
        expect(bs.length()).toBe(100)
        expect(bs.popcount()).toBe(0)
        expect(bs.any()).toBeFalse()
        Verdict.Pass
    }
    suite.add("constructors/size-zero") {
        val bs = Bitset(0)
        expect(bs.length()).toBe(0)
        expect(bs.capacity()).toBe(0)
        expect(bs.popcount()).toBe(0)
        Verdict.Pass
    }
    suite.add("constructors/capacity-rounded-up") {
        expect(Bitset(1).capacity()).toBe(64)
        expect(Bitset(64).capacity()).toBe(64)
        expect(Bitset(65).capacity()).toBe(128)
        expect(Bitset(200).capacity()).toBe(256)
        Verdict.Pass
    }
    suite.add("constructors/from-integer-zero") {
        val bs = Bitset.fromInteger(0L)
        expect(bs.length()).toBe(0)
        expect(bs.popcount()).toBe(0)
        Verdict.Pass
    }
    suite.add("constructors/from-integer-five") {
        val bs = Bitset.fromInteger(5L)
        expect(bs.length()).toBe(3)
        expect(bs.test(0)).toBeTrue()
        expect(bs.test(1)).toBeFalse()
        expect(bs.test(2)).toBeTrue()
        expect(bs.popcount()).toBe(2)
        Verdict.Pass
    }
    suite.add("constructors/from-integer-all-bits-set") {
        val bs = Bitset.fromInteger(-1L)
        expect(bs.length()).toBe(64)
        expect(bs.popcount()).toBe(64)
        Verdict.Pass
    }
    suite.add("constructors/from-binary-str-empty") {
        val bs = Bitset.fromBinaryStr("")
        expect(bs.length()).toBe(0)
        Verdict.Pass
    }
    suite.add("constructors/from-binary-str-101") {
        val bs = Bitset.fromBinaryStr("101")
        expect(bs.length()).toBe(3)
        expect(bs.test(0)).toBeTrue()
        expect(bs.test(1)).toBeFalse()
        expect(bs.test(2)).toBeTrue()
        Verdict.Pass
    }
    suite.add("constructors/from-binary-str-all-zeros") {
        val bs = Bitset.fromBinaryStr("0000")
        expect(bs.length()).toBe(4)
        expect(bs.popcount()).toBe(0)
        Verdict.Pass
    }
    suite.add("constructors/from-binary-str-invalid-char-throws") {
        expectThrown { Bitset.fromBinaryStr("102") }.toThrow<IllegalArgumentException>()
        expectThrown { Bitset.fromBinaryStr("abc") }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    // =========================================================================
    // 2. Single-bit Operations
    // =========================================================================

    suite.add("single-bit/set-and-test") {
        val bs = Bitset(10)
        expect(bs.test(5)).toBeFalse()
        bs.set(5)
        expect(bs.test(5)).toBeTrue()
        Verdict.Pass
    }
    suite.add("single-bit/set-is-idempotent") {
        val bs = Bitset(10)
        bs.set(3)
        bs.set(3)
        expect(bs.popcount()).toBe(1)
        Verdict.Pass
    }
    suite.add("single-bit/clear-bit") {
        val bs = Bitset(10)
        bs.set(5)
        bs.clear(5)
        expect(bs.test(5)).toBeFalse()
        Verdict.Pass
    }
    suite.add("single-bit/clear-out-of-range-noop") {
        val bs = Bitset(5)
        bs.clear(100)
        expect(bs.length()).toBe(5)
        Verdict.Pass
    }
    suite.add("single-bit/test-out-of-range-false") {
        expect(Bitset(5).test(100)).toBeFalse()
        Verdict.Pass
    }
    suite.add("single-bit/toggle-flips-bit") {
        val bs = Bitset(10)
        expect(bs.test(7)).toBeFalse()
        bs.toggle(7)
        expect(bs.test(7)).toBeTrue()
        bs.toggle(7)
        expect(bs.test(7)).toBeFalse()
        Verdict.Pass
    }

    // =========================================================================
    // 3. Auto-growth
    // =========================================================================

    suite.add("auto-growth/set") {
        val bs = Bitset(5)
        bs.set(200)
        expect(bs.length()).toBeGreaterThanOrEqual(201)
        expect(bs.test(200)).toBeTrue()
        Verdict.Pass
    }
    suite.add("auto-growth/toggle") {
        val bs = Bitset(0)
        bs.toggle(128)
        expect(bs.length()).toBeGreaterThanOrEqual(129)
        expect(bs.test(128)).toBeTrue()
        Verdict.Pass
    }

    // =========================================================================
    // 4. Bulk Bitwise Operations
    // =========================================================================

    suite.add("bulk/and-intersection") {
        val a = Bitset.fromBinaryStr("1100")
        val b = Bitset.fromBinaryStr("1010")
        expect(a.and(b).toBinaryStr()).toBe("1000")
        Verdict.Pass
    }
    suite.add("bulk/or-union") {
        val a = Bitset.fromBinaryStr("1100")
        val b = Bitset.fromBinaryStr("1010")
        expect(a.or(b).toBinaryStr()).toBe("1110")
        Verdict.Pass
    }
    suite.add("bulk/xor-symmetric-difference") {
        val a = Bitset.fromBinaryStr("1100")
        val b = Bitset.fromBinaryStr("1010")
        expect(a.xor(b).toBinaryStr()).toBe("0110")
        Verdict.Pass
    }
    suite.add("bulk/not-flips-bits") {
        val a = Bitset.fromBinaryStr("101")
        val result = a.not()
        expect(result.length()).toBe(3)
        expect(result.toBinaryStr()).toBe("010")
        Verdict.Pass
    }
    suite.add("bulk/not-clean-trailing-bits") {
        val bs = Bitset.fromBinaryStr("101")
        expect(bs.not().popcount()).toBe(1)
        Verdict.Pass
    }
    suite.add("bulk/and-not-difference") {
        val a = Bitset.fromBinaryStr("1100")
        val b = Bitset.fromBinaryStr("1010")
        expect(a.andNot(b).toBinaryStr()).toBe("0100")
        Verdict.Pass
    }
    suite.add("bulk/different-lengths") {
        val a = Bitset.fromBinaryStr("11001010")
        val b = Bitset.fromBinaryStr("1010")
        val result = a.or(b)
        expect(result.length()).toBe(8)
        Verdict.Pass
    }

    // =========================================================================
    // 5. Counting and Query Operations
    // =========================================================================

    suite.add("query/popcount") {
        val bs = Bitset.fromBinaryStr("10110101")
        expect(bs.popcount()).toBe(5)
        Verdict.Pass
    }
    suite.add("query/any") {
        val bs = Bitset(100)
        expect(bs.any()).toBeFalse()
        bs.set(50)
        expect(bs.any()).toBeTrue()
        Verdict.Pass
    }
    suite.add("query/all-true") {
        expect(Bitset.fromBinaryStr("111").all()).toBeTrue()
        Verdict.Pass
    }
    suite.add("query/all-false") {
        expect(Bitset.fromBinaryStr("101").all()).toBeFalse()
        Verdict.Pass
    }
    suite.add("query/all-vacuous-empty") {
        expect(Bitset(0).all()).toBeTrue()
        Verdict.Pass
    }
    suite.add("query/none-true") {
        expect(Bitset(10).none()).toBeTrue()
        Verdict.Pass
    }
    suite.add("query/none-false") {
        val bs = Bitset(10)
        bs.set(5)
        expect(bs.none()).toBeFalse()
        Verdict.Pass
    }

    // =========================================================================
    // 6. Iteration
    // =========================================================================

    suite.add("iteration/iter-set-bits-indices") {
        expect(Bitset.fromInteger(5L).iterSetBits()).toEqual(listOf(0, 2))
        Verdict.Pass
    }
    suite.add("iteration/iter-set-bits-empty") {
        expect(Bitset(0).iterSetBits().isEmpty()).toBeTrue()
        expect(Bitset(100).iterSetBits().isEmpty()).toBeTrue()
        Verdict.Pass
    }
    suite.add("iteration/iter-set-bits-ascending") {
        val bs = Bitset(70)
        bs.set(0); bs.set(63); bs.set(64); bs.set(69)
        expect(bs.iterSetBits()).toEqual(listOf(0, 63, 64, 69))
        Verdict.Pass
    }

    // =========================================================================
    // 7. Conversion
    // =========================================================================

    suite.add("conversion/to-integer-roundtrip") {
        for (v in listOf(0L, 1L, 5L, 42L, Long.MAX_VALUE)) {
            expect(Bitset.fromInteger(v).toInteger()).toBe(v)
        }
        Verdict.Pass
    }
    suite.add("conversion/to-integer-too-large-throws") {
        val bs = Bitset(128)
        bs.set(100)
        expectThrown { bs.toInteger() }.toThrow<ArithmeticException>()
        Verdict.Pass
    }
    suite.add("conversion/to-binary-str-roundtrip") {
        for (s in listOf("", "0", "1", "101", "11001010", "0000")) {
            expect(Bitset.fromBinaryStr(s).toBinaryStr()).toBe(s)
        }
        Verdict.Pass
    }
    suite.add("conversion/from-integer-and-binary-str-agreement") {
        val fromInt = Bitset.fromInteger(5L)
        val fromStr = Bitset.fromBinaryStr("101")
        expect(fromInt.toBinaryStr()).toBe(fromStr.toBinaryStr())
        expect(fromInt.length()).toBe(fromStr.length())
        expect(fromInt).toBe(fromStr)
        Verdict.Pass
    }

    // =========================================================================
    // 8. Equality
    // =========================================================================

    suite.add("equality/equal-bitsets") {
        val a = Bitset.fromBinaryStr("1010")
        val b = Bitset.fromBinaryStr("1010")
        expect(a).toBe(b)
        expect(a.hashCode()).toBe(b.hashCode())
        Verdict.Pass
    }
    suite.add("equality/unequal-by-bits") {
        expect(Bitset.fromBinaryStr("1010")).not().toBe(Bitset.fromBinaryStr("1110"))
        Verdict.Pass
    }
    suite.add("equality/unequal-by-length") {
        expect(Bitset.fromBinaryStr("0101")).not().toBe(Bitset.fromBinaryStr("101"))
        Verdict.Pass
    }

    // =========================================================================
    // 9. toString
    // =========================================================================

    suite.add("to-string/formatting") {
        expect(Bitset.fromBinaryStr("").toString()).toBe("Bitset()")
        expect(Bitset.fromBinaryStr("101").toString()).toBe("Bitset(101)")
        Verdict.Pass
    }

    // =========================================================================
    // 10. Security — Input Validation
    // =========================================================================

    suite.add("security/constructor-negative-size-throws") {
        expectThrown { Bitset(-1) }.toThrow<IllegalArgumentException>()
        expectThrown { Bitset(Int.MIN_VALUE) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }
    suite.add("security/constructor-exceeds-max-bits-throws") {
        expectThrown { Bitset(Bitset.MAX_BITS + 1) }.toThrow<IllegalArgumentException>()
        expectThrown { Bitset(Int.MAX_VALUE) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }
    suite.add("security/set-negative-index-throws") {
        val bs = Bitset(10)
        expectThrown { bs.set(-1) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }
    suite.add("security/toggle-negative-index-throws") {
        val bs = Bitset(10)
        expectThrown { bs.toggle(-1) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }
    suite.add("security/set-exceeds-max-bits-throws") {
        val bs = Bitset(10)
        expectThrown { bs.set(Bitset.MAX_BITS) }.toThrow<IllegalArgumentException>()
        expectThrown { bs.set(Int.MAX_VALUE) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }
    suite.add("security/clear-negative-index-throws") {
        val bs = Bitset(10)
        expectThrown { bs.clear(-1) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }
    suite.add("security/test-negative-index-throws") {
        val bs = Bitset(10)
        expectThrown { bs.test(-1) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }
    suite.add("security/from-binary-str-invalid-char-message") {
        expectThrown { Bitset.fromBinaryStr("01X01") }.toThrow<IllegalArgumentException>()
        expectThrown { Bitset.fromBinaryStr("01X01") }.toThrow("'X'")
        expectThrown { Bitset.fromBinaryStr("01X01") }.toThrow("2")
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
