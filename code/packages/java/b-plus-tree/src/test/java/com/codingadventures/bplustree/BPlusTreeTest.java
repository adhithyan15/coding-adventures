// ============================================================================
// BPlusTreeTest.java — Exhaustive tests for BPlusTree<K,V> (DT12)
// ============================================================================
//
// Test strategy:
//   - Start with empty-tree edge cases.
//   - Then single-key and small-tree basics.
//   - Then split / merge mechanics verified through isValid() and structural
//     assertions (height, size, full-scan ordering).
//   - Then delete mechanics: no-underflow, borrow-right, borrow-left, merge.
//   - Then range scan and full scan against brute-force reference.
//   - Finally, a randomised stress test that mirrors every mutation in a
//     reference TreeMap and compares the entire keyspace after each step.
//
// Each test calls isValid() at the end to ensure all B+ tree invariants hold.
// ============================================================================

package com.codingadventures.bplustree;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.*;
import java.util.stream.Collectors;

public final class BPlusTreeTest {

    private BPlusTreeTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "emptyTree_size", BPlusTreeTest::emptyTree_size);
        add(suite, "emptyTree_isEmpty", BPlusTreeTest::emptyTree_isEmpty);
        add(suite, "emptyTree_height", BPlusTreeTest::emptyTree_height);
        add(suite, "emptyTree_searchReturnsNull", BPlusTreeTest::emptyTree_searchReturnsNull);
        add(suite, "emptyTree_containsFalse", BPlusTreeTest::emptyTree_containsFalse);
        add(suite, "emptyTree_fullScanEmpty", BPlusTreeTest::emptyTree_fullScanEmpty);
        add(suite, "emptyTree_rangeScanEmpty", BPlusTreeTest::emptyTree_rangeScanEmpty);
        add(suite, "emptyTree_iteratorEmpty", BPlusTreeTest::emptyTree_iteratorEmpty);
        add(suite, "emptyTree_minKeyThrows", BPlusTreeTest::emptyTree_minKeyThrows);
        add(suite, "emptyTree_maxKeyThrows", BPlusTreeTest::emptyTree_maxKeyThrows);
        add(suite, "emptyTree_deleteNoOp", BPlusTreeTest::emptyTree_deleteNoOp);
        add(suite, "emptyTree_isValid", BPlusTreeTest::emptyTree_isValid);

        add(suite, "constructor_defaultDegreeIs2", BPlusTreeTest::constructor_defaultDegreeIs2);
        add(suite, "constructor_degreeOne_throws", BPlusTreeTest::constructor_degreeOne_throws);
        add(suite, "constructor_degreeZero_throws", BPlusTreeTest::constructor_degreeZero_throws);
        add(suite, "constructor_degreeNegative_throws", BPlusTreeTest::constructor_degreeNegative_throws);

        add(suite, "nullKey_insert_throws", BPlusTreeTest::nullKey_insert_throws);
        add(suite, "nullKey_search_throws", BPlusTreeTest::nullKey_search_throws);
        add(suite, "nullKey_contains_throws", BPlusTreeTest::nullKey_contains_throws);
        add(suite, "nullKey_delete_throws", BPlusTreeTest::nullKey_delete_throws);
        add(suite, "nullKey_rangeScanLow_throws", BPlusTreeTest::nullKey_rangeScanLow_throws);
        add(suite, "nullKey_rangeScanHigh_throws", BPlusTreeTest::nullKey_rangeScanHigh_throws);
        add(suite, "rangeScan_invertedBounds_throws", BPlusTreeTest::rangeScan_invertedBounds_throws);
        add(suite, "contains_withNullValue_returnsTrue", BPlusTreeTest::contains_withNullValue_returnsTrue);

        add(suite, "singleKey_insert_size1", BPlusTreeTest::singleKey_insert_size1);
        add(suite, "singleKey_search_found", BPlusTreeTest::singleKey_search_found);
        add(suite, "singleKey_contains", BPlusTreeTest::singleKey_contains);
        add(suite, "singleKey_height0", BPlusTreeTest::singleKey_height0);
        add(suite, "singleKey_minMaxKey", BPlusTreeTest::singleKey_minMaxKey);
        add(suite, "singleKey_fullScan", BPlusTreeTest::singleKey_fullScan);
        add(suite, "singleKey_delete_thenEmpty", BPlusTreeTest::singleKey_delete_thenEmpty);
        add(suite, "singleKey_isValid", BPlusTreeTest::singleKey_isValid);

        add(suite, "update_replacesValue", BPlusTreeTest::update_replacesValue);
        add(suite, "update_manyDuplicates_sizeUnchanged", BPlusTreeTest::update_manyDuplicates_sizeUnchanged);
        add(suite, "update_afterSplit_replacesValue", BPlusTreeTest::update_afterSplit_replacesValue);

        add(suite, "leafSplit_heightBeforeAndAfter", BPlusTreeTest::leafSplit_heightBeforeAndAfter);
        add(suite, "leafSplit_separatorStaysInRightLeaf", BPlusTreeTest::leafSplit_separatorStaysInRightLeaf);
        add(suite, "leafSplit_fullScanOrdered", BPlusTreeTest::leafSplit_fullScanOrdered);
        add(suite, "leafSplit_linkedListIntact", BPlusTreeTest::leafSplit_linkedListIntact);
        add(suite, "multipleSplits_sizeAndOrder", BPlusTreeTest::multipleSplits_sizeAndOrder);
        add(suite, "multipleSplits_reverseOrder", BPlusTreeTest::multipleSplits_reverseOrder);
        add(suite, "multipleSplits_randomOrder", BPlusTreeTest::multipleSplits_randomOrder);

        add(suite, "height_growsMonotonically", BPlusTreeTest::height_growsMonotonically);

        add(suite, "rangeScan_exactBounds", BPlusTreeTest::rangeScan_exactBounds);
        add(suite, "rangeScan_entireTree", BPlusTreeTest::rangeScan_entireTree);
        add(suite, "rangeScan_noResults", BPlusTreeTest::rangeScan_noResults);
        add(suite, "rangeScan_singleKey", BPlusTreeTest::rangeScan_singleKey);
        add(suite, "rangeScan_lowEqualsHigh_absent", BPlusTreeTest::rangeScan_lowEqualsHigh_absent);
        add(suite, "rangeScan_crossesLeafBoundary", BPlusTreeTest::rangeScan_crossesLeafBoundary);
        add(suite, "rangeScan_leftOpenBoundary", BPlusTreeTest::rangeScan_leftOpenBoundary);
        add(suite, "rangeScan_rightOpenBoundary", BPlusTreeTest::rangeScan_rightOpenBoundary);
        add(suite, "rangeScan_bruteForce", BPlusTreeTest::rangeScan_bruteForce);

        add(suite, "fullScan_emptyTree", BPlusTreeTest::fullScan_emptyTree);
        add(suite, "fullScan_sortedResult", BPlusTreeTest::fullScan_sortedResult);
        add(suite, "iterator_matchesFullScan", BPlusTreeTest::iterator_matchesFullScan);

        add(suite, "minMaxKey_singleKey", BPlusTreeTest::minMaxKey_singleKey);
        add(suite, "minMaxKey_multipleKeys", BPlusTreeTest::minMaxKey_multipleKeys);
        add(suite, "minMaxKey_afterInsertSmaller", BPlusTreeTest::minMaxKey_afterInsertSmaller);
        add(suite, "minMaxKey_afterInsertLarger", BPlusTreeTest::minMaxKey_afterInsertLarger);

        add(suite, "delete_noUnderflow_found", BPlusTreeTest::delete_noUnderflow_found);
        add(suite, "delete_noUnderflow_notPresent_noOp", BPlusTreeTest::delete_noUnderflow_notPresent_noOp);
        add(suite, "delete_allThree_empty", BPlusTreeTest::delete_allThree_empty);
        add(suite, "delete_borrowFromRight", BPlusTreeTest::delete_borrowFromRight);
        add(suite, "delete_borrowFromLeft", BPlusTreeTest::delete_borrowFromLeft);
        add(suite, "delete_mergeThenHeightDecreases", BPlusTreeTest::delete_mergeThenHeightDecreases);
        add(suite, "delete_mergePreservesLinkedList", BPlusTreeTest::delete_mergePreservesLinkedList);

        add(suite, "deleteAll_sequential", BPlusTreeTest::deleteAll_sequential);
        add(suite, "deleteAll_reverseOrder", BPlusTreeTest::deleteAll_reverseOrder);
        add(suite, "deleteAll_randomOrder", BPlusTreeTest::deleteAll_randomOrder);

        add(suite, "separatorInvariant_afterInserts", BPlusTreeTest::separatorInvariant_afterInserts);
        add(suite, "separatorInvariant_afterDeletes", BPlusTreeTest::separatorInvariant_afterDeletes);

        for (int t : new int[]{2, 3, 4, 5, 10}) {
            final int degree = t;
            add(suite, "parameterisedDegree_insertAndSearch/t" + degree, () -> parameterisedDegree_insertAndSearch(degree));
            add(suite, "parameterisedDegree_deleteAll/t" + degree, () -> parameterisedDegree_deleteAll(degree));
        }

        add(suite, "stringKeys_insertAndSearch", BPlusTreeTest::stringKeys_insertAndSearch);
        add(suite, "stringKeys_fullScanSorted", BPlusTreeTest::stringKeys_fullScanSorted);
        add(suite, "negativeKeys_insertAndScan", BPlusTreeTest::negativeKeys_insertAndScan);
        add(suite, "largeKeys_insertAndScan", BPlusTreeTest::largeKeys_insertAndScan);
        add(suite, "linkedList_integrityAfterMixedOps", BPlusTreeTest::linkedList_integrityAfterMixedOps);
        add(suite, "stress_randomOps_matchesTreeMap", BPlusTreeTest::stress_randomOps_matchesTreeMap);
        add(suite, "stress_largeTree_t4", BPlusTreeTest::stress_largeTree_t4);
        add(suite, "stress_repeatInsertDelete", BPlusTreeTest::stress_repeatInsertDelete);
        add(suite, "toString_containsSizeAndHeight", BPlusTreeTest::toString_containsSizeAndHeight);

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

    // ─────────────────────────────────────────────────────────────────────────
    // Helpers
    // ─────────────────────────────────────────────────────────────────────────

    private static <K, V> List<K> keys(List<Map.Entry<K, V>> entries) {
        return entries.stream().map(Map.Entry::getKey).collect(Collectors.toList());
    }

    private static <K, V> List<V> values(List<Map.Entry<K, V>> entries) {
        return entries.stream().map(Map.Entry::getValue).collect(Collectors.toList());
    }

    private static BPlusTree<Integer, String> treeOf(int t, int... keys) {
        BPlusTree<Integer, String> tree = new BPlusTree<>(t);
        for (int k : keys) tree.insert(k, "v" + k);
        return tree;
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 1. Empty-Tree Edge Cases
    // ─────────────────────────────────────────────────────────────────────────

    static void emptyTree_size() {
        BPlusTree<Integer, String> tree = new BPlusTree<>();
        expect(tree.size()).toBe(0);
    }

    static void emptyTree_isEmpty() {
        expect(new BPlusTree<Integer, String>().isEmpty()).toBeTrue();
    }

    static void emptyTree_height() {
        expect(new BPlusTree<Integer, String>().height()).toBe(0);
    }

    static void emptyTree_searchReturnsNull() {
        expect(new BPlusTree<Integer, String>().search(42)).toBeNull();
    }

    static void emptyTree_containsFalse() {
        expect(new BPlusTree<Integer, String>().contains(1)).toBeFalse();
    }

    static void emptyTree_fullScanEmpty() {
        expect(new BPlusTree<Integer, String>().fullScan().isEmpty()).toBeTrue();
    }

    static void emptyTree_rangeScanEmpty() {
        expect(new BPlusTree<Integer, String>().rangeScan(1, 100).isEmpty()).toBeTrue();
    }

    static void emptyTree_iteratorEmpty() {
        expect(new BPlusTree<Integer, String>().iterator().hasNext()).toBeFalse();
    }

    static void emptyTree_minKeyThrows() {
        expectThrown(() -> new BPlusTree<Integer, String>().minKey()).toThrow(NoSuchElementException.class);
    }

    static void emptyTree_maxKeyThrows() {
        expectThrown(() -> new BPlusTree<Integer, String>().maxKey()).toThrow(NoSuchElementException.class);
    }

    static void emptyTree_deleteNoOp() {
        BPlusTree<Integer, String> tree = new BPlusTree<>();
        expectThrown(() -> tree.delete(5)).not().toThrow();
        expect(tree.size()).toBe(0);
        expect(tree.isValid()).toBeTrue();
    }

    static void emptyTree_isValid() {
        expect(new BPlusTree<Integer, String>().isValid()).toBeTrue();
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 2. Constructor Validation
    // ─────────────────────────────────────────────────────────────────────────

    static void constructor_defaultDegreeIs2() {
        BPlusTree<String, Integer> tree = new BPlusTree<>();
        expect(tree.isEmpty()).toBeTrue();
        expect(tree.isValid()).toBeTrue();
    }

    static void constructor_degreeOne_throws() {
        expectThrown(() -> new BPlusTree<>(1)).toThrow(IllegalArgumentException.class);
    }

    static void constructor_degreeZero_throws() {
        expectThrown(() -> new BPlusTree<>(0)).toThrow(IllegalArgumentException.class);
    }

    static void constructor_degreeNegative_throws() {
        expectThrown(() -> new BPlusTree<>(-5)).toThrow(IllegalArgumentException.class);
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 2b. Null-Key and Inverted-Bounds Validation
    // ─────────────────────────────────────────────────────────────────────────

    static void nullKey_insert_throws() {
        BPlusTree<String, String> tree = new BPlusTree<>();
        expectThrown(() -> tree.insert(null, "v")).toThrow(NullPointerException.class);
    }

    static void nullKey_search_throws() {
        BPlusTree<String, String> tree = new BPlusTree<>();
        expectThrown(() -> tree.search(null)).toThrow(NullPointerException.class);
    }

    static void nullKey_contains_throws() {
        BPlusTree<String, String> tree = new BPlusTree<>();
        expectThrown(() -> tree.contains(null)).toThrow(NullPointerException.class);
    }

    static void nullKey_delete_throws() {
        BPlusTree<String, String> tree = new BPlusTree<>();
        expectThrown(() -> tree.delete(null)).toThrow(NullPointerException.class);
    }

    static void nullKey_rangeScanLow_throws() {
        BPlusTree<Integer, String> tree = new BPlusTree<>();
        expectThrown(() -> tree.rangeScan(null, 10)).toThrow(NullPointerException.class);
    }

    static void nullKey_rangeScanHigh_throws() {
        BPlusTree<Integer, String> tree = new BPlusTree<>();
        expectThrown(() -> tree.rangeScan(1, null)).toThrow(NullPointerException.class);
    }

    static void rangeScan_invertedBounds_throws() {
        BPlusTree<Integer, String> tree = treeOf(2, 1, 2, 3);
        expectThrown(() -> tree.rangeScan(5, 1)).toThrow(IllegalArgumentException.class);
    }

    static void contains_withNullValue_returnsTrue() {
        BPlusTree<Integer, String> tree = new BPlusTree<>();
        tree.insert(42, null);
        expect(tree.contains(42)).toBeTrue();
        expect(tree.search(42)).toBeNull();
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 3. Single-Key Operations
    // ─────────────────────────────────────────────────────────────────────────

    static void singleKey_insert_size1() {
        BPlusTree<Integer, String> tree = new BPlusTree<>(2);
        tree.insert(42, "answer");
        expect(tree.size()).toBe(1);
        expect(tree.isEmpty()).toBeFalse();
    }

    static void singleKey_search_found() {
        BPlusTree<Integer, String> tree = new BPlusTree<>(2);
        tree.insert(42, "answer");
        expect(tree.search(42)).toBe("answer");
    }

    static void singleKey_contains() {
        BPlusTree<Integer, String> tree = new BPlusTree<>(2);
        tree.insert(42, "answer");
        expect(tree.contains(42)).toBeTrue();
        expect(tree.contains(0)).toBeFalse();
    }

    static void singleKey_height0() {
        BPlusTree<Integer, String> tree = new BPlusTree<>(2);
        tree.insert(42, "answer");
        expect(tree.height()).toBe(0);
    }

    static void singleKey_minMaxKey() {
        BPlusTree<Integer, String> tree = new BPlusTree<>(2);
        tree.insert(42, "answer");
        expect(tree.minKey()).toBe(42);
        expect(tree.maxKey()).toBe(42);
    }

    static void singleKey_fullScan() {
        BPlusTree<Integer, String> tree = new BPlusTree<>(2);
        tree.insert(10, "ten");
        List<Map.Entry<Integer, String>> scan = tree.fullScan();
        expect(keys(scan)).toBe(List.of(10));
        expect(values(scan)).toBe(List.of("ten"));
    }

    static void singleKey_delete_thenEmpty() {
        BPlusTree<Integer, String> tree = new BPlusTree<>(2);
        tree.insert(10, "ten");
        tree.delete(10);
        expect(tree.size()).toBe(0);
        expect(tree.isEmpty()).toBeTrue();
        expect(tree.search(10)).toBeNull();
        expect(tree.isValid()).toBeTrue();
    }

    static void singleKey_isValid() {
        BPlusTree<Integer, String> tree = new BPlusTree<>(2);
        tree.insert(10, "ten");
        expect(tree.isValid()).toBeTrue();
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 4. In-Place Update (Duplicate Key)
    // ─────────────────────────────────────────────────────────────────────────

    static void update_replacesValue() {
        BPlusTree<Integer, String> tree = new BPlusTree<>(2);
        tree.insert(5, "five");
        tree.insert(5, "FIVE");
        expect(tree.size()).toBe(1);
        expect(tree.search(5)).toBe("FIVE");
    }

    static void update_manyDuplicates_sizeUnchanged() {
        BPlusTree<Integer, String> tree = new BPlusTree<>(2);
        for (int i = 0; i < 100; i++) {
            tree.insert(42, "v" + i);
        }
        expect(tree.size()).toBe(1);
        expect(tree.search(42)).toBe("v99");
        expect(tree.isValid()).toBeTrue();
    }

    static void update_afterSplit_replacesValue() {
        BPlusTree<Integer, String> tree = treeOf(2, 1, 2, 3, 4, 5);
        expect(tree.height()).toBeGreaterThanOrEqual(1);
        tree.insert(3, "three-updated");
        expect(tree.search(3)).toBe("three-updated");
        expect(tree.size()).toBe(5);
        expect(tree.isValid()).toBeTrue();
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 5. Leaf-Split Mechanics (t=2)
    // ─────────────────────────────────────────────────────────────────────────

    static void leafSplit_heightBeforeAndAfter() {
        BPlusTree<Integer, String> tree = new BPlusTree<>(2);
        tree.insert(1, "one");
        tree.insert(2, "two");
        tree.insert(3, "three");
        expect(tree.height()).toBe(0);
        tree.insert(4, "four");
        expect(tree.height()).toBe(1);
    }

    static void leafSplit_separatorStaysInRightLeaf() {
        BPlusTree<Integer, String> tree = treeOf(2, 1, 2, 3, 4);
        expect(tree.search(3)).toBe("v3");
        expect(tree.isValid()).toBeTrue();
    }

    static void leafSplit_fullScanOrdered() {
        BPlusTree<Integer, String> tree = treeOf(2, 1, 2, 3, 4);
        expect(keys(tree.fullScan())).toBe(List.of(1, 2, 3, 4));
    }

    static void leafSplit_linkedListIntact() {
        BPlusTree<Integer, String> tree = treeOf(2, 1, 2, 3, 4);
        expect(tree.fullScan().size()).toBe(4);
    }

    static void multipleSplits_sizeAndOrder() {
        BPlusTree<Integer, String> tree = treeOf(2, 1, 2, 3, 4, 5, 6, 7, 8);
        expect(tree.size()).toBe(8);
        expect(keys(tree.fullScan())).toBe(List.of(1, 2, 3, 4, 5, 6, 7, 8));
        expect(tree.isValid()).toBeTrue();
    }

    static void multipleSplits_reverseOrder() {
        BPlusTree<Integer, String> tree = treeOf(2, 8, 7, 6, 5, 4, 3, 2, 1);
        expect(tree.size()).toBe(8);
        expect(keys(tree.fullScan())).toBe(List.of(1, 2, 3, 4, 5, 6, 7, 8));
        expect(tree.isValid()).toBeTrue();
    }

    static void multipleSplits_randomOrder() {
        int[] shuffled = {5, 1, 8, 3, 7, 2, 6, 4};
        BPlusTree<Integer, String> tree = treeOf(2, shuffled);
        expect(tree.size()).toBe(8);
        expect(keys(tree.fullScan())).toBe(List.of(1, 2, 3, 4, 5, 6, 7, 8));
        expect(tree.isValid()).toBeTrue();
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 6. Height Behaviour (t=2)
    // ─────────────────────────────────────────────────────────────────────────

    static void height_growsMonotonically() {
        BPlusTree<Integer, String> tree = new BPlusTree<>(2);
        int lastHeight = 0;
        for (int i = 0; i < 50; i++) {
            tree.insert(i, "v" + i);
            int h = tree.height();
            expect(h).toBeGreaterThanOrEqual(lastHeight);
            lastHeight = h;
        }
        expect(lastHeight).toBeGreaterThanOrEqual(2);
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 7. Range Scan
    // ─────────────────────────────────────────────────────────────────────────

    static void rangeScan_exactBounds() {
        BPlusTree<Integer, String> tree = treeOf(2, 1, 2, 3, 4, 5);
        List<Map.Entry<Integer, String>> res = tree.rangeScan(2, 4);
        expect(keys(res)).toBe(List.of(2, 3, 4));
    }

    static void rangeScan_entireTree() {
        BPlusTree<Integer, String> tree = treeOf(2, 3, 1, 5, 2, 4);
        List<Map.Entry<Integer, String>> res = tree.rangeScan(1, 5);
        expect(keys(res)).toBe(List.of(1, 2, 3, 4, 5));
    }

    static void rangeScan_noResults() {
        BPlusTree<Integer, String> tree = treeOf(2, 1, 2, 3);
        expect(tree.rangeScan(10, 20).isEmpty()).toBeTrue();
    }

    static void rangeScan_singleKey() {
        BPlusTree<Integer, String> tree = treeOf(2, 1, 2, 3);
        List<Map.Entry<Integer, String>> res = tree.rangeScan(2, 2);
        expect(keys(res)).toBe(List.of(2));
    }

    static void rangeScan_lowEqualsHigh_absent() {
        BPlusTree<Integer, String> tree = treeOf(2, 1, 3, 5);
        expect(tree.rangeScan(2, 2).isEmpty()).toBeTrue();
    }

    static void rangeScan_crossesLeafBoundary() {
        BPlusTree<Integer, String> tree = treeOf(2, 1, 2, 3, 4, 5, 6);
        List<Map.Entry<Integer, String>> res = tree.rangeScan(2, 5);
        expect(keys(res)).toBe(List.of(2, 3, 4, 5));
    }

    static void rangeScan_leftOpenBoundary() {
        BPlusTree<Integer, String> tree = treeOf(2, 1, 2, 3, 4, 5);
        List<Map.Entry<Integer, String>> res = tree.rangeScan(1, 3);
        expect(keys(res)).toBe(List.of(1, 2, 3));
    }

    static void rangeScan_rightOpenBoundary() {
        BPlusTree<Integer, String> tree = treeOf(2, 1, 2, 3, 4, 5);
        List<Map.Entry<Integer, String>> res = tree.rangeScan(3, 5);
        expect(keys(res)).toBe(List.of(3, 4, 5));
    }

    static void rangeScan_bruteForce() {
        int n = 20;
        BPlusTree<Integer, String> tree = new BPlusTree<>(3);
        for (int i = 1; i <= n; i++) tree.insert(i, "v" + i);

        for (int lo = 1; lo <= n; lo++) {
            for (int hi = lo; hi <= n; hi++) {
                List<Integer> got = keys(tree.rangeScan(lo, hi));
                List<Integer> expected = new ArrayList<>();
                for (int k = lo; k <= hi; k++) expected.add(k);
                expect(got).toBe(expected);
            }
        }
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 8. Full Scan and Iterator
    // ─────────────────────────────────────────────────────────────────────────

    static void fullScan_emptyTree() {
        expect(new BPlusTree<Integer, String>().fullScan().isEmpty()).toBeTrue();
    }

    static void fullScan_sortedResult() {
        int[] shuffled = {9, 3, 7, 1, 5, 2, 8, 4, 6, 10};
        BPlusTree<Integer, String> tree = treeOf(2, shuffled);
        List<Integer> ks = keys(tree.fullScan());
        for (int i = 1; i < ks.size(); i++) {
            expect(ks.get(i - 1)).toBeLessThan(ks.get(i));
        }
    }

    static void iterator_matchesFullScan() {
        BPlusTree<Integer, String> tree = treeOf(2, 5, 3, 7, 1, 4, 6, 2);
        List<Map.Entry<Integer, String>> scan = tree.fullScan();
        List<Map.Entry<Integer, String>> iter = new ArrayList<>();
        for (Map.Entry<Integer, String> e : tree) iter.add(e);
        expect(keys(iter)).toBe(keys(scan));
        expect(values(iter)).toBe(values(scan));
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 9. Min / Max Key
    // ─────────────────────────────────────────────────────────────────────────

    static void minMaxKey_singleKey() {
        BPlusTree<Integer, String> tree = new BPlusTree<>(2);
        tree.insert(42, "x");
        expect(tree.minKey()).toBe(42);
        expect(tree.maxKey()).toBe(42);
    }

    static void minMaxKey_multipleKeys() {
        BPlusTree<Integer, String> tree = treeOf(2, 5, 1, 8, 3, 7);
        expect(tree.minKey()).toBe(1);
        expect(tree.maxKey()).toBe(8);
    }

    static void minMaxKey_afterInsertSmaller() {
        BPlusTree<Integer, String> tree = treeOf(2, 5, 6, 7);
        tree.insert(1, "one");
        expect(tree.minKey()).toBe(1);
    }

    static void minMaxKey_afterInsertLarger() {
        BPlusTree<Integer, String> tree = treeOf(2, 1, 2, 3);
        tree.insert(100, "hundred");
        expect(tree.maxKey()).toBe(100);
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 10. Delete — No Underflow
    // ─────────────────────────────────────────────────────────────────────────

    static void delete_noUnderflow_found() {
        BPlusTree<Integer, String> tree = treeOf(2, 1, 2, 3);
        tree.delete(2);
        expect(tree.size()).toBe(2);
        expect(tree.search(2)).toBeNull();
        expect(keys(tree.fullScan())).toBe(List.of(1, 3));
        expect(tree.isValid()).toBeTrue();
    }

    static void delete_noUnderflow_notPresent_noOp() {
        BPlusTree<Integer, String> tree = treeOf(2, 1, 2, 3);
        tree.delete(99);
        expect(tree.size()).toBe(3);
        expect(tree.isValid()).toBeTrue();
    }

    static void delete_allThree_empty() {
        BPlusTree<Integer, String> tree = treeOf(2, 1, 2, 3);
        tree.delete(1);
        tree.delete(2);
        tree.delete(3);
        expect(tree.size()).toBe(0);
        expect(tree.isEmpty()).toBeTrue();
        expect(tree.isValid()).toBeTrue();
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 11. Delete — Borrow From Right Sibling
    // ─────────────────────────────────────────────────────────────────────────

    static void delete_borrowFromRight() {
        BPlusTree<Integer, String> tree = treeOf(2, 1, 2, 3, 4, 5);
        expect(tree.height()).toBeGreaterThanOrEqual(1);
        tree.delete(1);
        expect(tree.size()).toBe(4);
        expect(tree.search(1)).toBeNull();
        expect(keys(tree.fullScan())).toBe(List.of(2, 3, 4, 5));
        expect(tree.isValid()).toBeTrue();
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 12. Delete — Borrow From Left Sibling
    // ─────────────────────────────────────────────────────────────────────────

    static void delete_borrowFromLeft() {
        BPlusTree<Integer, String> tree = new BPlusTree<>(3);
        for (int i = 1; i <= 6; i++) tree.insert(i, "v" + i);
        tree.delete(6);
        tree.delete(5);
        expect(tree.size()).toBe(4);
        expect(keys(tree.fullScan())).toBe(List.of(1, 2, 3, 4));
        expect(tree.isValid()).toBeTrue();
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 13. Delete — Merge Leaves
    // ─────────────────────────────────────────────────────────────────────────

    static void delete_mergeThenHeightDecreases() {
        BPlusTree<Integer, String> tree = treeOf(2, 1, 2, 3, 4);
        expect(tree.height()).toBe(1);
        tree.delete(2);
        tree.delete(3);
        tree.delete(4);
        expect(tree.size()).toBe(1);
        expect(tree.height()).toBe(0);
        expect(tree.isValid()).toBeTrue();
    }

    static void delete_mergePreservesLinkedList() {
        BPlusTree<Integer, String> tree = treeOf(2, 1, 2, 3, 4, 5, 6);
        tree.delete(3);
        tree.delete(4);
        List<Integer> remaining = keys(tree.fullScan());
        expect(remaining).toBe(List.of(1, 2, 5, 6));
        expect(tree.isValid()).toBeTrue();
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 14. Delete All Keys
    // ─────────────────────────────────────────────────────────────────────────

    static void deleteAll_sequential() {
        int n = 20;
        BPlusTree<Integer, String> tree = treeOf(2, intRange(1, n));
        for (int i = 1; i <= n; i++) {
            tree.delete(i);
            expect(tree.isValid()).toBeTrue();
        }
        expect(tree.size()).toBe(0);
        expect(tree.isEmpty()).toBeTrue();
    }

    static void deleteAll_reverseOrder() {
        int n = 20;
        BPlusTree<Integer, String> tree = treeOf(2, intRange(1, n));
        for (int i = n; i >= 1; i--) {
            tree.delete(i);
            expect(tree.isValid()).toBeTrue();
        }
        expect(tree.size()).toBe(0);
    }

    static void deleteAll_randomOrder() {
        int n = 30;
        int[] keys = intRange(1, n);
        shuffleArray(keys, new Random(42));
        BPlusTree<Integer, String> tree = treeOf(2, intRange(1, n));
        for (int k : keys) {
            tree.delete(k);
            expect(tree.isValid()).toBeTrue();
        }
        expect(tree.size()).toBe(0);
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 15. Routing Invariant (Separator Key Check)
    // ─────────────────────────────────────────────────────────────────────────

    static void separatorInvariant_afterInserts() {
        BPlusTree<Integer, String> tree = new BPlusTree<>(2);
        for (int i : new int[]{10, 20, 5, 15, 25, 1, 12, 18, 22}) {
            tree.insert(i, "v" + i);
            expect(tree.isValid()).toBeTrue();
        }
    }

    static void separatorInvariant_afterDeletes() {
        BPlusTree<Integer, String> tree = treeOf(2, 5, 10, 15, 20, 25, 30);
        for (int k : new int[]{15, 5, 25, 10}) {
            tree.delete(k);
            expect(tree.search(k)).toBeNull();
            expect(tree.isValid()).toBeTrue();
        }
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 16. Various Minimum Degrees
    // ─────────────────────────────────────────────────────────────────────────

    static void parameterisedDegree_insertAndSearch(int t) {
        BPlusTree<Integer, String> tree = new BPlusTree<>(t);
        int n = 4 * t * t;
        for (int i = 1; i <= n; i++) tree.insert(i, "v" + i);
        expect(tree.size()).toBe(n);
        for (int i = 1; i <= n; i++) expect(tree.search(i)).toBe("v" + i);
        expect(tree.isValid()).toBeTrue();
    }

    static void parameterisedDegree_deleteAll(int t) {
        int n = 3 * t;
        BPlusTree<Integer, String> tree = treeOf(t, intRange(1, n));
        for (int i = 1; i <= n; i++) {
            tree.delete(i);
            expect(tree.isValid()).toBeTrue();
        }
        expect(tree.size()).toBe(0);
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 17. String Keys (non-Integer key type)
    // ─────────────────────────────────────────────────────────────────────────

    static void stringKeys_insertAndSearch() {
        BPlusTree<String, Integer> tree = new BPlusTree<>(2);
        tree.insert("banana", 2);
        tree.insert("apple", 1);
        tree.insert("cherry", 3);
        tree.insert("date", 4);
        tree.insert("elderberry", 5);

        expect(tree.search("apple")).toBe(1);
        expect(tree.search("cherry")).toBe(3);
        expect(tree.search("fig")).toBeNull();
    }

    static void stringKeys_fullScanSorted() {
        BPlusTree<String, Integer> tree = new BPlusTree<>(2);
        String[] words = {"fig", "apple", "cherry", "banana", "elderberry", "date"};
        for (int i = 0; i < words.length; i++) tree.insert(words[i], i);

        List<String> ks = keys(tree.fullScan());
        List<String> sorted = Arrays.stream(words).sorted().collect(Collectors.toList());
        expect(ks).toBe(sorted);
        expect(tree.isValid()).toBeTrue();
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 18. Negative and Large Keys
    // ─────────────────────────────────────────────────────────────────────────

    static void negativeKeys_insertAndScan() {
        BPlusTree<Integer, String> tree = new BPlusTree<>(2);
        for (int i = -5; i <= 5; i++) tree.insert(i, "v" + i);
        List<Integer> ks = keys(tree.fullScan());
        for (int i = 1; i < ks.size(); i++) {
            expect(ks.get(i - 1)).toBeLessThan(ks.get(i));
        }
        expect(tree.size()).toBe(11);
        expect(tree.isValid()).toBeTrue();
    }

    static void largeKeys_insertAndScan() {
        BPlusTree<Integer, String> tree = new BPlusTree<>(4);
        tree.insert(Integer.MAX_VALUE, "max");
        tree.insert(Integer.MIN_VALUE, "min");
        tree.insert(0, "zero");
        expect(tree.minKey()).toBe(Integer.MIN_VALUE);
        expect(tree.maxKey()).toBe(Integer.MAX_VALUE);
        expect(tree.size()).toBe(3);
        expect(tree.isValid()).toBeTrue();
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 19. Linked-List Integrity After Mixed Operations
    // ─────────────────────────────────────────────────────────────────────────

    static void linkedList_integrityAfterMixedOps() {
        BPlusTree<Integer, String> tree = new BPlusTree<>(2);
        Random rng = new Random(7);
        TreeMap<Integer, String> ref = new TreeMap<>();
        int[] candidates = intRange(1, 30);
        for (int i = 0; i < 60; i++) {
            int k = candidates[rng.nextInt(candidates.length)];
            if (rng.nextBoolean()) {
                tree.insert(k, "v" + k);
                ref.put(k, "v" + k);
            } else {
                tree.delete(k);
                ref.remove(k);
            }
            expect(keys(tree.fullScan())).toBe(new ArrayList<>(ref.keySet()));
        }
        expect(tree.isValid()).toBeTrue();
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 20. Stress Test vs TreeMap Reference
    // ─────────────────────────────────────────────────────────────────────────

    static void stress_randomOps_matchesTreeMap() {
        BPlusTree<Integer, String> tree = new BPlusTree<>(3);
        TreeMap<Integer, String> ref = new TreeMap<>();
        Random rng = new Random(12345);

        int ops = 500;
        int keySpace = 100;

        for (int i = 0; i < ops; i++) {
            int k = rng.nextInt(keySpace);
            if (rng.nextInt(3) > 0) {
                String v = "v" + k + "_" + i;
                tree.insert(k, v);
                ref.put(k, v);
            } else {
                tree.delete(k);
                ref.remove(k);
            }
            for (int check : new int[]{k, rng.nextInt(keySpace)}) {
                expect(tree.search(check)).toBe(ref.get(check));
            }
        }

        expect(tree.size()).toBe(ref.size());
        expect(keys(tree.fullScan())).toBe(new ArrayList<>(ref.keySet()));
        for (Map.Entry<Integer, String> e : ref.entrySet()) {
            expect(tree.search(e.getKey())).toBe(e.getValue());
        }
        expect(tree.isValid()).toBeTrue();
    }

    static void stress_largeTree_t4() {
        BPlusTree<Integer, String> tree = new BPlusTree<>(4);
        int n = 1000;
        for (int i = 1; i <= n; i++) tree.insert(i, "v" + i);
        expect(tree.size()).toBe(n);
        expect(tree.isValid()).toBeTrue();
        List<Map.Entry<Integer, String>> scan = tree.rangeScan(1, n);
        expect(scan.size()).toBe(n);
        expect(scan.get(0).getKey()).toBe(1);
        expect(scan.get(n - 1).getKey()).toBe(n);
        for (int i = 2; i <= n; i += 2) tree.delete(i);
        expect(tree.size()).toBe(n / 2);
        expect(tree.isValid()).toBeTrue();
        List<Integer> ks = keys(tree.fullScan());
        for (int k : ks) expect(k % 2 != 0).toBeTrue();
    }

    static void stress_repeatInsertDelete() {
        BPlusTree<Integer, String> tree = new BPlusTree<>(2);
        for (int round = 0; round < 10; round++) {
            for (int i = 1; i <= 20; i++) tree.insert(i, "r" + round + "_" + i);
            expect(tree.isValid()).toBeTrue();
            expect(tree.size()).toBe(20);
            for (int i = 1; i <= 20; i++) tree.delete(i);
            expect(tree.isValid()).toBeTrue();
            expect(tree.size()).toBe(0);
        }
    }

    // ─────────────────────────────────────────────────────────────────────────
    // 21. toString Smoke Test
    // ─────────────────────────────────────────────────────────────────────────

    static void toString_containsSizeAndHeight() {
        BPlusTree<Integer, String> tree = treeOf(2, 1, 2, 3, 4, 5);
        String s = tree.toString();
        expect(s).toContain("size=5");
        expect(s).toContain("height=");
        expect(s).toContain("t=2");
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Private test utilities
    // ─────────────────────────────────────────────────────────────────────────

    private static int[] intRange(int from, int to) {
        int[] arr = new int[to - from + 1];
        for (int i = 0; i < arr.length; i++) arr[i] = from + i;
        return arr;
    }

    private static void shuffleArray(int[] arr, Random rng) {
        for (int i = arr.length - 1; i > 0; i--) {
            int j = rng.nextInt(i + 1);
            int tmp = arr[i]; arr[i] = arr[j]; arr[j] = tmp;
        }
    }
}
