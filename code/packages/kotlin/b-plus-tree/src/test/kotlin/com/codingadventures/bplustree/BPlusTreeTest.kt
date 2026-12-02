// ============================================================================
// BPlusTreeTest.kt — Exhaustive tests for BPlusTree<K,V> (DT12)
// ============================================================================
//
// Test strategy mirrors the Java suite:
//   - Empty-tree edge cases.
//   - Single-key and small-tree basics.
//   - Split / merge mechanics verified through isValid() and structural
//     assertions (height, size, full-scan ordering).
//   - Delete mechanics: no-underflow, borrow-right, borrow-left, merge.
//   - Range scan and full scan against brute-force reference.
//   - Randomised stress test vs TreeMap reference.
//
// Each test calls isValid() to verify all B+ tree invariants.
// ============================================================================

package com.codingadventures.bplustree

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import java.util.TreeMap
import kotlin.random.Random
import kotlin.system.exitProcess

private fun <K, V> List<Map.Entry<K, V>>.keys(): List<K> = map { it.key }
private fun <K, V> List<Map.Entry<K, V>>.values(): List<V> = map { it.value }

/** Build a BPlusTree<Int,String> from a vararg sequence of keys (values = "v"+key). */
private fun treeOf(t: Int, vararg keys: Int): BPlusTree<Int, String> {
    val tree = BPlusTree<Int, String>(t)
    for (k in keys) tree.insert(k, "v$k")
    return tree
}

private fun intRange(from: Int, to: Int): IntArray = IntArray(to - from + 1) { from + it }

private fun shuffled(arr: IntArray, rng: Random): IntArray {
    val a = arr.copyOf()
    for (i in a.size - 1 downTo 1) {
        val j = rng.nextInt(i + 1)
        val tmp = a[i]; a[i] = a[j]; a[j] = tmp
    }
    return a
}

fun buildSuite(): Suite {
    val suite = Suite()

    // ─────────────────────────────────────────────────────────────────────────
    // 1. Empty-Tree Edge Cases
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("empty-tree/size") {
        expect(BPlusTree<Int, String>().size).toBe(0)
        Verdict.Pass
    }
    suite.add("empty-tree/is-empty") {
        expect(BPlusTree<Int, String>().isEmpty).toBeTrue()
        Verdict.Pass
    }
    suite.add("empty-tree/height") {
        expect(BPlusTree<Int, String>().height()).toBe(0)
        Verdict.Pass
    }
    suite.add("empty-tree/search-returns-null") {
        expect(BPlusTree<Int, String>().search(42)).toBeNull()
        Verdict.Pass
    }
    suite.add("empty-tree/contains-false") {
        expect(BPlusTree<Int, String>().contains(1)).toBeFalse()
        Verdict.Pass
    }
    suite.add("empty-tree/full-scan-empty") {
        expect(BPlusTree<Int, String>().fullScan().isEmpty()).toBeTrue()
        Verdict.Pass
    }
    suite.add("empty-tree/range-scan-empty") {
        expect(BPlusTree<Int, String>().rangeScan(1, 100).isEmpty()).toBeTrue()
        Verdict.Pass
    }
    suite.add("empty-tree/iterator-empty") {
        expect(BPlusTree<Int, String>().iterator().hasNext()).toBeFalse()
        Verdict.Pass
    }
    suite.add("empty-tree/min-key-throws") {
        expectThrown { BPlusTree<Int, String>().minKey() }.toThrow<NoSuchElementException>()
        Verdict.Pass
    }
    suite.add("empty-tree/max-key-throws") {
        expectThrown { BPlusTree<Int, String>().maxKey() }.toThrow<NoSuchElementException>()
        Verdict.Pass
    }
    suite.add("empty-tree/delete-no-op") {
        val tree = BPlusTree<Int, String>()
        tree.delete(5)
        expect(tree.size).toBe(0)
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }
    suite.add("empty-tree/is-valid") {
        expect(BPlusTree<Int, String>().isValid()).toBeTrue()
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 2. Constructor Validation
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("constructor/default-degree-is-2") {
        val tree = BPlusTree<String, Int>()
        expect(tree.isEmpty).toBeTrue()
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }
    suite.add("constructor/degree-one-throws") {
        expectThrown { BPlusTree<Int, String>(1) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }
    suite.add("constructor/degree-zero-throws") {
        expectThrown { BPlusTree<Int, String>(0) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }
    suite.add("constructor/degree-negative-throws") {
        expectThrown { BPlusTree<Int, String>(-5) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 2b. Null-Key and Inverted-Bounds Validation
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("validation/null-key-insert-throws") {
        val tree = BPlusTree<String, String>()
        @Suppress("UNCHECKED_CAST")
        expectThrown { (tree as BPlusTree<String?, String>).insert(null, "v") }.toThrow<NullPointerException>()
        Verdict.Pass
    }
    suite.add("validation/range-scan-inverted-bounds-throws") {
        val tree = treeOf(2, 1, 2, 3)
        expectThrown { tree.rangeScan(5, 1) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }
    suite.add("validation/contains-with-null-value-returns-true") {
        val tree = BPlusTree<Int, String?>()
        tree.insert(42, null)
        expect(tree.contains(42)).toBeTrue()
        expect(tree.search(42)).toBeNull()
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 3. Single-Key Operations
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("single-key/insert-size-1") {
        val tree = BPlusTree<Int, String>(2)
        tree.insert(42, "answer")
        expect(tree.size).toBe(1)
        expect(tree.isEmpty).toBeFalse()
        Verdict.Pass
    }
    suite.add("single-key/search-found") {
        val tree = BPlusTree<Int, String>(2)
        tree.insert(42, "answer")
        expect(tree.search(42)).toBe("answer")
        Verdict.Pass
    }
    suite.add("single-key/contains") {
        val tree = BPlusTree<Int, String>(2)
        tree.insert(42, "answer")
        expect(tree.contains(42)).toBeTrue()
        expect(tree.contains(0)).toBeFalse()
        Verdict.Pass
    }
    suite.add("single-key/height-0") {
        val tree = BPlusTree<Int, String>(2)
        tree.insert(42, "answer")
        expect(tree.height()).toBe(0)
        Verdict.Pass
    }
    suite.add("single-key/min-max-key") {
        val tree = BPlusTree<Int, String>(2)
        tree.insert(42, "answer")
        expect(tree.minKey()).toBe(42)
        expect(tree.maxKey()).toBe(42)
        Verdict.Pass
    }
    suite.add("single-key/full-scan") {
        val tree = BPlusTree<Int, String>(2)
        tree.insert(10, "ten")
        val scan = tree.fullScan()
        expect(scan.keys()).toEqual(listOf(10))
        expect(scan.values()).toEqual(listOf("ten"))
        Verdict.Pass
    }
    suite.add("single-key/delete-then-empty") {
        val tree = BPlusTree<Int, String>(2)
        tree.insert(10, "ten")
        tree.delete(10)
        expect(tree.size).toBe(0)
        expect(tree.isEmpty).toBeTrue()
        expect(tree.search(10)).toBeNull()
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }
    suite.add("single-key/is-valid") {
        val tree = BPlusTree<Int, String>(2)
        tree.insert(10, "ten")
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 4. In-Place Update (Duplicate Key)
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("update/replaces-value") {
        val tree = BPlusTree<Int, String>(2)
        tree.insert(5, "five")
        tree.insert(5, "FIVE")
        expect(tree.size).toBe(1)
        expect(tree.search(5)).toBe("FIVE")
        Verdict.Pass
    }
    suite.add("update/many-duplicates-size-unchanged") {
        val tree = BPlusTree<Int, String>(2)
        repeat(100) { i -> tree.insert(42, "v$i") }
        expect(tree.size).toBe(1)
        expect(tree.search(42)).toBe("v99")
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }
    suite.add("update/after-split-replaces-value") {
        val tree = treeOf(2, 1, 2, 3, 4, 5)
        expect(tree.height()).toBeGreaterThanOrEqual(1)
        tree.insert(3, "three-updated")
        expect(tree.search(3)).toBe("three-updated")
        expect(tree.size).toBe(5)
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 5. Leaf-Split Mechanics (t=2)
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("leaf-split/height-before-and-after") {
        val tree = BPlusTree<Int, String>(2)
        tree.insert(1, "one")
        tree.insert(2, "two")
        tree.insert(3, "three")
        expect(tree.height()).toBe(0)
        tree.insert(4, "four")
        expect(tree.height()).toBe(1)
        Verdict.Pass
    }
    suite.add("leaf-split/separator-stays-in-right-leaf") {
        val tree = treeOf(2, 1, 2, 3, 4)
        expect(tree.search(3)).toBe("v3")
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }
    suite.add("leaf-split/full-scan-ordered") {
        val tree = treeOf(2, 1, 2, 3, 4)
        expect(tree.fullScan().keys()).toEqual(listOf(1, 2, 3, 4))
        Verdict.Pass
    }
    suite.add("leaf-split/linked-list-intact") {
        val tree = treeOf(2, 1, 2, 3, 4)
        expect(tree.fullScan().size).toBe(4)
        Verdict.Pass
    }
    suite.add("leaf-split/multiple-splits-size-and-order") {
        val tree = treeOf(2, 1, 2, 3, 4, 5, 6, 7, 8)
        expect(tree.size).toBe(8)
        expect(tree.fullScan().keys()).toEqual(listOf(1, 2, 3, 4, 5, 6, 7, 8))
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }
    suite.add("leaf-split/multiple-splits-reverse-order") {
        val tree = treeOf(2, 8, 7, 6, 5, 4, 3, 2, 1)
        expect(tree.size).toBe(8)
        expect(tree.fullScan().keys()).toEqual(listOf(1, 2, 3, 4, 5, 6, 7, 8))
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }
    suite.add("leaf-split/multiple-splits-random-order") {
        val tree = treeOf(2, 5, 1, 8, 3, 7, 2, 6, 4)
        expect(tree.size).toBe(8)
        expect(tree.fullScan().keys()).toEqual(listOf(1, 2, 3, 4, 5, 6, 7, 8))
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 6. Height Behaviour (t=2)
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("height/grows-monotonically") {
        val tree = BPlusTree<Int, String>(2)
        var lastHeight = 0
        for (i in 0 until 50) {
            tree.insert(i, "v$i")
            val h = tree.height()
            expect(h).toBeGreaterThanOrEqual(lastHeight)
            lastHeight = h
        }
        expect(lastHeight).toBeGreaterThanOrEqual(2)
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 7. Range Scan
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("range-scan/exact-bounds") {
        val tree = treeOf(2, 1, 2, 3, 4, 5)
        expect(tree.rangeScan(2, 4).keys()).toEqual(listOf(2, 3, 4))
        Verdict.Pass
    }
    suite.add("range-scan/entire-tree") {
        val tree = treeOf(2, 3, 1, 5, 2, 4)
        expect(tree.rangeScan(1, 5).keys()).toEqual(listOf(1, 2, 3, 4, 5))
        Verdict.Pass
    }
    suite.add("range-scan/no-results") {
        val tree = treeOf(2, 1, 2, 3)
        expect(tree.rangeScan(10, 20).isEmpty()).toBeTrue()
        Verdict.Pass
    }
    suite.add("range-scan/single-key") {
        val tree = treeOf(2, 1, 2, 3)
        expect(tree.rangeScan(2, 2).keys()).toEqual(listOf(2))
        Verdict.Pass
    }
    suite.add("range-scan/low-equals-high-absent") {
        val tree = treeOf(2, 1, 3, 5)
        expect(tree.rangeScan(2, 2).isEmpty()).toBeTrue()
        Verdict.Pass
    }
    suite.add("range-scan/crosses-leaf-boundary") {
        val tree = treeOf(2, 1, 2, 3, 4, 5, 6)
        expect(tree.rangeScan(2, 5).keys()).toEqual(listOf(2, 3, 4, 5))
        Verdict.Pass
    }
    suite.add("range-scan/left-open-boundary") {
        val tree = treeOf(2, 1, 2, 3, 4, 5)
        expect(tree.rangeScan(1, 3).keys()).toEqual(listOf(1, 2, 3))
        Verdict.Pass
    }
    suite.add("range-scan/right-open-boundary") {
        val tree = treeOf(2, 1, 2, 3, 4, 5)
        expect(tree.rangeScan(3, 5).keys()).toEqual(listOf(3, 4, 5))
        Verdict.Pass
    }
    suite.add("range-scan/brute-force") {
        val n = 20
        val tree = BPlusTree<Int, String>(3)
        for (i in 1..n) tree.insert(i, "v$i")
        for (lo in 1..n) {
            for (hi in lo..n) {
                val got = tree.rangeScan(lo, hi).keys()
                val expected = (lo..hi).toList()
                expect(got).toEqual(expected)
            }
        }
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 8. Full Scan and Iterator
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("full-scan/empty-tree") {
        expect(BPlusTree<Int, String>().fullScan().isEmpty()).toBeTrue()
        Verdict.Pass
    }
    suite.add("full-scan/sorted-result") {
        val tree = treeOf(2, 9, 3, 7, 1, 5, 2, 8, 4, 6, 10)
        val ks = tree.fullScan().keys()
        for (i in 1 until ks.size) {
            expect(ks[i - 1]).toBeLessThan(ks[i])
        }
        Verdict.Pass
    }
    suite.add("iterator/matches-full-scan") {
        val tree = treeOf(2, 5, 3, 7, 1, 4, 6, 2)
        val scan = tree.fullScan()
        val iter = tree.toList()
        expect(iter.map { it.key }).toEqual(scan.keys())
        expect(iter.map { it.value }).toEqual(scan.values())
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 9. Min / Max Key
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("min-max-key/single-key") {
        val tree = BPlusTree<Int, String>(2)
        tree.insert(42, "x")
        expect(tree.minKey()).toBe(42)
        expect(tree.maxKey()).toBe(42)
        Verdict.Pass
    }
    suite.add("min-max-key/multiple-keys") {
        val tree = treeOf(2, 5, 1, 8, 3, 7)
        expect(tree.minKey()).toBe(1)
        expect(tree.maxKey()).toBe(8)
        Verdict.Pass
    }
    suite.add("min-max-key/after-insert-smaller") {
        val tree = treeOf(2, 5, 6, 7)
        tree.insert(1, "one")
        expect(tree.minKey()).toBe(1)
        Verdict.Pass
    }
    suite.add("min-max-key/after-insert-larger") {
        val tree = treeOf(2, 1, 2, 3)
        tree.insert(100, "hundred")
        expect(tree.maxKey()).toBe(100)
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 10. Delete — No Underflow
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("delete/no-underflow-found") {
        val tree = treeOf(2, 1, 2, 3)
        tree.delete(2)
        expect(tree.size).toBe(2)
        expect(tree.search(2)).toBeNull()
        expect(tree.fullScan().keys()).toEqual(listOf(1, 3))
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }
    suite.add("delete/no-underflow-not-present-no-op") {
        val tree = treeOf(2, 1, 2, 3)
        tree.delete(99)
        expect(tree.size).toBe(3)
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }
    suite.add("delete/all-three-empty") {
        val tree = treeOf(2, 1, 2, 3)
        tree.delete(1); tree.delete(2); tree.delete(3)
        expect(tree.size).toBe(0)
        expect(tree.isEmpty).toBeTrue()
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 11. Delete — Borrow From Right Sibling
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("delete/borrow-from-right") {
        val tree = treeOf(2, 1, 2, 3, 4, 5)
        expect(tree.height()).toBeGreaterThanOrEqual(1)
        tree.delete(1)
        expect(tree.size).toBe(4)
        expect(tree.search(1)).toBeNull()
        expect(tree.fullScan().keys()).toEqual(listOf(2, 3, 4, 5))
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 12. Delete — Borrow From Left Sibling
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("delete/borrow-from-left") {
        val tree = BPlusTree<Int, String>(3)
        for (i in 1..6) tree.insert(i, "v$i")
        tree.delete(6)
        tree.delete(5)
        expect(tree.size).toBe(4)
        expect(tree.fullScan().keys()).toEqual(listOf(1, 2, 3, 4))
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 13. Delete — Merge Leaves
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("delete/merge-then-height-decreases") {
        val tree = treeOf(2, 1, 2, 3, 4)
        expect(tree.height()).toBe(1)
        tree.delete(2); tree.delete(3); tree.delete(4)
        expect(tree.size).toBe(1)
        expect(tree.height()).toBe(0)
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }
    suite.add("delete/merge-preserves-linked-list") {
        val tree = treeOf(2, 1, 2, 3, 4, 5, 6)
        tree.delete(3); tree.delete(4)
        expect(tree.fullScan().keys()).toEqual(listOf(1, 2, 5, 6))
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 14. Delete All Keys
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("delete-all/sequential") {
        val n = 20
        val tree = BPlusTree<Int, String>(2)
        for (i in 1..n) tree.insert(i, "v$i")
        for (i in 1..n) {
            tree.delete(i)
            expect(tree.isValid()).toBeTrue()
        }
        expect(tree.size).toBe(0)
        Verdict.Pass
    }
    suite.add("delete-all/reverse-order") {
        val n = 20
        val tree = BPlusTree<Int, String>(2)
        for (i in 1..n) tree.insert(i, "v$i")
        for (i in n downTo 1) {
            tree.delete(i)
            expect(tree.isValid()).toBeTrue()
        }
        expect(tree.size).toBe(0)
        Verdict.Pass
    }
    suite.add("delete-all/random-order") {
        val n = 30
        val keys = shuffled(intRange(1, n), Random(42))
        val tree = BPlusTree<Int, String>(2)
        for (i in 1..n) tree.insert(i, "v$i")
        for (k in keys) {
            tree.delete(k)
            expect(tree.isValid()).toBeTrue()
        }
        expect(tree.size).toBe(0)
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 15. Routing Invariant (Separator Key Check)
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("separator-invariant/after-inserts") {
        val tree = BPlusTree<Int, String>(2)
        for (i in intArrayOf(10, 20, 5, 15, 25, 1, 12, 18, 22)) {
            tree.insert(i, "v$i")
            expect(tree.isValid()).toBeTrue()
        }
        Verdict.Pass
    }
    suite.add("separator-invariant/after-deletes") {
        val tree = treeOf(2, 5, 10, 15, 20, 25, 30)
        for (k in intArrayOf(15, 5, 25, 10)) {
            tree.delete(k)
            expect(tree.search(k)).toBeNull()
            expect(tree.isValid()).toBeTrue()
        }
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 16. Various Minimum Degrees
    // ─────────────────────────────────────────────────────────────────────────

    for (t in listOf(2, 3, 4, 5, 10)) {
        suite.add("parameterised-degree/insert-and-search/t-$t") {
            val tree = BPlusTree<Int, String>(t)
            val n = 4 * t * t
            for (i in 1..n) tree.insert(i, "v$i")
            expect(tree.size).toBe(n)
            for (i in 1..n) expect(tree.search(i)).toBe("v$i")
            expect(tree.isValid()).toBeTrue()
            Verdict.Pass
        }
        suite.add("parameterised-degree/delete-all/t-$t") {
            val n = 3 * t
            val tree = BPlusTree<Int, String>(t)
            for (i in 1..n) tree.insert(i, "v$i")
            for (i in 1..n) {
                tree.delete(i)
                expect(tree.isValid()).toBeTrue()
            }
            expect(tree.size).toBe(0)
            Verdict.Pass
        }
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 17. String Keys
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("string-keys/insert-and-search") {
        val tree = BPlusTree<String, Int>(2)
        tree.insert("banana", 2)
        tree.insert("apple", 1)
        tree.insert("cherry", 3)
        tree.insert("date", 4)
        tree.insert("elderberry", 5)
        expect(tree.search("apple")).toBe(1)
        expect(tree.search("cherry")).toBe(3)
        expect(tree.search("fig")).toBeNull()
        Verdict.Pass
    }
    suite.add("string-keys/full-scan-sorted") {
        val tree = BPlusTree<String, Int>(2)
        val words = arrayOf("fig", "apple", "cherry", "banana", "elderberry", "date")
        words.forEachIndexed { i, w -> tree.insert(w, i) }
        val ks = tree.fullScan().keys()
        expect(ks).toEqual(words.sorted())
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 18. Negative and Large Keys
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("keys/negative-insert-and-scan") {
        val tree = BPlusTree<Int, String>(2)
        for (i in -5..5) tree.insert(i, "v$i")
        val ks = tree.fullScan().keys()
        for (i in 1 until ks.size) expect(ks[i - 1]).toBeLessThan(ks[i])
        expect(tree.size).toBe(11)
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }
    suite.add("keys/large-insert-and-scan") {
        val tree = BPlusTree<Int, String>(4)
        tree.insert(Int.MAX_VALUE, "max")
        tree.insert(Int.MIN_VALUE, "min")
        tree.insert(0, "zero")
        expect(tree.minKey()).toBe(Int.MIN_VALUE)
        expect(tree.maxKey()).toBe(Int.MAX_VALUE)
        expect(tree.size).toBe(3)
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 19. Linked-List Integrity After Mixed Operations
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("linked-list/integrity-after-mixed-ops") {
        val tree = BPlusTree<Int, String>(2)
        val rng = Random(7)
        val ref = TreeMap<Int, String>()
        val candidates = intRange(1, 30)
        repeat(60) {
            val k = candidates[rng.nextInt(candidates.size)]
            if (rng.nextBoolean()) {
                tree.insert(k, "v$k"); ref[k] = "v$k"
            } else {
                tree.delete(k); ref.remove(k)
            }
            expect(tree.fullScan().keys()).toEqual(ref.keys.toList())
        }
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 20. Stress Test vs TreeMap Reference
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("stress/random-ops-matches-treemap") {
        val tree = BPlusTree<Int, String>(3)
        val ref = TreeMap<Int, String>()
        val rng = Random(12345)
        val ops = 500
        val keySpace = 100

        repeat(ops) { i ->
            val k = rng.nextInt(keySpace)
            if (rng.nextInt(3) > 0) {
                val v = "v${k}_$i"
                tree.insert(k, v); ref[k] = v
            } else {
                tree.delete(k); ref.remove(k)
            }
            for (check in intArrayOf(k, rng.nextInt(keySpace))) {
                expect(tree.search(check)).toBe(ref[check])
            }
        }

        expect(tree.size).toBe(ref.size)
        expect(tree.fullScan().keys()).toEqual(ref.keys.toList())
        for ((k, v) in ref) expect(tree.search(k)).toBe(v)
        expect(tree.isValid()).toBeTrue()
        Verdict.Pass
    }
    suite.add("stress/large-tree-t4") {
        val tree = BPlusTree<Int, String>(4)
        val n = 1000
        for (i in 1..n) tree.insert(i, "v$i")
        expect(tree.size).toBe(n)
        expect(tree.isValid()).toBeTrue()
        val scan = tree.rangeScan(1, n)
        expect(scan.size).toBe(n)
        expect(scan.first().key).toBe(1)
        expect(scan.last().key).toBe(n)
        for (i in 2..n step 2) tree.delete(i)
        expect(tree.size).toBe(n / 2)
        expect(tree.isValid()).toBeTrue()
        val ks = tree.fullScan().keys()
        for (k in ks) expect(k % 2 != 0).toBeTrue()
        Verdict.Pass
    }
    suite.add("stress/repeat-insert-delete") {
        val tree = BPlusTree<Int, String>(2)
        repeat(10) { round ->
            for (i in 1..20) tree.insert(i, "r${round}_$i")
            expect(tree.isValid()).toBeTrue()
            expect(tree.size).toBe(20)
            for (i in 1..20) tree.delete(i)
            expect(tree.isValid()).toBeTrue()
            expect(tree.size).toBe(0)
        }
        Verdict.Pass
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 21. toString Smoke Test
    // ─────────────────────────────────────────────────────────────────────────

    suite.add("to-string/contains-size-and-height") {
        val tree = treeOf(2, 1, 2, 3, 4, 5)
        val s = tree.toString()
        expect(s).toContain("size=5")
        expect(s).toContain("height=")
        expect(s).toContain("t=2")
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
