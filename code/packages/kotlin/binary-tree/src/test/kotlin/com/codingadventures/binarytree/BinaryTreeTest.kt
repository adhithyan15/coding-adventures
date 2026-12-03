package com.codingadventures.binarytree

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

private fun sample(): BinaryTree<Int> =
    BinaryTree.fromLevelOrder(listOf(1, 2, 3, 4, 5, null, 6))

private fun perfect(): BinaryTree<Int> =
    BinaryTree.fromLevelOrder(listOf(1, 2, 3, 4, 5, 6, 7))

fun buildSuite(): Suite {
    val suite = Suite()

    // -------------------------------------------------------------------------
    // Construction
    // -------------------------------------------------------------------------

    suite.add("construction/empty-tree") {
        val t = BinaryTree<Int>()
        expect(t.size).toBe(0)
        expect(t.height()).toBe(-1)
        expect(t.isEmpty).toBeTrue()
        Verdict.Pass
    }
    suite.add("construction/single-node-tree") {
        val t = BinaryTree.fromLevelOrder(listOf(42))
        expect(t.size).toBe(1)
        expect(t.height()).toBe(0)
        expect(t.isEmpty).toBeFalse()
        expect(t.root?.value).toBe(42)
        Verdict.Pass
    }
    suite.add("construction/from-level-order-builds-correct-tree") {
        val t = sample()
        expect(t.size).toBe(6)
        expect(t.height()).toBe(2)
        expect(t.root?.value).toBe(1)
        expect(t.root?.left?.value).toBe(2)
        expect(t.root?.right?.value).toBe(3)
        expect(t.root?.right?.left).toBeNull()
        expect(t.root?.right?.right?.value).toBe(6)
        Verdict.Pass
    }
    suite.add("construction/from-level-order-null-values") {
        val t = BinaryTree.fromLevelOrder(listOf(1, null, 3))
        expect(t.root?.left).toBeNull()
        expect(t.root?.right?.value).toBe(3)
        Verdict.Pass
    }
    suite.add("construction/from-level-order-empty-list") {
        val t = BinaryTree.fromLevelOrder<Int>(emptyList())
        expect(t.isEmpty).toBeTrue()
        Verdict.Pass
    }

    // -------------------------------------------------------------------------
    // find / leftChild / rightChild
    // -------------------------------------------------------------------------

    suite.add("find/existing-node") {
        val node = sample().find(4)
        expect(node).toBeNotNull()
        expect(node!!.value).toBe(4)
        Verdict.Pass
    }
    suite.add("find/absent-value") {
        expect(sample().find(99)).toBeNull()
        Verdict.Pass
    }
    suite.add("find/empty-tree") {
        expect(BinaryTree<Int>().find(1)).toBeNull()
        Verdict.Pass
    }
    suite.add("left-child/correct-child") {
        val t = sample()
        expect(t.leftChild(2)?.value).toBe(4)
        expect(t.leftChild(4)).toBeNull()
        Verdict.Pass
    }
    suite.add("right-child/correct-child") {
        val t = sample()
        expect(t.rightChild(2)?.value).toBe(5)
        expect(t.rightChild(3)?.value).toBe(6)
        Verdict.Pass
    }
    suite.add("left-child/absent-value") {
        expect(sample().leftChild(99)).toBeNull()
        Verdict.Pass
    }

    // -------------------------------------------------------------------------
    // isFull
    // -------------------------------------------------------------------------

    suite.add("is-full/full-tree") {
        expect(BinaryTree.fromLevelOrder(listOf(1, 2, 3, 4, 5, 6, 7)).isFull()).toBeTrue()
        Verdict.Pass
    }
    suite.add("is-full/one-child-false") {
        expect(sample().isFull()).toBeFalse()
        Verdict.Pass
    }
    suite.add("is-full/single-node") {
        expect(BinaryTree.fromLevelOrder(listOf(1)).isFull()).toBeTrue()
        Verdict.Pass
    }
    suite.add("is-full/empty-tree") {
        expect(BinaryTree<Int>().isFull()).toBeTrue()
        Verdict.Pass
    }
    suite.add("is-full/both-children") {
        expect(BinaryTree.fromLevelOrder(listOf(1, 2, 3)).isFull()).toBeTrue()
        Verdict.Pass
    }

    // -------------------------------------------------------------------------
    // isComplete
    // -------------------------------------------------------------------------

    suite.add("is-complete/complete-tree") {
        expect(BinaryTree.fromLevelOrder(listOf(1, 2, 3, 4, 5, 6)).isComplete()).toBeTrue()
        Verdict.Pass
    }
    suite.add("is-complete/non-complete-false") {
        expect(sample().isComplete()).toBeFalse()
        Verdict.Pass
    }
    suite.add("is-complete/single-node") {
        expect(BinaryTree.fromLevelOrder(listOf(1)).isComplete()).toBeTrue()
        Verdict.Pass
    }
    suite.add("is-complete/empty-tree") {
        expect(BinaryTree<Int>().isComplete()).toBeTrue()
        Verdict.Pass
    }
    suite.add("is-complete/perfect-tree") {
        expect(perfect().isComplete()).toBeTrue()
        Verdict.Pass
    }

    // -------------------------------------------------------------------------
    // isPerfect
    // -------------------------------------------------------------------------

    suite.add("is-perfect/perfect-tree") {
        expect(perfect().isPerfect()).toBeTrue()
        Verdict.Pass
    }
    suite.add("is-perfect/imperfect-false") {
        expect(sample().isPerfect()).toBeFalse()
        expect(BinaryTree.fromLevelOrder(listOf(1, 2, 3, 4, 5, 6)).isPerfect()).toBeFalse()
        Verdict.Pass
    }
    suite.add("is-perfect/single-node") {
        expect(BinaryTree.fromLevelOrder(listOf(1)).isPerfect()).toBeTrue()
        Verdict.Pass
    }
    suite.add("is-perfect/empty-tree") {
        expect(BinaryTree<Int>().isPerfect()).toBeTrue()
        Verdict.Pass
    }

    // -------------------------------------------------------------------------
    // Traversals
    // -------------------------------------------------------------------------

    suite.add("traversals/inorder") {
        expect(sample().inorder()).toEqual(listOf(4, 2, 5, 1, 3, 6))
        Verdict.Pass
    }
    suite.add("traversals/preorder") {
        expect(sample().preorder()).toEqual(listOf(1, 2, 4, 5, 3, 6))
        Verdict.Pass
    }
    suite.add("traversals/postorder") {
        expect(sample().postorder()).toEqual(listOf(4, 5, 2, 6, 3, 1))
        Verdict.Pass
    }
    suite.add("traversals/level-order") {
        expect(sample().levelOrder()).toEqual(listOf(1, 2, 3, 4, 5, 6))
        Verdict.Pass
    }
    suite.add("traversals/empty-tree") {
        val t = BinaryTree<Int>()
        expect(t.inorder().isEmpty()).toBeTrue()
        expect(t.preorder().isEmpty()).toBeTrue()
        expect(t.postorder().isEmpty()).toBeTrue()
        expect(t.levelOrder().isEmpty()).toBeTrue()
        Verdict.Pass
    }
    suite.add("traversals/single-node") {
        val t = BinaryTree.fromLevelOrder(listOf(42))
        expect(t.inorder()).toEqual(listOf(42))
        expect(t.preorder()).toEqual(listOf(42))
        expect(t.postorder()).toEqual(listOf(42))
        expect(t.levelOrder()).toEqual(listOf(42))
        Verdict.Pass
    }

    // -------------------------------------------------------------------------
    // toArray
    // -------------------------------------------------------------------------

    suite.add("to-array/level-order-with-nulls") {
        val arr = sample().toArray()
        expect(arr.size).toBe(7)
        expect(arr[0]).toBe(1)
        expect(arr[1]).toBe(2)
        expect(arr[2]).toBe(3)
        expect(arr[3]).toBe(4)
        expect(arr[4]).toBe(5)
        expect(arr[5]).toBeNull()
        expect(arr[6]).toBe(6)
        Verdict.Pass
    }
    suite.add("to-array/empty-tree") {
        expect(BinaryTree<Int>().toArray().isEmpty()).toBeTrue()
        Verdict.Pass
    }

    // -------------------------------------------------------------------------
    // toAscii
    // -------------------------------------------------------------------------

    suite.add("to-ascii/empty-tree") {
        expect(BinaryTree<Int>().toAscii()).toBe("")
        Verdict.Pass
    }
    suite.add("to-ascii/single-node") {
        val ascii = BinaryTree.fromLevelOrder(listOf(42)).toAscii()
        expect(ascii).toContain("42")
        Verdict.Pass
    }
    suite.add("to-ascii/contains-all-values") {
        val ascii = sample().toAscii()
        for (v in 1..6) {
            expect(ascii).toContain(v.toString())
        }
        Verdict.Pass
    }

    // -------------------------------------------------------------------------
    // height / size
    // -------------------------------------------------------------------------

    suite.add("metrics/height") {
        expect(BinaryTree<Int>().height()).toBe(-1)
        expect(BinaryTree.fromLevelOrder(listOf(1)).height()).toBe(0)
        expect(sample().height()).toBe(2)
        expect(perfect().height()).toBe(2)
        Verdict.Pass
    }
    suite.add("metrics/size") {
        expect(BinaryTree<Int>().size).toBe(0)
        expect(BinaryTree.fromLevelOrder(listOf(1)).size).toBe(1)
        expect(sample().size).toBe(6)
        expect(perfect().size).toBe(7)
        Verdict.Pass
    }

    // -------------------------------------------------------------------------
    // toString
    // -------------------------------------------------------------------------

    suite.add("to-string/shows-root-and-size") {
        expect(BinaryTree<Int>().toString()).toBe("BinaryTree(root=null, size=0)")
        expect(sample().toString()).toBe("BinaryTree(root=1, size=6)")
        Verdict.Pass
    }

    // -------------------------------------------------------------------------
    // String values
    // -------------------------------------------------------------------------

    suite.add("types/string-values") {
        val t = BinaryTree.fromLevelOrder(listOf("root", "left", "right", null, "leaf", null, null))
        expect(t.levelOrder()).toEqual(listOf("root", "left", "right", "leaf"))
        expect(t.find("leaf")).toBeNotNull()
        Verdict.Pass
    }

    // -------------------------------------------------------------------------
    // Manual tree construction
    // -------------------------------------------------------------------------

    suite.add("construction/manual-tree") {
        val t = BinaryTree<Int>()
        t.root = t.Node(10)
        t.root!!.left = t.Node(5)
        t.root!!.right = t.Node(15)
        expect(t.inorder()).toEqual(listOf(5, 10, 15))
        expect(t.isFull()).toBeTrue()
        expect(t.isComplete()).toBeTrue()
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
