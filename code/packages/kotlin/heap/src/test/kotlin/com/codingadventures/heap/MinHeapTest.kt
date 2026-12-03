package com.codingadventures.heap

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    val t = MinHeapTest()

    add(suite, "heap/popsValuesInSortedOrder", t::popsValuesInSortedOrder)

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

class MinHeapTest {
    fun popsValuesInSortedOrder() {
        val heap = MinHeap<Int>()
        heap.push(5)
        heap.push(1)
        heap.push(3)

        expect(heap.pop()).toBe(1)
        expect(heap.pop()).toBe(3)
        expect(heap.pop()).toBe(5)
        expect(heap.pop()).toBeNull()
    }
}
