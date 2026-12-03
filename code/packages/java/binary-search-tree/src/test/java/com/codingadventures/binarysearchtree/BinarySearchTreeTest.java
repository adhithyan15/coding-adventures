package com.codingadventures.binarysearchtree;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.List;

public final class BinarySearchTreeTest {

    private BinarySearchTreeTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        com.codingadventures.bst.BinarySearchTreeTest.register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    public static void register(Suite suite) {
        add(suite, "binarysearchtree/insertSearchAndDeleteWorkImmutably", BinarySearchTreeTest::insertSearchAndDeleteWorkImmutably);
        add(suite, "binarysearchtree/fromSortedArrayBuildsBalancedTree", BinarySearchTreeTest::fromSortedArrayBuildsBalancedTree);
        add(suite, "binarysearchtree/emptyTreeReturnsNullsAndNeutralMetrics", BinarySearchTreeTest::emptyTreeReturnsNullsAndNeutralMetrics);
        add(suite, "binarysearchtree/duplicatesAndSingleChildDeleteKeepPersistentShape", BinarySearchTreeTest::duplicatesAndSingleChildDeleteKeepPersistentShape);
        add(suite, "binarysearchtree/validationCatchesBadOrderingAndStaleSizes", BinarySearchTreeTest::validationCatchesBadOrderingAndStaleSizes);
        add(suite, "binarysearchtree/staticHelpersSupportRawRootComposition", BinarySearchTreeTest::staticHelpersSupportRawRootComposition);
        add(suite, "binarysearchtree/referenceComparableValuesRetainSortedOrder", BinarySearchTreeTest::referenceComparableValuesRetainSortedOrder);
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

    static void insertSearchAndDeleteWorkImmutably() {
        BinarySearchTree<Integer> tree = populated();

        expect(tree.toSortedArray()).toBe(List.of(1, 3, 5, 7, 8));
        expect(tree.size()).toBe(5);
        expect(tree.contains(7)).toBeTrue();
        expect(tree.search(7).value()).toBe(7);
        expect(tree.minValue()).toBe(1);
        expect(tree.maxValue()).toBe(8);
        expect(tree.predecessor(5)).toBe(3);
        expect(tree.successor(5)).toBe(7);
        expect(tree.rank(4)).toBe(2);
        expect(tree.kthSmallest(4)).toBe(7);

        BinarySearchTree<Integer> deleted = tree.delete(5);
        expect(deleted.contains(5)).toBeFalse();
        expect(deleted.isValid()).toBeTrue();
        expect(tree.contains(5)).toBeTrue();
    }

    static void fromSortedArrayBuildsBalancedTree() {
        BinarySearchTree<Integer> tree = BinarySearchTree.fromSortedArray(List.of(1, 2, 3, 4, 5, 6, 7));

        expect(tree.toSortedArray()).toBe(List.of(1, 2, 3, 4, 5, 6, 7));
        expect(tree.height()).toBe(2);
        expect(tree.size()).toBe(7);
        expect(tree.isValid()).toBeTrue();
        expect(tree.root().value()).toBe(4);
    }

    static void emptyTreeReturnsNullsAndNeutralMetrics() {
        BinarySearchTree<Integer> tree = BinarySearchTree.empty();

        expect(tree.search(1)).toBeNull();
        expect(tree.minValue()).toBeNull();
        expect(tree.maxValue()).toBeNull();
        expect(tree.predecessor(1)).toBeNull();
        expect(tree.successor(1)).toBeNull();
        expect(tree.kthSmallest(0)).toBeNull();
        expect(tree.kthSmallest(1)).toBeNull();
        expect(tree.rank(1)).toBe(0);
        expect(tree.height()).toBe(-1);
        expect(tree.size()).toBe(0);
        expect(tree.toString()).toBe("BinarySearchTree(root=null, size=0)");
    }

    static void duplicatesAndSingleChildDeleteKeepPersistentShape() {
        BinarySearchTree<Integer> tree = BinarySearchTree.fromSortedArray(List.of(2, 4, 6, 8));

        expect(tree.root().value()).toBe(6);
        BinarySearchTree<Integer> duplicate = tree.insert(4);

        expect(duplicate.root().left()).toBeSameAs(tree.root().left());
        expect(duplicate.toSortedArray()).toBe(tree.toSortedArray());
        expect(tree.delete(2).toSortedArray()).toBe(List.of(4, 6, 8));
    }

    static void validationCatchesBadOrderingAndStaleSizes() {
        BinarySearchTree<Integer> badOrder = new BinarySearchTree<>(
                new BstNode<>(5, new BstNode<>(6), null, 2));
        BinarySearchTree<Integer> badSize = new BinarySearchTree<>(
                new BstNode<>(5, new BstNode<>(3), null, 99));

        expect(badOrder.isValid()).toBeFalse();
        expect(badSize.isValid()).toBeFalse();
    }

    static void staticHelpersSupportRawRootComposition() {
        BstNode<Integer> root = null;
        root = BinarySearchTree.insertNode(root, 5);
        root = BinarySearchTree.insertNode(root, 2);
        root = BinarySearchTree.insertNode(root, 9);

        expect(BinarySearchTree.searchNode(root, 5).value()).toBe(5);
        expect(BinarySearchTree.minValue(root)).toBe(2);
        expect(BinarySearchTree.maxValue(root)).toBe(9);
        expect(BinarySearchTree.kthSmallest(root, 2)).toBe(5);
        expect(BinarySearchTree.rank(root, 5)).toBe(1);
        expect(BinarySearchTree.height(root)).toBe(1);
        expect(BinarySearchTree.isValid(root)).toBeTrue();
        expect(BinarySearchTree.toSortedArray(root)).toBe(List.of(2, 5, 9));

        BstNode<Integer> deleted = BinarySearchTree.deleteNode(root, 2);
        expect(BinarySearchTree.toSortedArray(deleted)).toBe(List.of(5, 9));
        expect(BinarySearchTree.deleteNode(null, 2)).toBeNull();
    }

    static void referenceComparableValuesRetainSortedOrder() {
        BinarySearchTree<String> tree = BinarySearchTree.<String>empty()
                .insert("delta")
                .insert("alpha")
                .insert("gamma");

        expect(tree.toSortedArray()).toBe(List.of("alpha", "delta", "gamma"));
        expect(tree.toString()).toBe("BinarySearchTree(root=delta, size=3)");
        expect(tree.successor("delta")).toBe("gamma");
        expect(tree.predecessor("alpha")).toBeNull();
    }

    private static BinarySearchTree<Integer> populated() {
        BinarySearchTree<Integer> tree = BinarySearchTree.empty();
        for (int value : List.of(5, 1, 8, 3, 7)) {
            tree = tree.insert(value);
        }
        return tree;
    }
}
