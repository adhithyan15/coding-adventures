// ============================================================================
// LogicGatesTest.java — Unit Tests for LogicGates
// ============================================================================
//
// Tests verify every row of every truth table for all seven gates, plus:
//   - NAND-derived gates (functional completeness)
//   - Multi-input AND_N, OR_N, XOR_N
//   - Input validation (illegal values throw IllegalArgumentException)
// ============================================================================

package com.codingadventures.logicgates;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.Objects;

public final class LogicGatesTest {

    private LogicGatesTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        LogicGatesExhaustiveTest.register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    public static void register(Suite suite) {
        test(suite, "LogicGatesTest/not0Returns1", LogicGatesTest::not0Returns1);
        test(suite, "LogicGatesTest/not1Returns0", LogicGatesTest::not1Returns0);

        test(suite, "LogicGatesTest/and00", LogicGatesTest::and00);
        test(suite, "LogicGatesTest/and01", LogicGatesTest::and01);
        test(suite, "LogicGatesTest/and10", LogicGatesTest::and10);
        test(suite, "LogicGatesTest/and11", LogicGatesTest::and11);

        test(suite, "LogicGatesTest/or00", LogicGatesTest::or00);
        test(suite, "LogicGatesTest/or01", LogicGatesTest::or01);
        test(suite, "LogicGatesTest/or10", LogicGatesTest::or10);
        test(suite, "LogicGatesTest/or11", LogicGatesTest::or11);

        test(suite, "LogicGatesTest/xor00", LogicGatesTest::xor00);
        test(suite, "LogicGatesTest/xor01", LogicGatesTest::xor01);
        test(suite, "LogicGatesTest/xor10", LogicGatesTest::xor10);
        test(suite, "LogicGatesTest/xor11", LogicGatesTest::xor11);

        test(suite, "LogicGatesTest/nand00", LogicGatesTest::nand00);
        test(suite, "LogicGatesTest/nand01", LogicGatesTest::nand01);
        test(suite, "LogicGatesTest/nand10", LogicGatesTest::nand10);
        test(suite, "LogicGatesTest/nand11", LogicGatesTest::nand11);

        test(suite, "LogicGatesTest/nor00", LogicGatesTest::nor00);
        test(suite, "LogicGatesTest/nor01", LogicGatesTest::nor01);
        test(suite, "LogicGatesTest/nor10", LogicGatesTest::nor10);
        test(suite, "LogicGatesTest/nor11", LogicGatesTest::nor11);

        test(suite, "LogicGatesTest/xnor00", LogicGatesTest::xnor00);
        test(suite, "LogicGatesTest/xnor01", LogicGatesTest::xnor01);
        test(suite, "LogicGatesTest/xnor10", LogicGatesTest::xnor10);
        test(suite, "LogicGatesTest/xnor11", LogicGatesTest::xnor11);

        test(suite, "LogicGatesTest/nandNotMatchesNot", LogicGatesTest::nandNotMatchesNot);
        test(suite, "LogicGatesTest/nandAndMatchesAnd", LogicGatesTest::nandAndMatchesAnd);
        test(suite, "LogicGatesTest/nandOrMatchesOr", LogicGatesTest::nandOrMatchesOr);
        test(suite, "LogicGatesTest/nandXorMatchesXor", LogicGatesTest::nandXorMatchesXor);

        test(suite, "LogicGatesTest/andNAllOnes", LogicGatesTest::andNAllOnes);
        test(suite, "LogicGatesTest/andNWithOneZero", LogicGatesTest::andNWithOneZero);
        test(suite, "LogicGatesTest/andN2Inputs", LogicGatesTest::andN2Inputs);
        test(suite, "LogicGatesTest/andNRequiresAtLeast2Inputs", LogicGatesTest::andNRequiresAtLeast2Inputs);

        test(suite, "LogicGatesTest/orNAllZeros", LogicGatesTest::orNAllZeros);
        test(suite, "LogicGatesTest/orNWithOneOne", LogicGatesTest::orNWithOneOne);
        test(suite, "LogicGatesTest/orN2Inputs", LogicGatesTest::orN2Inputs);
        test(suite, "LogicGatesTest/orNRequiresAtLeast2Inputs", LogicGatesTest::orNRequiresAtLeast2Inputs);

        test(suite, "LogicGatesTest/xorNEmpty", LogicGatesTest::xorNEmpty);
        test(suite, "LogicGatesTest/xorNSingleBit0", LogicGatesTest::xorNSingleBit0);
        test(suite, "LogicGatesTest/xorNSingleBit1", LogicGatesTest::xorNSingleBit1);
        test(suite, "LogicGatesTest/xorNEvenNumberOfOnes", LogicGatesTest::xorNEvenNumberOfOnes);
        test(suite, "LogicGatesTest/xorNOddNumberOfOnes", LogicGatesTest::xorNOddNumberOfOnes);

        test(suite, "LogicGatesTest/notRejectsNegative", LogicGatesTest::notRejectsNegative);
        test(suite, "LogicGatesTest/notRejects2", LogicGatesTest::notRejects2);
        test(suite, "LogicGatesTest/andRejectsInvalidA", LogicGatesTest::andRejectsInvalidA);
        test(suite, "LogicGatesTest/andRejectsInvalidB", LogicGatesTest::andRejectsInvalidB);
        test(suite, "LogicGatesTest/orRejectsInvalid", LogicGatesTest::orRejectsInvalid);
        test(suite, "LogicGatesTest/xorRejectsInvalid", LogicGatesTest::xorRejectsInvalid);
        test(suite, "LogicGatesTest/nandRejectsInvalid", LogicGatesTest::nandRejectsInvalid);
        test(suite, "LogicGatesTest/norRejectsInvalid", LogicGatesTest::norRejectsInvalid);
        test(suite, "LogicGatesTest/xnorRejectsInvalid", LogicGatesTest::xnorRejectsInvalid);
        test(suite, "LogicGatesTest/andNRejectsInvalidInput", LogicGatesTest::andNRejectsInvalidInput);
        test(suite, "LogicGatesTest/orNRejectsInvalidInput", LogicGatesTest::orNRejectsInvalidInput);
        test(suite, "LogicGatesTest/xorNRejectsInvalidInput", LogicGatesTest::xorNRejectsInvalidInput);

        test(suite, "LogicGatesTest/nandIsNotAnd", LogicGatesTest::nandIsNotAnd);
        test(suite, "LogicGatesTest/norIsNotOr", LogicGatesTest::norIsNotOr);
        test(suite, "LogicGatesTest/xnorIsNotXor", LogicGatesTest::xnorIsNotXor);
        test(suite, "LogicGatesTest/deMorganAndToNand", LogicGatesTest::deMorganAndToNand);
        test(suite, "LogicGatesTest/deMorganOrToNor", LogicGatesTest::deMorganOrToNor);
    }

    static void test(Suite suite, String id, Expect.ThrowingRunnable body) {
        suite.add(
                id,
                ctx -> {
                    try {
                        body.run();
                        return Verdict.PASS;
                    } catch (BootstrapAssertionError e) {
                        return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
                    } catch (RuntimeException | Error e) {
                        throw e;
                    } catch (Throwable t) {
                        throw new AssertionError(t);
                    }
                });
    }

    static void assertEq(Object expected, Object actual, String msg) {
        if (!Objects.equals(expected, actual)) {
            throw new BootstrapAssertionError(
                    msg + ": expected " + expected + ", got " + actual);
        }
    }

    private static void not0Returns1() { expect(LogicGates.NOT(0)).toBe(1); }
    private static void not1Returns0() { expect(LogicGates.NOT(1)).toBe(0); }

    private static void and00() { expect(LogicGates.AND(0, 0)).toBe(0); }
    private static void and01() { expect(LogicGates.AND(0, 1)).toBe(0); }
    private static void and10() { expect(LogicGates.AND(1, 0)).toBe(0); }
    private static void and11() { expect(LogicGates.AND(1, 1)).toBe(1); }

    private static void or00() { expect(LogicGates.OR(0, 0)).toBe(0); }
    private static void or01() { expect(LogicGates.OR(0, 1)).toBe(1); }
    private static void or10() { expect(LogicGates.OR(1, 0)).toBe(1); }
    private static void or11() { expect(LogicGates.OR(1, 1)).toBe(1); }

    private static void xor00() { expect(LogicGates.XOR(0, 0)).toBe(0); }
    private static void xor01() { expect(LogicGates.XOR(0, 1)).toBe(1); }
    private static void xor10() { expect(LogicGates.XOR(1, 0)).toBe(1); }
    private static void xor11() { expect(LogicGates.XOR(1, 1)).toBe(0); }

    private static void nand00() { expect(LogicGates.NAND(0, 0)).toBe(1); }
    private static void nand01() { expect(LogicGates.NAND(0, 1)).toBe(1); }
    private static void nand10() { expect(LogicGates.NAND(1, 0)).toBe(1); }
    private static void nand11() { expect(LogicGates.NAND(1, 1)).toBe(0); }

    private static void nor00() { expect(LogicGates.NOR(0, 0)).toBe(1); }
    private static void nor01() { expect(LogicGates.NOR(0, 1)).toBe(0); }
    private static void nor10() { expect(LogicGates.NOR(1, 0)).toBe(0); }
    private static void nor11() { expect(LogicGates.NOR(1, 1)).toBe(0); }

    private static void xnor00() { expect(LogicGates.XNOR(0, 0)).toBe(1); }
    private static void xnor01() { expect(LogicGates.XNOR(0, 1)).toBe(0); }
    private static void xnor10() { expect(LogicGates.XNOR(1, 0)).toBe(0); }
    private static void xnor11() { expect(LogicGates.XNOR(1, 1)).toBe(1); }

    private static void nandNotMatchesNot() {
        expect(LogicGates.nandNOT(0)).toBe(LogicGates.NOT(0));
        expect(LogicGates.nandNOT(1)).toBe(LogicGates.NOT(1));
    }

    private static void nandAndMatchesAnd() {
        for (int a : new int[]{0, 1}) {
            for (int b : new int[]{0, 1}) {
                assertEq(LogicGates.AND(a, b), LogicGates.nandAND(a, b),
                    "nandAND(" + a + "," + b + ") should match AND");
            }
        }
    }

    private static void nandOrMatchesOr() {
        for (int a : new int[]{0, 1}) {
            for (int b : new int[]{0, 1}) {
                assertEq(LogicGates.OR(a, b), LogicGates.nandOR(a, b),
                    "nandOR(" + a + "," + b + ") should match OR");
            }
        }
    }

    private static void nandXorMatchesXor() {
        for (int a : new int[]{0, 1}) {
            for (int b : new int[]{0, 1}) {
                assertEq(LogicGates.XOR(a, b), LogicGates.nandXOR(a, b),
                    "nandXOR(" + a + "," + b + ") should match XOR");
            }
        }
    }

    private static void andNAllOnes() {
        expect(LogicGates.AND_N(1, 1, 1, 1)).toBe(1);
    }

    private static void andNWithOneZero() {
        expect(LogicGates.AND_N(1, 1, 0, 1)).toBe(0);
    }

    private static void andN2Inputs() {
        expect(LogicGates.AND_N(1, 1)).toBe(1);
        expect(LogicGates.AND_N(1, 0)).toBe(0);
    }

    private static void andNRequiresAtLeast2Inputs() {
        expectThrown(() -> LogicGates.AND_N(1)).toThrow(IllegalArgumentException.class);
        expectThrown(() -> LogicGates.AND_N()).toThrow(IllegalArgumentException.class);
    }

    private static void orNAllZeros() {
        expect(LogicGates.OR_N(0, 0, 0, 0)).toBe(0);
    }

    private static void orNWithOneOne() {
        expect(LogicGates.OR_N(0, 0, 1, 0)).toBe(1);
    }

    private static void orN2Inputs() {
        expect(LogicGates.OR_N(0, 0)).toBe(0);
        expect(LogicGates.OR_N(0, 1)).toBe(1);
    }

    private static void orNRequiresAtLeast2Inputs() {
        expectThrown(() -> LogicGates.OR_N(0)).toThrow(IllegalArgumentException.class);
        expectThrown(() -> LogicGates.OR_N()).toThrow(IllegalArgumentException.class);
    }

    private static void xorNEmpty() {
        expect(LogicGates.XOR_N()).toBe(0);
    }

    private static void xorNSingleBit0() {
        expect(LogicGates.XOR_N(0)).toBe(0);
    }

    private static void xorNSingleBit1() {
        expect(LogicGates.XOR_N(1)).toBe(1);
    }

    private static void xorNEvenNumberOfOnes() {
        expect(LogicGates.XOR_N(1, 1)).toBe(0);
        expect(LogicGates.XOR_N(1, 1, 1, 1)).toBe(0);
        expect(LogicGates.XOR_N(0, 0, 0, 0, 0, 0, 1, 1)).toBe(0);
    }

    private static void xorNOddNumberOfOnes() {
        expect(LogicGates.XOR_N(1, 0)).toBe(1);
        expect(LogicGates.XOR_N(1, 1, 1)).toBe(1);
        expect(LogicGates.XOR_N(0, 0, 0, 0, 0, 0, 0, 1)).toBe(1);
    }

    private static void notRejectsNegative() {
        expectThrown(() -> LogicGates.NOT(-1)).toThrow(IllegalArgumentException.class);
    }

    private static void notRejects2() {
        expectThrown(() -> LogicGates.NOT(2)).toThrow(IllegalArgumentException.class);
    }

    private static void andRejectsInvalidA() {
        expectThrown(() -> LogicGates.AND(2, 1)).toThrow(IllegalArgumentException.class);
    }

    private static void andRejectsInvalidB() {
        expectThrown(() -> LogicGates.AND(1, -1)).toThrow(IllegalArgumentException.class);
    }

    private static void orRejectsInvalid() {
        expectThrown(() -> LogicGates.OR(5, 0)).toThrow(IllegalArgumentException.class);
    }

    private static void xorRejectsInvalid() {
        expectThrown(() -> LogicGates.XOR(0, 2)).toThrow(IllegalArgumentException.class);
    }

    private static void nandRejectsInvalid() {
        expectThrown(() -> LogicGates.NAND(3, 1)).toThrow(IllegalArgumentException.class);
    }

    private static void norRejectsInvalid() {
        expectThrown(() -> LogicGates.NOR(0, -1)).toThrow(IllegalArgumentException.class);
    }

    private static void xnorRejectsInvalid() {
        expectThrown(() -> LogicGates.XNOR(2, 0)).toThrow(IllegalArgumentException.class);
    }

    private static void andNRejectsInvalidInput() {
        expectThrown(() -> LogicGates.AND_N(1, 2)).toThrow(IllegalArgumentException.class);
    }

    private static void orNRejectsInvalidInput() {
        expectThrown(() -> LogicGates.OR_N(1, -1)).toThrow(IllegalArgumentException.class);
    }

    private static void xorNRejectsInvalidInput() {
        expectThrown(() -> LogicGates.XOR_N(1, 2)).toThrow(IllegalArgumentException.class);
    }

    private static void nandIsNotAnd() {
        for (int a : new int[]{0, 1}) {
            for (int b : new int[]{0, 1}) {
                expect(LogicGates.NAND(a, b)).toBe(LogicGates.NOT(LogicGates.AND(a, b)));
            }
        }
    }

    private static void norIsNotOr() {
        for (int a : new int[]{0, 1}) {
            for (int b : new int[]{0, 1}) {
                expect(LogicGates.NOR(a, b)).toBe(LogicGates.NOT(LogicGates.OR(a, b)));
            }
        }
    }

    private static void xnorIsNotXor() {
        for (int a : new int[]{0, 1}) {
            for (int b : new int[]{0, 1}) {
                expect(LogicGates.XNOR(a, b)).toBe(LogicGates.NOT(LogicGates.XOR(a, b)));
            }
        }
    }

    private static void deMorganAndToNand() {
        for (int a : new int[]{0, 1}) {
            for (int b : new int[]{0, 1}) {
                int lhs = LogicGates.NAND(a, b);
                int rhs = LogicGates.OR(LogicGates.NOT(a), LogicGates.NOT(b));
                assertEq(lhs, rhs, "De Morgan: NAND(" + a + "," + b + ")");
            }
        }
    }

    private static void deMorganOrToNor() {
        for (int a : new int[]{0, 1}) {
            for (int b : new int[]{0, 1}) {
                int lhs = LogicGates.NOR(a, b);
                int rhs = LogicGates.AND(LogicGates.NOT(a), LogicGates.NOT(b));
                assertEq(lhs, rhs, "De Morgan: NOR(" + a + "," + b + ")");
            }
        }
    }
}
