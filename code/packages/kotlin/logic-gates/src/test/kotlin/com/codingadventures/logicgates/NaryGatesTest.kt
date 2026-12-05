package com.codingadventures.logicgates

import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown

/** LGE-KT-NARY: shape, snapshot, cap and naming behaviour of AND_N/OR_N/XOR_N. */
class NaryGatesTest {
    private val g = LogicGates

    private val nary: Map<String, Pair<(IntArray) -> Int, Int>> = mapOf(
        "AND_N" to ({ a: IntArray -> g.AND_N(*a) } to 2),
        "OR_N" to ({ a: IntArray -> g.OR_N(*a) } to 2),
        "XOR_N" to ({ a: IntArray -> g.XOR_N(*a) } to 0),
    )

    private fun expected(name: String, v: IntArray): Int = when (name) {
        "AND_N" -> if (v.all { it == 1 }) 1 else 0
        "OR_N" -> if (v.any { it == 1 }) 1 else 0
        else -> v.sum() % 2
    }

    fun register(suite: Suite) {
        addTest(suite, "nary/nullFromJavaCallerIsInvalidShape", ::nullFromJavaCallerIsInvalidShape)
        addTest(suite, "nary/lengthRules", ::lengthRules)
        addTest(suite, "nary/maxInputsBoundary", ::maxInputsBoundary)
        addTest(suite, "nary/namesFirstBadElement", ::namesFirstBadElement)
        addTest(suite, "nary/shapeWinsOverBit", ::shapeWinsOverBit)
        addTest(suite, "nary/exhaustiveOverSmallDomains", ::exhaustiveOverSmallDomains)
    }

    fun nullFromJavaCallerIsInvalidShape() {
        for (name in listOf("AND_N", "OR_N", "XOR_N")) {
            val m = LogicGates::class.java.getMethod(name, IntArray::class.java)
            val ex = catchThrown<java.lang.reflect.InvocationTargetException>(name) {
                m.invoke(LogicGates, null as Any?)
            }
            val cause = ex.cause
            expect(cause is InvalidShapeException).toBeTrue()
            expect((cause as InvalidShapeException).parameter).toBe("inputs")
        }
    }

    fun lengthRules() {
        expectThrown { g.AND_N(1) }.toThrow<InvalidShapeException>()
        expectThrown { g.AND_N() }.toThrow<InvalidShapeException>()
        expectThrown { g.OR_N(0) }.toThrow<InvalidShapeException>()
        expectThrown { g.OR_N() }.toThrow<InvalidShapeException>()
        expect(g.XOR_N()).toBe(0)
        expect(g.XOR_N(1)).toBe(1)
    }

    fun maxInputsBoundary() {
        expect(LogicGates.MAX_INPUTS).toBe(65536)
        val ok = IntArray(LogicGates.MAX_INPUTS) { 1 }
        expect(g.AND_N(*ok)).toBe(1)
        expect(g.OR_N(*ok)).toBe(1)
        expect(g.XOR_N(*ok)).toBe(0)
        val big = IntArray(LogicGates.MAX_INPUTS + 1) { 1 }
        expectThrown { g.AND_N(*big) }.toThrow<InvalidShapeException>()
        expectThrown { g.OR_N(*big) }.toThrow<InvalidShapeException>()
        expectThrown { g.XOR_N(*big) }.toThrow<InvalidShapeException>()
    }

    fun namesFirstBadElement() {
        for ((_, pair) in nary) {
            val ex = catchThrown<InvalidBitException> { pair.first(intArrayOf(1, 0, 7, 9)) }
            expect(ex.parameter).toBe("inputs[2]")
            expect(ex.value).toBe(7)
        }
    }

    fun shapeWinsOverBit() {
        val tooBig = IntArray(LogicGates.MAX_INPUTS + 1) { 1 }.also { it[0] = 5 }
        for ((_, pair) in nary) {
            expectThrown { pair.first(tooBig) }.toThrow<InvalidShapeException>()
        }
        expectThrown { g.AND_N(5) }.toThrow<InvalidShapeException>()
        expectThrown { g.OR_N(5) }.toThrow<InvalidShapeException>()
    }

    fun exhaustiveOverSmallDomains() {
        val domain = intArrayOf(-1, 0, 1, 2)
        for ((name, pair) in nary) {
            val (fn, min) = pair
            for (len in 0..8) {
                var combos = 1
                repeat(len) { combos *= domain.size }
                for (code in 0 until combos) {
                    val arr = IntArray(len)
                    var c = code
                    for (i in 0 until len) { arr[i] = domain[c % domain.size]; c /= domain.size }
                    val before = arr.copyOf()
                    val firstBad = arr.indexOfFirst { it != 0 && it != 1 }
                    when {
                        len < min -> expectThrown { fn(arr) }.toThrow<InvalidShapeException>()
                        firstBad >= 0 -> {
                            val ex = catchThrown<InvalidBitException> { fn(arr) }
                            expect(ex.parameter).toBe("inputs[$firstBad]")
                        }
                        else -> expect(fn(arr)).toBe(expected(name, arr))
                    }
                    expect(before.contentEquals(arr)).toBeTrue()
                }
            }
        }
    }
}
