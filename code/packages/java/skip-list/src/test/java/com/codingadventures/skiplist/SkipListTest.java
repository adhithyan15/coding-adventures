package com.codingadventures.skiplist;

import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.List;
import java.util.Map;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

public final class SkipListTest {

    private SkipListTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    static void register(Suite suite) {
        suite.add("skip_list/inserts_searches_and_deletes_in_sorted_order", ctx -> {
            SkipList<Integer, String> list = new SkipList<>();
            list.insert(20, "b");
            list.insert(10, "a");
            list.insert(30, "c");

            expect(list.toList()).toEqual(List.of(10, 20, 30));
            expect(list.search(20)).toBe("b");
            expect(list.delete(20)).toBeTrue();
            expect(list.search(20)).toBeNull();
            expect(list.toList()).toEqual(List.of(10, 30));
            return Verdict.PASS;
        });

        suite.add("skip_list/computes_rank_and_by_rank_consistently", ctx -> {
            SkipList<Integer, String> list = new SkipList<>();
            for (int key : List.of(50, 10, 30, 20)) {
                list.insert(key, Integer.toString(key));
            }

            expect(list.rank(10)).toBe(0);
            expect(list.rank(20)).toBe(1);
            expect(list.byRank(2)).toBe(30);

            SkipList<String, Integer> strings = new SkipList<>();
            strings.insert("alpha", 1);
            expect(strings.byRank(10)).toBeNull();
            return Verdict.PASS;
        });

        suite.add("skip_list/returns_bounded_ranges", ctx -> {
            SkipList<Integer, String> list = new SkipList<>();
            for (int key : List.of(10, 20, 30, 40, 50)) {
                list.insert(key, Integer.toString(key));
            }

            expect(list.range(15, 45, true))
                .toBe(List.of(Map.entry(20, "20"), Map.entry(30, "30"), Map.entry(40, "40")));
            expect(list.range(10, 40, false))
                .toBe(List.of(Map.entry(20, "20"), Map.entry(30, "30")));
            return Verdict.PASS;
        });

        suite.add("skip_list/supports_custom_comparators_for_composite_keys", ctx -> {
            SkipList.Comparator<ScoreMember> comparator = (left, right) -> {
                int byScore = Double.compare(left.score(), right.score());
                return byScore != 0 ? byScore : left.member().compareTo(right.member());
            };

            SkipList<ScoreMember, String> list = new SkipList<>(comparator);
            list.insert(new ScoreMember(10, "b"), "b");
            list.insert(new ScoreMember(10, "a"), "a");
            list.insert(new ScoreMember(5, "z"), "z");

            expect(list.toList())
                .toBe(List.of(new ScoreMember(5, "z"), new ScoreMember(10, "a"), new ScoreMember(10, "b")));
            return Verdict.PASS;
        });

        suite.add("skip_list/exposes_helpers_and_boundary_behaviors", ctx -> {
            SkipList<Integer, String> list = SkipList.withParams(-1, 2, null);
            SkipList<String, Integer> emptyStrings = new SkipList<>();
            expect(list.isEmpty()).toBeTrue();
            expect(list.maxLevel()).toBe(1);
            expect(list.probability()).toBe(0.5);
            expect(list.currentMax()).toBe(1);
            expect(emptyStrings.min()).toBeNull();
            expect(emptyStrings.max()).toBeNull();
            expect(list.rangeQuery(10, 1, true)).toEqual(List.of());

            list.insert(1, "one");
            list.insert(2, "two");
            list.insert(2, "two-updated");
            list.insert(3, "three");

            expect(list.contains(2)).toBeTrue();
            expect(list.containsKey(3)).toBeTrue();
            expect(list.contains(99)).toBeFalse();
            expect(list.search(2)).toBe("two-updated");
            expect(list.len()).toBe(3);
            expect(list.size()).toBe(3);
            expect(list.min()).toBe(1);
            expect(list.max()).toBe(3);
            expect(list.byRank(0)).toBe(1);
            expect(list.rank(99)).toBeNull();
            expect(list.currentMax()).toBeGreaterThanOrEqual(1);
            expect(list.entries())
                .toBe(List.of(Map.entry(1, "one"), Map.entry(2, "two-updated"), Map.entry(3, "three")));
            expect(list.delete(3)).toBeTrue();
            expect(list.delete(3)).toBeFalse();
            return Verdict.PASS;
        });
    }

    private record ScoreMember(double score, String member) {
    }
}
