package com.codingadventures.avltree

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

fun buildSuite(): Suite {
    val suite = Suite()

    suite.add("avl-tree/rotations-rebalance") {
        var tree = AvlTree.fromValues(listOf(10, 20, 30))

        expect(tree.toSortedArray()).toEqual(listOf(10, 20, 30))
        expect(tree.root?.value).toBe(20)
        expect(tree.isValidBst()).toBeTrue()
        expect(tree.isValidAvl()).toBeTrue()
        expect(tree.height()).toBe(1)
        expect(tree.size()).toBe(3)
        expect(tree.balanceFactor(tree.root)).toBe(0)

        tree = AvlTree.fromValues(listOf(30, 20, 10))
        expect(tree.root?.value).toBe(20)
        expect(tree.isValidAvl()).toBeTrue()
        Verdict.Pass
    }

    suite.add("avl-tree/search-and-order-statistics") {
        val tree = AvlTree.fromValues(listOf(40, 20, 60, 10, 30, 50, 70))

        expect(tree.search(20)?.value).toBe(20)
        expect(tree.contains(50)).toBeTrue()
        expect(tree.minValue()).toBe(10)
        expect(tree.maxValue()).toBe(70)
        expect(tree.predecessor(40)).toBe(30)
        expect(tree.successor(40)).toBe(50)
        expect(tree.kthSmallest(4)).toBe(40)
        expect(tree.rank(35)).toBe(3)

        val deleted = tree.delete(20)
        expect(deleted.contains(20)).toBeFalse()
        expect(deleted.isValidAvl()).toBeTrue()
        expect(tree.contains(20)).toBeTrue()
        Verdict.Pass
    }

    suite.add("avl-tree/empty-tree-and-duplicates") {
        val empty = AvlTree.empty<Int>()

        expect(empty.search(1)).toBeNull()
        expect(empty.minValue()).toBeNull()
        expect(empty.maxValue()).toBeNull()
        expect(empty.predecessor(1)).toBeNull()
        expect(empty.successor(1)).toBeNull()
        expect(empty.kthSmallest(0)).toBeNull()
        expect(empty.rank(1)).toBe(0)
        expect(empty.balanceFactor(null)).toBe(0)
        expect(empty.height()).toBe(-1)
        expect(empty.size()).toBe(0)
        expect(empty.toString()).toBe("AvlTree(root=null, size=0, height=-1)")

        val tree = AvlTree.fromValues(listOf(30, 20, 40, 10, 25, 35, 50))
        val duplicate = tree.insert(25)
        expect(duplicate.toSortedArray()).toEqual(tree.toSortedArray())
        expect(tree.delete(999).toSortedArray()).toEqual(tree.toSortedArray())
        Verdict.Pass
    }

    suite.add("avl-tree/double-rotations-and-validation-failures") {
        val leftRight = AvlTree.fromValues(listOf(30, 10, 20))
        val rightLeft = AvlTree.fromValues(listOf(10, 30, 20))

        expect(leftRight.root?.value).toBe(20)
        expect(rightLeft.root?.value).toBe(20)
        expect(leftRight.isValidAvl()).toBeTrue()
        expect(rightLeft.isValidAvl()).toBeTrue()

        val badOrder = AvlTree(AvlNode(5, left = AvlNode.leaf(6), height = 1, size = 2))
        val badRightOrder = AvlTree(AvlNode(5, right = AvlNode.leaf(4), height = 1, size = 2))
        val badHeight = AvlTree(AvlNode(5, left = AvlNode.leaf(3), height = 99, size = 2))

        expect(badOrder.isValidBst()).toBeFalse()
        expect(badOrder.isValidAvl()).toBeFalse()
        expect(badRightOrder.isValidBst()).toBeFalse()
        expect(badRightOrder.isValidAvl()).toBeFalse()
        expect(badHeight.isValidAvl()).toBeFalse()
        Verdict.Pass
    }

    suite.add("avl-tree/delete-nested-successor-and-static-helpers") {
        val tree = AvlTree.fromValues(listOf(5, 3, 8, 7, 9, 6))

        val deleted = tree.delete(5)
        expect(deleted.toSortedArray()).toEqual(listOf(3, 6, 7, 8, 9))
        expect(deleted.isValidAvl()).toBeTrue()
        expect(tree.kthSmallest(1)).toBe(3)
        expect(tree.kthSmallest(6)).toBe(9)
        expect(tree.rank(5)).toBe(1)

        var root: AvlNode<Int>? = null
        root = AvlTree.insertNode(root, 2)
        root = AvlTree.insertNode(root, 1)
        root = AvlTree.insertNode(root, 3)

        expect(AvlTree.searchNode(root, 2)?.value).toBe(2)
        expect(AvlTree.minValue(root)).toBe(1)
        expect(AvlTree.maxValue(root)).toBe(3)
        expect(AvlTree.kthSmallest(root, 2)).toBe(2)
        expect(AvlTree.rank(root, 2)).toBe(1)
        expect(AvlTree.balanceFactorNode(root)).toBe(0)
        expect(AvlTree.isValidBst(root)).toBeTrue()
        expect(AvlTree.isValidAvl(root)).toBeTrue()
        expect(AvlTree.toSortedArray(root)).toEqual(listOf(1, 2, 3))
        expect(AvlTree.toSortedArray(AvlTree.deleteNode(root, 1))).toEqual(listOf(2, 3))
        expect(AvlTree.deleteNode<Int>(null, 1)).toBeNull()
        Verdict.Pass
    }

    suite.add("avl-tree/reference-comparable-values") {
        val tree = AvlTree.fromValues(listOf("delta", "alpha", "gamma"))

        expect(tree.toSortedArray()).toEqual(listOf("alpha", "delta", "gamma"))
        expect(tree.toString()).toBe("AvlTree(root=delta, size=3, height=1)")
        expect(tree.successor("delta")).toBe("gamma")
        expect(tree.predecessor("alpha")).toBeNull()
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
