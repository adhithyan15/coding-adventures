package com.codingadventures.binarysearchtree

import com.codingadventures.bst.registerMutableBstTests
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

private fun populated(): BinarySearchTree<Int> =
    listOf(5, 1, 8, 3, 7).fold(BinarySearchTree.empty()) { tree, value ->
        tree.insert(value)
    }

fun registerImmutableBstTests(suite: Suite) {
    suite.add("immutable/insert-search-delete") {
        val tree = populated()

        expect(tree.toSortedArray()).toEqual(listOf(1, 3, 5, 7, 8))
        expect(tree.size()).toBe(5)
        expect(tree.contains(7)).toBeTrue()
        expect(tree.search(7)?.value).toBe(7)
        expect(tree.minValue()).toBe(1)
        expect(tree.maxValue()).toBe(8)
        expect(tree.predecessor(5)).toBe(3)
        expect(tree.successor(5)).toBe(7)
        expect(tree.rank(4)).toBe(2)
        expect(tree.kthSmallest(4)).toBe(7)

        val deleted = tree.delete(5)
        expect(deleted.contains(5)).toBeFalse()
        expect(deleted.isValid()).toBeTrue()
        expect(tree.contains(5)).toBeTrue()
        Verdict.Pass
    }

    suite.add("immutable/from-sorted-array-balanced") {
        val tree = BinarySearchTree.fromSortedArray(listOf(1, 2, 3, 4, 5, 6, 7))

        expect(tree.toSortedArray()).toEqual(listOf(1, 2, 3, 4, 5, 6, 7))
        expect(tree.height()).toBe(2)
        expect(tree.size()).toBe(7)
        expect(tree.isValid()).toBeTrue()
        expect(tree.root?.value).toBe(4)
        Verdict.Pass
    }

    suite.add("immutable/empty-tree-nulls-and-metrics") {
        val tree = BinarySearchTree.empty<Int>()

        expect(tree.search(1)).toBeNull()
        expect(tree.minValue()).toBeNull()
        expect(tree.maxValue()).toBeNull()
        expect(tree.predecessor(1)).toBeNull()
        expect(tree.successor(1)).toBeNull()
        expect(tree.kthSmallest(0)).toBeNull()
        expect(tree.kthSmallest(1)).toBeNull()
        expect(tree.rank(1)).toBe(0)
        expect(tree.height()).toBe(-1)
        expect(tree.size()).toBe(0)
        expect(tree.toString()).toBe("BinarySearchTree(root=null, size=0)")
        Verdict.Pass
    }

    suite.add("immutable/duplicates-and-single-child-delete") {
        val tree = BinarySearchTree.fromSortedArray(listOf(2, 4, 6, 8))

        expect(tree.root?.value).toBe(6)
        val duplicate = tree.insert(4)

        expect(duplicate.root?.left).toBeSameAs(tree.root?.left)
        expect(duplicate.toSortedArray()).toEqual(tree.toSortedArray())
        expect(tree.delete(2).toSortedArray()).toEqual(listOf(4, 6, 8))
        Verdict.Pass
    }

    suite.add("immutable/validation-catches-bad-ordering-and-sizes") {
        val badOrder = BinarySearchTree(BstNode(5, left = BstNode.leaf(6), size = 2))
        val badSize = BinarySearchTree(BstNode(5, left = BstNode.leaf(3), size = 99))

        expect(badOrder.isValid()).toBeFalse()
        expect(badSize.isValid()).toBeFalse()
        Verdict.Pass
    }

    suite.add("immutable/static-helpers-raw-root") {
        var root: BstNode<Int>? = null
        root = BinarySearchTree.insertNode(root, 5)
        root = BinarySearchTree.insertNode(root, 2)
        root = BinarySearchTree.insertNode(root, 9)

        expect(BinarySearchTree.searchNode(root, 5)?.value).toBe(5)
        expect(BinarySearchTree.minValue(root)).toBe(2)
        expect(BinarySearchTree.maxValue(root)).toBe(9)
        expect(BinarySearchTree.kthSmallest(root, 2)).toBe(5)
        expect(BinarySearchTree.rank(root, 5)).toBe(1)
        expect(BinarySearchTree.height(root)).toBe(1)
        expect(BinarySearchTree.isValid(root)).toBeTrue()
        expect(BinarySearchTree.toSortedArray(root)).toEqual(listOf(2, 5, 9))

        val deleted = BinarySearchTree.deleteNode(root, 2)
        expect(BinarySearchTree.toSortedArray(deleted)).toEqual(listOf(5, 9))
        expect(BinarySearchTree.deleteNode<Int>(null, 2)).toBeNull()
        Verdict.Pass
    }

    suite.add("immutable/reference-comparable-values") {
        val tree = BinarySearchTree.empty<String>()
            .insert("delta")
            .insert("alpha")
            .insert("gamma")

        expect(tree.toSortedArray()).toEqual(listOf("alpha", "delta", "gamma"))
        expect(tree.toString()).toBe("BinarySearchTree(root=delta, size=3)")
        expect(tree.successor("delta")).toBe("gamma")
        expect(tree.predecessor("alpha")).toBeNull()
        Verdict.Pass
    }
}

fun buildSuite(): Suite = Suite().apply {
    registerImmutableBstTests(this)
    registerMutableBstTests(this)
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
