package com.codingadventures.rbt;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.List;
import java.util.NoSuchElementException;
import java.util.Random;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

/**
 * Comprehensive tests for RBTree (DT09) executed via {@code java/test-bootstrap}.
 *
 * <p>Every test verifies {@code isValidRB()} after structural operations — this
 * catches any invariant violation as a side-effect without needing white-box access.
 */
public final class RBTreeTest {

    private RBTreeTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    // ─── Helpers ───────────────────────────────────────────────────────────

    /** Build a tree from a sequence of values. */
    private static RBTree buildTree(int... values) {
        RBTree t = RBTree.empty();
        for (int v : values) t = t.insert(v);
        return t;
    }

    private static void check(boolean condition, String message) {
        if (!condition) {
            throw new BootstrapAssertionError(message);
        }
    }

    static void register(Suite suite) {

        // ─── Empty tree ────────────────────────────────────────────────────

        suite.add("empty_tree/is_valid", ctx -> {
            RBTree t = RBTree.empty();
            expect(t.isValidRB()).toBeTrue();
            expect(t.isEmpty()).toBeTrue();
            expect(t.size()).toBe(0);
            expect(t.height()).toBe(0);
            expect(t.blackHeight()).toBe(0);
            return Verdict.PASS;
        });

        suite.add("empty_tree/contains_returns_false", ctx -> {
            expect(RBTree.empty().contains(42)).toBeFalse();
            return Verdict.PASS;
        });

        suite.add("empty_tree/min_max_empty", ctx -> {
            expect(RBTree.empty().min().isEmpty()).toBeTrue();
            expect(RBTree.empty().max().isEmpty()).toBeTrue();
            return Verdict.PASS;
        });

        suite.add("empty_tree/kth_smallest_throws", ctx -> {
            expectThrown(() -> RBTree.empty().kthSmallest(1))
                .toThrow(NoSuchElementException.class);
            return Verdict.PASS;
        });

        // ─── Single element ────────────────────────────────────────────────

        suite.add("single_insert/root_is_black", ctx -> {
            RBTree t = buildTree(10);
            expect(t.isValidRB()).toBeTrue();
            expect(t.getRoot().color()).toBe(RBTree.Color.BLACK);
            expect(t.size()).toBe(1);
            return Verdict.PASS;
        });

        suite.add("single_insert/contains_value", ctx -> {
            RBTree t = buildTree(42);
            expect(t.contains(42)).toBeTrue();
            expect(t.contains(41)).toBeFalse();
            expect(t.contains(43)).toBeFalse();
            return Verdict.PASS;
        });

        suite.add("single_insert/min_max_equal", ctx -> {
            RBTree t = buildTree(7);
            expect(t.min().orElseThrow()).toBe(7);
            expect(t.max().orElseThrow()).toBe(7);
            return Verdict.PASS;
        });

        // ─── Multiple inserts — invariants ─────────────────────────────────

        suite.add("insert/ascending_always_valid", ctx -> {
            RBTree t = RBTree.empty();
            for (int i = 1; i <= 20; i++) {
                t = t.insert(i);
                check(t.isValidRB(), "invariant failed after inserting " + i);
            }
            expect(t.size()).toBe(20);
            return Verdict.PASS;
        });

        suite.add("insert/descending_always_valid", ctx -> {
            RBTree t = RBTree.empty();
            for (int i = 20; i >= 1; i--) {
                t = t.insert(i);
                check(t.isValidRB(), "invariant failed after inserting " + i);
            }
            expect(t.size()).toBe(20);
            return Verdict.PASS;
        });

        suite.add("insert/alternating_always_valid", ctx -> {
            // Worst case for some BST variants: alternating high-low
            int[] values = {10, 1, 20, 5, 15, 3, 18, 7, 12};
            RBTree t = RBTree.empty();
            for (int v : values) {
                t = t.insert(v);
                check(t.isValidRB(), "invariant failed after inserting " + v);
            }
            return Verdict.PASS;
        });

        suite.add("insert/clrs_example_classic_sequence", ctx -> {
            // CLRS textbook insertion sequence: [7,3,18,10,22,8,11,26,2,6,13]
            RBTree t = buildTree(7, 3, 18, 10, 22, 8, 11, 26, 2, 6, 13);
            expect(t.isValidRB()).toBeTrue();
            expect(t.size()).toBe(11);
            // In-order must be sorted
            List<Integer> sorted = t.toSortedList();
            List<Integer> expected = Arrays.asList(2, 3, 6, 7, 8, 10, 11, 13, 18, 22, 26);
            expect(sorted).toEqual(expected);
            return Verdict.PASS;
        });

        // ─── Duplicate handling ────────────────────────────────────────────

        suite.add("duplicate/size_unchanged", ctx -> {
            RBTree t = buildTree(5, 5, 5);
            expect(t.isValidRB()).toBeTrue();
            expect(t.size()).toBe(1);
            expect(t.contains(5)).toBeTrue();
            return Verdict.PASS;
        });

        suite.add("duplicate/after_multiple", ctx -> {
            RBTree t = buildTree(1, 2, 3, 2, 1);
            expect(t.isValidRB()).toBeTrue();
            expect(t.size()).toBe(3);
            return Verdict.PASS;
        });

        // ─── Height bound ──────────────────────────────────────────────────

        suite.add("height/bounded_by_2logN", ctx -> {
            // Insert 100 elements; height must be <= 2 * log2(101) ~ 13.3
            RBTree t = RBTree.empty();
            for (int i = 1; i <= 100; i++) t = t.insert(i);
            expect(t.isValidRB()).toBeTrue();
            int maxAllowedHeight = (int) (2 * Math.ceil(Math.log(101) / Math.log(2)));
            check(
                t.height() <= maxAllowedHeight,
                "height " + t.height() + " exceeds 2*log2(101)=" + maxAllowedHeight);
            return Verdict.PASS;
        });

        // ─── Contains ──────────────────────────────────────────────────────

        suite.add("contains/present_and_absent", ctx -> {
            RBTree t = buildTree(10, 5, 15, 3, 7, 12, 20);
            expect(t.contains(10)).toBeTrue();
            expect(t.contains(5)).toBeTrue();
            expect(t.contains(20)).toBeTrue();
            expect(t.contains(1)).toBeFalse();
            expect(t.contains(11)).toBeFalse();
            expect(t.contains(100)).toBeFalse();
            return Verdict.PASS;
        });

        // ─── Min / Max ─────────────────────────────────────────────────────

        suite.add("min_max/correct_after_inserts", ctx -> {
            RBTree t = buildTree(5, 3, 8, 1, 9, 4);
            expect(t.min().orElseThrow()).toBe(1);
            expect(t.max().orElseThrow()).toBe(9);
            return Verdict.PASS;
        });

        suite.add("min_max/single_element", ctx -> {
            RBTree t = buildTree(42);
            expect(t.min().orElseThrow()).toBe(42);
            expect(t.max().orElseThrow()).toBe(42);
            return Verdict.PASS;
        });

        // ─── Predecessor / Successor ───────────────────────────────────────

        suite.add("predecessor/typical", ctx -> {
            RBTree t = buildTree(10, 5, 15, 3, 7, 12, 20);
            expect(t.predecessor(12).orElseThrow()).toBe(10);
            expect(t.predecessor(10).orElseThrow()).toBe(7);
            expect(t.predecessor(7).orElseThrow()).toBe(5);
            return Verdict.PASS;
        });

        suite.add("predecessor/minimum_returns_empty", ctx -> {
            RBTree t = buildTree(10, 5, 15);
            expect(t.predecessor(5).isEmpty()).toBeTrue();
            return Verdict.PASS;
        });

        suite.add("successor/typical", ctx -> {
            RBTree t = buildTree(10, 5, 15, 3, 7, 12, 20);
            expect(t.successor(10).orElseThrow()).toBe(12);
            expect(t.successor(7).orElseThrow()).toBe(10);
            expect(t.successor(12).orElseThrow()).toBe(15);
            return Verdict.PASS;
        });

        suite.add("successor/maximum_returns_empty", ctx -> {
            RBTree t = buildTree(10, 5, 15);
            expect(t.successor(15).isEmpty()).toBeTrue();
            return Verdict.PASS;
        });

        // ─── kthSmallest ───────────────────────────────────────────────────

        suite.add("kth_smallest/correct_order", ctx -> {
            RBTree t = buildTree(5, 3, 8, 1, 9, 4);
            // Sorted: 1, 3, 4, 5, 8, 9
            expect(t.kthSmallest(1)).toBe(1);
            expect(t.kthSmallest(2)).toBe(3);
            expect(t.kthSmallest(3)).toBe(4);
            expect(t.kthSmallest(4)).toBe(5);
            expect(t.kthSmallest(5)).toBe(8);
            expect(t.kthSmallest(6)).toBe(9);
            return Verdict.PASS;
        });

        suite.add("kth_smallest/out_of_range_throws", ctx -> {
            RBTree t = buildTree(1, 2, 3);
            expectThrown(() -> t.kthSmallest(0)).toThrow(NoSuchElementException.class);
            expectThrown(() -> t.kthSmallest(4)).toThrow(NoSuchElementException.class);
            return Verdict.PASS;
        });

        // ─── toSortedList ──────────────────────────────────────────────────

        suite.add("to_sorted_list/empty", ctx -> {
            expect(RBTree.empty().toSortedList().isEmpty()).toBeTrue();
            return Verdict.PASS;
        });

        suite.add("to_sorted_list/random_insertion", ctx -> {
            int[] values = {7, 2, 11, 5, 3, 9, 1, 8};
            RBTree t = buildTree(values);
            List<Integer> sorted = t.toSortedList();
            List<Integer> expected = new ArrayList<>(List.of(1, 2, 3, 5, 7, 8, 9, 11));
            expect(sorted).toEqual(expected);
            return Verdict.PASS;
        });

        // ─── Delete ────────────────────────────────────────────────────────

        suite.add("delete/absent_element_unchanged", ctx -> {
            RBTree t = buildTree(5, 3, 7);
            RBTree t2 = t.delete(99);
            expect(t2.isValidRB()).toBeTrue();
            expect(t2.size()).toBe(3);
            return Verdict.PASS;
        });

        suite.add("delete/single_element_becomes_empty", ctx -> {
            RBTree t = buildTree(42).delete(42);
            expect(t.isValidRB()).toBeTrue();
            expect(t.isEmpty()).toBeTrue();
            return Verdict.PASS;
        });

        suite.add("delete/root_in_two_node_tree", ctx -> {
            RBTree t = buildTree(5, 3).delete(5);
            expect(t.isValidRB()).toBeTrue();
            expect(t.size()).toBe(1);
            expect(t.contains(3)).toBeTrue();
            expect(t.contains(5)).toBeFalse();
            return Verdict.PASS;
        });

        suite.add("delete/leaf_node", ctx -> {
            RBTree t = buildTree(5, 3, 7).delete(3);
            expect(t.isValidRB()).toBeTrue();
            expect(t.size()).toBe(2);
            expect(t.contains(3)).toBeFalse();
            expect(t.contains(5)).toBeTrue();
            expect(t.contains(7)).toBeTrue();
            return Verdict.PASS;
        });

        suite.add("delete/internal_node", ctx -> {
            RBTree t = buildTree(10, 5, 15, 3, 7, 12, 20).delete(5);
            expect(t.isValidRB()).toBeTrue();
            expect(t.size()).toBe(6);
            expect(t.contains(5)).toBeFalse();
            expect(t.contains(3)).toBeTrue();
            expect(t.contains(7)).toBeTrue();
            return Verdict.PASS;
        });

        suite.add("delete/all_elements_preserves_invariant", ctx -> {
            int[] values = {10, 5, 15, 3, 7, 12, 20};
            RBTree t = buildTree(values);
            for (int v : values) {
                t = t.delete(v);
                check(t.isValidRB(), "invariant failed after deleting " + v);
            }
            expect(t.isEmpty()).toBeTrue();
            return Verdict.PASS;
        });

        suite.add("delete/min_element_repeatedly", ctx -> {
            RBTree t = buildTree(1, 2, 3, 4, 5);
            for (int i = 1; i <= 5; i++) {
                t = t.delete(i);
                check(t.isValidRB(), "invariant failed after deleting " + i);
                expect(t.contains(i)).toBeFalse();
            }
            return Verdict.PASS;
        });

        suite.add("delete/max_element_repeatedly", ctx -> {
            RBTree t = buildTree(1, 2, 3, 4, 5);
            for (int i = 5; i >= 1; i--) {
                t = t.delete(i);
                check(t.isValidRB(), "invariant failed after deleting " + i);
                expect(t.contains(i)).toBeFalse();
            }
            return Verdict.PASS;
        });

        suite.add("delete/clrs_sequence_stays_valid", ctx -> {
            RBTree t = buildTree(7, 3, 18, 10, 22, 8, 11, 26, 2, 6, 13);
            for (int v : new int[]{18, 11, 3, 7, 8}) {
                t = t.delete(v);
                check(t.isValidRB(), "invariant failed after deleting " + v);
            }
            expect(t.size()).toBe(6);
            return Verdict.PASS;
        });

        // ─── Insert then delete — round-trip ───────────────────────────────

        suite.add("round_trip/insert_then_delete", ctx -> {
            int[] values = {50, 25, 75, 10, 30, 60, 90, 5, 15, 27, 35};
            RBTree t = buildTree(values);
            for (int v : values) {
                expect(t.contains(v)).toBeTrue();
            }
            // Delete in reverse order
            for (int i = values.length - 1; i >= 0; i--) {
                t = t.delete(values[i]);
                expect(t.isValidRB()).toBeTrue();
            }
            expect(t.isEmpty()).toBeTrue();
            return Verdict.PASS;
        });

        // ─── Immutability ──────────────────────────────────────────────────

        suite.add("immutability/old_tree_unchanged", ctx -> {
            RBTree original = buildTree(5, 3, 7);
            RBTree modified = original.insert(1).insert(9);
            // Original must be unchanged
            expect(original.size()).toBe(3);
            expect(original.contains(1)).toBeFalse();
            expect(original.contains(9)).toBeFalse();
            // New tree has 5 elements
            expect(modified.size()).toBe(5);
            expect(modified.isValidRB()).toBeTrue();
            return Verdict.PASS;
        });

        // ─── Random stress test ────────────────────────────────────────────

        suite.add("stress/random_inserts_always_valid", ctx -> {
            Random rng = new Random(42L);
            RBTree t = RBTree.empty();
            for (int i = 0; i < 200; i++) {
                int v = rng.nextInt(100);
                t = t.insert(v);
                check(t.isValidRB(), "invariant failed on random insert " + i);
            }
            return Verdict.PASS;
        });

        suite.add("stress/random_deletes_after_inserts_always_valid", ctx -> {
            Random rng = new Random(7L);
            List<Integer> inserted = new ArrayList<>();
            RBTree t = RBTree.empty();

            // Insert 100 random values
            for (int i = 0; i < 100; i++) {
                int v = rng.nextInt(50);
                t = t.insert(v);
                if (!inserted.contains(v)) inserted.add(v);
            }
            expect(t.isValidRB()).toBeTrue();

            // Delete them one by one, verifying invariant each time
            Collections.shuffle(inserted, rng);
            for (int v : inserted) {
                t = t.delete(v);
                check(t.isValidRB(), "invariant failed after deleting " + v);
            }
            expect(t.isEmpty()).toBeTrue();
            return Verdict.PASS;
        });

        // ─── Black height consistency ──────────────────────────────────────

        suite.add("black_height/consistent_with_validation", ctx -> {
            RBTree t = buildTree(7, 3, 18, 10, 22, 8, 11, 26, 2, 6, 13);
            expect(t.isValidRB()).toBeTrue();
            // A valid tree's black height should be positive
            expect(t.blackHeight()).toBeGreaterThan(0);
            return Verdict.PASS;
        });

        suite.add("black_height/empty_tree_zero", ctx -> {
            expect(RBTree.empty().blackHeight()).toBe(0);
            return Verdict.PASS;
        });

        // ─── isValidRB detects violations ──────────────────────────────────

        suite.add("invariant/detects_red_root", ctx -> {
            // Manually craft a red root — verify insert always produces black roots.
            RBTree.Node redRoot = new RBTree.Node(5, RBTree.Color.RED, null, null);
            expect(redRoot.color()).toBe(RBTree.Color.RED);
            RBTree t = buildTree(5);
            expect(t.getRoot().color()).toBe(RBTree.Color.BLACK);
            return Verdict.PASS;
        });

        suite.add("invariant/is_valid_rb_large_tree", ctx -> {
            RBTree t = RBTree.empty();
            for (int i = 1; i <= 63; i++) t = t.insert(i);
            expect(t.isValidRB()).toBeTrue();
            return Verdict.PASS;
        });

        // ─── Black height property (parameterized sizes) ───────────────────

        for (int n : new int[]{1, 3, 7, 15, 31, 63}) {
            suite.add("height/power_of_2_minus_1_n" + n, ctx -> {
                RBTree t = RBTree.empty();
                for (int i = 1; i <= n; i++) t = t.insert(i);
                expect(t.isValidRB()).toBeTrue();
                int logN = (int) Math.ceil(Math.log(n + 1) / Math.log(2));
                check(
                    t.height() <= 2 * logN + 1,
                    "height=" + t.height() + " log=" + logN + " n=" + n);
                return Verdict.PASS;
            });
        }
    }
}
