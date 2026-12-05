package com.codingadventures.treap;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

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

/**
 * Comprehensive tests for Treap (DT10).
 *
 * Every structural test verifies isValidTreap() — this ensures both BST and
 * heap properties hold throughout the treap's lifecycle.
 */
class TreapTest {

    // ─── Helpers ───────────────────────────────────────────────────────────

    /** Build a treap with a fixed seed for deterministic behavior. */
    private static Treap buildTree(long seed, int... keys) {
        Treap t = Treap.withSeed(seed);
        for (int k : keys) t = t.insert(k);
        return t;
    }

    /** Build with default seed 42. */
    private static Treap buildTree(int... keys) {
        return buildTree(42L, keys);
    }

    private static void assertTrue(boolean condition, String message) {
        if (!condition) {
            throw new BootstrapAssertionError(message);
        }
    }

    private static void assertClose(double expected, double actual, double delta) {
        if (Double.compare(expected, actual) != 0 && !(Math.abs(expected - actual) <= delta)) {
            throw new BootstrapAssertionError(
                "expected " + actual + " to be within " + delta + " of " + expected);
        }
    }

    static void register(Suite suite) {
        // ─── Empty treap ───────────────────────────────────────────────────

        suite.add("emptyTreap_isValid", ctx -> {
            Treap t = Treap.withSeed(1L);
            expect(t.isValidTreap()).toBeTrue();
            expect(t.isEmpty()).toBeTrue();
            expect(t.size()).toBe(0);
            expect(t.height()).toBe(0);
            return Verdict.PASS;
        });

        suite.add("emptyTreap_containsReturnsFalse", ctx -> {
            expect(Treap.withSeed(1L).contains(42)).toBeFalse();
            return Verdict.PASS;
        });

        suite.add("emptyTreap_minMaxEmpty", ctx -> {
            expect(Treap.withSeed(1L).min().isEmpty()).toBeTrue();
            expect(Treap.withSeed(1L).max().isEmpty()).toBeTrue();
            return Verdict.PASS;
        });

        suite.add("emptyTreap_kthSmallestThrows", ctx -> {
            expectThrown(() -> Treap.withSeed(1L).kthSmallest(1))
                .toThrow(NoSuchElementException.class);
            return Verdict.PASS;
        });

        // ─── Single element ────────────────────────────────────────────────

        suite.add("singleInsert_valid", ctx -> {
            Treap t = buildTree(10);
            expect(t.isValidTreap()).toBeTrue();
            expect(t.size()).toBe(1);
            expect(t.getRoot()).toBeNotNull();
            expect(t.getRoot().key()).toBe(10);
            return Verdict.PASS;
        });

        suite.add("singleInsert_containsValue", ctx -> {
            Treap t = buildTree(42);
            expect(t.contains(42)).toBeTrue();
            expect(t.contains(41)).toBeFalse();
            expect(t.contains(43)).toBeFalse();
            return Verdict.PASS;
        });

        suite.add("singleInsert_minMaxEqual", ctx -> {
            Treap t = buildTree(7);
            expect(t.min().orElseThrow()).toBe(7);
            expect(t.max().orElseThrow()).toBe(7);
            return Verdict.PASS;
        });

        // ─── Deterministic priorities ──────────────────────────────────────

        suite.add("insertWithPriority_heapPropertyHolds", ctx -> {
            Treap t = Treap.withSeed(0L)
                    .insertWithPriority(5, 0.91)
                    .insertWithPriority(3, 0.53)
                    .insertWithPriority(7, 0.75)
                    .insertWithPriority(1, 0.22)
                    .insertWithPriority(4, 0.68);

            expect(t.isValidTreap()).toBeTrue();
            expect(t.getRoot().key()).toBe(5);
            assertClose(0.91, t.getRoot().priority(), 1e-10);
            return Verdict.PASS;
        });

        suite.add("insertWithPriority_sortedOrder", ctx -> {
            Treap t = Treap.withSeed(0L)
                    .insertWithPriority(5, 0.91)
                    .insertWithPriority(3, 0.53)
                    .insertWithPriority(7, 0.75)
                    .insertWithPriority(1, 0.22)
                    .insertWithPriority(4, 0.68);

            expect(t.toSortedList()).toBe(Arrays.asList(1, 3, 4, 5, 7));
            return Verdict.PASS;
        });

        // ─── Multiple inserts — invariants ─────────────────────────────────

        suite.add("insertAscending_alwaysValid", ctx -> {
            Treap t = Treap.withSeed(42L);
            for (int i = 1; i <= 20; i++) {
                t = t.insert(i);
                assertTrue(t.isValidTreap(), "invariant failed after inserting " + i);
            }
            expect(t.size()).toBe(20);
            return Verdict.PASS;
        });

        suite.add("insertDescending_alwaysValid", ctx -> {
            Treap t = Treap.withSeed(42L);
            for (int i = 20; i >= 1; i--) {
                t = t.insert(i);
                assertTrue(t.isValidTreap(), "invariant failed after inserting " + i);
            }
            expect(t.size()).toBe(20);
            return Verdict.PASS;
        });

        suite.add("insertMixed_alwaysValid", ctx -> {
            int[] values = {10, 5, 15, 3, 7, 12, 20, 1, 6, 9, 14, 18};
            Treap t = Treap.withSeed(7L);
            for (int v : values) {
                t = t.insert(v);
                assertTrue(t.isValidTreap(), "invariant failed after inserting " + v);
            }
            return Verdict.PASS;
        });

        // ─── Duplicate handling ────────────────────────────────────────────

        suite.add("insertDuplicate_sizeUnchanged", ctx -> {
            Treap t = buildTree(5, 5, 5);
            expect(t.isValidTreap()).toBeTrue();
            expect(t.size()).toBe(1);
            expect(t.contains(5)).toBeTrue();
            return Verdict.PASS;
        });

        suite.add("insertDuplicate_multipleExisting", ctx -> {
            Treap t = buildTree(1, 2, 3, 2, 1);
            expect(t.isValidTreap()).toBeTrue();
            expect(t.size()).toBe(3);
            return Verdict.PASS;
        });

        // ─── Height (probabilistic) ────────────────────────────────────────

        suite.add("height_roughlyLogarithmic_100elements", ctx -> {
            Treap t = Treap.withSeed(99L);
            for (int i = 1; i <= 100; i++) t = t.insert(i);
            expect(t.isValidTreap()).toBeTrue();
            assertTrue(t.height() < 40, "height=" + t.height() + " suspiciously large for 100 elements");
            return Verdict.PASS;
        });

        // ─── Contains ──────────────────────────────────────────────────────

        suite.add("contains_presentAndAbsent", ctx -> {
            Treap t = buildTree(10, 5, 15, 3, 7, 12, 20);
            expect(t.contains(10)).toBeTrue();
            expect(t.contains(5)).toBeTrue();
            expect(t.contains(20)).toBeTrue();
            expect(t.contains(1)).toBeFalse();
            expect(t.contains(11)).toBeFalse();
            expect(t.contains(100)).toBeFalse();
            return Verdict.PASS;
        });

        // ─── Min / Max ─────────────────────────────────────────────────────

        suite.add("minMax_correct", ctx -> {
            Treap t = buildTree(5, 3, 8, 1, 9, 4);
            expect(t.min().orElseThrow()).toBe(1);
            expect(t.max().orElseThrow()).toBe(9);
            return Verdict.PASS;
        });

        // ─── Predecessor / Successor ───────────────────────────────────────

        suite.add("predecessor_typical", ctx -> {
            Treap t = buildTree(10, 5, 15, 3, 7, 12, 20);
            expect(t.predecessor(12).orElseThrow()).toBe(10);
            expect(t.predecessor(10).orElseThrow()).toBe(7);
            expect(t.predecessor(7).orElseThrow()).toBe(5);
            return Verdict.PASS;
        });

        suite.add("predecessor_minimum_empty", ctx -> {
            Treap t = buildTree(10, 5, 15);
            expect(t.predecessor(5).isEmpty()).toBeTrue();
            return Verdict.PASS;
        });

        suite.add("successor_typical", ctx -> {
            Treap t = buildTree(10, 5, 15, 3, 7, 12, 20);
            expect(t.successor(10).orElseThrow()).toBe(12);
            expect(t.successor(7).orElseThrow()).toBe(10);
            expect(t.successor(12).orElseThrow()).toBe(15);
            return Verdict.PASS;
        });

        suite.add("successor_maximum_empty", ctx -> {
            Treap t = buildTree(10, 5, 15);
            expect(t.successor(15).isEmpty()).toBeTrue();
            return Verdict.PASS;
        });

        // ─── kthSmallest ───────────────────────────────────────────────────

        suite.add("kthSmallest_correct", ctx -> {
            Treap t = buildTree(5, 3, 8, 1, 9, 4);
            expect(t.kthSmallest(1)).toBe(1);
            expect(t.kthSmallest(2)).toBe(3);
            expect(t.kthSmallest(3)).toBe(4);
            expect(t.kthSmallest(4)).toBe(5);
            expect(t.kthSmallest(5)).toBe(8);
            expect(t.kthSmallest(6)).toBe(9);
            return Verdict.PASS;
        });

        suite.add("kthSmallest_outOfRange_throws", ctx -> {
            Treap t = buildTree(1, 2, 3);
            expectThrown(() -> t.kthSmallest(0)).toThrow(NoSuchElementException.class);
            expectThrown(() -> t.kthSmallest(4)).toThrow(NoSuchElementException.class);
            return Verdict.PASS;
        });

        // ─── toSortedList ──────────────────────────────────────────────────

        suite.add("toSortedList_empty", ctx -> {
            expect(Treap.withSeed(0L).toSortedList().isEmpty()).toBeTrue();
            return Verdict.PASS;
        });

        suite.add("toSortedList_alwaysSorted", ctx -> {
            Treap t = buildTree(7, 2, 11, 5, 3, 9, 1, 8);
            expect(t.toSortedList()).toBe(Arrays.asList(1, 2, 3, 5, 7, 8, 9, 11));
            return Verdict.PASS;
        });

        // ─── Split ─────────────────────────────────────────────────────────

        suite.add("split_correctPartition", ctx -> {
            Treap t = buildTree(1, 2, 3, 4, 5, 6, 7, 8, 9, 10);
            Treap.SplitResult parts = t.split(5);
            Treap left  = new Treap.Builder().fromNode(parts.left()).build();
            Treap right = new Treap.Builder().fromNode(parts.right()).build();

            for (int k : left.toSortedList()) {
                assertTrue(k <= 5, "left has key " + k + " > 5");
            }
            for (int k : right.toSortedList()) {
                assertTrue(k > 5, "right has key " + k + " <= 5");
            }
            expect(left.size()).toBe(5);
            expect(right.size()).toBe(5);
            return Verdict.PASS;
        });

        suite.add("split_atMin_leftEmpty", ctx -> {
            Treap t = buildTree(3, 5, 7);
            Treap.SplitResult parts = t.split(2);
            expect(parts.left()).toBeNull();
            expect(parts.right()).toBeNotNull();
            return Verdict.PASS;
        });

        suite.add("split_atMax_rightEmpty", ctx -> {
            Treap t = buildTree(3, 5, 7);
            Treap.SplitResult parts = t.split(7);
            expect(parts.left()).toBeNotNull();
            expect(parts.right()).toBeNull();
            return Verdict.PASS;
        });

        // ─── Merge ─────────────────────────────────────────────────────────

        suite.add("merge_reconstructsTreap", ctx -> {
            Treap original = buildTree(1, 2, 3, 4, 5, 6, 7, 8, 9, 10);
            Treap.SplitResult parts = original.split(5);

            Treap left  = new Treap.Builder().fromNode(parts.left()).withSeed(42L).build();
            Treap right = new Treap.Builder().fromNode(parts.right()).withSeed(42L).build();
            Treap merged = Treap.merge(left, right);

            expect(merged.isValidTreap()).toBeTrue();
            expect(merged.size()).toBe(10);
            expect(merged.toSortedList()).toBe(Arrays.asList(1, 2, 3, 4, 5, 6, 7, 8, 9, 10));
            return Verdict.PASS;
        });

        suite.add("merge_withEmptyLeft", ctx -> {
            Treap left  = Treap.withSeed(1L);
            Treap right = buildTree(1, 2, 3);
            Treap merged = Treap.merge(left, right);
            expect(merged.isValidTreap()).toBeTrue();
            expect(merged.size()).toBe(3);
            return Verdict.PASS;
        });

        suite.add("merge_withEmptyRight", ctx -> {
            Treap left  = buildTree(1, 2, 3);
            Treap right = Treap.withSeed(1L);
            Treap merged = Treap.merge(left, right);
            expect(merged.isValidTreap()).toBeTrue();
            expect(merged.size()).toBe(3);
            return Verdict.PASS;
        });

        // ─── Delete ────────────────────────────────────────────────────────

        suite.add("delete_absentKey_unchanged", ctx -> {
            Treap t = buildTree(5, 3, 7);
            Treap t2 = t.delete(99);
            expect(t2.isValidTreap()).toBeTrue();
            expect(t2.size()).toBe(3);
            return Verdict.PASS;
        });

        suite.add("delete_singleElement_becomesEmpty", ctx -> {
            Treap t = buildTree(42).delete(42);
            expect(t.isValidTreap()).toBeTrue();
            expect(t.isEmpty()).toBeTrue();
            return Verdict.PASS;
        });

        suite.add("delete_leafKey", ctx -> {
            Treap t = buildTree(5, 3, 7).delete(3);
            expect(t.isValidTreap()).toBeTrue();
            expect(t.size()).toBe(2);
            expect(t.contains(3)).toBeFalse();
            expect(t.contains(5)).toBeTrue();
            expect(t.contains(7)).toBeTrue();
            return Verdict.PASS;
        });

        suite.add("delete_rootKey", ctx -> {
            Treap t = Treap.withSeed(0L)
                    .insertWithPriority(5, 0.9)
                    .insertWithPriority(3, 0.5)
                    .insertWithPriority(7, 0.6);
            Treap t2 = t.delete(5);
            expect(t2.isValidTreap()).toBeTrue();
            expect(t2.size()).toBe(2);
            expect(t2.contains(5)).toBeFalse();
            return Verdict.PASS;
        });

        suite.add("delete_allElements_preservesInvariant", ctx -> {
            int[] values = {10, 5, 15, 3, 7, 12, 20};
            Treap t = buildTree(values);
            for (int v : values) {
                t = t.delete(v);
                assertTrue(t.isValidTreap(), "invariant failed after deleting " + v);
            }
            expect(t.isEmpty()).toBeTrue();
            return Verdict.PASS;
        });

        suite.add("delete_minElement_repeatedly", ctx -> {
            Treap t = buildTree(1, 2, 3, 4, 5);
            for (int i = 1; i <= 5; i++) {
                t = t.delete(i);
                assertTrue(t.isValidTreap(), "invariant failed after deleting " + i);
                expect(t.contains(i)).toBeFalse();
            }
            return Verdict.PASS;
        });

        suite.add("delete_maxElement_repeatedly", ctx -> {
            Treap t = buildTree(1, 2, 3, 4, 5);
            for (int i = 5; i >= 1; i--) {
                t = t.delete(i);
                assertTrue(t.isValidTreap(), "invariant failed after deleting " + i);
                expect(t.contains(i)).toBeFalse();
            }
            return Verdict.PASS;
        });

        // ─── Insert then delete — round-trip ───────────────────────────────

        suite.add("insertThenDelete_roundTrip", ctx -> {
            int[] values = {50, 25, 75, 10, 30, 60, 90, 5, 15, 27, 35};
            Treap t = buildTree(values);
            for (int v : values) expect(t.contains(v)).toBeTrue();
            for (int i = values.length - 1; i >= 0; i--) {
                t = t.delete(values[i]);
                expect(t.isValidTreap()).toBeTrue();
            }
            expect(t.isEmpty()).toBeTrue();
            return Verdict.PASS;
        });

        // ─── Immutability ──────────────────────────────────────────────────

        suite.add("immutability_oldTreapUnchanged", ctx -> {
            Treap original = buildTree(5, 3, 7);
            Treap modified = original.insert(1).insert(9);
            expect(original.size()).toBe(3);
            expect(original.contains(1)).toBeFalse();
            expect(original.contains(9)).toBeFalse();
            expect(modified.size()).toBe(5);
            expect(modified.isValidTreap()).toBeTrue();
            return Verdict.PASS;
        });

        // ─── Random stress test ────────────────────────────────────────────

        suite.add("randomInserts_alwaysValid", ctx -> {
            Random rng = new Random(42L);
            Treap t = Treap.withSeed(99L);
            for (int i = 0; i < 200; i++) {
                int v = rng.nextInt(100);
                t = t.insert(v);
                assertTrue(t.isValidTreap(), "invariant failed on random insert " + i);
            }
            return Verdict.PASS;
        });

        suite.add("randomDeletesAfterInserts_alwaysValid", ctx -> {
            Random rng = new Random(7L);
            List<Integer> inserted = new ArrayList<>();
            Treap t = Treap.withSeed(55L);

            for (int i = 0; i < 100; i++) {
                int v = rng.nextInt(50);
                t = t.insert(v);
                if (!inserted.contains(v)) inserted.add(v);
            }
            expect(t.isValidTreap()).toBeTrue();

            Collections.shuffle(inserted, rng);
            for (int v : inserted) {
                t = t.delete(v);
                assertTrue(t.isValidTreap(), "invariant failed after deleting " + v);
            }
            expect(t.isEmpty()).toBeTrue();
            return Verdict.PASS;
        });
    }

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }
}
