package com.codingadventures.binarytree;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.binarytree.BinaryTree.BinaryTreeNode;
import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.Arrays;
import java.util.List;

public final class BinaryTreeTest {

    private BinaryTreeTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "emptyTreeHasSizeZeroAndHeightMinusOne", BinaryTreeTest::emptyTreeHasSizeZeroAndHeightMinusOne);
        add(suite, "singleNodeTree", BinaryTreeTest::singleNodeTree);
        add(suite, "fromLevelOrderBuildsCorrectTree", BinaryTreeTest::fromLevelOrderBuildsCorrectTree);
        add(suite, "fromLevelOrderNullValuesCreateAbsentNodes", BinaryTreeTest::fromLevelOrderNullValuesCreateAbsentNodes);
        add(suite, "fromLevelOrderEmptyListReturnsEmptyTree", BinaryTreeTest::fromLevelOrderEmptyListReturnsEmptyTree);
        add(suite, "constructorWithRootValue", BinaryTreeTest::constructorWithRootValue);

        add(suite, "findLocatesExistingNode", BinaryTreeTest::findLocatesExistingNode);
        add(suite, "findReturnsNullForAbsentValue", BinaryTreeTest::findReturnsNullForAbsentValue);
        add(suite, "findReturnsNullForEmptyTree", BinaryTreeTest::findReturnsNullForEmptyTree);
        add(suite, "leftChildReturnsCorrectChild", BinaryTreeTest::leftChildReturnsCorrectChild);
        add(suite, "rightChildReturnsCorrectChild", BinaryTreeTest::rightChildReturnsCorrectChild);
        add(suite, "leftChildOfAbsentValueReturnsNull", BinaryTreeTest::leftChildOfAbsentValueReturnsNull);

        add(suite, "isFullReturnsTrueForFullTree", BinaryTreeTest::isFullReturnsTrueForFullTree);
        add(suite, "isFullReturnsFalseWhenNodeHasOneChild", BinaryTreeTest::isFullReturnsFalseWhenNodeHasOneChild);
        add(suite, "isFullReturnsTrueForSingleNode", BinaryTreeTest::isFullReturnsTrueForSingleNode);
        add(suite, "isFullReturnsTrueForEmptyTree", BinaryTreeTest::isFullReturnsTrueForEmptyTree);
        add(suite, "isFullReturnsTrueForNodeWithBothChildren", BinaryTreeTest::isFullReturnsTrueForNodeWithBothChildren);

        add(suite, "isCompleteReturnsTrueForCompleteTree", BinaryTreeTest::isCompleteReturnsTrueForCompleteTree);
        add(suite, "isCompleteReturnsFalseForNonCompleteTree", BinaryTreeTest::isCompleteReturnsFalseForNonCompleteTree);
        add(suite, "isCompleteReturnsTrueForSingleNode", BinaryTreeTest::isCompleteReturnsTrueForSingleNode);
        add(suite, "isCompleteReturnsTrueForEmptyTree", BinaryTreeTest::isCompleteReturnsTrueForEmptyTree);
        add(suite, "isCompleteReturnsTrueForPerfectTree", BinaryTreeTest::isCompleteReturnsTrueForPerfectTree);

        add(suite, "isPerfectReturnsTrueForPerfectTree", BinaryTreeTest::isPerfectReturnsTrueForPerfectTree);
        add(suite, "isPerfectReturnsFalseForImperfectTree", BinaryTreeTest::isPerfectReturnsFalseForImperfectTree);
        add(suite, "isPerfectReturnsTrueForSingleNode", BinaryTreeTest::isPerfectReturnsTrueForSingleNode);
        add(suite, "isPerfectReturnsTrueForEmptyTree", BinaryTreeTest::isPerfectReturnsTrueForEmptyTree);

        add(suite, "inorderTraversalCorrect", BinaryTreeTest::inorderTraversalCorrect);
        add(suite, "preorderTraversalCorrect", BinaryTreeTest::preorderTraversalCorrect);
        add(suite, "postorderTraversalCorrect", BinaryTreeTest::postorderTraversalCorrect);
        add(suite, "levelOrderTraversalCorrect", BinaryTreeTest::levelOrderTraversalCorrect);
        add(suite, "traversalsOnEmptyTreeReturnEmptyList", BinaryTreeTest::traversalsOnEmptyTreeReturnEmptyList);
        add(suite, "traversalsOnSingleNode", BinaryTreeTest::traversalsOnSingleNode);

        add(suite, "toArrayProducesLevelOrderWithNulls", BinaryTreeTest::toArrayProducesLevelOrderWithNulls);
        add(suite, "toArrayOnEmptyTreeReturnsEmptyList", BinaryTreeTest::toArrayOnEmptyTreeReturnsEmptyList);

        add(suite, "toAsciiOnEmptyTreeReturnsEmptyString", BinaryTreeTest::toAsciiOnEmptyTreeReturnsEmptyString);
        add(suite, "toAsciiOnSingleNodeReturnsRootLine", BinaryTreeTest::toAsciiOnSingleNodeReturnsRootLine);
        add(suite, "toAsciiContainsAllValues", BinaryTreeTest::toAsciiContainsAllValues);

        add(suite, "heightForVariousTrees", BinaryTreeTest::heightForVariousTrees);
        add(suite, "sizeForVariousTrees", BinaryTreeTest::sizeForVariousTrees);
        add(suite, "toStringShowsRootAndSize", BinaryTreeTest::toStringShowsRootAndSize);
        add(suite, "worksWithStringValues", BinaryTreeTest::worksWithStringValues);
        add(suite, "manualTreeConstruction", BinaryTreeTest::manualTreeConstruction);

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

    // -------------------------------------------------------------------------
    // Helpers
    // -------------------------------------------------------------------------

    private static BinaryTree<Integer> sample() {
        return BinaryTree.fromLevelOrder(Arrays.asList(1, 2, 3, 4, 5, null, 6));
    }

    private static BinaryTree<Integer> perfect() {
        return BinaryTree.fromLevelOrder(List.of(1, 2, 3, 4, 5, 6, 7));
    }

    // -------------------------------------------------------------------------
    // Construction
    // -------------------------------------------------------------------------

    static void emptyTreeHasSizeZeroAndHeightMinusOne() {
        BinaryTree<Integer> t = new BinaryTree<>();
        expect(t.size()).toBe(0);
        expect(t.height()).toBe(-1);
        expect(t.isEmpty()).toBeTrue();
    }

    static void singleNodeTree() {
        BinaryTree<Integer> t = BinaryTree.fromLevelOrder(List.of(42));
        expect(t.size()).toBe(1);
        expect(t.height()).toBe(0);
        expect(t.isEmpty()).toBeFalse();
        expect(t.root.value).toBe(42);
    }

    static void fromLevelOrderBuildsCorrectTree() {
        BinaryTree<Integer> t = sample();
        expect(t.size()).toBe(6);
        expect(t.height()).toBe(2);
        expect(t.root.value).toBe(1);
        expect(t.root.left.value).toBe(2);
        expect(t.root.right.value).toBe(3);
        expect(t.root.right.left).toBeNull();
        expect(t.root.right.right.value).toBe(6);
    }

    static void fromLevelOrderNullValuesCreateAbsentNodes() {
        BinaryTree<Integer> t = BinaryTree.fromLevelOrder(Arrays.asList(1, null, 3));
        expect(t.root.left).toBeNull();
        expect(t.root.right.value).toBe(3);
    }

    static void fromLevelOrderEmptyListReturnsEmptyTree() {
        BinaryTree<Integer> t = BinaryTree.fromLevelOrder(List.<Integer>of());
        expect(t.isEmpty()).toBeTrue();
    }

    static void constructorWithRootValue() {
        BinaryTree<String> t = new BinaryTree<>("hello");
        expect(t.root.value).toBe("hello");
        expect(t.size()).toBe(1);
    }

    // -------------------------------------------------------------------------
    // find / leftChild / rightChild
    // -------------------------------------------------------------------------

    static void findLocatesExistingNode() {
        BinaryTree<Integer> t = sample();
        BinaryTreeNode<Integer> node = t.find(4);
        expect(node).toBeNotNull();
        expect(node.value).toBe(4);
    }

    static void findReturnsNullForAbsentValue() {
        expect(sample().find(99)).toBeNull();
    }

    static void findReturnsNullForEmptyTree() {
        expect(new BinaryTree<Integer>().find(1)).toBeNull();
    }

    static void leftChildReturnsCorrectChild() {
        BinaryTree<Integer> t = sample();
        expect(t.leftChild(2).value).toBe(4);
        expect(t.leftChild(4)).toBeNull();
    }

    static void rightChildReturnsCorrectChild() {
        BinaryTree<Integer> t = sample();
        expect(t.rightChild(2).value).toBe(5);
        expect(t.rightChild(3).value).toBe(6);
    }

    static void leftChildOfAbsentValueReturnsNull() {
        expect(sample().leftChild(99)).toBeNull();
    }

    // -------------------------------------------------------------------------
    // Shape predicates: isFull
    // -------------------------------------------------------------------------

    static void isFullReturnsTrueForFullTree() {
        BinaryTree<Integer> t = BinaryTree.fromLevelOrder(List.of(1, 2, 3, 4, 5, 6, 7));
        expect(t.isFull()).toBeTrue();
    }

    static void isFullReturnsFalseWhenNodeHasOneChild() {
        expect(sample().isFull()).toBeFalse();
    }

    static void isFullReturnsTrueForSingleNode() {
        expect(new BinaryTree<>(1).isFull()).toBeTrue();
    }

    static void isFullReturnsTrueForEmptyTree() {
        expect(new BinaryTree<Integer>().isFull()).toBeTrue();
    }

    static void isFullReturnsTrueForNodeWithBothChildren() {
        BinaryTree<Integer> t = BinaryTree.fromLevelOrder(List.of(1, 2, 3));
        expect(t.isFull()).toBeTrue();
    }

    // -------------------------------------------------------------------------
    // Shape predicates: isComplete
    // -------------------------------------------------------------------------

    static void isCompleteReturnsTrueForCompleteTree() {
        BinaryTree<Integer> t = BinaryTree.fromLevelOrder(List.of(1, 2, 3, 4, 5, 6));
        expect(t.isComplete()).toBeTrue();
    }

    static void isCompleteReturnsFalseForNonCompleteTree() {
        expect(sample().isComplete()).toBeFalse();
    }

    static void isCompleteReturnsTrueForSingleNode() {
        expect(new BinaryTree<>(1).isComplete()).toBeTrue();
    }

    static void isCompleteReturnsTrueForEmptyTree() {
        expect(new BinaryTree<Integer>().isComplete()).toBeTrue();
    }

    static void isCompleteReturnsTrueForPerfectTree() {
        expect(perfect().isComplete()).toBeTrue();
    }

    // -------------------------------------------------------------------------
    // Shape predicates: isPerfect
    // -------------------------------------------------------------------------

    static void isPerfectReturnsTrueForPerfectTree() {
        expect(perfect().isPerfect()).toBeTrue();
    }

    static void isPerfectReturnsFalseForImperfectTree() {
        expect(sample().isPerfect()).toBeFalse();
        expect(BinaryTree.fromLevelOrder(List.of(1, 2, 3, 4, 5, 6)).isPerfect()).toBeFalse();
    }

    static void isPerfectReturnsTrueForSingleNode() {
        expect(new BinaryTree<>(1).isPerfect()).toBeTrue();
    }

    static void isPerfectReturnsTrueForEmptyTree() {
        expect(new BinaryTree<Integer>().isPerfect()).toBeTrue();
    }

    // -------------------------------------------------------------------------
    // Traversals
    // -------------------------------------------------------------------------

    static void inorderTraversalCorrect() {
        expect(sample().inorder()).toBe(List.of(4, 2, 5, 1, 3, 6));
    }

    static void preorderTraversalCorrect() {
        expect(sample().preorder()).toBe(List.of(1, 2, 4, 5, 3, 6));
    }

    static void postorderTraversalCorrect() {
        expect(sample().postorder()).toBe(List.of(4, 5, 2, 6, 3, 1));
    }

    static void levelOrderTraversalCorrect() {
        expect(sample().levelOrder()).toBe(List.of(1, 2, 3, 4, 5, 6));
    }

    static void traversalsOnEmptyTreeReturnEmptyList() {
        BinaryTree<Integer> t = new BinaryTree<>();
        expect(t.inorder().isEmpty()).toBeTrue();
        expect(t.preorder().isEmpty()).toBeTrue();
        expect(t.postorder().isEmpty()).toBeTrue();
        expect(t.levelOrder().isEmpty()).toBeTrue();
    }

    static void traversalsOnSingleNode() {
        BinaryTree<Integer> t = new BinaryTree<>(42);
        expect(t.inorder()).toBe(List.of(42));
        expect(t.preorder()).toBe(List.of(42));
        expect(t.postorder()).toBe(List.of(42));
        expect(t.levelOrder()).toBe(List.of(42));
    }

    // -------------------------------------------------------------------------
    // toArray
    // -------------------------------------------------------------------------

    static void toArrayProducesLevelOrderWithNulls() {
        List<Integer> arr = sample().toArray();
        expect(arr.size()).toBe(7);
        expect(arr.get(0)).toBe(1);
        expect(arr.get(1)).toBe(2);
        expect(arr.get(2)).toBe(3);
        expect(arr.get(3)).toBe(4);
        expect(arr.get(4)).toBe(5);
        expect(arr.get(5)).toBeNull();
        expect(arr.get(6)).toBe(6);
    }

    static void toArrayOnEmptyTreeReturnsEmptyList() {
        expect(new BinaryTree<Integer>().toArray().isEmpty()).toBeTrue();
    }

    // -------------------------------------------------------------------------
    // toAscii
    // -------------------------------------------------------------------------

    static void toAsciiOnEmptyTreeReturnsEmptyString() {
        expect(new BinaryTree<Integer>().toAscii()).toBe("");
    }

    static void toAsciiOnSingleNodeReturnsRootLine() {
        String ascii = new BinaryTree<>(42).toAscii();
        expect(ascii).toContain("42");
    }

    static void toAsciiContainsAllValues() {
        String ascii = sample().toAscii();
        for (int v : new int[]{1, 2, 3, 4, 5, 6}) {
            expect(ascii).toContain(String.valueOf(v));
        }
    }

    // -------------------------------------------------------------------------
    // height / size
    // -------------------------------------------------------------------------

    static void heightForVariousTrees() {
        expect(new BinaryTree<Integer>().height()).toBe(-1);
        expect(new BinaryTree<>(1).height()).toBe(0);
        expect(sample().height()).toBe(2);
        expect(perfect().height()).toBe(2);
    }

    static void sizeForVariousTrees() {
        expect(new BinaryTree<Integer>().size()).toBe(0);
        expect(new BinaryTree<>(1).size()).toBe(1);
        expect(sample().size()).toBe(6);
        expect(perfect().size()).toBe(7);
    }

    // -------------------------------------------------------------------------
    // toString
    // -------------------------------------------------------------------------

    static void toStringShowsRootAndSize() {
        expect(new BinaryTree<Integer>().toString()).toBe("BinaryTree(root=null, size=0)");
        expect(sample().toString()).toBe("BinaryTree(root=1, size=6)");
    }

    // -------------------------------------------------------------------------
    // String values
    // -------------------------------------------------------------------------

    static void worksWithStringValues() {
        BinaryTree<String> t = BinaryTree.fromLevelOrder(
            Arrays.asList("root", "left", "right", null, "leaf", null, null));
        expect(t.levelOrder()).toBe(List.of("root", "left", "right", "leaf"));
        expect(t.find("leaf")).toBeNotNull();
    }

    // -------------------------------------------------------------------------
    // Manual tree construction
    // -------------------------------------------------------------------------

    static void manualTreeConstruction() {
        BinaryTreeNode<Integer> root = new BinaryTreeNode<>(10);
        root.left = new BinaryTreeNode<>(5);
        root.right = new BinaryTreeNode<>(15);
        BinaryTree<Integer> t = new BinaryTree<>(root);
        expect(t.inorder()).toBe(List.of(5, 10, 15));
        expect(t.isFull()).toBeTrue();
        expect(t.isComplete()).toBeTrue();
    }
}
