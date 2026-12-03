package com.codingadventures.btree

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

/** Build a BTree<Int,String> with the given minimum degree and keys. */
private fun buildTree(t: Int, vararg keys: Int): BTree<Int, String> {
    val tree = BTree<Int, String>(t = t)
    for (k in keys) tree.insert(k, "v$k")
    return tree
}

fun buildSuite(): Suite {
    val suite = Suite()

    // =========================================================================
    // 1. Construction
    // =========================================================================

    suite.add("construction/default-constructor") {
        val tree = BTree<Int, String>()
        expect(tree.size).toBe(0)
        expect(tree.isEmpty).toBeTrue()
        expect(tree.height).toBe(0)
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }
    suite.add("construction/constructor-t2") {
        val tree = BTree<Int, String>(t = 2)
        expect(tree.size).toBe(0)
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }
    suite.add("construction/constructor-t3") {
        val tree = BTree<Int, String>(t = 3)
        expect(tree.size).toBe(0)
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }
    suite.add("construction/constructor-t5") {
        val tree = BTree<Int, String>(t = 5)
        expect(tree.size).toBe(0)
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }
    suite.add("construction/constructor-rejects-bad-t") {
        expectThrown { BTree<Int, String>(t = 1) }.toThrow<IllegalArgumentException>()
        expectThrown { BTree<Int, String>(t = 0) }.toThrow<IllegalArgumentException>()
        expectThrown { BTree<Int, String>(t = -5) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    // =========================================================================
    // 2. Insert
    // =========================================================================

    suite.add("insert/single-insert") {
        val tree = BTree<Int, String>(t = 2)
        tree.insert(10, "ten")
        expect(tree.size).toBe(1)
        expect(tree.isEmpty).toBeFalse()
        expect(tree.height).toBe(0)
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }
    suite.add("insert/multiple-inserts") {
        val tree = BTree<Int, String>(t = 2)
        val keys = intArrayOf(5, 3, 7, 1, 9, 2, 8)
        for ((idx, k) in keys.withIndex()) {
            tree.insert(k, "v$k")
            expect(tree.size).toBe(idx + 1)
            expect(tree.isValid()).toBeTrue()
        }
        Verdict.Pass
    }
    suite.add("insert/duplicate-key-updates-value") {
        val tree = BTree<Int, String>(t = 2)
        tree.insert(42, "original")
        tree.insert(42, "updated")
        expect(tree.size).toBe(1)
        expect(tree.search(42)).toBe("updated")
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }
    for (t in listOf(2, 3, 4, 5)) {
        suite.add("insert/root-split-forced-by-full-insertion/t-$t") {
            val tree = BTree<Int, String>(t = t)
            val n = 2 * t
            for (i in 0 until n) tree.insert(i, "v$i")
            expect(tree.size).toBe(n)
            expect(tree.isValid()).toBeTrue()
            expect(tree.height).toBeGreaterThanOrEqual(1)
            Verdict.Pass
        }
    }
    suite.add("insert/ascending-insert-100") {
        val tree = BTree<Int, String>(t = 2)
        for (i in 0 until 100) tree.insert(i, "v$i")
        expect(tree.size).toBe(100)
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }
    suite.add("insert/descending-insert-100") {
        val tree = BTree<Int, String>(t = 2)
        for (i in 99 downTo 0) tree.insert(i, "v$i")
        expect(tree.size).toBe(100)
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }
    suite.add("insert/insert-t3-large") {
        val tree = BTree<Int, String>(t = 3)
        val keys = (0 until 200).toMutableList().also { it.shuffle(java.util.Random(42)) }
        for (k in keys) {
            tree.insert(k, "v$k")
            expect(tree.isValid()).toBeTrue()
        }
        expect(tree.size).toBe(200)
        Verdict.Pass
    }

    // =========================================================================
    // 3. Search and contains
    // =========================================================================

    suite.add("search/hit") {
        val tree = BTree<String, Int>(t = 2)
        tree.insert("apple", 1)
        tree.insert("banana", 2)
        tree.insert("cherry", 3)
        expect(tree.search("apple")).toBe(1)
        expect(tree.search("banana")).toBe(2)
        expect(tree.search("cherry")).toBe(3)
        Verdict.Pass
    }
    suite.add("search/miss") {
        val tree = BTree<String, Int>(t = 2)
        tree.insert("apple", 1)
        expect(tree.search("mango")).toBeNull()
        Verdict.Pass
    }
    suite.add("search/contains-basic") {
        val tree = BTree<Int, String>(t = 2)
        tree.insert(10, "a")
        tree.insert(20, "b")
        expect(tree.contains(10)).toBeTrue()
        expect(tree.contains(20)).toBeTrue()
        expect(tree.contains(15)).toBeFalse()
        Verdict.Pass
    }

    // =========================================================================
    // 4. Delete
    // =========================================================================

    suite.add("delete/only-element") {
        val tree = BTree<Int, String>(t = 2)
        tree.insert(5, "five")
        tree.delete(5)
        expect(tree.size).toBe(0)
        expect(tree.isEmpty).toBeTrue()
        expect(tree.isValid()).toBeTrue()
        expect(tree.contains(5)).toBeFalse()
        Verdict.Pass
    }
    suite.add("delete/absent-key-throws") {
        val tree = BTree<Int, String>(t = 2)
        tree.insert(10, "ten")
        expectThrown { tree.delete(99) }.toThrow<NoSuchElementException>()
        Verdict.Pass
    }
    suite.add("delete/case-1-leaf") {
        val tree = buildTree(2, 1, 2, 3, 4, 5, 6, 7)
        val before = tree.size
        tree.delete(1)
        expect(tree.size).toBe(before - 1)
        expect(tree.contains(1)).toBeFalse()
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }
    suite.add("delete/all-keys-sequentially") {
        val tree = BTree<Int, String>(t = 2)
        val n = 20
        val keys = (1..n).toMutableList()
        for (i in 1..n) tree.insert(i, "v$i")
        keys.shuffle(java.util.Random(7))
        for (k in keys) {
            tree.delete(k)
            expect(tree.contains(k)).toBeFalse()
            expect(tree.isValid()).toBeTrue()
        }
        expect(tree.size).toBe(0)
        expect(tree.isEmpty).toBeTrue()
        Verdict.Pass
    }
    suite.add("delete/with-merge-shrinks-height") {
        val tree = BTree<Int, String>(t = 2)
        for (i in 1..15) tree.insert(i, "v$i")
        expect(tree.height).toBeGreaterThanOrEqual(2)
        for (i in 1..14) tree.delete(i)
        expect(tree.size).toBe(1)
        expect(tree.height).toBe(0)
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }
    suite.add("delete/all-t3") {
        val tree = BTree<Int, String>(t = 3)
        val n = 50
        val keys = (0 until n).map { it * 3 }.toMutableList()
        for (k in keys) tree.insert(k, "v")
        keys.shuffle(java.util.Random(13))
        for (k in keys) {
            tree.delete(k)
            expect(tree.isValid()).toBeTrue()
        }
        expect(tree.size).toBe(0)
        Verdict.Pass
    }
    suite.add("delete/mixed-insert-delete-t2") {
        val tree = BTree<Int, String>(t = 2)
        val rng = java.util.Random(99)
        val reference = java.util.TreeSet<Int>()
        repeat(200) {
            val k = rng.nextInt(50)
            if (rng.nextBoolean()) {
                tree.insert(k, "v$k")
                reference.add(k)
            } else if (k in reference) {
                tree.delete(k)
                reference.remove(k)
            }
            expect(tree.size).toBe(reference.size)
            expect(tree.isValid()).toBeTrue()
        }
        Verdict.Pass
    }

    // =========================================================================
    // 5. minKey / maxKey
    // =========================================================================

    suite.add("min-max/empty-throws") {
        val tree = BTree<Int, String>(t = 2)
        expectThrown { tree.minKey() }.toThrow<NoSuchElementException>()
        expectThrown { tree.maxKey() }.toThrow<NoSuchElementException>()
        Verdict.Pass
    }
    suite.add("min-max/basic") {
        val tree = buildTree(3, 10, 5, 20, 1, 15, 30)
        expect(tree.minKey()).toBe(1)
        expect(tree.maxKey()).toBe(30)
        Verdict.Pass
    }
    suite.add("min-max/after-delete") {
        val tree = buildTree(2, 10, 5, 20, 1, 15, 30)
        tree.delete(1)
        expect(tree.minKey()).toBe(5)
        tree.delete(30)
        expect(tree.maxKey()).toBe(20)
        Verdict.Pass
    }
    suite.add("min-max/single-element") {
        val tree = BTree<Int, String>(t = 2)
        tree.insert(42, "x")
        expect(tree.minKey()).toBe(42)
        expect(tree.maxKey()).toBe(42)
        Verdict.Pass
    }

    // =========================================================================
    // 6. rangeQuery
    // =========================================================================

    suite.add("range-query/empty") {
        expect(BTree<Int, String>(t = 2).rangeQuery(1, 10).isEmpty()).toBeTrue()
        Verdict.Pass
    }
    suite.add("range-query/basic") {
        val tree = buildTree(2, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10)
        val result = tree.rangeQuery(3, 7)
        expect(result.size).toBe(5)
        for ((idx, pair) in result.withIndex()) {
            expect(pair.first).toBe(idx + 3)
        }
        Verdict.Pass
    }
    suite.add("range-query/single-key") {
        val tree = buildTree(2, 10, 20, 30)
        val result = tree.rangeQuery(20, 20)
        expect(result.size).toBe(1)
        expect(result[0].first).toBe(20)
        Verdict.Pass
    }
    suite.add("range-query/miss") {
        val tree = buildTree(2, 10, 20, 30)
        expect(tree.rangeQuery(11, 19).isEmpty()).toBeTrue()
        expect(tree.rangeQuery(31, 40).isEmpty()).toBeTrue()
        Verdict.Pass
    }
    suite.add("range-query/multi-level") {
        val tree = BTree<Int, String>(t = 2)
        for (i in 1..50) tree.insert(i, "v$i")
        val result = tree.rangeQuery(10, 20)
        expect(result.size).toBe(11)
        for ((idx, pair) in result.withIndex()) {
            expect(pair.first).toBe(idx + 10)
        }
        Verdict.Pass
    }

    // =========================================================================
    // 7. inorder traversal
    // =========================================================================

    suite.add("inorder/ascending-order-t2") {
        val tree = buildTree(2, 5, 3, 7, 1, 4, 6, 8)
        val keys = tree.inorder().map { it.first }
        expect(keys).toEqual(keys.sorted())
        expect(keys.size).toBe(7)
        Verdict.Pass
    }
    suite.add("inorder/large-t3") {
        val tree = BTree<Int, String>(t = 3)
        val inserted = (0 until 200).map { it * 3 }
        for (k in inserted) tree.insert(k, "v")
        val fromTree = tree.inorder().map { it.first }
        expect(fromTree).toEqual(inserted.sorted())
        Verdict.Pass
    }
    suite.add("inorder/empty") {
        expect(BTree<Int, String>(t = 2).inorder().isEmpty()).toBeTrue()
        Verdict.Pass
    }

    // =========================================================================
    // 8. height
    // =========================================================================

    suite.add("height/empty") {
        expect(BTree<Int, String>(t = 2).height).toBe(0)
        Verdict.Pass
    }
    suite.add("height/logarithmic") {
        val tree = BTree<Int, String>(t = 2)
        for (i in 0 until 100) tree.insert(i, "v")
        val h = tree.height
        expect(h in 1..10).toBeTrue()
        Verdict.Pass
    }
    suite.add("height/root-only") {
        val tree = BTree<Int, String>(t = 5)
        for (i in 0 until 8) tree.insert(i, "v")
        expect(tree.height).toBe(0)
        Verdict.Pass
    }

    // =========================================================================
    // 9. isValid
    // =========================================================================

    suite.add("is-valid/empty-tree") {
        expect(BTree<Int, String>(t = 2).isValid()).toBeTrue()
        Verdict.Pass
    }
    suite.add("is-valid/after-inserts-t2") {
        val tree = BTree<Int, String>(t = 2)
        for (i in 0 until 100) {
            tree.insert(i, "v")
            expect(tree.isValid()).toBeTrue()
        }
        Verdict.Pass
    }
    suite.add("is-valid/after-inserts-t5") {
        val tree = BTree<Int, String>(t = 5)
        for (i in 0 until 200) {
            tree.insert(i, "v")
            expect(tree.isValid()).toBeTrue()
        }
        Verdict.Pass
    }

    // =========================================================================
    // 10. toString
    // =========================================================================

    suite.add("to-string/contains-info") {
        val tree = BTree<Int, String>(t = 3)
        tree.insert(1, "one")
        val s = tree.toString()
        expect(s).toContain("t=3")
        expect(s).toContain("size=1")
        expect(s).toContain("height=0")
        Verdict.Pass
    }

    // =========================================================================
    // 11. Stress test
    // =========================================================================

    suite.add("stress/1000-element-insert-delete-search") {
        val tree = BTree<Int, String>(t = 3)
        val ref = java.util.TreeMap<Int, String>()
        val rng = java.util.Random(1234)

        val keys = (0 until 1000).toMutableList().also { it.shuffle(rng) }
        for (k in keys) {
            val v = "v$k"
            tree.insert(k, v)
            ref[k] = v
        }
        expect(tree.size).toBe(ref.size)
        expect(tree.isValid()).toBeTrue()

        for (k in keys) expect(tree.search(k)).toBe(ref[k])

        val toDelete = keys.shuffled(rng).take(500)
        for (k in toDelete) {
            tree.delete(k)
            ref.remove(k)
        }
        expect(tree.size).toBe(ref.size)
        expect(tree.isValid()).toBeTrue()

        repeat(200) {
            val k = rng.nextInt(2000)
            if (rng.nextBoolean()) {
                tree.insert(k, "v$k"); ref[k] = "v$k"
            } else if (ref.containsKey(k)) {
                tree.delete(k); ref.remove(k)
            }
        }
        expect(tree.size).toBe(ref.size)
        expect(tree.isValid()).toBeTrue()

        val treeKeys = tree.inorder().map { it.first }
        val refKeys = ref.keys.toList()
        expect(treeKeys).toEqual(refKeys)
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
