package com.codingadventures.gf256

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    val t = GF256Test()

    add(suite, "exp_table_first_entry_is_1", t::expTableFirstEntryIs1)
    add(suite, "exp_table_second_entry_is_2", t::expTableSecondEntryIs2)
    add(suite, "exp_table_entry_8_is_29", t::expTableEntry8Is29)
    add(suite, "generator_has_order_255", t::generatorHasOrder255)
    add(suite, "log_of_0_is_minus_1", t::logOf0IsMinus1)
    add(suite, "log_and_exp_are_inverses", t::logAndExpAreInverses)
    add(suite, "all_255_non_zero_elements_in_exp", t::all255NonZeroElementsInExp)

    add(suite, "add_is_xor", t::addIsXor)
    add(suite, "add_is_own_inverse", t::addIsOwnInverse)
    add(suite, "add_is_commutative", t::addIsCommutative)
    add(suite, "add_with_zero_is_identity", t::addWithZeroIsIdentity)

    add(suite, "sub_equals_add", t::subEqualsAdd)

    add(suite, "mul_of_zero_is_zero", t::mulOfZeroIsZero)
    add(suite, "mul_by_one_is_identity", t::mulByOneIsIdentity)
    add(suite, "mul_is_commutative", t::mulIsCommutative)
    add(suite, "mul_spot_check_3_times_7", t::mulSpotCheck3Times7)
    add(suite, "mul_spot_check_inverse_pair", t::mulSpotCheckInversePair)
    add(suite, "mul_is_distributive_over_add", t::mulIsDistributiveOverAdd)

    add(suite, "div_by_zero_throws", t::divByZeroThrows)
    add(suite, "div_zero_by_non_zero_is_zero", t::divZeroByNonZeroIsZero)
    add(suite, "div_is_inverse_of_mul", t::divIsInverseOfMul)
    add(suite, "div_x_by_x_is_1", t::divXByXIs1)

    add(suite, "pow_0_to_0_is_1", t::pow0To0Is1)
    add(suite, "pow_0_to_positive_is_0", t::pow0ToPositiveIs0)
    add(suite, "pow_anything_to_0_is_1", t::powAnythingTo0Is1)
    add(suite, "pow_anything_to_1_is_itself", t::powAnythingTo1IsItself)
    add(suite, "pow_generator_to_255_is_1", t::powGeneratorTo255Is1)
    add(suite, "pow_negative_exponent_throws", t::powNegativeExponentThrows)
    add(suite, "pow_agrees_with_repeated_mul", t::powAgreesWithRepeatedMul)
    add(suite, "pow_large_exponent_uses_modular_arithmetic", t::powLargeExponentUsesModularArithmetic)

    add(suite, "inv_of_zero_throws", t::invOfZeroThrows)
    add(suite, "inv_of_1_is_1", t::invOf1Is1)
    add(suite, "a_times_inv_a_equals_1", t::aTimesInvAEquals1)
    add(suite, "inv_of_inv_is_original", t::invOfInvIsOriginal)
    add(suite, "inv_spot_check_0x53", t::invSpotCheck0x53)

    add(suite, "mul_is_associative", t::mulIsAssociative)
    add(suite, "add_is_associative", t::addIsAssociative)

    exitProcess(L0Runner.runMain(suite, args))
}

private fun add(suite: Suite, id: String, body: () -> Unit) {
    suite.add(id) {
        try {
            body()
            Verdict.Pass
        } catch (e: BootstrapAssertionError) {
            Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, e.message)
        }
    }
}

/**
 * Tests for GF(256) arithmetic with primitive polynomial 0x11D.
 *
 * Test vectors derived from the MA01 specification and cross-checked against
 * the TypeScript reference implementation.
 */
class GF256Test {

    // =========================================================================
    // Table sanity
    // =========================================================================

    fun expTableFirstEntryIs1() {
        // g^0 = 1 in any multiplicative group
        expect(GF256.EXP[0]).toBe(1)
    }

    fun expTableSecondEntryIs2() {
        // g = 2 is our primitive element
        expect(GF256.EXP[1]).toBe(2)
    }

    fun expTableEntry8Is29() {
        // 2^8 = 256; 256 XOR 0x11D = 29. The first time we overflow a byte.
        expect(GF256.EXP[8]).toBe(29)
    }

    fun generatorHasOrder255() {
        // g^255 wraps back to 1 (the multiplicative group has order 255).
        expect(GF256.EXP[255]).toBe(GF256.EXP[0])
    }

    fun logOf0IsMinus1() {
        expect(GF256.LOG[0]).toBe(-1)
    }

    fun logAndExpAreInverses() {
        // For every x in 1..255: EXP[LOG[x]] == x
        for (x in 1..255) {
            expect(GF256.EXP[GF256.LOG[x]]).toBe(x)
        }
    }

    fun all255NonZeroElementsInExp() {
        // The primitive element generates all non-zero field elements.
        val seen = mutableSetOf<Int>()
        for (i in 0 until 255) {
            val v = GF256.EXP[i]
            expect(v in 1..255).toBeTrue()
            expect(seen.add(v)).toBeTrue()
        }
        expect(seen.size).toBe(255)
    }

    // =========================================================================
    // Addition
    // =========================================================================

    fun addIsXor() {
        expect(GF256.add(0x53, 0xCA)).toBe(0x53 xor 0xCA)
    }

    fun addIsOwnInverse() {
        // In characteristic-2, every element is its own additive inverse.
        for (x in 0..255) {
            expect(GF256.add(x, x)).toBe(0)
        }
    }

    fun addIsCommutative() {
        expect(GF256.add(0x53, 0xCA)).toBe(GF256.add(0xCA, 0x53))
    }

    fun addWithZeroIsIdentity() {
        for (x in 0..255) {
            expect(GF256.add(x, 0)).toBe(x)
        }
    }

    // =========================================================================
    // Subtraction
    // =========================================================================

    fun subEqualsAdd() {
        // Subtraction and addition are identical in characteristic-2 fields.
        for (a in 0..15) {
            for (b in 0..15) {
                expect(GF256.sub(a, b)).toBe(GF256.add(a, b))
            }
        }
    }

    // =========================================================================
    // Multiplication
    // =========================================================================

    fun mulOfZeroIsZero() {
        for (x in 0..255) {
            expect(GF256.mul(0, x)).toBe(0)
            expect(GF256.mul(x, 0)).toBe(0)
        }
    }

    fun mulByOneIsIdentity() {
        for (x in 0..255) {
            expect(GF256.mul(x, 1)).toBe(x)
        }
    }

    fun mulIsCommutative() {
        for (a in 0..15) {
            for (b in 0..15) {
                expect(GF256.mul(a, b)).toBe(GF256.mul(b, a))
            }
        }
    }

    fun mulSpotCheck3Times7() {
        // Known value from GF(256) with 0x11D; cross-checked with TypeScript.
        expect(GF256.mul(3, 7)).toBe(9)
    }

    fun mulSpotCheckInversePair() {
        // Under 0x11D polynomial: 0x53 × 0x8C = 1
        expect(GF256.mul(0x53, 0x8C)).toBe(1)
    }

    fun mulIsDistributiveOverAdd() {
        // a × (b + c) = (a × b) + (a × c)
        for (a in listOf(2, 3, 7, 0x53)) {
            for (b in listOf(1, 5, 0xCA, 0xFF)) {
                for (c in listOf(0, 3, 0xAB)) {
                    val lhs = GF256.mul(a, GF256.add(b, c))
                    val rhs = GF256.add(GF256.mul(a, b), GF256.mul(a, c))
                    expect(lhs).toBe(rhs)
                }
            }
        }
    }

    // =========================================================================
    // Division
    // =========================================================================

    fun divByZeroThrows() {
        expectThrown { GF256.div(1, 0) }.toThrow<ArithmeticException>()
        expectThrown { GF256.div(0, 0) }.toThrow<ArithmeticException>()
    }

    fun divZeroByNonZeroIsZero() {
        for (b in 1..255) {
            expect(GF256.div(0, b)).toBe(0)
        }
    }

    fun divIsInverseOfMul() {
        // For all a in 1..255, b in 1..255: div(mul(a, b), b) == a
        for (a in listOf(1, 2, 3, 0x53, 0xFF)) {
            for (b in listOf(1, 2, 7, 0x8C, 0xFE)) {
                val product = GF256.mul(a, b)
                expect(GF256.div(product, b)).toBe(a)
            }
        }
    }

    fun divXByXIs1() {
        for (x in 1..255) {
            expect(GF256.div(x, x)).toBe(1)
        }
    }

    // =========================================================================
    // Power
    // =========================================================================

    fun pow0To0Is1() {
        expect(GF256.pow(0, 0)).toBe(1)
    }

    fun pow0ToPositiveIs0() {
        for (n in 1..10) {
            expect(GF256.pow(0, n)).toBe(0)
        }
    }

    fun powAnythingTo0Is1() {
        for (x in 0..255) {
            expect(GF256.pow(x, 0)).toBe(1)
        }
    }

    fun powAnythingTo1IsItself() {
        for (x in 0..255) {
            expect(GF256.pow(x, 1)).toBe(x)
        }
    }

    fun powGeneratorTo255Is1() {
        // g^255 = 1 because the multiplicative group has order 255.
        expect(GF256.pow(2, 255)).toBe(1)
    }

    fun powNegativeExponentThrows() {
        expectThrown { GF256.pow(2, -1) }.toThrow<IllegalArgumentException>()
    }

    fun powAgreesWithRepeatedMul() {
        var manual = 1
        for (i in 0 until 5) manual = GF256.mul(manual, 3)
        expect(GF256.pow(3, 5)).toBe(manual)
    }

    fun powLargeExponentUsesModularArithmetic() {
        // g^255 = 1, so g^256 = g^1 = 2, g^510 = g^0 = 1
        expect(GF256.pow(2, 256)).toBe(2)
        expect(GF256.pow(2, 510)).toBe(1)
    }

    // =========================================================================
    // Inverse
    // =========================================================================

    fun invOfZeroThrows() {
        expectThrown { GF256.inv(0) }.toThrow<ArithmeticException>()
    }

    fun invOf1Is1() {
        expect(GF256.inv(1)).toBe(1)
    }

    fun aTimesInvAEquals1() {
        for (a in 1..255) {
            expect(GF256.mul(a, GF256.inv(a))).toBe(1)
        }
    }

    fun invOfInvIsOriginal() {
        for (a in 1..255) {
            expect(GF256.inv(GF256.inv(a))).toBe(a)
        }
    }

    fun invSpotCheck0x53() {
        expect(GF256.inv(0x53)).toBe(0x8C)
    }

    // =========================================================================
    // Field axioms (comprehensive)
    // =========================================================================

    fun mulIsAssociative() {
        // (a × b) × c = a × (b × c)
        for (a in listOf(2, 3, 0x53)) {
            for (b in listOf(5, 7, 0xCA)) {
                for (c in listOf(11, 0x8C, 0xFF)) {
                    val lhs = GF256.mul(GF256.mul(a, b), c)
                    val rhs = GF256.mul(a, GF256.mul(b, c))
                    expect(lhs).toBe(rhs)
                }
            }
        }
    }

    fun addIsAssociative() {
        for (a in 0..15) {
            for (b in 0..15) {
                for (c in 0..15) {
                    expect(GF256.add(GF256.add(a, b), c)).toBe(GF256.add(a, GF256.add(b, c)))
                }
            }
        }
    }
}
