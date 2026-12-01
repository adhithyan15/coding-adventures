package com.codingadventures.segmenttree;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.List;
import java.util.Random;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

/**
 * Unit tests for {@link SegmentTree} executed via {@code java/test-bootstrap}.
 */
public final class SegmentTreeTest {

    private SegmentTreeTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    private static void checkEquals(int expected, int actual, String message) {
        if (expected != actual) {
            throw new BootstrapAssertionError(message + ": expected " + expected + ", got " + actual);
        }
    }

    static void register(Suite suite) {

        // ─────────────────────────────────────────────────────────────────────
        // 1. Empty and Single-Element Trees
        // ─────────────────────────────────────────────────────────────────────

        suite.add("empty_tree/metadata", ctx -> {
            SegmentTree<Integer> st = SegmentTree.sumTree(new int[]{});
            expect(st.size()).toBe(0);
            expect(st.isEmpty()).toBeTrue();
            return Verdict.PASS;
        });

        suite.add("empty_tree/query_throws", ctx -> {
            SegmentTree<Integer> st = SegmentTree.sumTree(new int[]{});
            expectThrown(() -> st.query(0, 0)).toThrow(IllegalArgumentException.class);
            return Verdict.PASS;
        });

        suite.add("single_element/sum_tree", ctx -> {
            SegmentTree<Integer> st = SegmentTree.sumTree(new int[]{42});
            expect(st.query(0, 0)).toBe(42);
            expect(st.size()).toBe(1);
            return Verdict.PASS;
        });

        suite.add("single_element/min_tree", ctx -> {
            SegmentTree<Integer> st = SegmentTree.minTree(new int[]{-7});
            expect(st.query(0, 0)).toBe(-7);
            return Verdict.PASS;
        });

        suite.add("single_element/max_tree", ctx -> {
            SegmentTree<Integer> st = SegmentTree.maxTree(new int[]{99});
            expect(st.query(0, 0)).toBe(99);
            return Verdict.PASS;
        });

        suite.add("single_element/update", ctx -> {
            SegmentTree<Integer> st = SegmentTree.sumTree(new int[]{10});
            st.update(0, 55);
            expect(st.query(0, 0)).toBe(55);
            return Verdict.PASS;
        });

        // ─────────────────────────────────────────────────────────────────────
        // 2. Sum Tree — Build and All Queries
        // ─────────────────────────────────────────────────────────────────────

        suite.add("sum_tree/spec_example_all_queries", ctx -> {
            int[] arr = {2, 1, 5, 3, 4};
            SegmentTree<Integer> st = SegmentTree.sumTree(arr);

            expect(st.query(0, 4)).toBe(15);
            expect(st.query(1, 3)).toBe(9);
            expect(st.query(0, 1)).toBe(3);
            expect(st.query(3, 4)).toBe(7);
            expect(st.query(2, 2)).toBe(5);
            return Verdict.PASS;
        });

        suite.add("sum_tree/spec_example_update", ctx -> {
            int[] arr = {2, 1, 5, 3, 4};
            SegmentTree<Integer> st = SegmentTree.sumTree(arr);

            expect(st.query(1, 3)).toBe(9);
            st.update(2, 7);
            expect(st.query(1, 3)).toBe(11);
            expect(st.query(0, 4)).toBe(17);
            return Verdict.PASS;
        });

        suite.add("sum_tree/brute_force_5_elements", ctx -> {
            int[] arr = {2, 1, 5, 3, 4};
            SegmentTree<Integer> st = SegmentTree.sumTree(arr);

            for (int l = 0; l < arr.length; l++) {
                for (int r = l; r < arr.length; r++) {
                    int expected = bruteSum(arr, l, r);
                    checkEquals(expected, st.query(l, r), "sum[" + l + ".." + r + "]");
                }
            }
            return Verdict.PASS;
        });

        // ─────────────────────────────────────────────────────────────────────
        // 3. Min Tree
        // ─────────────────────────────────────────────────────────────────────

        suite.add("min_tree/brute_force", ctx -> {
            int[] arr = {5, 3, 7, 1, 9, 2};
            SegmentTree<Integer> st = SegmentTree.minTree(arr);

            for (int l = 0; l < arr.length; l++) {
                for (int r = l; r < arr.length; r++) {
                    int expected = bruteMin(arr, l, r);
                    checkEquals(expected, st.query(l, r), "min[" + l + ".." + r + "]");
                }
            }
            return Verdict.PASS;
        });

        suite.add("min_tree/update", ctx -> {
            int[] arr = {5, 3, 7, 1, 9, 2};
            SegmentTree<Integer> st = SegmentTree.minTree(arr);

            expect(st.query(0, 5)).toBe(1);
            arr[3] = 10;
            st.update(3, 10);
            expect(st.query(0, 5)).toBe(2);

            for (int l = 0; l < arr.length; l++) {
                for (int r = l; r < arr.length; r++) {
                    expect(st.query(l, r)).toBe(bruteMin(arr, l, r));
                }
            }
            return Verdict.PASS;
        });

        // ─────────────────────────────────────────────────────────────────────
        // 4. Max Tree
        // ─────────────────────────────────────────────────────────────────────

        suite.add("max_tree/brute_force", ctx -> {
            int[] arr = {3, -1, 4, 1, 5, 9, 2, 6};
            SegmentTree<Integer> st = SegmentTree.maxTree(arr);

            for (int l = 0; l < arr.length; l++) {
                for (int r = l; r < arr.length; r++) {
                    int expected = bruteMax(arr, l, r);
                    checkEquals(expected, st.query(l, r), "max[" + l + ".." + r + "]");
                }
            }
            return Verdict.PASS;
        });

        suite.add("max_tree/update_new_max", ctx -> {
            int[] arr = {1, 2, 3, 4, 5};
            SegmentTree<Integer> st = SegmentTree.maxTree(arr);

            expect(st.query(0, 4)).toBe(5);
            arr[2] = 100;
            st.update(2, 100);

            expect(st.query(0, 4)).toBe(100);
            expect(st.query(1, 3)).toBe(100);
            expect(st.query(3, 4)).toBe(5);
            return Verdict.PASS;
        });

        // ─────────────────────────────────────────────────────────────────────
        // 5. GCD Tree
        // ─────────────────────────────────────────────────────────────────────

        suite.add("gcd_tree/spec_example", ctx -> {
            int[] arr = {12, 8, 6, 4, 9};
            SegmentTree<Integer> st = SegmentTree.gcdTree(arr);

            expect(st.query(0, 2)).toBe(2);
            expect(st.query(1, 4)).toBe(1);
            expect(st.query(3, 4)).toBe(1);
            expect(st.query(0, 1)).toBe(4);
            return Verdict.PASS;
        });

        suite.add("gcd_tree/brute_force", ctx -> {
            int[] arr = {12, 8, 6, 4, 9};
            SegmentTree<Integer> st = SegmentTree.gcdTree(arr);

            for (int l = 0; l < arr.length; l++) {
                for (int r = l; r < arr.length; r++) {
                    int expected = bruteGcd(arr, l, r);
                    checkEquals(expected, st.query(l, r), "gcd[" + l + ".." + r + "]");
                }
            }
            return Verdict.PASS;
        });

        // ─────────────────────────────────────────────────────────────────────
        // 6. toList Reconstruction
        // ─────────────────────────────────────────────────────────────────────

        suite.add("to_list/after_build", ctx -> {
            int[] arr = {2, 1, 5, 3, 4};
            SegmentTree<Integer> st = SegmentTree.sumTree(arr);
            expect(st.toList()).toEqual(List.of(2, 1, 5, 3, 4));
            return Verdict.PASS;
        });

        suite.add("to_list/after_update", ctx -> {
            int[] arr = {2, 1, 5, 3, 4};
            SegmentTree<Integer> st = SegmentTree.sumTree(arr);

            st.update(2, 99);
            st.update(0, -1);

            expect(st.toList()).toEqual(List.of(-1, 1, 99, 3, 4));
            return Verdict.PASS;
        });

        // ─────────────────────────────────────────────────────────────────────
        // 7. Edge Cases
        // ─────────────────────────────────────────────────────────────────────

        suite.add("edge_cases/full_range_query", ctx -> {
            int[] arr = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10};
            SegmentTree<Integer> st = SegmentTree.sumTree(arr);
            expect(st.query(0, 9)).toBe(55);
            return Verdict.PASS;
        });

        suite.add("edge_cases/all_equal", ctx -> {
            int[] arr = {7, 7, 7, 7, 7};
            SegmentTree<Integer> sum = SegmentTree.sumTree(arr);
            SegmentTree<Integer> min = SegmentTree.minTree(arr);
            SegmentTree<Integer> max = SegmentTree.maxTree(arr);

            expect(sum.query(0, 4)).toBe(35);
            expect(min.query(0, 4)).toBe(7);
            expect(max.query(0, 4)).toBe(7);
            expect(sum.query(0, 1)).toBe(14);
            return Verdict.PASS;
        });

        suite.add("edge_cases/negative_values", ctx -> {
            int[] arr = {-10, -5, -20, -1, -15};
            SegmentTree<Integer> min = SegmentTree.minTree(arr);
            SegmentTree<Integer> max = SegmentTree.maxTree(arr);
            SegmentTree<Integer> sum = SegmentTree.sumTree(arr);

            expect(min.query(0, 4)).toBe(-20);
            expect(max.query(0, 4)).toBe(-1);
            expect(sum.query(0, 4)).toBe(-51);
            return Verdict.PASS;
        });

        suite.add("edge_cases/mixed_values", ctx -> {
            int[] arr = {-3, 1, -4, 1, 5, -9, 2, 6};
            SegmentTree<Integer> st = SegmentTree.sumTree(arr);

            for (int l = 0; l < arr.length; l++) {
                for (int r = l; r < arr.length; r++) {
                    expect(st.query(l, r)).toBe(bruteSum(arr, l, r));
                }
            }
            return Verdict.PASS;
        });

        suite.add("edge_cases/non_power_of_two", ctx -> {
            int[] arr = {1, 2, 3, 4, 5, 6, 7};
            SegmentTree<Integer> st = SegmentTree.sumTree(arr);

            expect(st.query(0, 6)).toBe(28);
            expect(st.query(1, 3)).toBe(9);
            for (int l = 0; l < 7; l++) {
                for (int r = l; r < 7; r++) {
                    expect(st.query(l, r)).toBe(bruteSum(arr, l, r));
                }
            }
            return Verdict.PASS;
        });

        suite.add("edge_cases/update_same_value", ctx -> {
            int[] arr = {2, 1, 5, 3, 4};
            SegmentTree<Integer> st = SegmentTree.sumTree(arr);
            int before = st.query(0, 4);
            st.update(2, 5);
            expect(st.query(0, 4)).toBe(before);
            return Verdict.PASS;
        });

        // ─────────────────────────────────────────────────────────────────────
        // 8. Exception Paths
        // ─────────────────────────────────────────────────────────────────────

        suite.add("exceptions/query_invalid_range_ql_gt_qr", ctx -> {
            SegmentTree<Integer> st = SegmentTree.sumTree(new int[]{1, 2, 3});
            expectThrown(() -> st.query(2, 1)).toThrow(IllegalArgumentException.class);
            return Verdict.PASS;
        });

        suite.add("exceptions/query_negative_left", ctx -> {
            SegmentTree<Integer> st = SegmentTree.sumTree(new int[]{1, 2, 3});
            expectThrown(() -> st.query(-1, 2)).toThrow(IllegalArgumentException.class);
            return Verdict.PASS;
        });

        suite.add("exceptions/query_right_out_of_bounds", ctx -> {
            SegmentTree<Integer> st = SegmentTree.sumTree(new int[]{1, 2, 3});
            expectThrown(() -> st.query(0, 3)).toThrow(IllegalArgumentException.class);
            return Verdict.PASS;
        });

        suite.add("exceptions/update_negative_index", ctx -> {
            SegmentTree<Integer> st = SegmentTree.sumTree(new int[]{1, 2, 3});
            expectThrown(() -> st.update(-1, 5)).toThrow(IllegalArgumentException.class);
            return Verdict.PASS;
        });

        suite.add("exceptions/update_index_out_of_bounds", ctx -> {
            SegmentTree<Integer> st = SegmentTree.sumTree(new int[]{1, 2, 3});
            expectThrown(() -> st.update(3, 5)).toThrow(IllegalArgumentException.class);
            return Verdict.PASS;
        });

        // ─────────────────────────────────────────────────────────────────────
        // 9. Multiple Updates
        // ─────────────────────────────────────────────────────────────────────

        suite.add("updates/multiple_sequential_updates", ctx -> {
            int[] arr = {1, 2, 3, 4, 5};
            SegmentTree<Integer> st = SegmentTree.sumTree(arr);

            arr[0] = 10; st.update(0, 10);
            arr[4] = 20; st.update(4, 20);
            arr[2] = 0;  st.update(2, 0);

            for (int l = 0; l < arr.length; l++) {
                for (int r = l; r < arr.length; r++) {
                    checkEquals(bruteSum(arr, l, r), st.query(l, r), "After updates: sum[" + l + ".." + r + "]");
                }
            }
            return Verdict.PASS;
        });

        // ─────────────────────────────────────────────────────────────────────
        // 10. Random Stress Test
        // ─────────────────────────────────────────────────────────────────────

        suite.add("stress/random_queries_and_updates", ctx -> {
            Random rng = new Random(12345L);
            int n = 200;
            int[] arr = new int[n];
            for (int i = 0; i < n; i++) {
                arr[i] = rng.nextInt(1000) - 500;
            }

            SegmentTree<Integer> sumSt = SegmentTree.sumTree(arr);
            SegmentTree<Integer> minSt = SegmentTree.minTree(arr);
            SegmentTree<Integer> maxSt = SegmentTree.maxTree(arr);

            for (int iter = 0; iter < 50; iter++) {
                int l = rng.nextInt(n);
                int r = l + rng.nextInt(n - l);
                expect(sumSt.query(l, r)).toBe(bruteSum(arr, l, r));
                expect(minSt.query(l, r)).toBe(bruteMin(arr, l, r));
                expect(maxSt.query(l, r)).toBe(bruteMax(arr, l, r));
            }

            for (int iter = 0; iter < 200; iter++) {
                int idx = rng.nextInt(n);
                int val = rng.nextInt(1000) - 500;
                arr[idx] = val;
                sumSt.update(idx, val);
                minSt.update(idx, val);
                maxSt.update(idx, val);

                int l = rng.nextInt(n);
                int r = l + rng.nextInt(n - l);
                expect(sumSt.query(l, r)).toBe(bruteSum(arr, l, r));
                expect(minSt.query(l, r)).toBe(bruteMin(arr, l, r));
                expect(maxSt.query(l, r)).toBe(bruteMax(arr, l, r));
            }
            return Verdict.PASS;
        });

        suite.add("stress/large_array", ctx -> {
            int n = 100_000;
            int[] arr = new int[n];
            Random rng = new Random(99L);
            for (int i = 0; i < n; i++) arr[i] = rng.nextInt(1_000_000);

            SegmentTree<Integer> st = SegmentTree.sumTree(arr);

            expect(st.query(0, n - 1)).toBe(bruteSum(arr, 0, n - 1));
            expect(st.query(40_000, 59_999)).toBe(bruteSum(arr, 40_000, 59_999));
            expect(st.query(12_345, 12_345)).toBe(arr[12_345]);
            return Verdict.PASS;
        });

        // ─────────────────────────────────────────────────────────────────────
        // 11. Generic Combine (custom via constructor)
        // ─────────────────────────────────────────────────────────────────────

        suite.add("custom_combine/product", ctx -> {
            Integer[] arr = {2, 3, 4, 5};
            SegmentTree<Integer> st = new SegmentTree<>(arr, (a, b) -> a * b, 1);

            expect(st.query(0, 3)).toBe(120);
            expect(st.query(0, 2)).toBe(24);
            expect(st.query(2, 3)).toBe(20);
            expect(st.query(0, 1)).toBe(6);
            return Verdict.PASS;
        });

        suite.add("custom_combine/bitwise_or", ctx -> {
            Integer[] arr = {0b0001, 0b0010, 0b0100, 0b1000};
            SegmentTree<Integer> st = new SegmentTree<>(arr, (a, b) -> a | b, 0);

            expect(st.query(0, 3)).toBe(0b1111);
            expect(st.query(0, 1)).toBe(0b0011);
            expect(st.query(1, 2)).toBe(0b0110);
            return Verdict.PASS;
        });

        // ─────────────────────────────────────────────────────────────────────
        // 12. Parameterized: all array sizes 1..20 with sum tree
        // ─────────────────────────────────────────────────────────────────────

        for (int n : new int[]{1, 2, 3, 4, 5, 7, 8, 9, 15, 16, 17, 20}) {
            suite.add("sum_tree/all_sizes_brute_force_n" + n, ctx -> {
                int[] arr = new int[n];
                for (int i = 0; i < n; i++) arr[i] = i + 1;

                SegmentTree<Integer> st = SegmentTree.sumTree(arr);

                for (int l = 0; l < n; l++) {
                    for (int r = l; r < n; r++) {
                        expect(st.query(l, r)).toBe(bruteSum(arr, l, r));
                    }
                }
                return Verdict.PASS;
            });
        }
    }

    // ─────────────────────────────────────────────────────────────────────────
    // Brute-Force Helpers
    // ─────────────────────────────────────────────────────────────────────────

    private static int bruteSum(int[] arr, int l, int r) {
        int s = 0;
        for (int i = l; i <= r; i++) s += arr[i];
        return s;
    }

    private static int bruteMin(int[] arr, int l, int r) {
        int m = arr[l];
        for (int i = l + 1; i <= r; i++) m = Math.min(m, arr[i]);
        return m;
    }

    private static int bruteMax(int[] arr, int l, int r) {
        int m = arr[l];
        for (int i = l + 1; i <= r; i++) m = Math.max(m, arr[i]);
        return m;
    }

    private static int bruteGcd(int[] arr, int l, int r) {
        int g = arr[l];
        for (int i = l + 1; i <= r; i++) {
            int b = arr[i];
            while (b != 0) { int t = b; b = g % b; g = t; }
        }
        return g;
    }
}
