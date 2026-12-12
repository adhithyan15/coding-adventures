package com.codingadventures.treeset;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.List;

/**
 * Comprehensive tests for {@link TreeSet}.
 *
 * <p>Test organisation:
 * <ol>
 *   <li>Construction</li>
 *   <li>add / remove / contains</li>
 *   <li>min / max / first / last</li>
 *   <li>predecessor / successor</li>
 *   <li>rank / byRank / kthSmallest</li>
 *   <li>range</li>
 *   <li>toList / toSortedArray</li>
 *   <li>Set algebra: union, intersection, difference, symmetricDifference</li>
 *   <li>Predicates: isSubset, isSuperset, isDisjoint</li>
 *   <li>equals / hashCode</li>
 *   <li>Iteration order</li>
 *   <li>Stress test</li>
 * </ol>
 */
class TreeSetTest {

    static void register(Suite suite) {
        // =====================================================================
        // 1. Construction
        // =====================================================================

        suite.add("emptyConstructor", ctx -> {
            TreeSet<Integer> s = new TreeSet<>();
            expect(s.size()).toBe(0);
            expect(s.isEmpty()).toBeTrue();
            return Verdict.PASS;
        });

        suite.add("iterableConstructor", ctx -> {
            TreeSet<Integer> s = new TreeSet<>(List.of(3, 1, 4, 1, 5, 9, 2, 6));
            expect(s.size()).toBe(7);
            expect(s.contains(3)).toBeTrue();
            expect(s.contains(9)).toBeTrue();
            return Verdict.PASS;
        });

        suite.add("copyConstructor", ctx -> {
            TreeSet<Integer> original = new TreeSet<>(List.of(1, 2, 3));
            TreeSet<Integer> copy = new TreeSet<>(original);
            copy.add(99);
            expect(original.contains(99)).toBeFalse();
            expect(original.size()).toBe(3);
            return Verdict.PASS;
        });

        // =====================================================================
        // 2. add / remove / contains
        // =====================================================================

        suite.add("addBasic", ctx -> {
            TreeSet<String> s = new TreeSet<>();
            s.add("apple").add("banana").add("apple");
            expect(s.size()).toBe(2);
            expect(s.contains("apple")).toBeTrue();
            expect(s.contains("banana")).toBeTrue();
            return Verdict.PASS;
        });

        suite.add("addNullThrows", ctx -> {
            expectThrown(() -> new TreeSet<Integer>().add(null))
                .toThrow(IllegalArgumentException.class);
            return Verdict.PASS;
        });

        suite.add("removePresent", ctx -> {
            TreeSet<Integer> s = new TreeSet<>(List.of(1, 2, 3));
            expect(s.remove(2)).toBeTrue();
            expect(s.contains(2)).toBeFalse();
            expect(s.size()).toBe(2);
            return Verdict.PASS;
        });

        suite.add("removeAbsent", ctx -> {
            TreeSet<Integer> s = new TreeSet<>(List.of(1, 2, 3));
            expect(s.remove(99)).toBeFalse();
            expect(s.size()).toBe(3);
            return Verdict.PASS;
        });

        suite.add("deleteDiscardAliases", ctx -> {
            TreeSet<Integer> s = new TreeSet<>(List.of(10, 20));
            expect(s.delete(10)).toBeTrue();
            expect(s.discard(99)).toBeFalse();
            expect(s.size()).toBe(1);
            return Verdict.PASS;
        });

        suite.add("containsNull", ctx -> {
            TreeSet<Integer> s = new TreeSet<>(List.of(1, 2));
            expect(s.contains(null)).toBeFalse();
            return Verdict.PASS;
        });

        // =====================================================================
        // 3. min / max / first / last
        // =====================================================================

        suite.add("minMaxEmpty", ctx -> {
            TreeSet<Integer> s = new TreeSet<>();
            expect(s.min()).toBeNull();
            expect(s.max()).toBeNull();
            return Verdict.PASS;
        });

        suite.add("minMaxBasic", ctx -> {
            TreeSet<Integer> s = new TreeSet<>(List.of(5, 3, 8, 1, 9));
            expect(s.min()).toBe(1);
            expect(s.max()).toBe(9);
            expect(s.first()).toBe(1);
            expect(s.last()).toBe(9);
            return Verdict.PASS;
        });

        // =====================================================================
        // 4. predecessor / successor
        // =====================================================================

        suite.add("predecessorOfMin", ctx -> {
            TreeSet<Integer> s = new TreeSet<>(List.of(1, 3, 5));
            expect(s.predecessor(1)).toBeNull();
            return Verdict.PASS;
        });

        suite.add("predecessorBasic", ctx -> {
            TreeSet<Integer> s = new TreeSet<>(List.of(10, 20, 30, 40));
            expect(s.predecessor(20)).toBe(10);
            expect(s.predecessor(25)).toBe(20);
            expect(s.predecessor(40)).toBe(30);
            return Verdict.PASS;
        });

        suite.add("successorOfMax", ctx -> {
            TreeSet<Integer> s = new TreeSet<>(List.of(1, 3, 5));
            expect(s.successor(5)).toBeNull();
            return Verdict.PASS;
        });

        suite.add("successorBasic", ctx -> {
            TreeSet<Integer> s = new TreeSet<>(List.of(10, 20, 30, 40));
            expect(s.successor(20)).toBe(30);
            expect(s.successor(25)).toBe(30);
            expect(s.successor(40)).toBeNull();
            return Verdict.PASS;
        });

        // =====================================================================
        // 5. rank / byRank / kthSmallest
        // =====================================================================

        suite.add("rankBasic", ctx -> {
            TreeSet<Integer> s = new TreeSet<>(List.of(10, 20, 30, 40, 50));
            expect(s.rank(10)).toBe(0);
            expect(s.rank(20)).toBe(1);
            expect(s.rank(30)).toBe(2);
            expect(s.rank(50)).toBe(4);
            return Verdict.PASS;
        });

        suite.add("rankAbsent", ctx -> {
            TreeSet<Integer> s = new TreeSet<>(List.of(10, 20, 30));
            expect(s.rank(15)).toBe(1);
            expect(s.rank(5)).toBe(0);
            expect(s.rank(35)).toBe(3);
            return Verdict.PASS;
        });

        suite.add("byRankBasic", ctx -> {
            TreeSet<Integer> s = new TreeSet<>(List.of(5, 3, 7, 1));
            expect(s.byRank(0)).toBe(1);
            expect(s.byRank(1)).toBe(3);
            expect(s.byRank(2)).toBe(5);
            expect(s.byRank(3)).toBe(7);
            return Verdict.PASS;
        });

        suite.add("byRankOutOfRange", ctx -> {
            TreeSet<Integer> s = new TreeSet<>(List.of(1, 2, 3));
            expect(s.byRank(-1)).toBeNull();
            expect(s.byRank(3)).toBeNull();
            return Verdict.PASS;
        });

        suite.add("kthSmallestBasic", ctx -> {
            TreeSet<Integer> s = new TreeSet<>(List.of(5, 3, 7, 1));
            expect(s.kthSmallest(1)).toBe(1);
            expect(s.kthSmallest(2)).toBe(3);
            expect(s.kthSmallest(3)).toBe(5);
            expect(s.kthSmallest(4)).toBe(7);
            expect(s.kthSmallest(0)).toBeNull();
            expect(s.kthSmallest(5)).toBeNull();
            return Verdict.PASS;
        });

        // =====================================================================
        // 6. range
        // =====================================================================

        suite.add("rangeInclusive", ctx -> {
            TreeSet<Integer> s = new TreeSet<>(List.of(1, 2, 3, 4, 5, 6, 7, 8, 9, 10));
            expect(s.range(3, 7)).toBe(List.of(3, 4, 5, 6, 7));
            return Verdict.PASS;
        });

        suite.add("rangeSingleElement", ctx -> {
            TreeSet<Integer> s = new TreeSet<>(List.of(10, 20, 30));
            expect(s.range(20, 20)).toBe(List.of(20));
            return Verdict.PASS;
        });

        suite.add("rangeMiss", ctx -> {
            TreeSet<Integer> s = new TreeSet<>(List.of(1, 2, 3));
            expect(s.range(5, 10).isEmpty()).toBeTrue();
            return Verdict.PASS;
        });

        suite.add("rangeExclusive", ctx -> {
            TreeSet<Integer> s = new TreeSet<>(List.of(1, 2, 3, 4, 5));
            expect(s.range(1, 5, false)).toBe(List.of(2, 3, 4));
            return Verdict.PASS;
        });

        // =====================================================================
        // 7. toList / toSortedArray
        // =====================================================================

        suite.add("toListSorted", ctx -> {
            TreeSet<Integer> s = new TreeSet<>(List.of(5, 3, 7, 1, 4, 6, 8));
            expect(s.toList()).toBe(List.of(1, 3, 4, 5, 6, 7, 8));
            expect(s.toSortedArray()).toBe(s.toList());
            return Verdict.PASS;
        });

        // =====================================================================
        // 8. Set algebra
        // =====================================================================

        suite.add("union", ctx -> {
            TreeSet<Integer> a = new TreeSet<>(List.of(1, 3, 5));
            TreeSet<Integer> b = new TreeSet<>(List.of(2, 3, 4));
            expect(a.union(b).toList()).toBe(List.of(1, 2, 3, 4, 5));
            return Verdict.PASS;
        });

        suite.add("intersection", ctx -> {
            TreeSet<Integer> a = new TreeSet<>(List.of(1, 2, 3, 4, 5));
            TreeSet<Integer> b = new TreeSet<>(List.of(3, 4, 5, 6, 7));
            expect(a.intersection(b).toList()).toBe(List.of(3, 4, 5));
            return Verdict.PASS;
        });

        suite.add("intersectionDisjoint", ctx -> {
            TreeSet<Integer> a = new TreeSet<>(List.of(1, 2, 3));
            TreeSet<Integer> b = new TreeSet<>(List.of(4, 5, 6));
            expect(a.intersection(b).isEmpty()).toBeTrue();
            return Verdict.PASS;
        });

        suite.add("difference", ctx -> {
            TreeSet<Integer> a = new TreeSet<>(List.of(1, 2, 3, 4, 5));
            TreeSet<Integer> b = new TreeSet<>(List.of(3, 4, 5, 6, 7));
            expect(a.difference(b).toList()).toBe(List.of(1, 2));
            return Verdict.PASS;
        });

        suite.add("symmetricDifference", ctx -> {
            TreeSet<Integer> a = new TreeSet<>(List.of(1, 2, 3, 4));
            TreeSet<Integer> b = new TreeSet<>(List.of(3, 4, 5, 6));
            expect(a.symmetricDifference(b).toList()).toBe(List.of(1, 2, 5, 6));
            return Verdict.PASS;
        });

        suite.add("algebraDoesNotMutate", ctx -> {
            TreeSet<Integer> a = new TreeSet<>(List.of(1, 2, 3));
            TreeSet<Integer> b = new TreeSet<>(List.of(2, 3, 4));
            a.union(b);
            a.intersection(b);
            a.difference(b);
            a.symmetricDifference(b);
            expect(a.size()).toBe(3);
            expect(b.size()).toBe(3);
            return Verdict.PASS;
        });

        // =====================================================================
        // 9. Predicates
        // =====================================================================

        suite.add("isSubset", ctx -> {
            TreeSet<Integer> sub = new TreeSet<>(List.of(2, 3));
            TreeSet<Integer> sup = new TreeSet<>(List.of(1, 2, 3, 4));
            expect(sub.isSubset(sup)).toBeTrue();
            expect(sup.isSubset(sub)).toBeFalse();
            return Verdict.PASS;
        });

        suite.add("isSuperset", ctx -> {
            TreeSet<Integer> small = new TreeSet<>(List.of(2, 3));
            TreeSet<Integer> large = new TreeSet<>(List.of(1, 2, 3, 4));
            expect(large.isSuperset(small)).toBeTrue();
            expect(small.isSuperset(large)).toBeFalse();
            return Verdict.PASS;
        });

        suite.add("emptyIsSubset", ctx -> {
            TreeSet<Integer> empty = new TreeSet<>();
            TreeSet<Integer> some  = new TreeSet<>(List.of(1, 2));
            expect(empty.isSubset(some)).toBeTrue();
            expect(some.isSubset(empty)).toBeFalse();
            return Verdict.PASS;
        });

        suite.add("isDisjoint", ctx -> {
            TreeSet<Integer> a = new TreeSet<>(List.of(1, 2, 3));
            TreeSet<Integer> b = new TreeSet<>(List.of(4, 5, 6));
            expect(a.isDisjoint(b)).toBeTrue();
            return Verdict.PASS;
        });

        suite.add("isDisjointOverlap", ctx -> {
            TreeSet<Integer> a = new TreeSet<>(List.of(1, 2, 3));
            TreeSet<Integer> b = new TreeSet<>(List.of(3, 4, 5));
            expect(a.isDisjoint(b)).toBeFalse();
            return Verdict.PASS;
        });

        // =====================================================================
        // 10. equals / hashCode
        // =====================================================================

        suite.add("equalsBasic", ctx -> {
            TreeSet<Integer> a = new TreeSet<>(List.of(1, 2, 3));
            TreeSet<Integer> b = new TreeSet<>(List.of(3, 2, 1));
            expect(b).toBe(a);
            expect(b.hashCode()).toBe(a.hashCode());
            return Verdict.PASS;
        });

        suite.add("notEqual", ctx -> {
            TreeSet<Integer> a = new TreeSet<>(List.of(1, 2, 3));
            TreeSet<Integer> b = new TreeSet<>(List.of(1, 2, 4));
            expect(b).not().toBe(a);
            return Verdict.PASS;
        });

        // =====================================================================
        // 11. Iteration order
        // =====================================================================

        suite.add("iterationOrder", ctx -> {
            TreeSet<Integer> s = new TreeSet<>(List.of(5, 2, 8, 1, 9, 3));
            java.util.List<Integer> actual = new java.util.ArrayList<>();
            for (int v : s) actual.add(v);
            expect(actual).toBe(List.of(1, 2, 3, 5, 8, 9));
            return Verdict.PASS;
        });

        // =====================================================================
        // 12. Stress test
        // =====================================================================

        suite.add("stressTest", ctx -> {
            TreeSet<Integer> our = new TreeSet<>();
            java.util.TreeSet<Integer> ref = new java.util.TreeSet<>();
            java.util.Random rng = new java.util.Random(314);

            for (int i = 0; i < 500; i++) {
                int k = rng.nextInt(300);
                our.add(k);
                ref.add(k);
            }
            expect(our.size()).toBe(ref.size());
            expect(our.toList()).toBe(new java.util.ArrayList<>(ref));

            java.util.List<Integer> keys = new java.util.ArrayList<>(ref).subList(0, 200);
            for (int k : keys) { our.remove(k); ref.remove(k); }
            expect(our.size()).toBe(ref.size());

            for (int i = 0; i < 300; i++) {
                int k = rng.nextInt(600);
                if (rng.nextBoolean()) { our.add(k); ref.add(k); }
                else if (ref.contains(k)) { our.remove(k); ref.remove(k); }
            }
            expect(our.size()).toBe(ref.size());
            expect(our.toList()).toBe(new java.util.ArrayList<>(ref));

            expect(our.min()).toBe(ref.first());
            expect(our.max()).toBe(ref.last());
            return Verdict.PASS;
        });
    }

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }
}
