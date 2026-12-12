package com.codingadventures.hyperloglog

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    val t = HyperLogLogTest()

    add(suite, "hll/startsEmpty", t::startsEmpty)
    add(suite, "hll/ignoresDuplicatesAndGrowsForUniqueValues", t::ignoresDuplicatesAndGrowsForUniqueValues)
    add(suite, "hll/mergesSketchesWithSamePrecision", t::mergesSketchesWithSamePrecision)
    add(suite, "hll/rejectsPrecisionMismatches", t::rejectsPrecisionMismatches)
    add(suite, "hll/exposesHelperMath", t::exposesHelperMath)
    add(suite, "hll/supportsConstructionCloningAndRepresentation", t::supportsConstructionCloningAndRepresentation)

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

class HyperLogLogTest {
    fun startsEmpty() {
        val hll = HyperLogLog()
        expect(hll.count()).toBe(0)
        expect(hll.len()).toBe(0)
    }

    fun ignoresDuplicatesAndGrowsForUniqueValues() {
        val hll = HyperLogLog()
        repeat(1_000) { hll.add("same") }
        expect(hll.count() < 10).toBeTrue()

        val spread = HyperLogLog()
        repeat(1_000) { index -> spread.add("item-$index") }
        expect(spread.count() in 800..1_200).toBeTrue()
    }

    fun mergesSketchesWithSamePrecision() {
        val left = HyperLogLog(10)
        val right = HyperLogLog(10)
        repeat(200) { index ->
            left.add("left-$index")
            right.add("right-$index")
        }

        val merged = left.merge(right)
        expect(merged.count() >= left.count()).toBeTrue()
        expect(merged.count() >= right.count()).toBeTrue()
    }

    fun rejectsPrecisionMismatches() {
        val left = HyperLogLog(10)
        val right = HyperLogLog(14)
        expect(left.tryMerge(right)).toBeNull()
        expectThrown { left.merge(right) }.toThrow<HyperLogLogError>()
    }

    fun exposesHelperMath() {
        expect(HyperLogLog.memoryBytes(14)).toBe(12_288)
        expect(HyperLogLog.optimalPrecision(0.01)).toBe(14)
        expect(HyperLogLog.errorRateForPrecision(14) > 0.008).toBeTrue()
    }

    fun supportsConstructionCloningAndRepresentation() {
        expectThrown { HyperLogLog(2) }.toThrow<HyperLogLogError>()
        expect(HyperLogLog.tryWithPrecision(99)).toBeNull()

        val first = HyperLogLog.withPrecision(8)
        first.addBytes(byteArrayOf(1, 2, 3))
        first.add(true).add(123).add("sample")

        val clone = first.copy()

        expect(clone).toBe(first)
        expect(clone.hashCode()).toBe(first.hashCode())
        expect(first.precision()).toBe(8)
        expect(first.numRegisters()).toBe(256)
        expect(first.toString().contains("precision=8")).toBeTrue()
    }
}
