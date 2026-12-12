// ============================================================================
// FenwickTreeTest.kt — Unit Tests for FenwickTree
// ============================================================================

package com.codingadventures.fenwicktree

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
    val t = FenwickTreeTest()

    add(suite, "constructEmpty", t::constructEmpty)
    add(suite, "constructFromArray", t::constructFromArray)
    add(suite, "constructFromArraySingleElement", t::constructFromArraySingleElement)
    add(suite, "constructRejectsEmptyArray", t::constructRejectsEmptyArray)
    add(suite, "constructRejectsZeroCapacity", t::constructRejectsZeroCapacity)

    add(suite, "updateAndPrefixSumSingle", t::updateAndPrefixSumSingle)
    add(suite, "updateMultiplePositions", t::updateMultiplePositions)
    add(suite, "updateNegativeDelta", t::updateNegativeDelta)
    add(suite, "updateAllPositions", t::updateAllPositions)
    add(suite, "prefixSumAtOne", t::prefixSumAtOne)

    add(suite, "rangeSumFullRange", t::rangeSumFullRange)
    add(suite, "rangeSumMiddle", t::rangeSumMiddle)
    add(suite, "rangeSumSingleElement", t::rangeSumSingleElement)
    add(suite, "rangeSumStartsAtOne", t::rangeSumStartsAtOne)
    add(suite, "rangeSumAfterUpdate", t::rangeSumAfterUpdate)

    add(suite, "updateRejectsOutOfRange", t::updateRejectsOutOfRange)
    add(suite, "prefixSumRejectsOutOfRange", t::prefixSumRejectsOutOfRange)
    add(suite, "rangeSumRejectsLGreaterThanR", t::rangeSumRejectsLGreaterThanR)
    add(suite, "singleElementTree", t::singleElementTree)

    add(suite, "largeDataset", t::largeDataset)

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

class FenwickTreeTest {

    // =========================================================================
    // 1. Construction
    // =========================================================================

    fun constructEmpty() {
        val t = FenwickTree(5)
        expect(t.capacity).toBe(5)
        expect(t.prefixSum(5)).toBe(0L)
    }

    fun constructFromArray() {
        val t = FenwickTree(longArrayOf(3, 2, -1, 6, 5))
        expect(t.capacity).toBe(5)
        expect(t.prefixSum(1)).toBe(3L)
        expect(t.prefixSum(2)).toBe(5L)
        expect(t.prefixSum(3)).toBe(4L)
        expect(t.prefixSum(4)).toBe(10L)
        expect(t.prefixSum(5)).toBe(15L)
    }

    fun constructFromArraySingleElement() {
        val t = FenwickTree(longArrayOf(42))
        expect(t.prefixSum(1)).toBe(42L)
    }

    fun constructRejectsEmptyArray() {
        expectThrown { FenwickTree(LongArray(0)) }.toThrow<IllegalArgumentException>()
    }

    fun constructRejectsZeroCapacity() {
        expectThrown { FenwickTree(0) }.toThrow<IllegalArgumentException>()
        expectThrown { FenwickTree(-1) }.toThrow<IllegalArgumentException>()
    }

    // =========================================================================
    // 2. update / prefixSum — basic
    // =========================================================================

    fun updateAndPrefixSumSingle() {
        val t = FenwickTree(5)
        t.update(3, 10)
        expect(t.prefixSum(2)).toBe(0L)
        expect(t.prefixSum(3)).toBe(10L)
        expect(t.prefixSum(5)).toBe(10L)
    }

    fun updateMultiplePositions() {
        val t = FenwickTree(5)
        t.update(1, 3)
        t.update(2, 2)
        t.update(3, -1)
        t.update(4, 6)
        t.update(5, 5)
        expect(t.prefixSum(1)).toBe(3L)
        expect(t.prefixSum(2)).toBe(5L)
        expect(t.prefixSum(3)).toBe(4L)
        expect(t.prefixSum(4)).toBe(10L)
        expect(t.prefixSum(5)).toBe(15L)
    }

    fun updateNegativeDelta() {
        val t = FenwickTree(3)
        t.update(2, 10)
        t.update(2, -3)
        expect(t.prefixSum(2)).toBe(7L)
    }

    fun updateAllPositions() {
        val n = 10
        val t = FenwickTree(n)
        for (i in 1..n) t.update(i, i.toLong())
        for (i in 1..n) {
            val expected = i.toLong() * (i + 1) / 2
            expect(t.prefixSum(i)).toBe(expected)
        }
    }

    fun prefixSumAtOne() {
        val t = FenwickTree(5)
        t.update(1, 7)
        expect(t.prefixSum(1)).toBe(7L)
    }

    // =========================================================================
    // 3. rangeSum
    // =========================================================================

    fun rangeSumFullRange() {
        val t = FenwickTree(longArrayOf(3, 2, -1, 6, 5))
        expect(t.rangeSum(1, 5)).toBe(15L)
    }

    fun rangeSumMiddle() {
        val t = FenwickTree(longArrayOf(3, 2, -1, 6, 5))
        expect(t.rangeSum(2, 4)).toBe(7L) // 2 + (-1) + 6
    }

    fun rangeSumSingleElement() {
        val t = FenwickTree(longArrayOf(3, 2, -1, 6, 5))
        expect(t.rangeSum(3, 3)).toBe(-1L)
        expect(t.rangeSum(4, 4)).toBe(6L)
    }

    fun rangeSumStartsAtOne() {
        val t = FenwickTree(longArrayOf(3, 2, -1, 6, 5))
        expect(t.rangeSum(1, 3)).toBe(4L)
    }

    fun rangeSumAfterUpdate() {
        val t = FenwickTree(longArrayOf(1, 2, 3, 4, 5))
        t.update(3, 10) // arr[3] becomes 13
        expect(t.rangeSum(2, 4)).toBe(19L) // 2 + 13 + 4
    }

    // =========================================================================
    // 4. Edge cases and bounds
    // =========================================================================

    fun updateRejectsOutOfRange() {
        val t = FenwickTree(5)
        expectThrown { t.update(0, 1) }.toThrow<IllegalArgumentException>()
        expectThrown { t.update(6, 1) }.toThrow<IllegalArgumentException>()
    }

    fun prefixSumRejectsOutOfRange() {
        val t = FenwickTree(5)
        expectThrown { t.prefixSum(0) }.toThrow<IllegalArgumentException>()
        expectThrown { t.prefixSum(6) }.toThrow<IllegalArgumentException>()
    }

    fun rangeSumRejectsLGreaterThanR() {
        val t = FenwickTree(5)
        t.update(2, 1)
        expectThrown { t.rangeSum(3, 2) }.toThrow<IllegalArgumentException>()
    }

    fun singleElementTree() {
        val t = FenwickTree(1)
        t.update(1, 42)
        expect(t.prefixSum(1)).toBe(42L)
        expect(t.rangeSum(1, 1)).toBe(42L)
    }

    // =========================================================================
    // 5. Large dataset smoke test
    // =========================================================================

    fun largeDataset() {
        val n = 1000
        val t = FenwickTree(n)
        for (i in 1..n) t.update(i, i.toLong())
        val expected = n.toLong() * (n + 1) / 2
        expect(t.prefixSum(n)).toBe(expected)
        val lo = 499L * 500 / 2
        expect(t.rangeSum(500, n)).toBe(expected - lo)
    }
}
