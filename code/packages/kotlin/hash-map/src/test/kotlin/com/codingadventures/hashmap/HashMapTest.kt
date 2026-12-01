package com.codingadventures.hashmap

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    val t = HashMapTest()

    add(suite, "hashMap/storesAndDeletesValues", t::storesAndDeletesValues)

    exitProcess(L0Runner.runMain(suite, args))
}

private fun add(suite: Suite, id: String, body: () -> Unit) {
    suite.add(id) {
        try {
            body()
            Verdict.Pass
        } catch (e: BootstrapAssertionError) {
            Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, e.message)
        }
    }
}

class HashMapTest {
    fun storesAndDeletesValues() {
        val map = HashMap<String, Int>()
        map.set("alpha", 1).set("beta", 2)

        expect(map.size).toBe(2)
        expect(map.has("alpha")).toBeTrue()
        expect(map["beta"]).toBe(2)
        expect(map.delete("alpha")).toBeTrue()
        expect(map.has("alpha")).toBeFalse()
    }
}
