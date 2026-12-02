package com.codingadventures.logicgates

import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown

/**
 * Exhaustive validation of the 11 basic gates.
 *
 * Type confusion (Long, Char, Boolean, Double arguments) is a COMPILE-time
 * error in Kotlin because there is no implicit widening and the API has no
 * Number/Any overloads; only out-of-range Ints can reach runtime.
 */
class LogicGatesExhaustiveTest {
    private val g = LogicGates

    private val unary: Map<String, Pair<(Int) -> Int, List<Int>>> = mapOf(
        "NOT" to (g::NOT to listOf(1, 0)),
        "nandNOT" to (g::nandNOT to listOf(1, 0)),
    )

    // Truth tables listed in order (0,0) (0,1) (1,0) (1,1).
    private val binary: Map<String, Pair<(Int, Int) -> Int, List<Int>>> = mapOf(
        "AND" to (g::AND to listOf(0, 0, 0, 1)),
        "OR" to (g::OR to listOf(0, 1, 1, 1)),
        "XOR" to (g::XOR to listOf(0, 1, 1, 0)),
        "NAND" to (g::NAND to listOf(1, 1, 1, 0)),
        "NOR" to (g::NOR to listOf(1, 0, 0, 0)),
        "XNOR" to (g::XNOR to listOf(1, 0, 0, 1)),
        "nandAND" to (g::nandAND to listOf(0, 0, 0, 1)),
        "nandOR" to (g::nandOR to listOf(0, 1, 1, 1)),
        "nandXOR" to (g::nandXOR to listOf(0, 1, 1, 0)),
    )

    private val invalid: List<Int> =
        (-1024..1024).filter { it != 0 && it != 1 } +
            listOf(Int.MIN_VALUE, Int.MIN_VALUE + 1, Int.MAX_VALUE - 1, Int.MAX_VALUE)

    fun register(suite: Suite) {
        addTest(suite, "exhaustive/unaryTruthTables", ::unaryTruthTables)
        addTest(suite, "exhaustive/binaryTruthTables", ::binaryTruthTables)
        addTest(suite, "exhaustive/nandBuiltMatchesDirect", ::nandBuiltMatchesDirect)
        addTest(suite, "exhaustive/unaryRejectsEveryInvalid", ::unaryRejectsEveryInvalid)
        addTest(suite, "exhaustive/binaryRejectsEveryInvalidInEveryPosition", ::binaryRejectsEveryInvalidInEveryPosition)
        addTest(suite, "exhaustive/exceptionIsIllegalArgumentException", ::exceptionIsIllegalArgumentException)
        addTest(suite, "exhaustive/multiInputGatesStillValidate", ::multiInputGatesStillValidate)
    }

    fun unaryTruthTables() {
        for ((_, p) in unary) {
            expect(p.first(0)).toBe(p.second[0])
            expect(p.first(1)).toBe(p.second[1])
        }
    }

    fun binaryTruthTables() {
        for ((_, p) in binary) {
            var i = 0
            for (a in 0..1) for (b in 0..1) {
                val r = p.first(a, b)
                expect(r).toBe(p.second[i++])
                expect(r == 0 || r == 1).toBeTrue()
            }
        }
    }

    fun nandBuiltMatchesDirect() {
        for (a in 0..1) {
            expect(g.nandNOT(a)).toBe(g.NOT(a))
            for (b in 0..1) {
                expect(g.nandAND(a, b)).toBe(g.AND(a, b))
                expect(g.nandOR(a, b)).toBe(g.OR(a, b))
                expect(g.nandXOR(a, b)).toBe(g.XOR(a, b))
            }
        }
    }

    private fun check(e: InvalidBitException, param: String, value: Int) {
        expect(e.parameter).toBe(param)
        expect(e.value).toBe(value)
    }

    fun unaryRejectsEveryInvalid() {
        for ((name, p) in unary) for (v in invalid) {
            val e = catchThrown<InvalidBitException>("$name($v)") { p.first(v) }
            check(e, "a", v)
        }
    }

    fun binaryRejectsEveryInvalidInEveryPosition() {
        for ((name, p) in binary) for (v in invalid) {
            for (other in listOf(0, 1)) {
                check(catchThrown<InvalidBitException>("$name($v,$other)") { p.first(v, other) }, "a", v)
                check(catchThrown<InvalidBitException>("$name($other,$v)") { p.first(other, v) }, "b", v)
            }
            // Both invalid: the FIRST parameter is reported.
            check(catchThrown<InvalidBitException>("$name($v,$v)") { p.first(v, v) }, "a", v)
        }
    }

    fun exceptionIsIllegalArgumentException() {
        expectThrown { g.NAND(2, 0) }.toThrow<IllegalArgumentException>()
    }

    fun multiInputGatesStillValidate() {
        expectThrown { g.AND_N(1, 2, 1) }.toThrow<InvalidBitException>()
        expectThrown { g.OR_N(0, 0, 5) }.toThrow<InvalidBitException>()
        expectThrown { g.XOR_N(0, 7) }.toThrow<InvalidBitException>()
        expectThrown { g.AND_N(1) }.toThrow<IllegalArgumentException>()
        expect(g.XOR_N()).toBe(0)
    }
}
