package com.codingadventures.polynomial

import com.codingadventures.gf256.GF256
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

/**
 * Tests for GF(256) polynomial arithmetic.
 *
 * All arithmetic is over GF(2^8) with primitive polynomial 0x11D.
 * Test vectors are cross-checked against the TypeScript reference
 * implementation and the MA00/MA01 specifications.
 */

// This suite runs on test-bootstrap's L0 runner (suite.add cases, expect matchers).

fun buildSuite(): Suite {
    val suite = Suite()

    // =========================================================================
    // normalize
    // =========================================================================
    suite.add("polynomial/normalize-removes-trailing-zeros") {
        expect((normalize(intArrayOf(1, 0, 0))).toList()).toBe((intArrayOf(1)).toList())
        Verdict.Pass
    }

    suite.add("polynomial/normalize-of-all-zeros-is-empty") {
        expect((normalize(intArrayOf(0))).toList()).toBe(intArrayOf().toList())
        expect((normalize(intArrayOf(0, 0, 0))).toList()).toBe(intArrayOf().toList())
        Verdict.Pass
    }

    suite.add("polynomial/normalize-preserves-already-normalised-polynomial") {
        expect((normalize(intArrayOf(1, 2, 3))).toList()).toBe((intArrayOf(1, 2, 3)).toList())
        Verdict.Pass
    }

    suite.add("polynomial/normalize-of-empty-is-empty") {
        expect((normalize(intArrayOf())).toList()).toBe(intArrayOf().toList())
        Verdict.Pass
    }

    // =========================================================================
    // degree
    // =========================================================================
    suite.add("polynomial/degree-of-zero-polynomial-is--1") {
        expect(degree(intArrayOf())).toBe(-1)
        expect(degree(intArrayOf(0))).toBe(-1)
        Verdict.Pass
    }

    suite.add("polynomial/degree-of-constant-polynomial-is-0") {
        expect(degree(intArrayOf(7))).toBe(0)
        Verdict.Pass
    }

    suite.add("polynomial/degree-of-x-squared-term-is-2") {
        expect(degree(intArrayOf(3, 0, 2))).toBe(2)
        Verdict.Pass
    }

    // =========================================================================
    // add / sub
    // =========================================================================
    suite.add("polynomial/add-is-XOR-of-each-coefficient") {
        // [1, 2, 3] + [4, 5] = [1^4, 2^5, 3] = [5, 7, 3]
        expect((add(intArrayOf(1, 2, 3), intArrayOf(4, 5))).toList()).toBe((intArrayOf(5, 7, 3)).toList())
        Verdict.Pass
    }

    suite.add("polynomial/add-with-zero-polynomial-is-identity") {
        val p = intArrayOf(1, 2, 3)
        expect((add(p, intArrayOf())).toList()).toBe(p.toList())
        expect((add(intArrayOf(), p)).toList()).toBe(p.toList())
        Verdict.Pass
    }

    suite.add("polynomial/add-a-polynomial-to-itself-gives-zero") {
        // In GF(256), p + p = 0 for any polynomial p.
        val p = intArrayOf(1, 2, 3, 255)
        expect((add(p, p)).toList()).toBe(intArrayOf().toList())
        Verdict.Pass
    }

    suite.add("polynomial/sub-equals-add-in-GF-256") {
        val a = intArrayOf(3, 7, 0x53)
        val b = intArrayOf(0xCA, 1)
        expect((sub(a, b)).toList()).toBe((add(a, b)).toList())
        Verdict.Pass
    }

    suite.add("polynomial/add-is-commutative") {
        val a = intArrayOf(1, 2, 3)
        val b = intArrayOf(4, 5, 6)
        expect((add(b, a)).toList()).toBe((add(a, b)).toList())
        Verdict.Pass
    }

    // =========================================================================
    // mul
    // =========================================================================
    suite.add("polynomial/mul-by-zero-polynomial-gives-zero") {
        val p = intArrayOf(1, 2, 3)
        expect((mul(p, intArrayOf())).toList()).toBe(intArrayOf().toList())
        expect((mul(intArrayOf(), p)).toList()).toBe(intArrayOf().toList())
        Verdict.Pass
    }

    suite.add("polynomial/mul-by-one-polynomial-is-identity") {
        val p = intArrayOf(3, 7, 0x53)
        expect((mul(p, intArrayOf(1))).toList()).toBe(p.toList())
        expect((mul(intArrayOf(1), p)).toList()).toBe(p.toList())
        Verdict.Pass
    }

    suite.add("polynomial/mul-by-scalar-scales-every-coefficient") {
        // [1, 2, 3] × [c] = [mul(1,c), mul(2,c), mul(3,c)]
        val c = 3
        val p = intArrayOf(1, 2, 3)
        val expected = IntArray(p.size) { GF256.mul(p[it], c) }
        expect((mul(p, intArrayOf(c))).toList()).toBe(expected.toList())
        Verdict.Pass
    }

    suite.add("polynomial/mul-degree-is-sum-of-degrees") {
        val a = intArrayOf(1, 0, 1)  // degree 2
        val b = intArrayOf(1, 1)     // degree 1
        val product = mul(a, b)
        expect(degree(product)).toBe(degree(a) + degree(b))
        Verdict.Pass
    }

    suite.add("polynomial/mul-is-commutative") {
        val a = intArrayOf(1, 2, 3)
        val b = intArrayOf(4, 5)
        expect((mul(b, a)).toList()).toBe((mul(a, b)).toList())
        Verdict.Pass
    }

    suite.add("polynomial/mul-is-distributive-over-add") {
        // a × (b + c) = a×b + a×c
        val a = intArrayOf(1, 2)
        val b = intArrayOf(3, 4, 5)
        val c = intArrayOf(6, 7)
        expect((add(mul(a, b), mul(a, c))).toList()).toBe((mul(a, add(b, c))).toList())
        Verdict.Pass
    }

    suite.add("polynomial/mul-known-RS-generator---2-check-bytes") {
        // buildGenerator(2) in RS gives [8, 6, 1] (little-endian)
        // Manually: start with [1], multiply by [2, 1] (x + alpha^1 = x + 2):
        //   [1] × [2, 1] = [2, 1]
        // then multiply by [4, 1] (x + alpha^2 = x + 4):
        //   [2, 1] × [4, 1] = [mul(2,4)^0, mul(2,1)^mul(1,4), 1]
        //                   = [8, 2^4, 1] = [8, 6, 1]
        val factor1 = intArrayOf(2, 1)   // (x + alpha^1)
        val factor2 = intArrayOf(4, 1)   // (x + alpha^2)
        val gen = mul(factor1, factor2)
        expect(gen.toList()).toBe((intArrayOf(8, 6, 1)).toList())
        Verdict.Pass
    }

    // =========================================================================
    // divmod
    // =========================================================================
    suite.add("polynomial/divmod-by-zero-throws") {
        expectThrown {
            divmod(intArrayOf(1, 2, 3), intArrayOf())
        }.toThrow<ArithmeticException>()
        Verdict.Pass
    }

    suite.add("polynomial/divmod-when-dividend-degree-less-than-divisor") {
        // x / (x^2 + 1) = quotient 0, remainder x
        val (q, r) = divmod(intArrayOf(0, 1), intArrayOf(1, 0, 1))
        expect(q.toList()).toBe(intArrayOf().toList())
        expect(r.toList()).toBe((intArrayOf(0, 1)).toList())
        Verdict.Pass
    }

    suite.add("polynomial/divmod-basic-case---exact-division") {
        // [2, 1] × [4, 1] = [8, 6, 1], so [8, 6, 1] / [2, 1] = [4, 1], rem 0
        val product = mul(intArrayOf(2, 1), intArrayOf(4, 1))
        val (q, r) = divmod(product, intArrayOf(2, 1))
        expect(q.toList()).toBe((intArrayOf(4, 1)).toList())
        expect(r.toList()).toBe(intArrayOf().toList())
        Verdict.Pass
    }

    suite.add("polynomial/divmod-remainder-has-lower-degree-than-divisor") {
        val a = intArrayOf(1, 2, 3, 4)   // degree 3
        val b = intArrayOf(1, 1, 1)      // degree 2
        val (q, r) = divmod(a, b)
        expect(degree(r) < degree(b)).toBeTrue()
        Verdict.Pass
    }

    suite.add("polynomial/divmod-satisfies-a-equals-b-times-q-plus-r") {
        // The fundamental division identity: a = b*q + r
        val a = intArrayOf(3, 1, 4, 1, 5)
        val b = intArrayOf(1, 2, 1)
        val (q, r) = divmod(a, b)
        val reconstructed = add(mul(b, q), r)
        expect(reconstructed.toList()).toBe((normalize(a)).toList())
        Verdict.Pass
    }

    suite.add("polynomial/divmod-single-byte-divisor") {
        // [6, 4, 2] / [2] = [div(6,2), div(4,2), div(2,2)] = [3, 2, 1]
        val (q, r) = divmod(intArrayOf(6, 4, 2), intArrayOf(2))
        expect(r.toList()).toBe(intArrayOf().toList())
        // Verify b * q = a
        expect((mul(intArrayOf(2), q)).toList()).toBe((normalize(intArrayOf(6, 4, 2))).toList())
        Verdict.Pass
    }

    // =========================================================================
    // eval
    // =========================================================================
    suite.add("polynomial/eval-of-zero-polynomial-at-any-point-is-0") {
        for (x in 0..255) {
            expect(eval(intArrayOf(), x)).toBe(0)
        }
        Verdict.Pass
    }

    suite.add("polynomial/eval-of-constant-polynomial-is-that-constant") {
        expect(eval(intArrayOf(7), 0)).toBe(7)
        expect(eval(intArrayOf(7), 5)).toBe(7)
        expect(eval(intArrayOf(7), 255)).toBe(7)
        Verdict.Pass
    }

    suite.add("polynomial/eval-of-polynomial-at-0-is-constant-term") {
        // p(0) = p[0] (only the constant term survives when x = 0)
        val p = intArrayOf(42, 7, 3, 1)
        expect(eval(p, 0)).toBe(42)
        Verdict.Pass
    }

    suite.add("polynomial/eval-linear-polynomial") {
        // p(x) = 3 + 5x  →  p(2) = 3 XOR mul(5, 2)
        val p = intArrayOf(3, 5)
        val expected = GF256.add(3, GF256.mul(5, 2))
        expect(eval(p, 2)).toBe(expected)
        Verdict.Pass
    }

    suite.add("polynomial/eval-agrees-with-direct-computation") {
        // p(x) = 1 + 2x + 3x^2; evaluate at x = 7
        // = 1 XOR mul(2,7) XOR mul(3, mul(7,7))
        val p = intArrayOf(1, 2, 3)
        val x = 7
        val manual = GF256.add(
            GF256.add(1, GF256.mul(2, x)),
            GF256.mul(3, GF256.mul(x, x))
        )
        expect(eval(p, x)).toBe(manual)
        Verdict.Pass
    }

    suite.add("polynomial/eval-generator-roots-are-zero---RS-property") {
        // The RS generator polynomial g = [8, 6, 1] has roots alpha^1=2, alpha^2=4.
        val gen = intArrayOf(8, 6, 1)
        expect(eval(gen, 2)).toBe(0)
        expect(eval(gen, 4)).toBe(0)
        Verdict.Pass
    }

    // =========================================================================
    // gcd
    // =========================================================================
    suite.add("polynomial/gcd-of-polynomial-with-itself-is-normalised-self") {
        val p = intArrayOf(1, 2, 3)
        val g = gcd(p, p)
        // GCD is defined up to a scalar; the leading coefficient may differ.
        // The key property: g divides p with zero remainder.
        val (_, r) = divmod(p, g)
        expect(r.toList()).toBe(intArrayOf().toList())
        Verdict.Pass
    }

    suite.add("polynomial/gcd-of-polynomial-with-zero-is-that-polynomial") {
        val p = intArrayOf(1, 2, 3)
        val g = gcd(p, intArrayOf())
        expect(g.toList()).toBe((normalize(p)).toList())
        Verdict.Pass
    }

    suite.add("polynomial/gcd-of-coprime-polynomials-is-constant") {
        // p = (x + 2)(x + 4) = [8, 6, 1]; q = (x + 3) = [3, 1]
        // These share no common root, so GCD should be degree 0.
        val p = mul(intArrayOf(2, 1), intArrayOf(4, 1))  // [8, 6, 1]
        val q = intArrayOf(3, 1)
        val g = gcd(p, q)
        expect(degree(g)).toBe(0)
        Verdict.Pass
    }

    suite.add("polynomial/gcd-divides-both-inputs") {
        val a = mul(intArrayOf(2, 1), intArrayOf(4, 1))  // (x+2)(x+4)
        val b = mul(intArrayOf(2, 1), intArrayOf(3, 1))  // (x+2)(x+3)
        val g = gcd(a, b)
        // g must divide both a and b
        val (_, ra) = divmod(a, g)
        val (_, rb) = divmod(b, g)
        expect(ra.toList()).toBe(intArrayOf().toList())
        expect(rb.toList()).toBe(intArrayOf().toList())
        Verdict.Pass
    }

    // =========================================================================
    // poly helper
    // =========================================================================
    suite.add("polynomial/poly-vararg-constructor-normalises") {
        expect((poly(1, 0, 0)).toList()).toBe((intArrayOf(1)).toList())
        expect((poly(0)).toList()).toBe(intArrayOf().toList())
        Verdict.Pass
    }

    suite.add("polynomial/poly-with-multiple-non-zero-coefficients") {
        expect((poly(3, 0, 2)).toList()).toBe((intArrayOf(3, 0, 2)).toList())
        Verdict.Pass
    }

    // =========================================================================
    // zero and one helpers
    // =========================================================================
    suite.add("polynomial/zero-polynomial-is-empty") {
        expect(zero().toList()).toBe(intArrayOf().toList())
        Verdict.Pass
    }

    suite.add("polynomial/one-polynomial-is-the-constant-1") {
        expect(one().toList()).toBe((intArrayOf(1)).toList())
        Verdict.Pass
    }

    suite.add("polynomial/add-with-zero-is-identity-via-zero-helper") {
        val p = poly(3, 7, 0x53)
        expect((add(p, zero())).toList()).toBe(p.toList())
        Verdict.Pass
    }

    suite.add("polynomial/mul-with-one-is-identity-via-one-helper") {
        val p = poly(3, 7, 0x53)
        expect((mul(p, one())).toList()).toBe(p.toList())
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
