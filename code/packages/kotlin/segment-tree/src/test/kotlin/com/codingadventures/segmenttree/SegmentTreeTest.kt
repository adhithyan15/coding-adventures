package com.codingadventures.segmenttree

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.random.Random
import kotlin.system.exitProcess

/**
 * Unit tests for [SegmentTree] executed via `kotlin/test-bootstrap`.
 */
fun main(args: Array<String>) {
    val suite = Suite()
    registerSegmentTreeTests(suite)
    exitProcess(L0Runner.runMain(suite, args))
}

private fun check(condition: Boolean, message: String) {
    if (!condition) {
        throw BootstrapAssertionError(message)
    }
}

private fun bruteSum(arr: IntArray, l: Int, r: Int): Int = (l..r).sumOf { arr[it] }

private fun bruteMin(arr: IntArray, l: Int, r: Int): Int = (l..r).minOf { arr[it] }

private fun bruteMax(arr: IntArray, l: Int, r: Int): Int = (l..r).maxOf { arr[it] }

private fun bruteGcd(arr: IntArray, l: Int, r: Int): Int {
    var g = arr[l]
    for (i in l + 1..r) {
        var a = g
        var b = arr[i]
        while (b != 0) {
            val t = b
            b = a % b
            a = t
        }
        g = a
    }
    return g
}

internal fun registerSegmentTreeTests(suite: Suite) {

    // ─────────────────────────────────────────────────────────────────────────
    // 1. Empty and Single-Element Trees
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("empty_tree/metadata") {
        val st = SegmentTree.sumTree(intArrayOf())
        expect(st.size).toBe(0)
        expect(st.isEmpty).toBeTrue()
        Verdict.PASS
    }

    suite.add("empty_tree/query_throws") {
        val st = SegmentTree.sumTree(intArrayOf())
        expectThrown { st.query(0, 0) }.toThrow<IllegalArgumentException>()
        Verdict.PASS
    }

    suite.add("single_element/sum_tree") {
        val st = SegmentTree.sumTree(intArrayOf(42))
        expect(st.query(0, 0)).toBe(42)
        expect(st.size).toBe(1)
        Verdict.PASS
    }

    suite.add("single_element/min_tree") {
        val st = SegmentTree.minTree(intArrayOf(-7))
        expect(st.query(0, 0)).toBe(-7)
        Verdict.PASS
    }

    suite.add("single_element/max_tree") {
        val st = SegmentTree.maxTree(intArrayOf(99))
        expect(st.query(0, 0)).toBe(99)
        Verdict.PASS
    }

    suite.add("single_element/update") {
        val st = SegmentTree.sumTree(intArrayOf(10))
        st.update(0, 55)
        expect(st.query(0, 0)).toBe(55)
        Verdict.PASS
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 2. Sum Tree — Build and All Queries
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("sum_tree/spec_example_all_queries") {
        val st = SegmentTree.sumTree(intArrayOf(2, 1, 5, 3, 4))

        expect(st.query(0, 4)).toBe(15)
        expect(st.query(1, 3)).toBe(9)
        expect(st.query(0, 1)).toBe(3)
        expect(st.query(3, 4)).toBe(7)
        expect(st.query(2, 2)).toBe(5)
        Verdict.PASS
    }

    suite.add("sum_tree/spec_example_update") {
        val st = SegmentTree.sumTree(intArrayOf(2, 1, 5, 3, 4))

        expect(st.query(1, 3)).toBe(9)

        st.update(2, 7)

        expect(st.query(1, 3)).toBe(11)
        expect(st.query(0, 4)).toBe(17)
        Verdict.PASS
    }

    suite.add("sum_tree/brute_force_5_elements") {
        val arr = intArrayOf(2, 1, 5, 3, 4)
        val st = SegmentTree.sumTree(arr)

        for (l in arr.indices) {
            for (r in l until arr.size) {
                val expected = bruteSum(arr, l, r)
                val actual = st.query(l, r)
                check(actual == expected, "sum[$l..$r]: expected $expected, got $actual")
            }
        }
        Verdict.PASS
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 3. Min Tree
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("min_tree/brute_force") {
        val arr = intArrayOf(5, 3, 7, 1, 9, 2)
        val st = SegmentTree.minTree(arr)

        for (l in arr.indices) {
            for (r in l until arr.size) {
                val expected = bruteMin(arr, l, r)
                val actual = st.query(l, r)
                check(actual == expected, "min[$l..$r]: expected $expected, got $actual")
            }
        }
        Verdict.PASS
    }

    suite.add("min_tree/update") {
        val arr = intArrayOf(5, 3, 7, 1, 9, 2)
        val st = SegmentTree.minTree(arr)

        expect(st.query(0, 5)).toBe(1)

        arr[3] = 10
        st.update(3, 10)

        expect(st.query(0, 5)).toBe(2)

        for (l in arr.indices) {
            for (r in l until arr.size) {
                expect(st.query(l, r)).toBe(bruteMin(arr, l, r))
            }
        }
        Verdict.PASS
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 4. Max Tree
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("max_tree/brute_force") {
        val arr = intArrayOf(3, -1, 4, 1, 5, 9, 2, 6)
        val st = SegmentTree.maxTree(arr)

        for (l in arr.indices) {
            for (r in l until arr.size) {
                val expected = bruteMax(arr, l, r)
                val actual = st.query(l, r)
                check(actual == expected, "max[$l..$r]: expected $expected, got $actual")
            }
        }
        Verdict.PASS
    }

    suite.add("max_tree/update_new_max") {
        val arr = intArrayOf(1, 2, 3, 4, 5)
        val st = SegmentTree.maxTree(arr)

        expect(st.query(0, 4)).toBe(5)

        arr[2] = 100
        st.update(2, 100)

        expect(st.query(0, 4)).toBe(100)
        expect(st.query(1, 3)).toBe(100)
        expect(st.query(3, 4)).toBe(5)
        Verdict.PASS
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 5. GCD Tree
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("gcd_tree/spec_example") {
        val st = SegmentTree.gcdTree(intArrayOf(12, 8, 6, 4, 9))

        expect(st.query(0, 2)).toBe(2)
        expect(st.query(1, 4)).toBe(1)
        expect(st.query(3, 4)).toBe(1)
        expect(st.query(0, 1)).toBe(4)
        Verdict.PASS
    }

    suite.add("gcd_tree/brute_force") {
        val arr = intArrayOf(12, 8, 6, 4, 9)
        val st = SegmentTree.gcdTree(arr)

        for (l in arr.indices) {
            for (r in l until arr.size) {
                val expected = bruteGcd(arr, l, r)
                val actual = st.query(l, r)
                check(actual == expected, "gcd[$l..$r]: expected $expected, got $actual")
            }
        }
        Verdict.PASS
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 6. toList Reconstruction
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("to_list/after_build") {
        val st = SegmentTree.sumTree(intArrayOf(2, 1, 5, 3, 4))
        expect(st.toList()).toBe(listOf(2, 1, 5, 3, 4))
        Verdict.PASS
    }

    suite.add("to_list/after_update") {
        val st = SegmentTree.sumTree(intArrayOf(2, 1, 5, 3, 4))
        st.update(2, 99)
        st.update(0, -1)
        expect(st.toList()).toBe(listOf(-1, 1, 99, 3, 4))
        Verdict.PASS
    }

    suite.add("to_list/empty_tree") {
        val st = SegmentTree.sumTree(intArrayOf())
        expect(st.toList()).toBe(emptyList<Int>())
        Verdict.PASS
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 7. Edge Cases
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("edge/full_range_query") {
        val st = SegmentTree.sumTree(intArrayOf(1, 2, 3, 4, 5, 6, 7, 8, 9, 10))
        expect(st.query(0, 9)).toBe(55)
        Verdict.PASS
    }

    suite.add("edge/all_equal") {
        val arr = intArrayOf(7, 7, 7, 7, 7)
        expect(SegmentTree.sumTree(arr).query(0, 4)).toBe(35)
        expect(SegmentTree.minTree(arr).query(0, 4)).toBe(7)
        expect(SegmentTree.maxTree(arr).query(0, 4)).toBe(7)
        Verdict.PASS
    }

    suite.add("edge/negative_values") {
        val arr = intArrayOf(-10, -5, -20, -1, -15)
        expect(SegmentTree.minTree(arr).query(0, 4)).toBe(-20)
        expect(SegmentTree.maxTree(arr).query(0, 4)).toBe(-1)
        expect(SegmentTree.sumTree(arr).query(0, 4)).toBe(-51)
        Verdict.PASS
    }

    suite.add("edge/non_power_of_two") {
        val arr = intArrayOf(1, 2, 3, 4, 5, 6, 7)
        val st = SegmentTree.sumTree(arr)

        expect(st.query(0, 6)).toBe(28)
        expect(st.query(1, 3)).toBe(9)

        for (l in arr.indices) {
            for (r in l until arr.size) {
                expect(st.query(l, r)).toBe(bruteSum(arr, l, r))
            }
        }
        Verdict.PASS
    }

    suite.add("edge/update_same_value") {
        val arr = intArrayOf(2, 1, 5, 3, 4)
        val st = SegmentTree.sumTree(arr)
        val before = st.query(0, 4)
        st.update(2, 5)
        expect(st.query(0, 4)).toBe(before)
        Verdict.PASS
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 8. Exception Paths
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("exception/query_invalid_range_ql_gt_qr") {
        val st = SegmentTree.sumTree(intArrayOf(1, 2, 3))
        expectThrown { st.query(2, 1) }.toThrow<IllegalArgumentException>()
        Verdict.PASS
    }

    suite.add("exception/query_negative_left") {
        val st = SegmentTree.sumTree(intArrayOf(1, 2, 3))
        expectThrown { st.query(-1, 2) }.toThrow<IllegalArgumentException>()
        Verdict.PASS
    }

    suite.add("exception/query_right_out_of_bounds") {
        val st = SegmentTree.sumTree(intArrayOf(1, 2, 3))
        expectThrown { st.query(0, 3) }.toThrow<IllegalArgumentException>()
        Verdict.PASS
    }

    suite.add("exception/update_negative_index") {
        val st = SegmentTree.sumTree(intArrayOf(1, 2, 3))
        expectThrown { st.update(-1, 5) }.toThrow<IllegalArgumentException>()
        Verdict.PASS
    }

    suite.add("exception/update_index_out_of_bounds") {
        val st = SegmentTree.sumTree(intArrayOf(1, 2, 3))
        expectThrown { st.update(3, 5) }.toThrow<IllegalArgumentException>()
        Verdict.PASS
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 9. Multiple Updates
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("updates/multiple_sequential") {
        val arr = intArrayOf(1, 2, 3, 4, 5)
        val st = SegmentTree.sumTree(arr)

        arr[0] = 10; st.update(0, 10)
        arr[4] = 20; st.update(4, 20)
        arr[2] = 0; st.update(2, 0)

        for (l in arr.indices) {
            for (r in l until arr.size) {
                val expected = bruteSum(arr, l, r)
                val actual = st.query(l, r)
                check(actual == expected, "After updates: sum[$l..$r]: expected $expected, got $actual")
            }
        }
        Verdict.PASS
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 10. Random Stress Test
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("stress/random_queries_and_updates") {
        val rng = Random(12345L)
        val n = 200
        val arr = IntArray(n) { rng.nextInt(1000) - 500 }

        val sumSt = SegmentTree.sumTree(arr)
        val minSt = SegmentTree.minTree(arr)
        val maxSt = SegmentTree.maxTree(arr)

        repeat(50) {
            val l = rng.nextInt(n)
            val r = l + rng.nextInt(n - l)
            expect(sumSt.query(l, r)).toBe(bruteSum(arr, l, r))
            expect(minSt.query(l, r)).toBe(bruteMin(arr, l, r))
            expect(maxSt.query(l, r)).toBe(bruteMax(arr, l, r))
        }

        repeat(200) {
            val idx = rng.nextInt(n)
            val v = rng.nextInt(1000) - 500
            arr[idx] = v
            sumSt.update(idx, v)
            minSt.update(idx, v)
            maxSt.update(idx, v)

            val l = rng.nextInt(n)
            val r = l + rng.nextInt(n - l)
            expect(sumSt.query(l, r)).toBe(bruteSum(arr, l, r))
            expect(minSt.query(l, r)).toBe(bruteMin(arr, l, r))
            expect(maxSt.query(l, r)).toBe(bruteMax(arr, l, r))
        }
        Verdict.PASS
    }

    suite.add("stress/large_array") {
        val n = 100_000
        val rng = Random(99L)
        val arr = IntArray(n) { rng.nextInt(1_000_000) }
        val st = SegmentTree.sumTree(arr)

        expect(st.query(0, n - 1)).toBe(bruteSum(arr, 0, n - 1))
        expect(st.query(40_000, 59_999)).toBe(bruteSum(arr, 40_000, 59_999))
        expect(st.query(12_345, 12_345)).toBe(arr[12_345])
        Verdict.PASS
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 11. Generic Combine
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("custom_combine/product") {
        val arr = arrayOf(2, 3, 4, 5)
        val st = SegmentTree(arr, { a, b -> a * b }, 1)

        expect(st.query(0, 3)).toBe(120)
        expect(st.query(0, 2)).toBe(24)
        expect(st.query(2, 3)).toBe(20)
        expect(st.query(0, 1)).toBe(6)
        Verdict.PASS
    }

    suite.add("custom_combine/bitwise_or") {
        val arr = arrayOf(0b0001, 0b0010, 0b0100, 0b1000)
        val st = SegmentTree(arr, { a, b -> a or b }, 0)

        expect(st.query(0, 3)).toBe(0b1111)
        expect(st.query(0, 1)).toBe(0b0011)
        expect(st.query(1, 2)).toBe(0b0110)
        Verdict.PASS
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 12. Parameterized: array sizes 1..20
    // ─────────────────────────────────────────────────────────────────────────

    for (n in intArrayOf(1, 2, 3, 4, 5, 7, 8, 9, 15, 16, 17, 20)) {
        suite.add("sum_tree/all_sizes_brute_force_n$n") {
            val arr = IntArray(n) { it + 1 }
            val st = SegmentTree.sumTree(arr)

            for (l in arr.indices) {
                for (r in l until arr.size) {
                    expect(st.query(l, r)).toBe(bruteSum(arr, l, r))
                }
            }
            Verdict.PASS
        }
    }
}
