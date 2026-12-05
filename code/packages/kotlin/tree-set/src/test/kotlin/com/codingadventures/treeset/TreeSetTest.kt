package com.codingadventures.treeset

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

/**
 * Comprehensive tests for [TreeSet].
 *
 * Test organisation:
 * 1. Construction
 * 2. add / remove / contains
 * 3. min / max / first / last
 * 4. predecessor / successor
 * 5. rank / byRank / kthSmallest
 * 6. range
 * 7. toList / toSortedArray
 * 8. Set algebra: union, intersection, difference, symmetricDifference
 * 9. Predicates: isSubset, isSuperset, isDisjoint
 * 10. equals / hashCode
 * 11. Iteration order
 * 12. Stress test
 */
fun main(args: Array<String>) {
    val suite = Suite()
    registerTreeSetTests(suite)
    exitProcess(L0Runner.runMain(suite, args))
}

internal fun registerTreeSetTests(suite: Suite) {
    // =========================================================================
    // 1. Construction
    // =========================================================================

    suite.add("tree_set/empty_constructor") {
        val s = TreeSet<Int>()
        expect(s.size).toBe(0)
        expect(s.isEmpty).toBeTrue()
        Verdict.PASS
    }

    suite.add("tree_set/iterable_constructor") {
        val s = TreeSet(listOf(3, 1, 4, 1, 5, 9, 2, 6))
        expect(s.size).toBe(7) // 1 duplicate collapsed
        expect(s.contains(3)).toBeTrue()
        expect(s.contains(9)).toBeTrue()
        Verdict.PASS
    }

    suite.add("tree_set/factory_of") {
        val s = TreeSet.of(5, 3, 7)
        expect(s.size).toBe(3)
        expect(s.contains(5)).toBeTrue()
        Verdict.PASS
    }

    // =========================================================================
    // 2. add / remove / contains
    // =========================================================================

    suite.add("tree_set/add_basic") {
        val s = TreeSet<String>()
        s.add("apple").add("banana").add("apple")
        expect(s.size).toBe(2)
        expect(s.contains("apple")).toBeTrue()
        expect(s.contains("banana")).toBeTrue()
        Verdict.PASS
    }

    suite.add("tree_set/remove_present") {
        val s = TreeSet(listOf(1, 2, 3))
        expect(s.remove(2)).toBeTrue()
        expect(s.contains(2)).toBeFalse()
        expect(s.size).toBe(2)
        Verdict.PASS
    }

    suite.add("tree_set/remove_absent") {
        val s = TreeSet(listOf(1, 2, 3))
        expect(s.remove(99)).toBeFalse()
        expect(s.size).toBe(3)
        Verdict.PASS
    }

    suite.add("tree_set/delete_discard_aliases") {
        val s = TreeSet(listOf(10, 20))
        expect(s.delete(10)).toBeTrue()
        expect(s.discard(99)).toBeFalse()
        expect(s.size).toBe(1)
        Verdict.PASS
    }

    // =========================================================================
    // 3. min / max / first / last
    // =========================================================================

    suite.add("tree_set/min_max_empty") {
        val s = TreeSet<Int>()
        expect(s.min()).toBeNull()
        expect(s.max()).toBeNull()
        Verdict.PASS
    }

    suite.add("tree_set/min_max_basic") {
        val s = TreeSet(listOf(5, 3, 8, 1, 9))
        expect(s.min()).toBe(1)
        expect(s.max()).toBe(9)
        expect(s.first()).toBe(1)
        expect(s.last()).toBe(9)
        Verdict.PASS
    }

    // =========================================================================
    // 4. predecessor / successor
    // =========================================================================

    suite.add("tree_set/predecessor_of_min") {
        val s = TreeSet(listOf(1, 3, 5))
        expect(s.predecessor(1)).toBeNull()
        Verdict.PASS
    }

    suite.add("tree_set/predecessor_basic") {
        val s = TreeSet(listOf(10, 20, 30, 40))
        expect(s.predecessor(20)).toBe(10)
        expect(s.predecessor(25)).toBe(20) // 25 not in set
        expect(s.predecessor(40)).toBe(30)
        Verdict.PASS
    }

    suite.add("tree_set/successor_of_max") {
        val s = TreeSet(listOf(1, 3, 5))
        expect(s.successor(5)).toBeNull()
        Verdict.PASS
    }

    suite.add("tree_set/successor_basic") {
        val s = TreeSet(listOf(10, 20, 30, 40))
        expect(s.successor(20)).toBe(30)
        expect(s.successor(25)).toBe(30) // 25 not in set
        expect(s.successor(40)).toBeNull()
        Verdict.PASS
    }

    // =========================================================================
    // 5. rank / byRank / kthSmallest
    // =========================================================================

    suite.add("tree_set/rank_basic") {
        val s = TreeSet(listOf(10, 20, 30, 40, 50))
        expect(s.rank(10)).toBe(0)
        expect(s.rank(20)).toBe(1)
        expect(s.rank(30)).toBe(2)
        expect(s.rank(50)).toBe(4)
        Verdict.PASS
    }

    suite.add("tree_set/rank_absent") {
        val s = TreeSet(listOf(10, 20, 30))
        expect(s.rank(15)).toBe(1)
        expect(s.rank(5)).toBe(0)
        expect(s.rank(35)).toBe(3)
        Verdict.PASS
    }

    suite.add("tree_set/by_rank_basic") {
        val s = TreeSet(listOf(5, 3, 7, 1))
        expect(s.byRank(0)).toBe(1)
        expect(s.byRank(1)).toBe(3)
        expect(s.byRank(2)).toBe(5)
        expect(s.byRank(3)).toBe(7)
        Verdict.PASS
    }

    suite.add("tree_set/by_rank_out_of_range") {
        val s = TreeSet(listOf(1, 2, 3))
        expect(s.byRank(-1)).toBeNull()
        expect(s.byRank(3)).toBeNull()
        Verdict.PASS
    }

    suite.add("tree_set/kth_smallest_basic") {
        val s = TreeSet(listOf(5, 3, 7, 1))
        expect(s.kthSmallest(1)).toBe(1)
        expect(s.kthSmallest(2)).toBe(3)
        expect(s.kthSmallest(3)).toBe(5)
        expect(s.kthSmallest(4)).toBe(7)
        expect(s.kthSmallest(0)).toBeNull()
        expect(s.kthSmallest(5)).toBeNull()
        Verdict.PASS
    }

    // =========================================================================
    // 6. range
    // =========================================================================

    suite.add("tree_set/range_inclusive") {
        val s = TreeSet((1..10).toList())
        expect(s.range(3, 7)).toEqual(listOf(3, 4, 5, 6, 7))
        Verdict.PASS
    }

    suite.add("tree_set/range_single_element") {
        val s = TreeSet(listOf(10, 20, 30))
        expect(s.range(20, 20)).toEqual(listOf(20))
        Verdict.PASS
    }

    suite.add("tree_set/range_miss") {
        val s = TreeSet(listOf(1, 2, 3))
        expect(s.range(5, 10).isEmpty()).toBeTrue()
        Verdict.PASS
    }

    suite.add("tree_set/range_exclusive") {
        val s = TreeSet(listOf(1, 2, 3, 4, 5))
        expect(s.range(1, 5, inclusive = false)).toEqual(listOf(2, 3, 4))
        Verdict.PASS
    }

    // =========================================================================
    // 7. toList / toSortedArray
    // =========================================================================

    suite.add("tree_set/to_list_sorted") {
        val s = TreeSet(listOf(5, 3, 7, 1, 4, 6, 8))
        expect(s.toList()).toEqual(listOf(1, 3, 4, 5, 6, 7, 8))
        expect(s.toSortedArray()).toEqual(s.toList())
        Verdict.PASS
    }

    // =========================================================================
    // 8. Set algebra
    // =========================================================================

    suite.add("tree_set/union") {
        val a = TreeSet(listOf(1, 3, 5))
        val b = TreeSet(listOf(2, 3, 4))
        expect(a.union(b).toList()).toEqual(listOf(1, 2, 3, 4, 5))
        Verdict.PASS
    }

    suite.add("tree_set/intersection") {
        val a = TreeSet(listOf(1, 2, 3, 4, 5))
        val b = TreeSet(listOf(3, 4, 5, 6, 7))
        expect(a.intersection(b).toList()).toEqual(listOf(3, 4, 5))
        Verdict.PASS
    }

    suite.add("tree_set/intersection_disjoint") {
        val a = TreeSet(listOf(1, 2, 3))
        val b = TreeSet(listOf(4, 5, 6))
        expect(a.intersection(b).isEmpty).toBeTrue()
        Verdict.PASS
    }

    suite.add("tree_set/difference") {
        val a = TreeSet(listOf(1, 2, 3, 4, 5))
        val b = TreeSet(listOf(3, 4, 5, 6, 7))
        expect(a.difference(b).toList()).toEqual(listOf(1, 2))
        Verdict.PASS
    }

    suite.add("tree_set/symmetric_difference") {
        val a = TreeSet(listOf(1, 2, 3, 4))
        val b = TreeSet(listOf(3, 4, 5, 6))
        expect(a.symmetricDifference(b).toList()).toEqual(listOf(1, 2, 5, 6))
        Verdict.PASS
    }

    suite.add("tree_set/algebra_does_not_mutate") {
        val a = TreeSet(listOf(1, 2, 3))
        val b = TreeSet(listOf(2, 3, 4))
        a.union(b)
        a.intersection(b)
        a.difference(b)
        a.symmetricDifference(b)
        expect(a.size).toBe(3)
        expect(b.size).toBe(3)
        Verdict.PASS
    }

    // =========================================================================
    // 9. Predicates
    // =========================================================================

    suite.add("tree_set/is_subset") {
        val sub = TreeSet(listOf(2, 3))
        val sup = TreeSet(listOf(1, 2, 3, 4))
        expect(sub.isSubset(sup)).toBeTrue()
        expect(sup.isSubset(sub)).toBeFalse()
        Verdict.PASS
    }

    suite.add("tree_set/is_superset") {
        val small = TreeSet(listOf(2, 3))
        val large = TreeSet(listOf(1, 2, 3, 4))
        expect(large.isSuperset(small)).toBeTrue()
        expect(small.isSuperset(large)).toBeFalse()
        Verdict.PASS
    }

    suite.add("tree_set/empty_is_subset") {
        val empty = TreeSet<Int>()
        val some = TreeSet(listOf(1, 2))
        expect(empty.isSubset(some)).toBeTrue()
        expect(some.isSubset(empty)).toBeFalse()
        Verdict.PASS
    }

    suite.add("tree_set/is_disjoint") {
        val a = TreeSet(listOf(1, 2, 3))
        val b = TreeSet(listOf(4, 5, 6))
        expect(a.isDisjoint(b)).toBeTrue()
        Verdict.PASS
    }

    suite.add("tree_set/is_disjoint_overlap") {
        val a = TreeSet(listOf(1, 2, 3))
        val b = TreeSet(listOf(3, 4, 5))
        expect(a.isDisjoint(b)).toBeFalse()
        Verdict.PASS
    }

    // =========================================================================
    // 10. equals / hashCode
    // =========================================================================

    suite.add("tree_set/equals_basic") {
        val a = TreeSet(listOf(1, 2, 3))
        val b = TreeSet(listOf(3, 2, 1))
        expect(a).toBe(b)
        expect(a.hashCode()).toBe(b.hashCode())
        Verdict.PASS
    }

    suite.add("tree_set/not_equal") {
        val a = TreeSet(listOf(1, 2, 3))
        val b = TreeSet(listOf(1, 2, 4))
        expect(a).not().toBe(b)
        Verdict.PASS
    }

    // =========================================================================
    // 11. Iteration order
    // =========================================================================

    suite.add("tree_set/iteration_order") {
        val s = TreeSet(listOf(5, 2, 8, 1, 9, 3))
        expect(s.toList()).toEqual(listOf(1, 2, 3, 5, 8, 9))
        Verdict.PASS
    }

    // =========================================================================
    // 12. Stress test
    // =========================================================================

    suite.add("tree_set/stress_test") {
        val our = TreeSet<Int>()
        val ref = java.util.TreeSet<Int>()
        val rng = java.util.Random(314)

        // Phase 1: 500 inserts
        repeat(500) {
            val k = rng.nextInt(300)
            our.add(k)
            ref.add(k)
        }
        expect(our.size).toBe(ref.size)
        expect(our.toList()).toEqual(ref.toList())

        // Phase 2: 200 deletes
        val keys = ref.toList().take(200)
        for (k in keys) {
            our.remove(k)
            ref.remove(k)
        }
        expect(our.size).toBe(ref.size)

        // Phase 3: 300 mixed ops
        repeat(300) {
            val k = rng.nextInt(600)
            if (rng.nextBoolean()) {
                our.add(k)
                ref.add(k)
            } else if (ref.contains(k)) {
                our.remove(k)
                ref.remove(k)
            }
        }
        expect(our.size).toBe(ref.size)
        expect(our.toList()).toEqual(ref.toList())

        // Phase 4: min/max match
        expect(our.min()).toBe(ref.first())
        expect(our.max()).toBe(ref.last())
        Verdict.PASS
    }
}
