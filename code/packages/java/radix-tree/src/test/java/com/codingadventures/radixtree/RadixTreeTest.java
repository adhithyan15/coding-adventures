package com.codingadventures.radixtree;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.List;

final class RadixTreeTest {

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    static void register(Suite suite) {
        addCheck(suite, "radixTree/insertAndSearchCoverSplitCases", RadixTreeTest::insertAndSearchCoverSplitCases);
        addCheck(suite, "radixTree/deletePrunesAndMerges", RadixTreeTest::deletePrunesAndMerges);
        addCheck(suite, "radixTree/supportsPrefixQueriesAndMatches", RadixTreeTest::supportsPrefixQueriesAndMatches);
        addCheck(suite, "radixTree/supportsEmptyStringAndSortedKeys", RadixTreeTest::supportsEmptyStringAndSortedKeys);
    }

    private static void addCheck(Suite suite, String id, Runnable body) {
        suite.add(
                id,
                ctx -> {
                    try {
                        body.run();
                        return Verdict.PASS;
                    } catch (BootstrapAssertionError e) {
                        return Verdict.fail(
                                FailureIds.NOT_DEEP_EQUAL,
                                e.getMessage() == null ? "assertion failed" : e.getMessage());
                    }
                });
    }

    static void insertAndSearchCoverSplitCases() {
        RadixTree<Integer> tree = new RadixTree<>();
        tree.insert("application", 1);
        tree.insert("apple", 2);
        tree.insert("app", 3);
        tree.insert("apt", 4);
        expect(tree.search("application")).toBe(1);
        expect(tree.search("apple")).toBe(2);
        expect(tree.search("app")).toBe(3);
        expect(tree.search("apt")).toBe(4);
        expect(tree.search("appl")).toBeNull();
    }

    static void deletePrunesAndMerges() {
        RadixTree<Integer> tree = new RadixTree<>();
        tree.insert("app", 1);
        tree.insert("apple", 2);
        expect(tree.nodeCount()).toBe(3);
        expect(tree.delete("app")).toBeTrue();
        expect(tree.search("app")).toBeNull();
        expect(tree.search("apple")).toBe(2);
        expect(tree.nodeCount()).toBe(2);
    }

    static void supportsPrefixQueriesAndMatches() {
        RadixTree<Integer> tree = new RadixTree<>();
        tree.insert("search", 1);
        tree.insert("searcher", 2);
        tree.insert("searching", 3);
        tree.insert("banana", 4);

        expect(tree.startsWith("sear")).toBeTrue();
        expect(tree.startsWith("seek")).toBeFalse();
        expect(tree.wordsWithPrefix("search")).toEqual(List.of("search", "searcher", "searching"));
        expect(tree.longestPrefixMatch("search-party")).toBe("search");
        expect(tree.longestPrefixMatch("xyz")).toBeNull();
    }

    static void supportsEmptyStringAndSortedKeys() {
        RadixTree<Integer> tree = new RadixTree<>();
        tree.insert("", 1);
        tree.insert("banana", 2);
        tree.insert("apple", 3);
        tree.insert("apricot", 4);
        tree.insert("app", 5);

        expect(tree.search("")).toBe(1);
        expect(tree.longestPrefixMatch("xyz")).toBe("");
        expect(tree.delete("")).toBeTrue();
        expect(tree.search("")).toBeNull();
        expect(tree.keys()).toEqual(List.of("app", "apple", "apricot", "banana"));
        expect(tree.len()).toBe(4);
        expect(tree.isEmpty()).toBeFalse();
    }
}
