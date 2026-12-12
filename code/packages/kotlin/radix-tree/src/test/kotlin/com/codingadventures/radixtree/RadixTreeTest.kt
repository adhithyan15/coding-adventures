package com.codingadventures.radixtree

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

internal fun Suite.registerTest(id: String, body: () -> Unit) {
    add(id) { _ ->
        try {
            body()
            Verdict.PASS
        } catch (e: BootstrapAssertionError) {
            Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.message)
        }
    }
}

object RadixTreeTest {

    @JvmStatic
    fun main(args: Array<String>) {
        val suite = Suite()
        register(suite)
        exitProcess(L0Runner.runMain(suite, args))
    }

    fun register(suite: Suite) {
        suite.registerTest("RadixTreeTest/insertAndSearchCoverSplitCases", ::insertAndSearchCoverSplitCases)
        suite.registerTest("RadixTreeTest/deletePrunesAndMerges", ::deletePrunesAndMerges)
        suite.registerTest("RadixTreeTest/supportsPrefixQueriesAndMatches", ::supportsPrefixQueriesAndMatches)
        suite.registerTest("RadixTreeTest/supportsEmptyStringAndSortedKeys", ::supportsEmptyStringAndSortedKeys)
    }

    private fun insertAndSearchCoverSplitCases() {
        val tree = RadixTree<Int>()
        tree.insert("application", 1)
        tree.insert("apple", 2)
        tree.insert("app", 3)
        tree.insert("apt", 4)
        expect(tree.search("application")).toBe(1)
        expect(tree.search("apple")).toBe(2)
        expect(tree.search("app")).toBe(3)
        expect(tree.search("apt")).toBe(4)
        expect(tree.search("appl")).toBeNull()
    }

    private fun deletePrunesAndMerges() {
        val tree = RadixTree<Int>()
        tree.insert("app", 1)
        tree.insert("apple", 2)
        expect(tree.nodeCount()).toBe(3)
        expect(tree.delete("app")).toBeTrue()
        expect(tree.search("app")).toBeNull()
        expect(tree.search("apple")).toBe(2)
        expect(tree.nodeCount()).toBe(2)
    }

    private fun supportsPrefixQueriesAndMatches() {
        val tree = RadixTree<Int>()
        tree.insert("search", 1)
        tree.insert("searcher", 2)
        tree.insert("searching", 3)
        tree.insert("banana", 4)

        expect(tree.startsWith("sear")).toBeTrue()
        expect(tree.startsWith("seek")).toBeFalse()
        expect(tree.wordsWithPrefix("search")).toBe(listOf("search", "searcher", "searching"))
        expect(tree.longestPrefixMatch("search-party")).toBe("search")
        expect(tree.longestPrefixMatch("xyz")).toBeNull()
    }

    private fun supportsEmptyStringAndSortedKeys() {
        val tree = RadixTree<Int>()
        tree.insert("", 1)
        tree.insert("banana", 2)
        tree.insert("apple", 3)
        tree.insert("apricot", 4)
        tree.insert("app", 5)

        expect(tree.search("")).toBe(1)
        expect(tree.longestPrefixMatch("xyz")).toBe("")
        expect(tree.delete("")).toBeTrue()
        expect(tree.search("")).toBeNull()
        expect(tree.keys()).toBe(listOf("app", "apple", "apricot", "banana"))
        expect(tree.len()).toBe(4)
        expect(tree.isEmpty()).toBeFalse()
    }
}
