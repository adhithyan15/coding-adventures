package com.codingadventures.bst;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.List;

public final class BinarySearchTreeTest {

    private BinarySearchTreeTest() {}

    public static void register(Suite suite) {
        add(suite, "bst/emptyTreeHasSizeZeroAndHeightMinusOne", BinarySearchTreeTest::emptyTreeHasSizeZeroAndHeightMinusOne);
        add(suite, "bst/singleInsertProducesRootWithSizeOneAndHeightZero", BinarySearchTreeTest::singleInsertProducesRootWithSizeOneAndHeightZero);
        add(suite, "bst/fromSortedListBuildsBalancedTree", BinarySearchTreeTest::fromSortedListBuildsBalancedTree);
        add(suite, "bst/fromSortedListEmptyProducesEmptyTree", BinarySearchTreeTest::fromSortedListEmptyProducesEmptyTree);

        add(suite, "bst/insertedElementsAreSortedByInorder", BinarySearchTreeTest::insertedElementsAreSortedByInorder);
        add(suite, "bst/insertDuplicateIsNoOp", BinarySearchTreeTest::insertDuplicateIsNoOp);
        add(suite, "bst/insertNullThrows", BinarySearchTreeTest::insertNullThrows);

        add(suite, "bst/searchFindsExistingValues", BinarySearchTreeTest::searchFindsExistingValues);
        add(suite, "bst/searchReturnsNullForMissingValues", BinarySearchTreeTest::searchReturnsNullForMissingValues);
        add(suite, "bst/containsReturnsTrueForPresentValues", BinarySearchTreeTest::containsReturnsTrueForPresentValues);
        add(suite, "bst/containsReturnsFalseForAbsentValues", BinarySearchTreeTest::containsReturnsFalseForAbsentValues);

        add(suite, "bst/deleteLeafRemovesElement", BinarySearchTreeTest::deleteLeafRemovesElement);
        add(suite, "bst/deleteNodeWithOneChild", BinarySearchTreeTest::deleteNodeWithOneChild);
        add(suite, "bst/deleteNodeWithTwoChildrenUsesSuccessor", BinarySearchTreeTest::deleteNodeWithTwoChildrenUsesSuccessor);
        add(suite, "bst/deleteAbsentValueIsNoOp", BinarySearchTreeTest::deleteAbsentValueIsNoOp);
        add(suite, "bst/deleteNullThrows", BinarySearchTreeTest::deleteNullThrows);
        add(suite, "bst/deleteAllElementsLeavesEmptyTree", BinarySearchTreeTest::deleteAllElementsLeavesEmptyTree);

        add(suite, "bst/minValueReturnsSmallestElement", BinarySearchTreeTest::minValueReturnsSmallestElement);
        add(suite, "bst/maxValueReturnsLargestElement", BinarySearchTreeTest::maxValueReturnsLargestElement);
        add(suite, "bst/minValueOnEmptyTreeReturnsEmpty", BinarySearchTreeTest::minValueOnEmptyTreeReturnsEmpty);
        add(suite, "bst/maxValueOnEmptyTreeReturnsEmpty", BinarySearchTreeTest::maxValueOnEmptyTreeReturnsEmpty);

        add(suite, "bst/predecessorReturnsPreviousValue", BinarySearchTreeTest::predecessorReturnsPreviousValue);
        add(suite, "bst/predecessorOfMinReturnsEmpty", BinarySearchTreeTest::predecessorOfMinReturnsEmpty);
        add(suite, "bst/successorReturnsNextValue", BinarySearchTreeTest::successorReturnsNextValue);
        add(suite, "bst/successorOfMaxReturnsEmpty", BinarySearchTreeTest::successorOfMaxReturnsEmpty);
        add(suite, "bst/predecessorAndSuccessorForAbsentValue", BinarySearchTreeTest::predecessorAndSuccessorForAbsentValue);

        add(suite, "bst/kthSmallestReturnsCorrectRankElement", BinarySearchTreeTest::kthSmallestReturnsCorrectRankElement);
        add(suite, "bst/kthSmallestOutOfRangeReturnsEmpty", BinarySearchTreeTest::kthSmallestOutOfRangeReturnsEmpty);
        add(suite, "bst/kthSmallestOnEmptyTreeReturnsEmpty", BinarySearchTreeTest::kthSmallestOnEmptyTreeReturnsEmpty);

        add(suite, "bst/rankReturnsCountOfElementsLessThanValue", BinarySearchTreeTest::rankReturnsCountOfElementsLessThanValue);
        add(suite, "bst/rankForAbsentValues", BinarySearchTreeTest::rankForAbsentValues);

        add(suite, "bst/isValidReturnsTrueForCorrectlyBuiltTree", BinarySearchTreeTest::isValidReturnsTrueForCorrectlyBuiltTree);
        add(suite, "bst/isValidReturnsTrueForEmptyTree", BinarySearchTreeTest::isValidReturnsTrueForEmptyTree);
        add(suite, "bst/isValidDetectsViolationOfBstProperty", BinarySearchTreeTest::isValidDetectsViolationOfBstProperty);
        add(suite, "bst/isValidDetectsSizeInvariantViolation", BinarySearchTreeTest::isValidDetectsSizeInvariantViolation);

        add(suite, "bst/heightOfSingleNodeIsZero", BinarySearchTreeTest::heightOfSingleNodeIsZero);
        add(suite, "bst/heightOfBalancedTreeIsLog2n", BinarySearchTreeTest::heightOfBalancedTreeIsLog2n);
        add(suite, "bst/toStringShowsRootAndSize", BinarySearchTreeTest::toStringShowsRootAndSize);

        add(suite, "bst/insertAndDeleteThousandElementsLeavesValidTree", BinarySearchTreeTest::insertAndDeleteThousandElementsLeavesValidTree);
        add(suite, "bst/randomInsertOrderPreservesOrderStatistics", BinarySearchTreeTest::randomInsertOrderPreservesOrderStatistics);
        add(suite, "bst/worksWithStringKeys", BinarySearchTreeTest::worksWithStringKeys);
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

    // -------------------------------------------------------------------------
    // Helpers
    // -------------------------------------------------------------------------

    private static BinarySearchTree<Integer> populated() {
        BinarySearchTree<Integer> t = new BinarySearchTree<>();
        for (int v : new int[]{5, 1, 8, 3, 7}) t.insert(v);
        return t;
    }

    // -------------------------------------------------------------------------
    // Construction
    // -------------------------------------------------------------------------

    static void emptyTreeHasSizeZeroAndHeightMinusOne() {
        BinarySearchTree<Integer> t = new BinarySearchTree<>();
        expect(t.size()).toBe(0);
        expect(t.height()).toBe(-1);
        expect(t.isEmpty()).toBeTrue();
    }

    static void singleInsertProducesRootWithSizeOneAndHeightZero() {
        BinarySearchTree<Integer> t = new BinarySearchTree<>();
        t.insert(42);
        expect(t.size()).toBe(1);
        expect(t.height()).toBe(0);
        expect(t.isEmpty()).toBeFalse();
    }

    static void fromSortedListBuildsBalancedTree() {
        BinarySearchTree<Integer> t = BinarySearchTree.fromSortedList(List.of(1, 2, 3, 4, 5, 6, 7));
        expect(t.toSortedList()).toBe(List.of(1, 2, 3, 4, 5, 6, 7));
        expect(t.height()).toBe(2);
        expect(t.size()).toBe(7);
        expect(t.isValid()).toBeTrue();
    }

    static void fromSortedListEmptyProducesEmptyTree() {
        BinarySearchTree<Integer> t = BinarySearchTree.fromSortedList(List.<Integer>of());
        expect(t.size()).toBe(0);
        expect(t.isEmpty()).toBeTrue();
    }

    // -------------------------------------------------------------------------
    // Insert
    // -------------------------------------------------------------------------

    static void insertedElementsAreSortedByInorder() {
        BinarySearchTree<Integer> t = populated();
        expect(t.toSortedList()).toBe(List.of(1, 3, 5, 7, 8));
        expect(t.size()).toBe(5);
    }

    static void insertDuplicateIsNoOp() {
        BinarySearchTree<Integer> t = populated();
        t.insert(5);
        expect(t.size()).toBe(5);
        expect(t.toSortedList()).toBe(List.of(1, 3, 5, 7, 8));
    }

    static void insertNullThrows() {
        BinarySearchTree<Integer> t = new BinarySearchTree<>();
        expectThrown(() -> t.insert(null)).toThrow(IllegalArgumentException.class);
    }

    // -------------------------------------------------------------------------
    // Search / contains
    // -------------------------------------------------------------------------

    static void searchFindsExistingValues() {
        BinarySearchTree<Integer> t = populated();
        expect(t.search(7)).toBeNotNull();
        expect(t.search(7).value).toBe(7);
    }

    static void searchReturnsNullForMissingValues() {
        BinarySearchTree<Integer> t = populated();
        expect(t.search(42)).toBeNull();
    }

    static void containsReturnsTrueForPresentValues() {
        BinarySearchTree<Integer> t = populated();
        expect(t.contains(1)).toBeTrue();
        expect(t.contains(5)).toBeTrue();
        expect(t.contains(8)).toBeTrue();
    }

    static void containsReturnsFalseForAbsentValues() {
        BinarySearchTree<Integer> t = populated();
        expect(t.contains(0)).toBeFalse();
        expect(t.contains(6)).toBeFalse();
        expect(t.contains(100)).toBeFalse();
    }

    // -------------------------------------------------------------------------
    // Delete
    // -------------------------------------------------------------------------

    static void deleteLeafRemovesElement() {
        BinarySearchTree<Integer> t = populated();
        t.delete(1);
        expect(t.contains(1)).toBeFalse();
        expect(t.size()).toBe(4);
        expect(t.isValid()).toBeTrue();
        expect(t.toSortedList()).toBe(List.of(3, 5, 7, 8));
    }

    static void deleteNodeWithOneChild() {
        BinarySearchTree<Integer> t = new BinarySearchTree<>();
        for (int v : new int[]{5, 3, 1}) t.insert(v);
        t.delete(3);
        expect(t.contains(3)).toBeFalse();
        expect(t.contains(1)).toBeTrue();
        expect(t.isValid()).toBeTrue();
    }

    static void deleteNodeWithTwoChildrenUsesSuccessor() {
        BinarySearchTree<Integer> t = populated();
        t.delete(5);
        expect(t.contains(5)).toBeFalse();
        expect(t.size()).toBe(4);
        expect(t.isValid()).toBeTrue();
        expect(t.toSortedList()).toBe(List.of(1, 3, 7, 8));
    }

    static void deleteAbsentValueIsNoOp() {
        BinarySearchTree<Integer> t = populated();
        t.delete(99);
        expect(t.size()).toBe(5);
        expect(t.isValid()).toBeTrue();
    }

    static void deleteNullThrows() {
        BinarySearchTree<Integer> t = new BinarySearchTree<>();
        expectThrown(() -> t.delete(null)).toThrow(IllegalArgumentException.class);
    }

    static void deleteAllElementsLeavesEmptyTree() {
        BinarySearchTree<Integer> t = populated();
        for (int v : new int[]{1, 3, 5, 7, 8}) t.delete(v);
        expect(t.size()).toBe(0);
        expect(t.isEmpty()).toBeTrue();
        expect(t.search(5)).toBeNull();
    }

    // -------------------------------------------------------------------------
    // Min / Max
    // -------------------------------------------------------------------------

    static void minValueReturnsSmallestElement() {
        expect(populated().minValue().orElseThrow()).toBe(1);
    }

    static void maxValueReturnsLargestElement() {
        expect(populated().maxValue().orElseThrow()).toBe(8);
    }

    static void minValueOnEmptyTreeReturnsEmpty() {
        expect(new BinarySearchTree<Integer>().minValue().isEmpty()).toBeTrue();
    }

    static void maxValueOnEmptyTreeReturnsEmpty() {
        expect(new BinarySearchTree<Integer>().maxValue().isEmpty()).toBeTrue();
    }

    // -------------------------------------------------------------------------
    // Predecessor / Successor
    // -------------------------------------------------------------------------

    static void predecessorReturnsPreviousValue() {
        BinarySearchTree<Integer> t = populated();
        expect(t.predecessor(5).orElseThrow()).toBe(3);
        expect(t.predecessor(8).orElseThrow()).toBe(7);
        expect(t.predecessor(3).orElseThrow()).toBe(1);
    }

    static void predecessorOfMinReturnsEmpty() {
        expect(populated().predecessor(1).isEmpty()).toBeTrue();
    }

    static void successorReturnsNextValue() {
        BinarySearchTree<Integer> t = populated();
        expect(t.successor(5).orElseThrow()).toBe(7);
        expect(t.successor(1).orElseThrow()).toBe(3);
    }

    static void successorOfMaxReturnsEmpty() {
        expect(populated().successor(8).isEmpty()).toBeTrue();
    }

    static void predecessorAndSuccessorForAbsentValue() {
        BinarySearchTree<Integer> t = populated();
        expect(t.predecessor(4).orElseThrow()).toBe(3);
        expect(t.successor(4).orElseThrow()).toBe(5);
    }

    // -------------------------------------------------------------------------
    // Order statistics: kthSmallest
    // -------------------------------------------------------------------------

    static void kthSmallestReturnsCorrectRankElement() {
        BinarySearchTree<Integer> t = populated();
        expect(t.kthSmallest(1).orElseThrow()).toBe(1);
        expect(t.kthSmallest(2).orElseThrow()).toBe(3);
        expect(t.kthSmallest(3).orElseThrow()).toBe(5);
        expect(t.kthSmallest(4).orElseThrow()).toBe(7);
        expect(t.kthSmallest(5).orElseThrow()).toBe(8);
    }

    static void kthSmallestOutOfRangeReturnsEmpty() {
        BinarySearchTree<Integer> t = populated();
        expect(t.kthSmallest(0).isEmpty()).toBeTrue();
        expect(t.kthSmallest(6).isEmpty()).toBeTrue();
        expect(t.kthSmallest(-1).isEmpty()).toBeTrue();
    }

    static void kthSmallestOnEmptyTreeReturnsEmpty() {
        expect(new BinarySearchTree<Integer>().kthSmallest(1).isEmpty()).toBeTrue();
    }

    // -------------------------------------------------------------------------
    // Order statistics: rank
    // -------------------------------------------------------------------------

    static void rankReturnsCountOfElementsLessThanValue() {
        BinarySearchTree<Integer> t = populated();
        expect(t.rank(1)).toBe(0);
        expect(t.rank(3)).toBe(1);
        expect(t.rank(5)).toBe(2);
        expect(t.rank(7)).toBe(3);
        expect(t.rank(8)).toBe(4);
    }

    static void rankForAbsentValues() {
        BinarySearchTree<Integer> t = populated();
        expect(t.rank(4)).toBe(2);
        expect(t.rank(0)).toBe(0);
        expect(t.rank(9)).toBe(5);
    }

    // -------------------------------------------------------------------------
    // Validation
    // -------------------------------------------------------------------------

    static void isValidReturnsTrueForCorrectlyBuiltTree() {
        expect(populated().isValid()).toBeTrue();
    }

    static void isValidReturnsTrueForEmptyTree() {
        expect(new BinarySearchTree<Integer>().isValid()).toBeTrue();
    }

    static void isValidDetectsViolationOfBstProperty() {
        BinarySearchTree<Integer> bad = new BinarySearchTree<>();
        bad.root = new BinarySearchTree.Node<>(5);
        bad.root.left = new BinarySearchTree.Node<>(6);
        bad.root.left.size = 1;
        bad.root.size = 2;
        expect(bad.isValid()).toBeFalse();
    }

    static void isValidDetectsSizeInvariantViolation() {
        BinarySearchTree<Integer> bad = new BinarySearchTree<>();
        bad.root = new BinarySearchTree.Node<>(5);
        bad.root.left = new BinarySearchTree.Node<>(3);
        bad.root.left.size = 1;
        bad.root.size = 99;
        expect(bad.isValid()).toBeFalse();
    }

    // -------------------------------------------------------------------------
    // Height
    // -------------------------------------------------------------------------

    static void heightOfSingleNodeIsZero() {
        BinarySearchTree<Integer> t = new BinarySearchTree<>();
        t.insert(1);
        expect(t.height()).toBe(0);
    }

    static void heightOfBalancedTreeIsLog2n() {
        BinarySearchTree<Integer> t = BinarySearchTree.fromSortedList(List.of(1, 2, 3, 4, 5, 6, 7));
        expect(t.height()).toBe(2);
    }

    // -------------------------------------------------------------------------
    // toString
    // -------------------------------------------------------------------------

    static void toStringShowsRootAndSize() {
        BinarySearchTree<Integer> empty = new BinarySearchTree<>();
        expect(empty.toString()).toBe("BinarySearchTree(root=null, size=0)");

        BinarySearchTree<Integer> t = new BinarySearchTree<>();
        t.insert(5);
        expect(t.toString()).toBe("BinarySearchTree(root=5, size=1)");
    }

    // -------------------------------------------------------------------------
    // Stress test
    // -------------------------------------------------------------------------

    static void insertAndDeleteThousandElementsLeavesValidTree() {
        BinarySearchTree<Integer> t = new BinarySearchTree<>();
        for (int i = 1; i <= 1000; i++) t.insert(i);
        expect(t.size()).toBe(1000);

        for (int i = 1; i <= 1000; i += 2) t.delete(i);
        expect(t.size()).toBe(500);
        expect(t.isValid()).toBeTrue();

        List<Integer> sorted = t.toSortedList();
        expect(sorted.size()).toBe(500);
        for (int i = 0; i < sorted.size(); i++) {
            expect(sorted.get(i)).toBe(2 * (i + 1));
        }
    }

    static void randomInsertOrderPreservesOrderStatistics() {
        BinarySearchTree<Integer> t = new BinarySearchTree<>();
        for (int v : new int[]{7, 2, 9, 1, 4, 8, 3}) t.insert(v);

        expect(t.isValid()).toBeTrue();
        expect(t.toSortedList()).toBe(List.of(1, 2, 3, 4, 7, 8, 9));
        expect(t.kthSmallest(1).orElseThrow()).toBe(1);
        expect(t.kthSmallest(7).orElseThrow()).toBe(9);
        expect(t.rank(4)).toBe(3);
    }

    // -------------------------------------------------------------------------
    // String keys
    // -------------------------------------------------------------------------

    static void worksWithStringKeys() {
        BinarySearchTree<String> t = new BinarySearchTree<>();
        t.insert("banana");
        t.insert("apple");
        t.insert("cherry");

        expect(t.toSortedList()).toBe(List.of("apple", "banana", "cherry"));
        expect(t.contains("apple")).toBeTrue();
        expect(t.minValue().orElseThrow()).toBe("apple");
        expect(t.maxValue().orElseThrow()).toBe("cherry");
    }
}
