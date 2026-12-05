// ============================================================================
// LogicGatesTest.kt — Unit Tests for LogicGates
// ============================================================================
//
// Tests verify every row of every truth table for all seven gates, plus:
//   - NAND-derived gates (functional completeness)
//   - Multi-input AND_N, OR_N, XOR_N
//   - Input validation (illegal values throw IllegalArgumentException)
// ============================================================================

package com.codingadventures.logicgates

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
    LogicGatesTest().register(suite)
    LogicGatesExhaustiveTest().register(suite)
    NaryGatesTest().register(suite)
    NullGuardTest().register(suite)
    exitProcess(L0Runner.runMain(suite, args))
}

internal fun addTest(suite: Suite, id: String, body: () -> Unit) {
    suite.add(id) {
        try {
            body()
            Verdict.Pass
        } catch (e: BootstrapAssertionError) {
            Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, e.message)
        }
    }
}

internal inline fun <reified E : Throwable> catchThrown(message: String = "", block: () -> Unit): E {
    var caught: Throwable? = null
    try {
        block()
    } catch (t: Throwable) {
        caught = t
    }
    if (caught == null) {
        throw BootstrapAssertionError(
            if (message.isEmpty()) "expected ${E::class.java.name} to be thrown"
            else "$message: expected ${E::class.java.name} to be thrown",
        )
    }
    if (caught !is E) {
        throw BootstrapAssertionError(
            if (message.isEmpty()) "expected ${E::class.java.name}, got ${caught::class.java.name}"
            else "$message: expected ${E::class.java.name}, got ${caught::class.java.name}",
        )
    }
    return caught
}

class LogicGatesTest {

    fun register(suite: Suite) {
        addTest(suite, "basic/not0Returns1", ::not0Returns1)
        addTest(suite, "basic/not1Returns0", ::not1Returns0)

        addTest(suite, "basic/and00", ::and00)
        addTest(suite, "basic/and01", ::and01)
        addTest(suite, "basic/and10", ::and10)
        addTest(suite, "basic/and11", ::and11)

        addTest(suite, "basic/or00", ::or00)
        addTest(suite, "basic/or01", ::or01)
        addTest(suite, "basic/or10", ::or10)
        addTest(suite, "basic/or11", ::or11)

        addTest(suite, "basic/xor00", ::xor00)
        addTest(suite, "basic/xor01", ::xor01)
        addTest(suite, "basic/xor10", ::xor10)
        addTest(suite, "basic/xor11", ::xor11)

        addTest(suite, "basic/nand00", ::nand00)
        addTest(suite, "basic/nand01", ::nand01)
        addTest(suite, "basic/nand10", ::nand10)
        addTest(suite, "basic/nand11", ::nand11)

        addTest(suite, "basic/nor00", ::nor00)
        addTest(suite, "basic/nor01", ::nor01)
        addTest(suite, "basic/nor10", ::nor10)
        addTest(suite, "basic/nor11", ::nor11)

        addTest(suite, "basic/xnor00", ::xnor00)
        addTest(suite, "basic/xnor01", ::xnor01)
        addTest(suite, "basic/xnor10", ::xnor10)
        addTest(suite, "basic/xnor11", ::xnor11)

        addTest(suite, "basic/nandNotMatchesNot", ::nandNotMatchesNot)
        addTest(suite, "basic/nandAndMatchesAnd", ::nandAndMatchesAnd)
        addTest(suite, "basic/nandOrMatchesOr", ::nandOrMatchesOr)
        addTest(suite, "basic/nandXorMatchesXor", ::nandXorMatchesXor)

        addTest(suite, "basic/andNAllOnes", ::andNAllOnes)
        addTest(suite, "basic/andNWithOneZero", ::andNWithOneZero)
        addTest(suite, "basic/andN2Inputs", ::andN2Inputs)
        addTest(suite, "basic/andNRequiresAtLeast2Inputs", ::andNRequiresAtLeast2Inputs)

        addTest(suite, "basic/orNAllZeros", ::orNAllZeros)
        addTest(suite, "basic/orNWithOneOne", ::orNWithOneOne)
        addTest(suite, "basic/orN2Inputs", ::orN2Inputs)
        addTest(suite, "basic/orNRequiresAtLeast2Inputs", ::orNRequiresAtLeast2Inputs)

        addTest(suite, "basic/xorNEmpty", ::xorNEmpty)
        addTest(suite, "basic/xorNSingleBit0", ::xorNSingleBit0)
        addTest(suite, "basic/xorNSingleBit1", ::xorNSingleBit1)
        addTest(suite, "basic/xorNEvenNumberOfOnes", ::xorNEvenNumberOfOnes)
        addTest(suite, "basic/xorNOddNumberOfOnes", ::xorNOddNumberOfOnes)

        addTest(suite, "basic/notRejectsNegative", ::notRejectsNegative)
        addTest(suite, "basic/notRejects2", ::notRejects2)
        addTest(suite, "basic/andRejectsInvalidA", ::andRejectsInvalidA)
        addTest(suite, "basic/andRejectsInvalidB", ::andRejectsInvalidB)
        addTest(suite, "basic/orRejectsInvalid", ::orRejectsInvalid)
        addTest(suite, "basic/xorRejectsInvalid", ::xorRejectsInvalid)
        addTest(suite, "basic/nandRejectsInvalid", ::nandRejectsInvalid)
        addTest(suite, "basic/norRejectsInvalid", ::norRejectsInvalid)
        addTest(suite, "basic/xnorRejectsInvalid", ::xnorRejectsInvalid)
        addTest(suite, "basic/andNRejectsInvalidInput", ::andNRejectsInvalidInput)
        addTest(suite, "basic/orNRejectsInvalidInput", ::orNRejectsInvalidInput)
        addTest(suite, "basic/xorNRejectsInvalidInput", ::xorNRejectsInvalidInput)

        addTest(suite, "basic/nandIsNotAnd", ::nandIsNotAnd)
        addTest(suite, "basic/norIsNotOr", ::norIsNotOr)
        addTest(suite, "basic/xnorIsNotXor", ::xnorIsNotXor)
        addTest(suite, "basic/deMorganAndToNand", ::deMorganAndToNand)
        addTest(suite, "basic/deMorganOrToNor", ::deMorganOrToNor)
    }

    // =========================================================================
    // 1. NOT — truth table
    // =========================================================================

    fun not0Returns1() = expect(LogicGates.NOT(0)).toBe(1)
    fun not1Returns0() = expect(LogicGates.NOT(1)).toBe(0)

    // =========================================================================
    // 2. AND — truth table
    // =========================================================================

    fun and00() = expect(LogicGates.AND(0, 0)).toBe(0)
    fun and01() = expect(LogicGates.AND(0, 1)).toBe(0)
    fun and10() = expect(LogicGates.AND(1, 0)).toBe(0)
    fun and11() = expect(LogicGates.AND(1, 1)).toBe(1)

    // =========================================================================
    // 3. OR — truth table
    // =========================================================================

    fun or00() = expect(LogicGates.OR(0, 0)).toBe(0)
    fun or01() = expect(LogicGates.OR(0, 1)).toBe(1)
    fun or10() = expect(LogicGates.OR(1, 0)).toBe(1)
    fun or11() = expect(LogicGates.OR(1, 1)).toBe(1)

    // =========================================================================
    // 4. XOR — truth table
    // =========================================================================

    fun xor00() = expect(LogicGates.XOR(0, 0)).toBe(0)
    fun xor01() = expect(LogicGates.XOR(0, 1)).toBe(1)
    fun xor10() = expect(LogicGates.XOR(1, 0)).toBe(1)
    fun xor11() = expect(LogicGates.XOR(1, 1)).toBe(0)

    // =========================================================================
    // 5. NAND — truth table
    // =========================================================================

    fun nand00() = expect(LogicGates.NAND(0, 0)).toBe(1)
    fun nand01() = expect(LogicGates.NAND(0, 1)).toBe(1)
    fun nand10() = expect(LogicGates.NAND(1, 0)).toBe(1)
    fun nand11() = expect(LogicGates.NAND(1, 1)).toBe(0)

    // =========================================================================
    // 6. NOR — truth table
    // =========================================================================

    fun nor00() = expect(LogicGates.NOR(0, 0)).toBe(1)
    fun nor01() = expect(LogicGates.NOR(0, 1)).toBe(0)
    fun nor10() = expect(LogicGates.NOR(1, 0)).toBe(0)
    fun nor11() = expect(LogicGates.NOR(1, 1)).toBe(0)

    // =========================================================================
    // 7. XNOR — truth table
    // =========================================================================

    fun xnor00() = expect(LogicGates.XNOR(0, 0)).toBe(1)
    fun xnor01() = expect(LogicGates.XNOR(0, 1)).toBe(0)
    fun xnor10() = expect(LogicGates.XNOR(1, 0)).toBe(0)
    fun xnor11() = expect(LogicGates.XNOR(1, 1)).toBe(1)

    // =========================================================================
    // 8. NAND-derived gates match the originals (functional completeness)
    // =========================================================================

    fun nandNotMatchesNot() {
        expect(LogicGates.nandNOT(0)).toBe(LogicGates.NOT(0))
        expect(LogicGates.nandNOT(1)).toBe(LogicGates.NOT(1))
    }

    fun nandAndMatchesAnd() {
        for (a in 0..1) for (b in 0..1) {
            expect(LogicGates.nandAND(a, b)).toBe(LogicGates.AND(a, b))
        }
    }

    fun nandOrMatchesOr() {
        for (a in 0..1) for (b in 0..1) {
            expect(LogicGates.nandOR(a, b)).toBe(LogicGates.OR(a, b))
        }
    }

    fun nandXorMatchesXor() {
        for (a in 0..1) for (b in 0..1) {
            expect(LogicGates.nandXOR(a, b)).toBe(LogicGates.XOR(a, b))
        }
    }

    // =========================================================================
    // 9. AND_N
    // =========================================================================

    fun andNAllOnes() = expect(LogicGates.AND_N(1, 1, 1, 1)).toBe(1)
    fun andNWithOneZero() = expect(LogicGates.AND_N(1, 1, 0, 1)).toBe(0)

    fun andN2Inputs() {
        expect(LogicGates.AND_N(1, 1)).toBe(1)
        expect(LogicGates.AND_N(1, 0)).toBe(0)
    }

    fun andNRequiresAtLeast2Inputs() {
        expectThrown { LogicGates.AND_N(1) }.toThrow<IllegalArgumentException>()
        expectThrown { LogicGates.AND_N() }.toThrow<IllegalArgumentException>()
    }

    // =========================================================================
    // 10. OR_N
    // =========================================================================

    fun orNAllZeros() = expect(LogicGates.OR_N(0, 0, 0, 0)).toBe(0)
    fun orNWithOneOne() = expect(LogicGates.OR_N(0, 0, 1, 0)).toBe(1)

    fun orN2Inputs() {
        expect(LogicGates.OR_N(0, 0)).toBe(0)
        expect(LogicGates.OR_N(0, 1)).toBe(1)
    }

    fun orNRequiresAtLeast2Inputs() {
        expectThrown { LogicGates.OR_N(0) }.toThrow<IllegalArgumentException>()
        expectThrown { LogicGates.OR_N() }.toThrow<IllegalArgumentException>()
    }

    // =========================================================================
    // 11. XOR_N (parity)
    // =========================================================================

    fun xorNEmpty() = expect(LogicGates.XOR_N()).toBe(0)
    fun xorNSingleBit0() = expect(LogicGates.XOR_N(0)).toBe(0)
    fun xorNSingleBit1() = expect(LogicGates.XOR_N(1)).toBe(1)

    fun xorNEvenNumberOfOnes() {
        expect(LogicGates.XOR_N(1, 1)).toBe(0)
        expect(LogicGates.XOR_N(1, 1, 1, 1)).toBe(0)
        expect(LogicGates.XOR_N(0, 0, 0, 0, 0, 0, 1, 1)).toBe(0)
    }

    fun xorNOddNumberOfOnes() {
        expect(LogicGates.XOR_N(1, 0)).toBe(1)
        expect(LogicGates.XOR_N(1, 1, 1)).toBe(1)
        expect(LogicGates.XOR_N(0, 0, 0, 0, 0, 0, 0, 1)).toBe(1)
    }

    // =========================================================================
    // 12. Input validation — invalid values
    // =========================================================================

    fun notRejectsNegative() = expectThrown { LogicGates.NOT(-1) }.toThrow<IllegalArgumentException>()
    fun notRejects2() = expectThrown { LogicGates.NOT(2) }.toThrow<IllegalArgumentException>()
    fun andRejectsInvalidA() = expectThrown { LogicGates.AND(2, 1) }.toThrow<IllegalArgumentException>()
    fun andRejectsInvalidB() = expectThrown { LogicGates.AND(1, -1) }.toThrow<IllegalArgumentException>()
    fun orRejectsInvalid() = expectThrown { LogicGates.OR(5, 0) }.toThrow<IllegalArgumentException>()
    fun xorRejectsInvalid() = expectThrown { LogicGates.XOR(0, 2) }.toThrow<IllegalArgumentException>()
    fun nandRejectsInvalid() = expectThrown { LogicGates.NAND(3, 1) }.toThrow<IllegalArgumentException>()
    fun norRejectsInvalid() = expectThrown { LogicGates.NOR(0, -1) }.toThrow<IllegalArgumentException>()
    fun xnorRejectsInvalid() = expectThrown { LogicGates.XNOR(2, 0) }.toThrow<IllegalArgumentException>()

    fun andNRejectsInvalidInput() {
        expectThrown { LogicGates.AND_N(1, 2) }.toThrow<IllegalArgumentException>()
    }

    fun orNRejectsInvalidInput() {
        expectThrown { LogicGates.OR_N(1, -1) }.toThrow<IllegalArgumentException>()
    }

    fun xorNRejectsInvalidInput() {
        expectThrown { LogicGates.XOR_N(1, 2) }.toThrow<IllegalArgumentException>()
    }

    // =========================================================================
    // 13. Cross-consistency checks
    // =========================================================================

    fun nandIsNotAnd() {
        for (a in 0..1) for (b in 0..1) {
            expect(LogicGates.NAND(a, b)).toBe(LogicGates.NOT(LogicGates.AND(a, b)))
        }
    }

    fun norIsNotOr() {
        for (a in 0..1) for (b in 0..1) {
            expect(LogicGates.NOR(a, b)).toBe(LogicGates.NOT(LogicGates.OR(a, b)))
        }
    }

    fun xnorIsNotXor() {
        for (a in 0..1) for (b in 0..1) {
            expect(LogicGates.XNOR(a, b)).toBe(LogicGates.NOT(LogicGates.XOR(a, b)))
        }
    }

    fun deMorganAndToNand() {
        for (a in 0..1) for (b in 0..1) {
            val lhs = LogicGates.NAND(a, b)
            val rhs = LogicGates.OR(LogicGates.NOT(a), LogicGates.NOT(b))
            expect(rhs).toBe(lhs)
        }
    }

    fun deMorganOrToNor() {
        for (a in 0..1) for (b in 0..1) {
            val lhs = LogicGates.NOR(a, b)
            val rhs = LogicGates.AND(LogicGates.NOT(a), LogicGates.NOT(b))
            expect(rhs).toBe(lhs)
        }
    }
}
