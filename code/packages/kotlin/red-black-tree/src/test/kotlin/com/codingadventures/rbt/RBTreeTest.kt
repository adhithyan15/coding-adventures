package com.codingadventures.rbt

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.math.ceil
import kotlin.math.log2
import kotlin.random.Random
import kotlin.system.exitProcess

/**
 * Comprehensive tests for Kotlin RBTree (DT09) executed via `kotlin/test-bootstrap`.
 *
 * Every structural test verifies isValidRB() — this ensures all 5 RB invariants
 * hold throughout the tree's lifecycle.
 */
fun main(args: Array<String>) {
    val suite = Suite()
    registerRBTreeTests(suite)
    exitProcess(L0Runner.runMain(suite, args))
}

private fun buildTree(vararg values: Int): RBTree =
    values.fold(RBTree.empty()) { t, v -> t.insert(v) }

private fun check(condition: Boolean, message: String) {
    if (!condition) {
        throw BootstrapAssertionError(message)
    }
}

internal fun registerRBTreeTests(suite: Suite) {

    // ─── Empty tree ──────────────────────────────────────────────────────────

    suite.add("empty_tree/is_valid") {
        val t = RBTree.empty()
        expect(t.isValidRB()).toBeTrue()
        expect(t.isEmpty).toBeTrue()
        expect(t.size).toBe(0)
        expect(t.height).toBe(0)
        expect(t.blackHeight).toBe(0)
        Verdict.PASS
    }

    suite.add("empty_tree/contains_returns_false") {
        expect(RBTree.empty().contains(42)).toBeFalse()
        Verdict.PASS
    }

    suite.add("empty_tree/min_max_null") {
        expect(RBTree.empty().min).toBeNull()
        expect(RBTree.empty().max).toBeNull()
        Verdict.PASS
    }

    suite.add("empty_tree/kth_smallest_throws") {
        expectThrown { RBTree.empty().kthSmallest(1) }
            .toThrow<IllegalArgumentException>()
        Verdict.PASS
    }

    // ─── Single element ──────────────────────────────────────────────────────

    suite.add("single_insert/root_is_black") {
        val t = buildTree(10)
        expect(t.isValidRB()).toBeTrue()
        expect(t.root?.color).toBe(Color.BLACK)
        expect(t.size).toBe(1)
        Verdict.PASS
    }

    suite.add("single_insert/contains_value") {
        val t = buildTree(42)
        expect(t.contains(42)).toBeTrue()
        expect(t.contains(41)).toBeFalse()
        expect(t.contains(43)).toBeFalse()
        Verdict.PASS
    }

    suite.add("single_insert/min_max_equal") {
        val t = buildTree(7)
        expect(t.min).toBe(7)
        expect(t.max).toBe(7)
        Verdict.PASS
    }

    // ─── Multiple inserts — invariants ───────────────────────────────────────

    suite.add("insert/ascending_always_valid") {
        var t = RBTree.empty()
        for (i in 1..20) {
            t = t.insert(i)
            check(t.isValidRB(), "invariant failed after inserting $i")
        }
        expect(t.size).toBe(20)
        Verdict.PASS
    }

    suite.add("insert/descending_always_valid") {
        var t = RBTree.empty()
        for (i in 20 downTo 1) {
            t = t.insert(i)
            check(t.isValidRB(), "invariant failed after inserting $i")
        }
        expect(t.size).toBe(20)
        Verdict.PASS
    }

    suite.add("insert/alternating_always_valid") {
        val values = intArrayOf(10, 1, 20, 5, 15, 3, 18, 7, 12)
        var t = RBTree.empty()
        for (v in values) {
            t = t.insert(v)
            check(t.isValidRB(), "invariant failed after inserting $v")
        }
        Verdict.PASS
    }

    suite.add("insert/clrs_example_classic_sequence") {
        val t = buildTree(7, 3, 18, 10, 22, 8, 11, 26, 2, 6, 13)
        expect(t.isValidRB()).toBeTrue()
        expect(t.size).toBe(11)
        val sorted = t.toSortedList()
        expect(sorted).toBe(listOf(2, 3, 6, 7, 8, 10, 11, 13, 18, 22, 26))
        Verdict.PASS
    }

    // ─── Duplicate handling ──────────────────────────────────────────────────

    suite.add("insert/duplicate_size_unchanged") {
        val t = buildTree(5, 5, 5)
        expect(t.isValidRB()).toBeTrue()
        expect(t.size).toBe(1)
        expect(t.contains(5)).toBeTrue()
        Verdict.PASS
    }

    suite.add("insert/duplicate_after_multiple") {
        val t = buildTree(1, 2, 3, 2, 1)
        expect(t.isValidRB()).toBeTrue()
        expect(t.size).toBe(3)
        Verdict.PASS
    }

    // ─── Height bound ────────────────────────────────────────────────────────

    suite.add("height/bounded_by_2_log_n") {
        var t = RBTree.empty()
        for (i in 1..100) t = t.insert(i)
        expect(t.isValidRB()).toBeTrue()
        val maxAllowed = (2 * ceil(log2(101.0))).toInt()
        check(
            t.height <= maxAllowed,
            "height=${t.height} exceeds 2*log2(101)=$maxAllowed",
        )
        Verdict.PASS
    }

    // ─── Contains ────────────────────────────────────────────────────────────

    suite.add("contains/present_and_absent") {
        val t = buildTree(10, 5, 15, 3, 7, 12, 20)
        expect(t.contains(10)).toBeTrue()
        expect(t.contains(5)).toBeTrue()
        expect(t.contains(20)).toBeTrue()
        expect(t.contains(1)).toBeFalse()
        expect(t.contains(11)).toBeFalse()
        expect(t.contains(100)).toBeFalse()
        Verdict.PASS
    }

    // ─── Min / Max ───────────────────────────────────────────────────────────

    suite.add("min_max/correct_after_inserts") {
        val t = buildTree(5, 3, 8, 1, 9, 4)
        expect(t.min).toBe(1)
        expect(t.max).toBe(9)
        Verdict.PASS
    }

    // ─── Predecessor / Successor ─────────────────────────────────────────────

    suite.add("predecessor/typical") {
        val t = buildTree(10, 5, 15, 3, 7, 12, 20)
        expect(t.predecessor(12)).toBe(10)
        expect(t.predecessor(10)).toBe(7)
        expect(t.predecessor(7)).toBe(5)
        Verdict.PASS
    }

    suite.add("predecessor/minimum_returns_null") {
        val t = buildTree(10, 5, 15)
        expect(t.predecessor(5)).toBeNull()
        Verdict.PASS
    }

    suite.add("successor/typical") {
        val t = buildTree(10, 5, 15, 3, 7, 12, 20)
        expect(t.successor(10)).toBe(12)
        expect(t.successor(7)).toBe(10)
        expect(t.successor(12)).toBe(15)
        Verdict.PASS
    }

    suite.add("successor/maximum_returns_null") {
        val t = buildTree(10, 5, 15)
        expect(t.successor(15)).toBeNull()
        Verdict.PASS
    }

    // ─── kthSmallest ─────────────────────────────────────────────────────────

    suite.add("kth_smallest/correct_order") {
        val t = buildTree(5, 3, 8, 1, 9, 4)
        // Sorted: 1, 3, 4, 5, 8, 9
        expect(t.kthSmallest(1)).toBe(1)
        expect(t.kthSmallest(2)).toBe(3)
        expect(t.kthSmallest(3)).toBe(4)
        expect(t.kthSmallest(4)).toBe(5)
        expect(t.kthSmallest(5)).toBe(8)
        expect(t.kthSmallest(6)).toBe(9)
        Verdict.PASS
    }

    suite.add("kth_smallest/out_of_range_throws") {
        val t = buildTree(1, 2, 3)
        expectThrown { t.kthSmallest(0) }.toThrow<IllegalArgumentException>()
        expectThrown { t.kthSmallest(4) }.toThrow<IllegalArgumentException>()
        Verdict.PASS
    }

    // ─── toSortedList ────────────────────────────────────────────────────────

    suite.add("to_sorted_list/empty") {
        expect(RBTree.empty().toSortedList().isEmpty()).toBeTrue()
        Verdict.PASS
    }

    suite.add("to_sorted_list/random_insertion") {
        val t = buildTree(7, 2, 11, 5, 3, 9, 1, 8)
        expect(t.toSortedList()).toBe(listOf(1, 2, 3, 5, 7, 8, 9, 11))
        Verdict.PASS
    }

    // ─── Delete ──────────────────────────────────────────────────────────────

    suite.add("delete/absent_element_unchanged") {
        val t = buildTree(5, 3, 7)
        val t2 = t.delete(99)
        expect(t2.isValidRB()).toBeTrue()
        expect(t2.size).toBe(3)
        Verdict.PASS
    }

    suite.add("delete/single_element_becomes_empty") {
        val t = buildTree(42).delete(42)
        expect(t.isValidRB()).toBeTrue()
        expect(t.isEmpty).toBeTrue()
        Verdict.PASS
    }

    suite.add("delete/root_in_two_node_tree") {
        val t = buildTree(5, 3).delete(5)
        expect(t.isValidRB()).toBeTrue()
        expect(t.size).toBe(1)
        expect(t.contains(3)).toBeTrue()
        expect(t.contains(5)).toBeFalse()
        Verdict.PASS
    }

    suite.add("delete/leaf_node") {
        val t = buildTree(5, 3, 7).delete(3)
        expect(t.isValidRB()).toBeTrue()
        expect(t.size).toBe(2)
        expect(t.contains(3)).toBeFalse()
        expect(t.contains(5)).toBeTrue()
        expect(t.contains(7)).toBeTrue()
        Verdict.PASS
    }

    suite.add("delete/internal_node") {
        val t = buildTree(10, 5, 15, 3, 7, 12, 20).delete(5)
        expect(t.isValidRB()).toBeTrue()
        expect(t.size).toBe(6)
        expect(t.contains(5)).toBeFalse()
        expect(t.contains(3)).toBeTrue()
        expect(t.contains(7)).toBeTrue()
        Verdict.PASS
    }

    suite.add("delete/all_elements_preserves_invariant") {
        val values = intArrayOf(10, 5, 15, 3, 7, 12, 20)
        var t = buildTree(*values)
        for (v in values) {
            t = t.delete(v)
            check(t.isValidRB(), "invariant failed after deleting $v")
        }
        expect(t.isEmpty).toBeTrue()
        Verdict.PASS
    }

    suite.add("delete/min_element_repeatedly") {
        var t = buildTree(1, 2, 3, 4, 5)
        for (i in 1..5) {
            t = t.delete(i)
            check(t.isValidRB(), "invariant failed after deleting $i")
            expect(t.contains(i)).toBeFalse()
        }
        Verdict.PASS
    }

    suite.add("delete/max_element_repeatedly") {
        var t = buildTree(1, 2, 3, 4, 5)
        for (i in 5 downTo 1) {
            t = t.delete(i)
            check(t.isValidRB(), "invariant failed after deleting $i")
            expect(t.contains(i)).toBeFalse()
        }
        Verdict.PASS
    }

    suite.add("delete/clrs_sequence_stays_valid") {
        var t = buildTree(7, 3, 18, 10, 22, 8, 11, 26, 2, 6, 13)
        for (v in intArrayOf(18, 11, 3, 7, 8)) {
            t = t.delete(v)
            check(t.isValidRB(), "invariant failed after deleting $v")
        }
        expect(t.size).toBe(6)
        Verdict.PASS
    }

    // ─── Insert then delete — round-trip ─────────────────────────────────────

    suite.add("round_trip/insert_then_delete") {
        val values = intArrayOf(50, 25, 75, 10, 30, 60, 90, 5, 15, 27, 35)
        var t = buildTree(*values)
        values.forEach { expect(t.contains(it)).toBeTrue() }
        // Delete in reverse order
        for (i in values.indices.reversed()) {
            t = t.delete(values[i])
            expect(t.isValidRB()).toBeTrue()
        }
        expect(t.isEmpty).toBeTrue()
        Verdict.PASS
    }

    // ─── Immutability ────────────────────────────────────────────────────────

    suite.add("immutability/old_tree_unchanged") {
        val original = buildTree(5, 3, 7)
        val modified = original.insert(1).insert(9)
        expect(original.size).toBe(3)
        expect(original.contains(1)).toBeFalse()
        expect(original.contains(9)).toBeFalse()
        expect(modified.size).toBe(5)
        expect(modified.isValidRB()).toBeTrue()
        Verdict.PASS
    }

    // ─── Random stress test ──────────────────────────────────────────────────

    suite.add("stress/random_inserts_always_valid") {
        val rng = Random(42L)
        var t = RBTree.empty()
        repeat(200) { i ->
            val v = rng.nextInt(100)
            t = t.insert(v)
            check(t.isValidRB(), "invariant failed on random insert $i (v=$v)")
        }
        Verdict.PASS
    }

    suite.add("stress/random_deletes_after_inserts_always_valid") {
        val rng = Random(7L)
        val inserted = mutableListOf<Int>()
        var t = RBTree.empty()

        repeat(100) {
            val v = rng.nextInt(50)
            t = t.insert(v)
            if (!inserted.contains(v)) inserted.add(v)
        }
        expect(t.isValidRB()).toBeTrue()

        inserted.shuffle(java.util.Random(7L))
        for (v in inserted) {
            t = t.delete(v)
            check(t.isValidRB(), "invariant failed after deleting $v")
        }
        expect(t.isEmpty).toBeTrue()
        Verdict.PASS
    }

    // ─── Black height ─────────────────────────────────────────────────────────

    suite.add("black_height/empty_tree_zero") {
        expect(RBTree.empty().blackHeight).toBe(0)
        Verdict.PASS
    }

    suite.add("black_height/consistent_with_validation") {
        val t = buildTree(7, 3, 18, 10, 22, 8, 11, 26, 2, 6, 13)
        expect(t.isValidRB()).toBeTrue()
        expect(t.blackHeight).toBeGreaterThan(0)
        Verdict.PASS
    }

    suite.add("invariant/root_always_black") {
        val t = buildTree(5)
        expect(t.root?.color).toBe(Color.BLACK)
        Verdict.PASS
    }

    suite.add("invariant/is_valid_rb_large_tree") {
        var t = RBTree.empty()
        for (i in 1..63) t = t.insert(i)
        expect(t.isValidRB()).toBeTrue()
        Verdict.PASS
    }

    // ─── Height bound parameterized ──────────────────────────────────────────

    for (n in intArrayOf(1, 3, 7, 15, 31, 63)) {
        suite.add("height/power_of_2_minus_1_n$n") {
            var t = RBTree.empty()
            for (i in 1..n) t = t.insert(i)
            expect(t.isValidRB()).toBeTrue()
            val logN = ceil(log2((n + 1).toDouble())).toInt()
            check(
                t.height <= 2 * logN + 1,
                "height=${t.height} logN=$logN n=$n",
            )
            Verdict.PASS
        }
    }
}
