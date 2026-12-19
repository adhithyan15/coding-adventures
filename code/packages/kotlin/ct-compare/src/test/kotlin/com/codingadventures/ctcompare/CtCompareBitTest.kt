// Test suite for ct-compare.
//
// This suite runs on test-bootstrap's L0 runner (TAP v14), not on JUnit or
// kotlin.test: `gradle test` delegates to the `runTests` JavaExec task,
// which calls main() below.
package com.codingadventures.ctcompare

import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect

/** The bit-returning equality variants (CT01): agree with the Booleans, 0 or 1 only. */
internal fun addCtCompareBitCases(suite: Suite) {
    suite.add("ct-compare/ctEqBitAgreesOnEveryBytePair") {
        for (a in 0 until 256) {
            for (b in 0 until 256) {
                val left = byteArrayOf(a.toByte())
                val right = byteArrayOf(b.toByte())
                val want = if (CtCompare.ctEq(left, right)) 1 else 0
                expect(CtCompare.ctEqBit(left, right)).toBe(want)
                expect(CtCompare.ctEqFixedBit(left, right)).toBe(want)
            }
        }
        Verdict.Pass
    }

    suite.add("ct-compare/lengthsAndEveryBitPosition") {
        expect(CtCompare.ctEqBit(ByteArray(0), ByteArray(0))).toBe(1)
        expect(CtCompare.ctEqBit(byteArrayOf(1), byteArrayOf(1, 2))).toBe(0)
        val base = ByteArray(64)
        for (i in base.indices) {
            for (bit in 0 until 8) {
                val other = base.copyOf()
                other[i] = (other[i].toInt() xor (1 shl bit)).toByte()
                expect(CtCompare.ctEqBit(base, other)).toBe(0)
            }
        }
        Verdict.Pass
    }

    suite.add("ct-compare/ctEqU64Bit") {
        val values = longArrayOf(0L, 1L, 2L, Long.MIN_VALUE, Long.MAX_VALUE, -1L, 0x0123456789abcdefL)
        for (x in values) {
            for (y in values) expect(CtCompare.ctEqU64Bit(x, y)).toBe(if (x == y) 1 else 0)
            for (bit in 0 until 64) expect(CtCompare.ctEqU64Bit(x, x xor (1L shl bit))).toBe(0)
        }
        Verdict.Pass
    }

    suite.add("ct-compare/equalityBitFeedsSelection") {
        val a = "left".toByteArray()
        val b = "rite".toByteArray()
        expect(a.contentEquals(CtCompare.ctSelectBytes(a, b, CtCompare.ctEqBit("k".toByteArray(), "k".toByteArray())))).toBeTrue()
        expect(b.contentEquals(CtCompare.ctSelectBytes(a, b, CtCompare.ctEqBit("k".toByteArray(), "j".toByteArray())))).toBeTrue()
        expect(a.contentEquals(CtCompare.ctSelectBytes(a, b, CtCompare.ctEqU64Bit(7L, 7L)))).toBeTrue()
        Verdict.Pass
    }
}
