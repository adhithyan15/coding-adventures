// Test suite for ct-compare.
//
// This suite runs on test-bootstrap's L0 runner (TAP v14), not on JUnit or
// kotlin.test: `gradle test` delegates to the `runTests` JavaExec task,
// which calls main() below.
//
// One entry point: this file's cases and the bit-returning cases from
// CtCompareBitTest.kt are registered on a single Suite.
package com.codingadventures.ctcompare

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

fun buildSuite(): Suite {
    val suite = Suite()

    suite.add("ct-compare/ctEqMatchesByteEquality") {
        expect(CtCompare.ctEq("abcdef".encodeToByteArray(), "abcdef".encodeToByteArray())).toBeTrue()
        expect(CtCompare.ctEq(ByteArray(0), ByteArray(0))).toBeTrue()
        expect(CtCompare.ctEq("abcdef".encodeToByteArray(), "abcdeg".encodeToByteArray())).toBeFalse()
        expect(CtCompare.ctEq("abcdef".encodeToByteArray(), "bbcdef".encodeToByteArray())).toBeFalse()
        expect(CtCompare.ctEq("abc".encodeToByteArray(), "abcd".encodeToByteArray())).toBeFalse()
        Verdict.Pass
    }

    suite.add("ct-compare/ctEqDetectsEverySingleBitPosition") {
        val baseline = ByteArray(32) { 0x42 }
        for (index in baseline.indices) {
            for (bit in 0 until 8) {
                val flipped = baseline.copyOf()
                flipped[index] = (flipped[index].toInt() xor (1 shl bit)).toByte()
                expect(CtCompare.ctEq(baseline, flipped)).toBeFalse()
            }
        }
        Verdict.Pass
    }

    suite.add("ct-compare/ctEqFixedIsDynamicAlias") {
        expect(CtCompare.ctEqFixed(ByteArray(16), ByteArray(16))).toBeTrue()
        val different = ByteArray(16)
        different[15] = 1
        expect(CtCompare.ctEqFixed(ByteArray(16), different)).toBeFalse()
        Verdict.Pass
    }

    suite.add("ct-compare/ctSelectBytesChoosesWithoutMutatingInputs") {
        val left = ByteArray(256) { it.toByte() }
        val right = ByteArray(256) { (255 - it).toByte() }

        expect(left.contentEquals(CtCompare.ctSelectBytes(left, right, 1))).toBeTrue()
        expect(right.contentEquals(CtCompare.ctSelectBytes(left, right, 0))).toBeTrue()
        expect(ByteArray(0).contentEquals(CtCompare.ctSelectBytes(ByteArray(0), ByteArray(0), 1))).toBeTrue()
        expectThrown {
            CtCompare.ctSelectBytes(ByteArray(1), ByteArray(2), 1)
        }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    suite.add("ct-compare/ctEqU64HandlesEdges") {
        expect(CtCompare.ctEqU64(0L, 0L)).toBeTrue()
        expect(CtCompare.ctEqU64(-1L, -1L)).toBeTrue()
        expect(CtCompare.ctEqU64(0L, Long.MIN_VALUE)).toBeFalse()

        val baseline = 0x1234_5678_9ABC_DEF0L
        for (bit in 0 until 64) {
            expect(CtCompare.ctEqU64(baseline, baseline xor (1L shl bit))).toBeFalse()
        }
        Verdict.Pass
    }

    suite.add("ct-compare/ctSelectBytesRejectsChoiceOtherThanZeroOrOne") {
        for (bad in intArrayOf(2, -1, 3, 255, Int.MIN_VALUE)) {
            expectThrown {
                CtCompare.ctSelectBytes(byteArrayOf(1), byteArrayOf(2), bad)
            }.toThrow<IllegalArgumentException>()
        }
        Verdict.Pass
    }

    suite.add("ct-compare/ctSelectBytesReturnsAFreshCopy") {
        val left = byteArrayOf(1, 2, 3)
        val picked = CtCompare.ctSelectBytes(left, byteArrayOf(4, 5, 6), 1)
        left[0] = 99
        expect(byteArrayOf(1, 2, 3).contentEquals(picked)).toBeTrue()
        Verdict.Pass
    }

    addCtCompareBitCases(suite)
    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
