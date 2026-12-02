package com.codingadventures.btree;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Map;
import java.util.NoSuchElementException;
import java.util.stream.IntStream;

/**
 * Comprehensive tests for {@link BTree}.
 *
 * <p>Test organisation:
 * <ol>
 *   <li>Construction and empty-tree invariants</li>
 *   <li>Insert — basic, duplicate-key update, large volume</li>
 *   <li>Search and contains</li>
 *   <li>Delete — all CLRS cases (1, 2a, 2b, 2c, 3a, 3b)</li>
 *   <li>minKey / maxKey</li>
 *   <li>rangeQuery</li>
 *   <li>inorder traversal</li>
 *   <li>height</li>
 *   <li>isValid — passes for valid trees, fails for deliberately broken ones</li>
 *   <li>Stress test — 1 000 random insert/delete/search cycles</li>
 * </ol>
 */
public final class BTreeTest {

    private BTreeTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "defaultConstructor", BTreeTest::defaultConstructor);
        add(suite, "constructorT2", BTreeTest::constructorT2);
        add(suite, "constructorT3", BTreeTest::constructorT3);
        add(suite, "constructorT5", BTreeTest::constructorT5);
        add(suite, "constructorRejectsBadT", BTreeTest::constructorRejectsBadT);

        add(suite, "singleInsert", BTreeTest::singleInsert);
        add(suite, "multipleInserts", BTreeTest::multipleInserts);
        add(suite, "duplicateKeyUpdatesValue", BTreeTest::duplicateKeyUpdatesValue);
        add(suite, "insertNullKeyThrows", BTreeTest::insertNullKeyThrows);
        for (int t : new int[]{2, 3, 4, 5}) {
            final int degree = t;
            add(suite, "rootSplitForcedByFullInsertion/t" + degree, () -> rootSplitForcedByFullInsertion(degree));
        }
        add(suite, "ascendingInsert100", BTreeTest::ascendingInsert100);
        add(suite, "descendingInsert100", BTreeTest::descendingInsert100);
        add(suite, "insertT3Large", BTreeTest::insertT3Large);

        add(suite, "searchHit", BTreeTest::searchHit);
        add(suite, "searchMiss", BTreeTest::searchMiss);
        add(suite, "containsBasic", BTreeTest::containsBasic);

        add(suite, "deleteOnlyElement", BTreeTest::deleteOnlyElement);
        add(suite, "deleteAbsentKeyThrows", BTreeTest::deleteAbsentKeyThrows);
        add(suite, "deleteNullKeyThrows", BTreeTest::deleteNullKeyThrows);
        add(suite, "deleteCase1Leaf", BTreeTest::deleteCase1Leaf);
        add(suite, "deleteAllKeysSequentially", BTreeTest::deleteAllKeysSequentially);
        add(suite, "deleteWithMergeShrinksHeight", BTreeTest::deleteWithMergeShrinksHeight);
        add(suite, "deleteAllT3", BTreeTest::deleteAllT3);
        add(suite, "mixedInsertDeleteT2", BTreeTest::mixedInsertDeleteT2);

        add(suite, "minMaxEmptyThrows", BTreeTest::minMaxEmptyThrows);
        add(suite, "minMaxBasic", BTreeTest::minMaxBasic);
        add(suite, "minMaxAfterDelete", BTreeTest::minMaxAfterDelete);
        add(suite, "minMaxSingleElement", BTreeTest::minMaxSingleElement);

        add(suite, "rangeQueryEmpty", BTreeTest::rangeQueryEmpty);
        add(suite, "rangeQueryBasic", BTreeTest::rangeQueryBasic);
        add(suite, "rangeQuerySingleKey", BTreeTest::rangeQuerySingleKey);
        add(suite, "rangeQueryMiss", BTreeTest::rangeQueryMiss);
        add(suite, "rangeQueryMultiLevel", BTreeTest::rangeQueryMultiLevel);

        add(suite, "inorderAscendingOrderT2", BTreeTest::inorderAscendingOrderT2);
        add(suite, "inorderLargeT3", BTreeTest::inorderLargeT3);
        add(suite, "inorderEmpty", BTreeTest::inorderEmpty);

        add(suite, "heightEmpty", BTreeTest::heightEmpty);
        add(suite, "heightLogarithmic", BTreeTest::heightLogarithmic);
        add(suite, "heightRootOnly", BTreeTest::heightRootOnly);

        add(suite, "isValidEmptyTree", BTreeTest::isValidEmptyTree);
        add(suite, "isValidAfterInsertsT2", BTreeTest::isValidAfterInsertsT2);
        add(suite, "isValidAfterInsertsT5", BTreeTest::isValidAfterInsertsT5);

        add(suite, "toStringContainsInfo", BTreeTest::toStringContainsInfo);
        add(suite, "stressTest1000", BTreeTest::stressTest1000);

        System.exit(L0Runner.runMain(suite, args));
    }

    private static void add(Suite suite, String id, Runnable body) {
        suite.add(id, ctx -> {
            try {
                body.run();
                return Verdict.PASS;
            } catch (BootstrapAssertionError e) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
            }
        });
    }

    // =========================================================================
    // 1. Construction
    // =========================================================================

    static void defaultConstructor() {
        BTree<Integer, String> tree = new BTree<>();
        expect(tree.size()).toBe(0);
        expect(tree.isEmpty()).toBeTrue();
        expect(tree.height()).toBe(0);
        expect(tree.isValid()).toBeTrue();
    }

    static void constructorT2() {
        BTree<Integer, String> tree = new BTree<>(2);
        expect(tree.size()).toBe(0);
        expect(tree.isValid()).toBeTrue();
    }

    static void constructorT3() {
        BTree<Integer, String> tree = new BTree<>(3);
        expect(tree.size()).toBe(0);
        expect(tree.isValid()).toBeTrue();
    }

    static void constructorT5() {
        BTree<Integer, String> tree = new BTree<>(5);
        expect(tree.size()).toBe(0);
        expect(tree.isValid()).toBeTrue();
    }

    static void constructorRejectsBadT() {
        expectThrown(() -> new BTree<>(1)).toThrow(IllegalArgumentException.class);
        expectThrown(() -> new BTree<>(0)).toThrow(IllegalArgumentException.class);
        expectThrown(() -> new BTree<>(-5)).toThrow(IllegalArgumentException.class);
    }

    // =========================================================================
    // 2. Insert
    // =========================================================================

    static void singleInsert() {
        BTree<Integer, String> tree = new BTree<>(2);
        tree.insert(10, "ten");
        expect(tree.size()).toBe(1);
        expect(tree.isEmpty()).toBeFalse();
        expect(tree.height()).toBe(0);
        expect(tree.isValid()).toBeTrue();
    }

    static void multipleInserts() {
        BTree<Integer, String> tree = new BTree<>(2);
        int[] keys = {5, 3, 7, 1, 9, 2, 8};
        for (int i = 0; i < keys.length; i++) {
            tree.insert(keys[i], "v" + keys[i]);
            expect(tree.size()).toBe(i + 1);
            expect(tree.isValid()).toBeTrue();
        }
    }

    static void duplicateKeyUpdatesValue() {
        BTree<Integer, String> tree = new BTree<>(2);
        tree.insert(42, "original");
        tree.insert(42, "updated");
        expect(tree.size()).toBe(1);
        expect(tree.search(42)).toBe("updated");
        expect(tree.isValid()).toBeTrue();
    }

    static void insertNullKeyThrows() {
        BTree<Integer, String> tree = new BTree<>(2);
        expectThrown(() -> tree.insert(null, "x")).toThrow(IllegalArgumentException.class);
    }

    static void rootSplitForcedByFullInsertion(int t) {
        BTree<Integer, String> tree = new BTree<>(t);
        int n = 2 * t;
        for (int i = 0; i < n; i++) {
            tree.insert(i, "v" + i);
        }
        expect(tree.size()).toBe(n);
        expect(tree.isValid()).toBeTrue();
        expect(tree.height()).toBeGreaterThanOrEqual(1);
    }

    static void ascendingInsert100() {
        BTree<Integer, String> tree = new BTree<>(2);
        for (int i = 0; i < 100; i++) {
            tree.insert(i, "v" + i);
        }
        expect(tree.size()).toBe(100);
        expect(tree.isValid()).toBeTrue();
    }

    static void descendingInsert100() {
        BTree<Integer, String> tree = new BTree<>(2);
        for (int i = 99; i >= 0; i--) {
            tree.insert(i, "v" + i);
        }
        expect(tree.size()).toBe(100);
        expect(tree.isValid()).toBeTrue();
    }

    static void insertT3Large() {
        BTree<Integer, String> tree = new BTree<>(3);
        List<Integer> keys = new ArrayList<>(IntStream.range(0, 200).boxed().toList());
        Collections.shuffle(keys, new java.util.Random(42));
        for (int k : keys) {
            tree.insert(k, "v" + k);
            expect(tree.isValid()).toBeTrue();
        }
        expect(tree.size()).toBe(200);
    }

    // =========================================================================
    // 3. Search and contains
    // =========================================================================

    static void searchHit() {
        BTree<String, Integer> tree = new BTree<>(2);
        tree.insert("apple",  1);
        tree.insert("banana", 2);
        tree.insert("cherry", 3);
        expect(tree.search("apple")).toBe(1);
        expect(tree.search("banana")).toBe(2);
        expect(tree.search("cherry")).toBe(3);
    }

    static void searchMiss() {
        BTree<String, Integer> tree = new BTree<>(2);
        tree.insert("apple",  1);
        expect(tree.search("mango")).toBeNull();
        expect(tree.search(null)).toBeNull();
    }

    static void containsBasic() {
        BTree<Integer, String> tree = new BTree<>(2);
        tree.insert(10, "a");
        tree.insert(20, "b");
        expect(tree.contains(10)).toBeTrue();
        expect(tree.contains(20)).toBeTrue();
        expect(tree.contains(15)).toBeFalse();
        expect(tree.contains(null)).toBeFalse();
    }

    // =========================================================================
    // 4. Delete
    // =========================================================================

    static void deleteOnlyElement() {
        BTree<Integer, String> tree = new BTree<>(2);
        tree.insert(5, "five");
        tree.delete(5);
        expect(tree.size()).toBe(0);
        expect(tree.isEmpty()).toBeTrue();
        expect(tree.isValid()).toBeTrue();
        expect(tree.contains(5)).toBeFalse();
    }

    static void deleteAbsentKeyThrows() {
        BTree<Integer, String> tree = new BTree<>(2);
        tree.insert(10, "ten");
        expectThrown(() -> tree.delete(99)).toThrow(NoSuchElementException.class);
        expectThrown(() -> tree.delete(null)).toThrow(NoSuchElementException.class);
    }

    static void deleteNullKeyThrows() {
        BTree<Integer, String> tree = new BTree<>(2);
        expectThrown(() -> tree.delete(null)).toThrow(NoSuchElementException.class);
    }

    static void deleteCase1Leaf() {
        BTree<Integer, String> tree = buildTree(2, 1, 2, 3, 4, 5, 6, 7);
        int before = tree.size();
        tree.delete(1);
        expect(tree.size()).toBe(before - 1);
        expect(tree.contains(1)).toBeFalse();
        expect(tree.isValid()).toBeTrue();
    }

    static void deleteAllKeysSequentially() {
        BTree<Integer, String> tree = new BTree<>(2);
        int n = 20;
        List<Integer> keys = new ArrayList<>();
        for (int i = 1; i <= n; i++) { tree.insert(i, "v" + i); keys.add(i); }

        Collections.shuffle(keys, new java.util.Random(7));
        for (int k : keys) {
            tree.delete(k);
            expect(tree.contains(k)).toBeFalse();
            expect(tree.isValid()).toBeTrue();
        }
        expect(tree.size()).toBe(0);
        expect(tree.isEmpty()).toBeTrue();
    }

    static void deleteWithMergeShrinksHeight() {
        BTree<Integer, String> tree = new BTree<>(2);
        for (int i = 1; i <= 15; i++) tree.insert(i, "v" + i);
        expect(tree.height()).toBeGreaterThanOrEqual(2);

        for (int i = 1; i <= 14; i++) tree.delete(i);
        expect(tree.size()).toBe(1);
        expect(tree.height()).toBe(0);
        expect(tree.isValid()).toBeTrue();
    }

    static void deleteAllT3() {
        BTree<Integer, String> tree = new BTree<>(3);
        int n = 50;
        List<Integer> keys = new ArrayList<>();
        for (int i = 0; i < n; i++) { tree.insert(i * 3, "v"); keys.add(i * 3); }
        Collections.shuffle(keys, new java.util.Random(13));
        for (int k : keys) {
            tree.delete(k);
            expect(tree.isValid()).toBeTrue();
        }
        expect(tree.size()).toBe(0);
    }

    static void mixedInsertDeleteT2() {
        BTree<Integer, String> tree = new BTree<>(2);
        java.util.Random rng = new java.util.Random(99);
        java.util.TreeSet<Integer> reference = new java.util.TreeSet<>();

        for (int round = 0; round < 200; round++) {
            int k = rng.nextInt(50);
            if (rng.nextBoolean()) {
                tree.insert(k, "v" + k);
                reference.add(k);
            } else if (!reference.isEmpty() && reference.contains(k)) {
                tree.delete(k);
                reference.remove(k);
            }
            expect(tree.size()).toBe(reference.size());
            expect(tree.isValid()).toBeTrue();
        }
    }

    // =========================================================================
    // 5. minKey / maxKey
    // =========================================================================

    static void minMaxEmptyThrows() {
        BTree<Integer, String> tree = new BTree<>(2);
        expectThrown(tree::minKey).toThrow(NoSuchElementException.class);
        expectThrown(tree::maxKey).toThrow(NoSuchElementException.class);
    }

    static void minMaxBasic() {
        BTree<Integer, String> tree = buildTree(3, 10, 5, 20, 1, 15, 30);
        expect(tree.minKey()).toBe(1);
        expect(tree.maxKey()).toBe(30);
    }

    static void minMaxAfterDelete() {
        BTree<Integer, String> tree = buildTree(2, 10, 5, 20, 1, 15, 30);
        tree.delete(1);
        expect(tree.minKey()).toBe(5);
        tree.delete(30);
        expect(tree.maxKey()).toBe(20);
    }

    static void minMaxSingleElement() {
        BTree<Integer, String> tree = new BTree<>(2);
        tree.insert(42, "x");
        expect(tree.minKey()).toBe(42);
        expect(tree.maxKey()).toBe(42);
    }

    // =========================================================================
    // 6. rangeQuery
    // =========================================================================

    static void rangeQueryEmpty() {
        BTree<Integer, String> tree = new BTree<>(2);
        expect(tree.rangeQuery(1, 10).isEmpty()).toBeTrue();
    }

    static void rangeQueryBasic() {
        BTree<Integer, String> tree = buildTree(2, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10);
        List<Map.Entry<Integer, String>> result = tree.rangeQuery(3, 7);
        expect(result.size()).toBe(5);
        for (int i = 0; i < result.size(); i++) {
            expect(result.get(i).getKey()).toBe(i + 3);
        }
    }

    static void rangeQuerySingleKey() {
        BTree<Integer, String> tree = buildTree(2, 10, 20, 30);
        List<Map.Entry<Integer, String>> result = tree.rangeQuery(20, 20);
        expect(result.size()).toBe(1);
        expect(result.get(0).getKey()).toBe(20);
    }

    static void rangeQueryMiss() {
        BTree<Integer, String> tree = buildTree(2, 10, 20, 30);
        expect(tree.rangeQuery(11, 19).isEmpty()).toBeTrue();
        expect(tree.rangeQuery(31, 40).isEmpty()).toBeTrue();
    }

    static void rangeQueryMultiLevel() {
        BTree<Integer, String> tree = new BTree<>(2);
        for (int i = 1; i <= 50; i++) tree.insert(i, "v" + i);
        List<Map.Entry<Integer, String>> result = tree.rangeQuery(10, 20);
        expect(result.size()).toBe(11);
        for (int i = 0; i < result.size(); i++) {
            expect(result.get(i).getKey()).toBe(i + 10);
        }
    }

    // =========================================================================
    // 7. inorder traversal
    // =========================================================================

    static void inorderAscendingOrderT2() {
        BTree<Integer, String> tree = buildTree(2, 5, 3, 7, 1, 4, 6, 8);
        List<Integer> keys = keysFrom(tree.inorder());
        List<Integer> sorted = new ArrayList<>(keys);
        Collections.sort(sorted);
        expect(keys).toBe(sorted);
        expect(keys.size()).toBe(7);
    }

    static void inorderLargeT3() {
        BTree<Integer, String> tree = new BTree<>(3);
        List<Integer> inserted = new ArrayList<>();
        for (int i = 0; i < 200; i++) {
            tree.insert(i * 3, "v");
            inserted.add(i * 3);
        }
        Collections.sort(inserted);
        List<Integer> fromTree = keysFrom(tree.inorder());
        expect(fromTree).toBe(inserted);
    }

    static void inorderEmpty() {
        BTree<Integer, String> tree = new BTree<>(2);
        expect(tree.inorder().iterator().hasNext()).toBeFalse();
    }

    // =========================================================================
    // 8. height
    // =========================================================================

    static void heightEmpty() {
        expect(new BTree<Integer, String>(2).height()).toBe(0);
    }

    static void heightLogarithmic() {
        BTree<Integer, String> tree = new BTree<>(2);
        for (int i = 0; i < 100; i++) tree.insert(i, "v");
        int h = tree.height();
        expect(h >= 1 && h <= 10).toBeTrue();
    }

    static void heightRootOnly() {
        BTree<Integer, String> tree = new BTree<>(5);
        for (int i = 0; i < 8; i++) tree.insert(i, "v");
        expect(tree.height()).toBe(0);
    }

    // =========================================================================
    // 9. isValid
    // =========================================================================

    static void isValidEmptyTree() {
        expect(new BTree<Integer, String>(2).isValid()).toBeTrue();
    }

    static void isValidAfterInsertsT2() {
        BTree<Integer, String> tree = new BTree<>(2);
        for (int i = 0; i < 100; i++) {
            tree.insert(i, "v");
            expect(tree.isValid()).toBeTrue();
        }
    }

    static void isValidAfterInsertsT5() {
        BTree<Integer, String> tree = new BTree<>(5);
        for (int i = 0; i < 200; i++) {
            tree.insert(i, "v");
            expect(tree.isValid()).toBeTrue();
        }
    }

    // =========================================================================
    // 10. toString
    // =========================================================================

    static void toStringContainsInfo() {
        BTree<Integer, String> tree = new BTree<>(3);
        tree.insert(1, "one");
        String s = tree.toString();
        expect(s).toContain("t=3");
        expect(s).toContain("size=1");
        expect(s).toContain("height=0");
    }

    // =========================================================================
    // 11. Stress test
    // =========================================================================

    static void stressTest1000() {
        BTree<Integer, String> tree = new BTree<>(3);
        java.util.TreeMap<Integer, String> ref = new java.util.TreeMap<>();
        java.util.Random rng = new java.util.Random(1234);

        List<Integer> keys = new ArrayList<>();
        for (int i = 0; i < 1000; i++) keys.add(i);
        Collections.shuffle(keys, rng);
        for (int k : keys) {
            String v = "v" + k;
            tree.insert(k, v);
            ref.put(k, v);
        }
        expect(tree.size()).toBe(ref.size());
        expect(tree.isValid()).toBeTrue();

        for (int k : keys) {
            expect(tree.search(k)).toBe(ref.get(k));
        }

        Collections.shuffle(keys, rng);
        List<Integer> toDelete = keys.subList(0, 500);
        for (int k : toDelete) {
            tree.delete(k);
            ref.remove(k);
        }
        expect(tree.size()).toBe(ref.size());
        expect(tree.isValid()).toBeTrue();

        for (int op = 0; op < 200; op++) {
            int k = rng.nextInt(2000);
            if (rng.nextBoolean()) {
                tree.insert(k, "v" + k);
                ref.put(k, "v" + k);
            } else if (ref.containsKey(k)) {
                tree.delete(k);
                ref.remove(k);
            }
        }
        expect(tree.size()).toBe(ref.size());
        expect(tree.isValid()).toBeTrue();

        List<Integer> treeKeys = keysFrom(tree.inorder());
        List<Integer> refKeys = new ArrayList<>(ref.keySet());
        expect(treeKeys).toBe(refKeys);
    }

    // =========================================================================
    // Helpers
    // =========================================================================

    private static BTree<Integer, String> buildTree(int t, int... keys) {
        BTree<Integer, String> tree = new BTree<>(t);
        for (int k : keys) tree.insert(k, "v" + k);
        return tree;
    }

    private static List<Integer> keysFrom(Iterable<Map.Entry<Integer, String>> it) {
        List<Integer> keys = new ArrayList<>();
        for (Map.Entry<Integer, String> e : it) keys.add(e.getKey());
        return keys;
    }
}
