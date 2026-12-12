package com.codingadventures.avltree;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.List;

public final class AvlTreeTest {

    private AvlTreeTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "rotationsRebalanceTheTree", AvlTreeTest::rotationsRebalanceTheTree);
        add(suite, "searchAndOrderStatisticsWork", AvlTreeTest::searchAndOrderStatisticsWork);
        add(suite, "emptyTreeAndDuplicatesHandleEdges", AvlTreeTest::emptyTreeAndDuplicatesHandleEdges);
        add(suite, "doubleRotationsAndValidationFailuresAreCovered", AvlTreeTest::doubleRotationsAndValidationFailuresAreCovered);
        add(suite, "deleteWithNestedSuccessorAndStaticHelpersWork", AvlTreeTest::deleteWithNestedSuccessorAndStaticHelpersWork);
        add(suite, "referenceComparableValuesRetainSortedOrder", AvlTreeTest::referenceComparableValuesRetainSortedOrder);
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

    static void rotationsRebalanceTheTree() {
        AvlTree<Integer> tree = AvlTree.fromValues(List.of(10, 20, 30));

        expect(tree.toSortedArray()).toBe(List.of(10, 20, 30));
        expect(tree.root().value()).toBe(20);
        expect(tree.isValidBst()).toBeTrue();
        expect(tree.isValidAvl()).toBeTrue();
        expect(tree.height()).toBe(1);
        expect(tree.size()).toBe(3);
        expect(tree.balanceFactor(tree.root())).toBe(0);

        tree = AvlTree.fromValues(List.of(30, 20, 10));
        expect(tree.root().value()).toBe(20);
        expect(tree.isValidAvl()).toBeTrue();
    }

    static void searchAndOrderStatisticsWork() {
        AvlTree<Integer> tree = AvlTree.fromValues(List.of(40, 20, 60, 10, 30, 50, 70));

        expect(tree.search(20).value()).toBe(20);
        expect(tree.contains(50)).toBeTrue();
        expect(tree.minValue()).toBe(10);
        expect(tree.maxValue()).toBe(70);
        expect(tree.predecessor(40)).toBe(30);
        expect(tree.successor(40)).toBe(50);
        expect(tree.kthSmallest(4)).toBe(40);
        expect(tree.rank(35)).toBe(3);

        AvlTree<Integer> deleted = tree.delete(20);
        expect(deleted.contains(20)).toBeFalse();
        expect(deleted.isValidAvl()).toBeTrue();
        expect(tree.contains(20)).toBeTrue();
    }

    static void emptyTreeAndDuplicatesHandleEdges() {
        AvlTree<Integer> empty = AvlTree.empty();

        expect(empty.search(1)).toBeNull();
        expect(empty.minValue()).toBeNull();
        expect(empty.maxValue()).toBeNull();
        expect(empty.predecessor(1)).toBeNull();
        expect(empty.successor(1)).toBeNull();
        expect(empty.kthSmallest(0)).toBeNull();
        expect(empty.rank(1)).toBe(0);
        expect(empty.balanceFactor(null)).toBe(0);
        expect(empty.height()).toBe(-1);
        expect(empty.size()).toBe(0);
        expect(empty.toString()).toBe("AvlTree(root=null, size=0, height=-1)");

        AvlTree<Integer> tree = AvlTree.fromValues(List.of(30, 20, 40, 10, 25, 35, 50));
        AvlTree<Integer> duplicate = tree.insert(25);
        expect(duplicate.toSortedArray()).toBe(tree.toSortedArray());
        expect(tree.delete(999).toSortedArray()).toBe(tree.toSortedArray());
    }

    static void doubleRotationsAndValidationFailuresAreCovered() {
        AvlTree<Integer> leftRight = AvlTree.fromValues(List.of(30, 10, 20));
        AvlTree<Integer> rightLeft = AvlTree.fromValues(List.of(10, 30, 20));

        expect(leftRight.root().value()).toBe(20);
        expect(rightLeft.root().value()).toBe(20);
        expect(leftRight.isValidAvl()).toBeTrue();
        expect(rightLeft.isValidAvl()).toBeTrue();

        AvlTree<Integer> badOrder = new AvlTree<>(new AvlNode<>(5, new AvlNode<>(6), null, 1, 2));
        AvlTree<Integer> badRightOrder = new AvlTree<>(new AvlNode<>(5, null, new AvlNode<>(4), 1, 2));
        AvlTree<Integer> badHeight = new AvlTree<>(new AvlNode<>(5, new AvlNode<>(3), null, 99, 2));

        expect(badOrder.isValidBst()).toBeFalse();
        expect(badOrder.isValidAvl()).toBeFalse();
        expect(badRightOrder.isValidBst()).toBeFalse();
        expect(badRightOrder.isValidAvl()).toBeFalse();
        expect(badHeight.isValidAvl()).toBeFalse();
    }

    static void deleteWithNestedSuccessorAndStaticHelpersWork() {
        AvlTree<Integer> tree = AvlTree.fromValues(List.of(5, 3, 8, 7, 9, 6));

        AvlTree<Integer> deleted = tree.delete(5);
        expect(deleted.toSortedArray()).toBe(List.of(3, 6, 7, 8, 9));
        expect(deleted.isValidAvl()).toBeTrue();
        expect(tree.kthSmallest(1)).toBe(3);
        expect(tree.kthSmallest(6)).toBe(9);
        expect(tree.rank(5)).toBe(1);

        AvlNode<Integer> root = null;
        root = AvlTree.insertNode(root, 2);
        root = AvlTree.insertNode(root, 1);
        root = AvlTree.insertNode(root, 3);

        expect(AvlTree.searchNode(root, 2).value()).toBe(2);
        expect(AvlTree.minValue(root)).toBe(1);
        expect(AvlTree.maxValue(root)).toBe(3);
        expect(AvlTree.kthSmallest(root, 2)).toBe(2);
        expect(AvlTree.rank(root, 2)).toBe(1);
        expect(AvlTree.balanceFactorNode(root)).toBe(0);
        expect(AvlTree.isValidBst(root)).toBeTrue();
        expect(AvlTree.isValidAvl(root)).toBeTrue();
        expect(AvlTree.toSortedArray(root)).toBe(List.of(1, 2, 3));
        expect(AvlTree.toSortedArray(AvlTree.deleteNode(root, 1))).toBe(List.of(2, 3));
        expect(AvlTree.deleteNode(null, 1)).toBeNull();
    }

    static void referenceComparableValuesRetainSortedOrder() {
        AvlTree<String> tree = AvlTree.fromValues(List.of("delta", "alpha", "gamma"));

        expect(tree.toSortedArray()).toBe(List.of("alpha", "delta", "gamma"));
        expect(tree.toString()).toBe("AvlTree(root=delta, size=3, height=1)");
        expect(tree.successor("delta")).toBe("gamma");
        expect(tree.predecessor("alpha")).toBeNull();
    }
}
