package com.codingadventures.skiplist

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

private data class ScoreMember(val score: Double, val member: String)

fun main(args: Array<String>) {
    val suite = Suite()
    registerSkipListTests(suite)
    exitProcess(L0Runner.runMain(suite, args))
}

internal fun registerSkipListTests(suite: Suite) {
    suite.add("skip_list/inserts_searches_and_deletes_in_sorted_order") {
        val list = SkipList<Int, String>()
        list.insert(20, "b")
        list.insert(10, "a")
        list.insert(30, "c")

        expect(list.toList()).toBe(listOf(10, 20, 30))
        expect(list.search(20)).toBe("b")
        expect(list.delete(20)).toBeTrue()
        expect(list.search(20)).toBeNull()
        expect(list.toList()).toBe(listOf(10, 30))
        Verdict.PASS
    }

    suite.add("skip_list/computes_rank_and_by_rank_consistently") {
        val list = SkipList<Int, String>()
        listOf(50, 10, 30, 20).forEach { key -> list.insert(key, key.toString()) }

        expect(list.rank(10)).toBe(0)
        expect(list.rank(20)).toBe(1)
        expect(list.byRank(2)).toBe(30)

        val strings = SkipList<String, Int>()
        strings.insert("alpha", 1)
        expect(strings.byRank(10)).toBeNull()
        Verdict.PASS
    }

    suite.add("skip_list/returns_bounded_ranges") {
        val list = SkipList<Int, String>()
        listOf(10, 20, 30, 40, 50).forEach { key -> list.insert(key, key.toString()) }

        expect(list.range(15, 45, true)).toBe(listOf(20 to "20", 30 to "30", 40 to "40"))
        expect(list.range(10, 40, false)).toBe(listOf(20 to "20", 30 to "30"))
        Verdict.PASS
    }

    suite.add("skip_list/supports_custom_comparators_for_composite_keys") {
        val list = SkipList<ScoreMember, String>({ left, right ->
            compareValuesBy(left, right, ScoreMember::score, ScoreMember::member)
        })
        list.insert(ScoreMember(10.0, "b"), "b")
        list.insert(ScoreMember(10.0, "a"), "a")
        list.insert(ScoreMember(5.0, "z"), "z")

        expect(list.toList()).toBe(
            listOf(ScoreMember(5.0, "z"), ScoreMember(10.0, "a"), ScoreMember(10.0, "b")),
        )
        Verdict.PASS
    }

    suite.add("skip_list/exposes_helpers_and_boundary_behaviors") {
        val list = SkipList.withParams<Int, String>(maxLevel = -1, probability = 2.0)
        val emptyStrings = SkipList<String, Int>()
        expect(list.isEmpty()).toBeTrue()
        expect(list.maxLevel()).toBe(1)
        expect(list.probability()).toBe(0.5)
        expect(list.currentMax()).toBe(1)
        expect(emptyStrings.min()).toBeNull()
        expect(emptyStrings.max()).toBeNull()
        expect(list.rangeQuery(10, 1, true)).toBe(emptyList<Pair<Int, String>>())

        list.insert(1, "one")
        list.insert(2, "two")
        list.insert(2, "two-updated")
        list.insert(3, "three")

        expect(list.contains(2)).toBeTrue()
        expect(list.containsKey(3)).toBeTrue()
        expect(list.contains(99)).toBeFalse()
        expect(list.search(2)).toBe("two-updated")
        expect(list.len()).toBe(3)
        expect(list.size()).toBe(3)
        expect(list.min()).toBe(1)
        expect(list.max()).toBe(3)
        expect(list.byRank(0)).toBe(1)
        expect(list.rank(99)).toBeNull()
        expect(list.currentMax()).toBeGreaterThanOrEqual(1)
        expect(list.entries()).toBe(listOf(1 to "one", 2 to "two-updated", 3 to "three"))
        expect(list.delete(3)).toBeTrue()
        expect(list.delete(3)).toBeFalse()
        Verdict.PASS
    }
}
