package com.codingadventures.treap

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.math.abs
import kotlin.system.exitProcess

/**
 * Comprehensive tests for Kotlin Treap (DT10).
 *
 * Every structural test calls isValidTreap() to verify both BST and heap
 * properties hold throughout the treap's lifecycle.
 */
fun main(args: Array<String>) {
    val suite = Suite()
    registerTreapTests(suite)
    exitProcess(L0Runner.runMain(suite, args))
}

private fun check(condition: Boolean, message: String) {
    if (!condition) throw BootstrapAssertionError(message)
}

private fun assertClose(expected: Double, actual: Double, tol: Double, message: String = "") {
    if (expected.isNaN() || actual.isNaN() || abs(expected - actual) > tol) {
        val prefix = if (message.isNotEmpty()) "$message: " else ""
        throw BootstrapAssertionError("${prefix}expected $actual to be within $tol of $expected")
    }
}

private fun buildTree(seed: Long = 42L, vararg keys: Int): Treap =
    keys.fold(Treap.withSeed(seed)) { t, k -> t.insert(k) }

internal fun registerTreapTests(suite: Suite) {
    // ─── Empty treap ──────────────────────────────────────────────────────────

    suite.add("treap/empty_treap_is_valid") {
        val t = Treap.withSeed(1L)
        expect(t.isValidTreap()).toBeTrue()
        expect(t.isEmpty).toBeTrue()
        expect(t.size).toBe(0)
        expect(t.height).toBe(0)
        Verdict.PASS
    }

    suite.add("treap/empty_treap_contains_returns_false") {
        expect(Treap.withSeed(1L).contains(42)).toBeFalse()
        Verdict.PASS
    }

    suite.add("treap/empty_treap_min_max_null") {
        expect(Treap.withSeed(1L).min).toBeNull()
        expect(Treap.withSeed(1L).max).toBeNull()
        Verdict.PASS
    }

    suite.add("treap/empty_treap_kth_smallest_throws") {
        expectThrown { Treap.withSeed(1L).kthSmallest(1) }.toThrow<IllegalArgumentException>()
        Verdict.PASS
    }

    // ─── Single element ──────────────────────────────────────────────────────

    suite.add("treap/single_insert_valid") {
        val t = buildTree(42L, 10)
        expect(t.isValidTreap()).toBeTrue()
        expect(t.size).toBe(1)
        expect(t.root).toBeNotNull()
        expect(t.root!!.key).toBe(10)
        Verdict.PASS
    }

    suite.add("treap/single_insert_contains_value") {
        val t = buildTree(42L, 42)
        expect(t.contains(42)).toBeTrue()
        expect(t.contains(41)).toBeFalse()
        expect(t.contains(43)).toBeFalse()
        Verdict.PASS
    }

    suite.add("treap/single_insert_min_max_equal") {
        val t = buildTree(42L, 7)
        expect(t.min).toBe(7)
        expect(t.max).toBe(7)
        Verdict.PASS
    }

    // ─── Deterministic priorities ─────────────────────────────────────────────

    suite.add("treap/insert_with_priority_heap_property_holds") {
        val t = Treap.withSeed(0L)
            .insertWithPriority(5, 0.91)
            .insertWithPriority(3, 0.53)
            .insertWithPriority(7, 0.75)
            .insertWithPriority(1, 0.22)
            .insertWithPriority(4, 0.68)

        expect(t.isValidTreap()).toBeTrue()
        // Root must be 5 (highest priority 0.91)
        expect(t.root!!.key).toBe(5)
        assertClose(0.91, t.root!!.priority, 1e-10)
        Verdict.PASS
    }

    suite.add("treap/insert_with_priority_sorted_order") {
        val t = Treap.withSeed(0L)
            .insertWithPriority(5, 0.91)
            .insertWithPriority(3, 0.53)
            .insertWithPriority(7, 0.75)
            .insertWithPriority(1, 0.22)
            .insertWithPriority(4, 0.68)

        expect(t.toSortedList()).toEqual(listOf(1, 3, 4, 5, 7))
        Verdict.PASS
    }

    // ─── Multiple inserts — invariants ───────────────────────────────────────

    suite.add("treap/insert_ascending_always_valid") {
        var t = Treap.withSeed(42L)
        for (i in 1..20) {
            t = t.insert(i)
            check(t.isValidTreap(), "invariant failed after inserting $i")
        }
        expect(t.size).toBe(20)
        Verdict.PASS
    }

    suite.add("treap/insert_descending_always_valid") {
        var t = Treap.withSeed(42L)
        for (i in 20 downTo 1) {
            t = t.insert(i)
            check(t.isValidTreap(), "invariant failed after inserting $i")
        }
        expect(t.size).toBe(20)
        Verdict.PASS
    }

    suite.add("treap/insert_mixed_always_valid") {
        val values = intArrayOf(10, 5, 15, 3, 7, 12, 20, 1, 6, 9, 14, 18)
        var t = Treap.withSeed(7L)
        for (v in values) {
            t = t.insert(v)
            check(t.isValidTreap(), "invariant failed after inserting $v")
        }
        Verdict.PASS
    }

    // ─── Duplicate handling ──────────────────────────────────────────────────

    suite.add("treap/insert_duplicate_size_unchanged") {
        val t = buildTree(42L, 5, 5, 5)
        expect(t.isValidTreap()).toBeTrue()
        expect(t.size).toBe(1)
        expect(t.contains(5)).toBeTrue()
        Verdict.PASS
    }

    suite.add("treap/insert_duplicate_multiple_existing") {
        val t = buildTree(42L, 1, 2, 3, 2, 1)
        expect(t.isValidTreap()).toBeTrue()
        expect(t.size).toBe(3)
        Verdict.PASS
    }

    // ─── Height ──────────────────────────────────────────────────────────────

    suite.add("treap/height_roughly_logarithmic_100_elements") {
        var t = Treap.withSeed(99L)
        for (i in 1..100) t = t.insert(i)
        expect(t.isValidTreap()).toBeTrue()
        check(t.height < 40, "height=${t.height} suspiciously large")
        Verdict.PASS
    }

    // ─── Contains ────────────────────────────────────────────────────────────

    suite.add("treap/contains_present_and_absent") {
        val t = buildTree(42L, 10, 5, 15, 3, 7, 12, 20)
        expect(t.contains(10)).toBeTrue()
        expect(t.contains(5)).toBeTrue()
        expect(t.contains(20)).toBeTrue()
        expect(t.contains(1)).toBeFalse()
        expect(t.contains(11)).toBeFalse()
        expect(t.contains(100)).toBeFalse()
        Verdict.PASS
    }

    // ─── Min / Max ───────────────────────────────────────────────────────────

    suite.add("treap/min_max_correct") {
        val t = buildTree(42L, 5, 3, 8, 1, 9, 4)
        expect(t.min).toBe(1)
        expect(t.max).toBe(9)
        Verdict.PASS
    }

    // ─── Predecessor / Successor ─────────────────────────────────────────────

    suite.add("treap/predecessor_typical") {
        val t = buildTree(42L, 10, 5, 15, 3, 7, 12, 20)
        expect(t.predecessor(12)).toBe(10)
        expect(t.predecessor(10)).toBe(7)
        expect(t.predecessor(7)).toBe(5)
        Verdict.PASS
    }

    suite.add("treap/predecessor_minimum_null") {
        val t = buildTree(42L, 10, 5, 15)
        expect(t.predecessor(5)).toBeNull()
        Verdict.PASS
    }

    suite.add("treap/successor_typical") {
        val t = buildTree(42L, 10, 5, 15, 3, 7, 12, 20)
        expect(t.successor(10)).toBe(12)
        expect(t.successor(7)).toBe(10)
        expect(t.successor(12)).toBe(15)
        Verdict.PASS
    }

    suite.add("treap/successor_maximum_null") {
        val t = buildTree(42L, 10, 5, 15)
        expect(t.successor(15)).toBeNull()
        Verdict.PASS
    }

    // ─── kthSmallest ─────────────────────────────────────────────────────────

    suite.add("treap/kth_smallest_correct") {
        val t = buildTree(42L, 5, 3, 8, 1, 9, 4)
        expect(t.kthSmallest(1)).toBe(1)
        expect(t.kthSmallest(2)).toBe(3)
        expect(t.kthSmallest(3)).toBe(4)
        expect(t.kthSmallest(4)).toBe(5)
        expect(t.kthSmallest(5)).toBe(8)
        expect(t.kthSmallest(6)).toBe(9)
        Verdict.PASS
    }

    suite.add("treap/kth_smallest_out_of_range_throws") {
        val t = buildTree(42L, 1, 2, 3)
        expectThrown { t.kthSmallest(0) }.toThrow<IllegalArgumentException>()
        expectThrown { t.kthSmallest(4) }.toThrow<IllegalArgumentException>()
        Verdict.PASS
    }

    // ─── toSortedList ────────────────────────────────────────────────────────

    suite.add("treap/to_sorted_list_empty") {
        expect(Treap.withSeed(0L).toSortedList().isEmpty()).toBeTrue()
        Verdict.PASS
    }

    suite.add("treap/to_sorted_list_always_sorted") {
        val t = buildTree(42L, 7, 2, 11, 5, 3, 9, 1, 8)
        expect(t.toSortedList()).toEqual(listOf(1, 2, 3, 5, 7, 8, 9, 11))
        Verdict.PASS
    }

    // ─── Split ───────────────────────────────────────────────────────────────

    suite.add("treap/split_correct_partition") {
        val t = buildTree(42L, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10)
        val (left, right) = t.split(5)
        for (k in left.toSortedList()) check(k <= 5, "left has key $k > 5")
        for (k in right.toSortedList()) check(k > 5, "right has key $k <= 5")
        expect(left.size).toBe(5)
        expect(right.size).toBe(5)
        Verdict.PASS
    }

    suite.add("treap/split_at_min_left_empty") {
        val t = buildTree(42L, 3, 5, 7)
        val (left, right) = t.split(2)
        expect(left.root).toBeNull()
        expect(right.root).toBeNotNull()
        Verdict.PASS
    }

    suite.add("treap/split_at_max_right_empty") {
        val t = buildTree(42L, 3, 5, 7)
        val (left, right) = t.split(7)
        expect(left.root).toBeNotNull()
        expect(right.root).toBeNull()
        Verdict.PASS
    }

    // ─── mergeTreaps ─────────────────────────────────────────────────────────

    suite.add("treap/merge_treaps_reconstructs_original") {
        val original = buildTree(42L, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10)
        val (left, right) = original.split(5)
        val merged = mergeTreaps(left, right)
        expect(merged.isValidTreap()).toBeTrue()
        expect(merged.size).toBe(10)
        expect(merged.toSortedList()).toEqual((1..10).toList())
        Verdict.PASS
    }

    suite.add("treap/merge_treaps_with_empty_left") {
        val left = Treap.withSeed(1L)
        val right = buildTree(42L, 1, 2, 3)
        val merged = mergeTreaps(left, right)
        expect(merged.isValidTreap()).toBeTrue()
        expect(merged.size).toBe(3)
        Verdict.PASS
    }

    suite.add("treap/merge_treaps_with_empty_right") {
        val left = buildTree(42L, 1, 2, 3)
        val right = Treap.withSeed(1L)
        val merged = mergeTreaps(left, right)
        expect(merged.isValidTreap()).toBeTrue()
        expect(merged.size).toBe(3)
        Verdict.PASS
    }

    // ─── Delete ──────────────────────────────────────────────────────────────

    suite.add("treap/delete_absent_key_unchanged") {
        val t = buildTree(42L, 5, 3, 7)
        val t2 = t.delete(99)
        expect(t2.isValidTreap()).toBeTrue()
        expect(t2.size).toBe(3)
        Verdict.PASS
    }

    suite.add("treap/delete_single_element_becomes_empty") {
        val t = buildTree(42L, 42).delete(42)
        expect(t.isValidTreap()).toBeTrue()
        expect(t.isEmpty).toBeTrue()
        Verdict.PASS
    }

    suite.add("treap/delete_leaf_key") {
        val t = buildTree(42L, 5, 3, 7).delete(3)
        expect(t.isValidTreap()).toBeTrue()
        expect(t.size).toBe(2)
        expect(t.contains(3)).toBeFalse()
        expect(t.contains(5)).toBeTrue()
        expect(t.contains(7)).toBeTrue()
        Verdict.PASS
    }

    suite.add("treap/delete_root_key") {
        val t = Treap.withSeed(0L)
            .insertWithPriority(5, 0.9)
            .insertWithPriority(3, 0.5)
            .insertWithPriority(7, 0.6)
        val t2 = t.delete(5)
        expect(t2.isValidTreap()).toBeTrue()
        expect(t2.size).toBe(2)
        expect(t2.contains(5)).toBeFalse()
        Verdict.PASS
    }

    suite.add("treap/delete_all_elements_preserves_invariant") {
        val values = intArrayOf(10, 5, 15, 3, 7, 12, 20)
        var t = buildTree(42L, *values)
        for (v in values) {
            t = t.delete(v)
            check(t.isValidTreap(), "invariant failed after deleting $v")
        }
        expect(t.isEmpty).toBeTrue()
        Verdict.PASS
    }

    suite.add("treap/delete_min_element_repeatedly") {
        var t = buildTree(42L, 1, 2, 3, 4, 5)
        for (i in 1..5) {
            t = t.delete(i)
            check(t.isValidTreap(), "invariant failed after deleting $i")
            expect(t.contains(i)).toBeFalse()
        }
        Verdict.PASS
    }

    suite.add("treap/delete_max_element_repeatedly") {
        var t = buildTree(42L, 1, 2, 3, 4, 5)
        for (i in 5 downTo 1) {
            t = t.delete(i)
            check(t.isValidTreap(), "invariant failed after deleting $i")
            expect(t.contains(i)).toBeFalse()
        }
        Verdict.PASS
    }

    // ─── Round-trip ──────────────────────────────────────────────────────────

    suite.add("treap/insert_then_delete_round_trip") {
        val values = intArrayOf(50, 25, 75, 10, 30, 60, 90, 5, 15, 27, 35)
        var t = buildTree(42L, *values)
        values.forEach { expect(t.contains(it)).toBeTrue() }
        for (i in values.indices.reversed()) {
            t = t.delete(values[i])
            expect(t.isValidTreap()).toBeTrue()
        }
        expect(t.isEmpty).toBeTrue()
        Verdict.PASS
    }

    // ─── Immutability ────────────────────────────────────────────────────────

    suite.add("treap/immutability_old_treap_unchanged") {
        val original = buildTree(42L, 5, 3, 7)
        val modified = original.insert(1).insert(9)
        expect(original.size).toBe(3)
        expect(original.contains(1)).toBeFalse()
        expect(original.contains(9)).toBeFalse()
        expect(modified.size).toBe(5)
        expect(modified.isValidTreap()).toBeTrue()
        Verdict.PASS
    }

    // ─── Random stress ───────────────────────────────────────────────────────

    suite.add("treap/random_inserts_always_valid") {
        val javaRng = java.util.Random(42L)
        var t = Treap.withSeed(99L)
        repeat(200) { i ->
            val v = javaRng.nextInt(100)
            t = t.insert(v)
            check(t.isValidTreap(), "invariant failed on insert $i (v=$v)")
        }
        Verdict.PASS
    }

    suite.add("treap/random_deletes_after_inserts_always_valid") {
        val javaRng = java.util.Random(7L)
        val inserted = mutableListOf<Int>()
        var t = Treap.withSeed(55L)

        repeat(100) {
            val v = javaRng.nextInt(50)
            t = t.insert(v)
            if (!inserted.contains(v)) inserted.add(v)
        }
        expect(t.isValidTreap()).toBeTrue()

        inserted.shuffle(javaRng)
        for (v in inserted) {
            t = t.delete(v)
            check(t.isValidTreap(), "invariant failed after deleting $v")
        }
        expect(t.isEmpty).toBeTrue()
        Verdict.PASS
    }
}
