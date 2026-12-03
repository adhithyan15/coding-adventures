package com.codingadventures.bst

import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect

private fun populated(): BinarySearchTree<Int> {
    val t = BinarySearchTree<Int>()
    listOf(5, 1, 8, 3, 7).forEach { t.insert(it) }
    return t
}

fun registerMutableBstTests(suite: Suite) {
    // -------------------------------------------------------------------------
    // Construction
    // -------------------------------------------------------------------------

    suite.add("mutable/construction/empty-tree") {
        val t = BinarySearchTree<Int>()
        expect(t.size).toBe(0)
        expect(t.height()).toBe(-1)
        expect(t.isEmpty).toBeTrue()
        Verdict.Pass
    }
    suite.add("mutable/construction/single-insert") {
        val t = BinarySearchTree<Int>()
        t.insert(42)
        expect(t.size).toBe(1)
        expect(t.height()).toBe(0)
        expect(t.isEmpty).toBeFalse()
        Verdict.Pass
    }
    suite.add("mutable/construction/from-sorted-list-balanced") {
        val t = BinarySearchTree.fromSortedList(listOf(1, 2, 3, 4, 5, 6, 7))
        expect(t.toSortedList()).toEqual(listOf(1, 2, 3, 4, 5, 6, 7))
        expect(t.height()).toBe(2)
        expect(t.size).toBe(7)
        expect(t.isValid()).toBeTrue()
        Verdict.Pass
    }
    suite.add("mutable/construction/from-sorted-list-empty") {
        val t = BinarySearchTree.fromSortedList(emptyList<Int>())
        expect(t.size).toBe(0)
        expect(t.isEmpty).toBeTrue()
        Verdict.Pass
    }

    // -------------------------------------------------------------------------
    // Insert
    // -------------------------------------------------------------------------

    suite.add("mutable/insert/sorted-by-inorder") {
        val t = populated()
        expect(t.toSortedList()).toEqual(listOf(1, 3, 5, 7, 8))
        expect(t.size).toBe(5)
        Verdict.Pass
    }
    suite.add("mutable/insert/duplicate-is-noop") {
        val t = populated()
        t.insert(5)
        expect(t.size).toBe(5)
        expect(t.toSortedList()).toEqual(listOf(1, 3, 5, 7, 8))
        Verdict.Pass
    }

    // -------------------------------------------------------------------------
    // Search / contains
    // -------------------------------------------------------------------------

    suite.add("mutable/search/finds-existing") {
        val t = populated()
        expect(t.search(7)).toBeNotNull()
        expect(t.search(7)?.value).toBe(7)
        Verdict.Pass
    }
    suite.add("mutable/search/returns-null-missing") {
        expect(populated().search(42)).toBeNull()
        Verdict.Pass
    }
    suite.add("mutable/contains/true-for-present") {
        val t = populated()
        expect(t.contains(1)).toBeTrue()
        expect(t.contains(5)).toBeTrue()
        expect(t.contains(8)).toBeTrue()
        Verdict.Pass
    }
    suite.add("mutable/contains/false-for-absent") {
        val t = populated()
        expect(t.contains(0)).toBeFalse()
        expect(t.contains(6)).toBeFalse()
        expect(t.contains(100)).toBeFalse()
        Verdict.Pass
    }

    // -------------------------------------------------------------------------
    // Delete
    // -------------------------------------------------------------------------

    suite.add("mutable/delete/leaf") {
        val t = populated()
        t.delete(1)
        expect(t.contains(1)).toBeFalse()
        expect(t.size).toBe(4)
        expect(t.isValid()).toBeTrue()
        expect(t.toSortedList()).toEqual(listOf(3, 5, 7, 8))
        Verdict.Pass
    }
    suite.add("mutable/delete/one-child") {
        val t = BinarySearchTree<Int>()
        listOf(5, 3, 1).forEach { t.insert(it) }
        t.delete(3)
        expect(t.contains(3)).toBeFalse()
        expect(t.contains(1)).toBeTrue()
        expect(t.isValid()).toBeTrue()
        Verdict.Pass
    }
    suite.add("mutable/delete/two-children-successor") {
        val t = populated()
        t.delete(5)
        expect(t.contains(5)).toBeFalse()
        expect(t.size).toBe(4)
        expect(t.isValid()).toBeTrue()
        expect(t.toSortedList()).toEqual(listOf(1, 3, 7, 8))
        Verdict.Pass
    }
    suite.add("mutable/delete/absent-noop") {
        val t = populated()
        t.delete(99)
        expect(t.size).toBe(5)
        expect(t.isValid()).toBeTrue()
        Verdict.Pass
    }
    suite.add("mutable/delete/all-elements") {
        val t = populated()
        listOf(1, 3, 5, 7, 8).forEach { t.delete(it) }
        expect(t.size).toBe(0)
        expect(t.isEmpty).toBeTrue()
        expect(t.search(5)).toBeNull()
        Verdict.Pass
    }

    // -------------------------------------------------------------------------
    // Min / Max
    // -------------------------------------------------------------------------

    suite.add("mutable/min-max/min-value") {
        expect(populated().minValue()).toBe(1)
        Verdict.Pass
    }
    suite.add("mutable/min-max/max-value") {
        expect(populated().maxValue()).toBe(8)
        Verdict.Pass
    }
    suite.add("mutable/min-max/min-empty-null") {
        expect(BinarySearchTree<Int>().minValue()).toBeNull()
        Verdict.Pass
    }
    suite.add("mutable/min-max/max-empty-null") {
        expect(BinarySearchTree<Int>().maxValue()).toBeNull()
        Verdict.Pass
    }

    // -------------------------------------------------------------------------
    // Predecessor / Successor
    // -------------------------------------------------------------------------

    suite.add("mutable/pred-succ/predecessor") {
        val t = populated()
        expect(t.predecessor(5)).toBe(3)
        expect(t.predecessor(8)).toBe(7)
        expect(t.predecessor(3)).toBe(1)
        Verdict.Pass
    }
    suite.add("mutable/pred-succ/predecessor-of-min-null") {
        expect(populated().predecessor(1)).toBeNull()
        Verdict.Pass
    }
    suite.add("mutable/pred-succ/successor") {
        val t = populated()
        expect(t.successor(5)).toBe(7)
        expect(t.successor(1)).toBe(3)
        Verdict.Pass
    }
    suite.add("mutable/pred-succ/successor-of-max-null") {
        expect(populated().successor(8)).toBeNull()
        Verdict.Pass
    }
    suite.add("mutable/pred-succ/absent-value") {
        val t = populated()
        expect(t.predecessor(4)).toBe(3)
        expect(t.successor(4)).toBe(5)
        Verdict.Pass
    }

    // -------------------------------------------------------------------------
    // Order statistics: kthSmallest
    // -------------------------------------------------------------------------

    suite.add("mutable/kth-smallest/valid-ranks") {
        val t = populated()
        expect(t.kthSmallest(1)).toBe(1)
        expect(t.kthSmallest(2)).toBe(3)
        expect(t.kthSmallest(3)).toBe(5)
        expect(t.kthSmallest(4)).toBe(7)
        expect(t.kthSmallest(5)).toBe(8)
        Verdict.Pass
    }
    suite.add("mutable/kth-smallest/out-of-range-null") {
        val t = populated()
        expect(t.kthSmallest(0)).toBeNull()
        expect(t.kthSmallest(6)).toBeNull()
        expect(t.kthSmallest(-1)).toBeNull()
        Verdict.Pass
    }
    suite.add("mutable/kth-smallest/empty-null") {
        expect(BinarySearchTree<Int>().kthSmallest(1)).toBeNull()
        Verdict.Pass
    }

    // -------------------------------------------------------------------------
    // Order statistics: rank
    // -------------------------------------------------------------------------

    suite.add("mutable/rank/present-values") {
        val t = populated()
        expect(t.rank(1)).toBe(0)
        expect(t.rank(3)).toBe(1)
        expect(t.rank(5)).toBe(2)
        expect(t.rank(7)).toBe(3)
        expect(t.rank(8)).toBe(4)
        Verdict.Pass
    }
    suite.add("mutable/rank/absent-values") {
        val t = populated()
        expect(t.rank(4)).toBe(2)
        expect(t.rank(0)).toBe(0)
        expect(t.rank(9)).toBe(5)
        Verdict.Pass
    }

    // -------------------------------------------------------------------------
    // Validation
    // -------------------------------------------------------------------------

    suite.add("mutable/validation/valid-tree") {
        expect(populated().isValid()).toBeTrue()
        Verdict.Pass
    }
    suite.add("mutable/validation/empty-tree") {
        expect(BinarySearchTree<Int>().isValid()).toBeTrue()
        Verdict.Pass
    }
    suite.add("mutable/validation/bst-violation") {
        val bad = BinarySearchTree<Int>()
        bad.root = bad.Node(5)
        bad.root!!.left = bad.Node(6).also { it.size = 1 }
        bad.root!!.size = 2
        expect(bad.isValid()).toBeFalse()
        Verdict.Pass
    }
    suite.add("mutable/validation/size-violation") {
        val bad = BinarySearchTree<Int>()
        bad.root = bad.Node(5)
        bad.root!!.left = bad.Node(3).also { it.size = 1 }
        bad.root!!.size = 99
        expect(bad.isValid()).toBeFalse()
        Verdict.Pass
    }

    // -------------------------------------------------------------------------
    // Height
    // -------------------------------------------------------------------------

    suite.add("mutable/height/single-node") {
        val t = BinarySearchTree<Int>()
        t.insert(1)
        expect(t.height()).toBe(0)
        Verdict.Pass
    }
    suite.add("mutable/height/balanced-tree") {
        val t = BinarySearchTree.fromSortedList(listOf(1, 2, 3, 4, 5, 6, 7))
        expect(t.height()).toBe(2)
        Verdict.Pass
    }

    // -------------------------------------------------------------------------
    // toString
    // -------------------------------------------------------------------------

    suite.add("mutable/to-string/shows-root-and-size") {
        val empty = BinarySearchTree<Int>()
        expect(empty.toString()).toBe("BinarySearchTree(root=null, size=0)")

        val t = BinarySearchTree<Int>()
        t.insert(5)
        expect(t.toString()).toBe("BinarySearchTree(root=5, size=1)")
        Verdict.Pass
    }

    // -------------------------------------------------------------------------
    // Stress test
    // -------------------------------------------------------------------------

    suite.add("mutable/stress/thousand-elements") {
        val t = BinarySearchTree<Int>()
        (1..1000).forEach { t.insert(it) }
        expect(t.size).toBe(1000)

        (1..1000 step 2).forEach { t.delete(it) }
        expect(t.size).toBe(500)
        expect(t.isValid()).toBeTrue()

        val sorted = t.toSortedList()
        expect(sorted.size).toBe(500)
        sorted.forEachIndexed { i, v ->
            expect(v).toBe(2 * (i + 1))
        }
        Verdict.Pass
    }
    suite.add("mutable/stress/random-insert-order-statistics") {
        val t = BinarySearchTree<Int>()
        listOf(7, 2, 9, 1, 4, 8, 3).forEach { t.insert(it) }
        expect(t.isValid()).toBeTrue()
        expect(t.toSortedList()).toEqual(listOf(1, 2, 3, 4, 7, 8, 9))
        expect(t.kthSmallest(1)).toBe(1)
        expect(t.kthSmallest(7)).toBe(9)
        expect(t.rank(4)).toBe(3)
        Verdict.Pass
    }

    // -------------------------------------------------------------------------
    // String keys
    // -------------------------------------------------------------------------

    suite.add("mutable/string-keys/basic") {
        val t = BinarySearchTree<String>()
        listOf("banana", "apple", "cherry").forEach { t.insert(it) }
        expect(t.toSortedList()).toEqual(listOf("apple", "banana", "cherry"))
        expect(t.contains("apple")).toBeTrue()
        expect(t.minValue()).toBe("apple")
        expect(t.maxValue()).toBe("cherry")
        Verdict.Pass
    }
}
