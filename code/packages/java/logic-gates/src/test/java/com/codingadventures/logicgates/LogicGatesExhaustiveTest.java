package com.codingadventures.logicgates;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.Suite;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.function.IntBinaryOperator;
import java.util.function.IntUnaryOperator;

/**
 * Lane-local exhaustive validation of the 11 basic gates (LG02).
 *
 * <p>Note: long/double/boolean arguments do not compile (parameters are int);
 * char/byte/short widen to int and are rejected at runtime.
 */
public final class LogicGatesExhaustiveTest {

    private LogicGatesExhaustiveTest() {}

    public static void register(Suite suite) {
        LogicGatesTest.test(suite, "LogicGatesExhaustiveTest/truthTables", LogicGatesExhaustiveTest::truthTables);
        LogicGatesTest.test(suite, "LogicGatesExhaustiveTest/nandBuiltEqualsDirect", LogicGatesExhaustiveTest::nandBuiltEqualsDirect);
        LogicGatesTest.test(suite, "LogicGatesExhaustiveTest/resultsAreExactlyZeroOrOne", LogicGatesExhaustiveTest::resultsAreExactlyZeroOrOne);
        LogicGatesTest.test(suite, "LogicGatesExhaustiveTest/oneInputGatesRejectEveryInvalidInt", LogicGatesExhaustiveTest::oneInputGatesRejectEveryInvalidInt);
        LogicGatesTest.test(suite, "LogicGatesExhaustiveTest/twoInputGatesRejectEveryInvalidIntInEveryPosition", LogicGatesExhaustiveTest::twoInputGatesRejectEveryInvalidIntInEveryPosition);
        LogicGatesTest.test(suite, "LogicGatesExhaustiveTest/charByteShortWidenAndAreRejectedAtRuntime", LogicGatesExhaustiveTest::charByteShortWidenAndAreRejectedAtRuntime);
        LogicGatesTest.test(suite, "LogicGatesExhaustiveTest/exceptionMessageNamesParameterAndValue", LogicGatesExhaustiveTest::exceptionMessageNamesParameterAndValue);
        LogicGatesTest.test(suite, "LogicGatesExhaustiveTest/multiInputStillValidates", LogicGatesExhaustiveTest::multiInputStillValidates);
        LogicGatesTest.test(suite, "LogicGatesExhaustiveTest/nullArrayIsPackageErrorNotNpe", LogicGatesExhaustiveTest::nullArrayIsPackageErrorNotNpe);
        LogicGatesTest.test(suite, "LogicGatesExhaustiveTest/shortArraysAreShapeErrorsForAndOrOnly", LogicGatesExhaustiveTest::shortArraysAreShapeErrorsForAndOrOnly);
        LogicGatesTest.test(suite, "LogicGatesExhaustiveTest/shapeErrorWinsOverBitError", LogicGatesExhaustiveTest::shapeErrorWinsOverBitError);
        LogicGatesTest.test(suite, "LogicGatesExhaustiveTest/oversizedArrayRejected", LogicGatesExhaustiveTest::oversizedArrayRejected);
        LogicGatesTest.test(suite, "LogicGatesExhaustiveTest/badElementNamedInputsIndexInAllNaryGates", LogicGatesExhaustiveTest::badElementNamedInputsIndexInAllNaryGates);
        LogicGatesTest.test(suite, "LogicGatesExhaustiveTest/naryNeverReturnsNonBitExhaustive", LogicGatesExhaustiveTest::naryNeverReturnsNonBitExhaustive);
    }

    private static <T extends Throwable> T expectThrows(Class<T> type, Expect.ThrowingRunnable action) {
        return expectThrows(type, action, type.getName());
    }

    private static <T extends Throwable> T expectThrows(
            Class<T> type, Expect.ThrowingRunnable action, String context) {
        Throwable caught = null;
        try {
            action.run();
        } catch (Throwable t) {
            caught = t;
        }
        if (caught == null) {
            throw new BootstrapAssertionError(context + ": expected " + type.getName() + ", nothing thrown");
        }
        if (!type.isInstance(caught)) {
            throw new BootstrapAssertionError(
                    context + ": expected " + type.getName() + ", got " + caught.getClass().getName());
        }
        return type.cast(caught);
    }

    private static final String[] NAMES2 =
        {"AND", "OR", "XOR", "NAND", "NOR", "XNOR", "nandAND", "nandOR", "nandXOR"};
    private static final IntBinaryOperator[] FN2 = {
        LogicGates::AND, LogicGates::OR, LogicGates::XOR, LogicGates::NAND,
        LogicGates::NOR, LogicGates::XNOR, LogicGates::nandAND,
        LogicGates::nandOR, LogicGates::nandXOR
    };
    private static final int[][] TABLE2 = {
        {0, 0, 0, 1},
        {0, 1, 1, 1},
        {0, 1, 1, 0},
        {1, 1, 1, 0},
        {1, 0, 0, 0},
        {1, 0, 0, 1},
        {0, 0, 0, 1},
        {0, 1, 1, 1},
        {0, 1, 1, 0},
    };

    private static final IntUnaryOperator[] FN1 = {LogicGates::NOT, LogicGates::nandNOT};
    private static final String[] NAMES1 = {"NOT", "nandNOT"};

    private static List<Integer> invalidValues() {
        List<Integer> v = new ArrayList<>();
        for (int i = -1024; i <= 1024; i++) {
            if (i != 0 && i != 1) v.add(i);
        }
        v.add(Integer.MIN_VALUE);
        v.add(Integer.MIN_VALUE + 1);
        v.add(Integer.MAX_VALUE - 1);
        v.add(Integer.MAX_VALUE);
        return v;
    }

    private static void truthTables() {
        for (int g = 0; g < FN2.length; g++) {
            for (int row = 0; row < 4; row++) {
                int a = row >> 1, b = row & 1;
                LogicGatesTest.assertEq(
                        TABLE2[g][row], FN2[g].applyAsInt(a, b), NAMES2[g] + "(" + a + "," + b + ")");
            }
        }
        for (int g = 0; g < 2; g++) {
            LogicGatesTest.assertEq(1, FN1[g].applyAsInt(0), NAMES1[g] + "(0)");
            LogicGatesTest.assertEq(0, FN1[g].applyAsInt(1), NAMES1[g] + "(1)");
        }
    }

    private static void nandBuiltEqualsDirect() {
        for (int a = 0; a <= 1; a++) {
            expect(LogicGates.nandNOT(a)).toBe(LogicGates.NOT(a));
            for (int b = 0; b <= 1; b++) {
                expect(LogicGates.nandAND(a, b)).toBe(LogicGates.AND(a, b));
                expect(LogicGates.nandOR(a, b)).toBe(LogicGates.OR(a, b));
                expect(LogicGates.nandXOR(a, b)).toBe(LogicGates.XOR(a, b));
            }
        }
    }

    private static void resultsAreExactlyZeroOrOne() {
        for (int a = 0; a <= 1; a++) {
            for (IntUnaryOperator f : FN1) {
                int r = f.applyAsInt(a);
                expect(r == 0 || r == 1).toBeTrue();
            }
            for (int b = 0; b <= 1; b++) {
                for (IntBinaryOperator f : FN2) {
                    int r = f.applyAsInt(a, b);
                    expect(r == 0 || r == 1).toBeTrue();
                }
            }
        }
    }

    private static void expectReject(String param, int value, Expect.ThrowingRunnable call) {
        InvalidBitException e = expectThrows(InvalidBitException.class, call);
        expect(e.getParameter()).toBe(param);
        expect(e.getValue()).toBe(value);
        expect(e).toBeInstanceOf(IllegalArgumentException.class);
    }

    private static void oneInputGatesRejectEveryInvalidInt() {
        for (IntUnaryOperator f : FN1) {
            for (int v : invalidValues()) {
                expectReject("a", v, () -> f.applyAsInt(v));
            }
        }
    }

    private static void twoInputGatesRejectEveryInvalidIntInEveryPosition() {
        for (IntBinaryOperator f : FN2) {
            for (int v : invalidValues()) {
                for (int ok = 0; ok <= 1; ok++) {
                    final int o = ok;
                    expectReject("a", v, () -> f.applyAsInt(v, o));
                    expectReject("b", v, () -> f.applyAsInt(o, v));
                }
                expectReject("a", v, () -> f.applyAsInt(v, 7));
            }
            expectReject("b", 7, () -> f.applyAsInt(1, 7));
        }
    }

    private static void charByteShortWidenAndAreRejectedAtRuntime() {
        char c = 'a';
        expectReject("a", 97, () -> LogicGates.AND(c, 1));
        expectReject("b", 97, () -> LogicGates.nandOR(1, c));
        expectReject("a", 97, () -> LogicGates.nandNOT(c));
        byte by = 2;
        expectReject("a", 2, () -> LogicGates.NOT(by));
        byte neg = -1;
        expectReject("b", -1, () -> LogicGates.XOR(0, neg));
        short sh = 300;
        expectReject("a", 300, () -> LogicGates.NAND(sh, 0));
        expect(LogicGates.AND((byte) 1, (short) 1)).toBe(1);
        expect(LogicGates.NOT((char) 0)).toBe(1);
    }

    private static void exceptionMessageNamesParameterAndValue() {
        InvalidBitException e = expectThrows(InvalidBitException.class, () -> LogicGates.AND(1, 5));
        expect(e.getMessage()).toBe("b must be 0 or 1, got: 5");
    }

    private static void multiInputStillValidates() {
        InvalidBitException e = expectThrows(InvalidBitException.class, () -> LogicGates.XOR_N(1, 0, 3));
        expect(e.getParameter()).toBe("inputs[2]");
        expect(e.getValue()).toBe(3);
    }

    private interface NaryGate { int apply(int... inputs); }

    private static final String[] NARY_NAMES = {"AND_N", "OR_N", "XOR_N"};
    private static final NaryGate[] NARY = {LogicGates::AND_N, LogicGates::OR_N, LogicGates::XOR_N};

    private static void nullArrayIsPackageErrorNotNpe() {
        for (int g = 0; g < 3; g++) {
            NaryGate gate = NARY[g];
            InvalidShapeException e = expectThrows(
                    InvalidShapeException.class, () -> gate.apply((int[]) null), NARY_NAMES[g]);
            expect(e.getParameter()).toBe("inputs");
            expect(e).toBeInstanceOf(IllegalArgumentException.class);
        }
    }

    private static void shortArraysAreShapeErrorsForAndOrOnly() {
        for (int g = 0; g < 2; g++) {
            NaryGate gate = NARY[g];
            expectThrows(InvalidShapeException.class, () -> gate.apply(), NARY_NAMES[g]);
            expectThrows(InvalidShapeException.class, () -> gate.apply(1), NARY_NAMES[g]);
        }
        expect(LogicGates.XOR_N()).toBe(0);
        expect(LogicGates.XOR_N(1)).toBe(1);
        expect(LogicGates.XOR_N(0)).toBe(0);
    }

    private static void shapeErrorWinsOverBitError() {
        for (int g = 0; g < 2; g++) {
            NaryGate gate = NARY[g];
            expectThrows(InvalidShapeException.class, () -> gate.apply(new int[] {5}), NARY_NAMES[g]);
        }
        int[] bigBad = new int[LogicGates.MAX_INPUTS + 1];
        bigBad[0] = 7;
        for (int g = 0; g < 3; g++) {
            NaryGate gate = NARY[g];
            expectThrows(InvalidShapeException.class, () -> gate.apply(bigBad), NARY_NAMES[g]);
        }
        expectThrown(() -> LogicGates.XOR_N(new int[] {5})).toThrow(InvalidBitException.class);
    }

    private static void oversizedArrayRejected() {
        int[] big = new int[LogicGates.MAX_INPUTS + 1];
        for (int g = 0; g < 3; g++) {
            NaryGate gate = NARY[g];
            expectThrows(InvalidShapeException.class, () -> gate.apply(big), NARY_NAMES[g]);
        }
        int[] max = new int[LogicGates.MAX_INPUTS];
        expect(LogicGates.OR_N(max)).toBe(0);
        expect(LogicGates.XOR_N(max)).toBe(0);
        expect(LogicGates.AND_N(max)).toBe(0);
    }

    private static void badElementNamedInputsIndexInAllNaryGates() {
        for (int g = 0; g < 3; g++) {
            NaryGate gate = NARY[g];
            InvalidBitException e = expectThrows(
                    InvalidBitException.class, () -> gate.apply(1, 0, 7, 9), NARY_NAMES[g]);
            expect(e.getParameter()).toBe("inputs[2]");
            expect(e.getValue()).toBe(7);
            InvalidBitException first = expectThrows(
                    InvalidBitException.class, () -> gate.apply(-1, 1), NARY_NAMES[g]);
            expect(first.getParameter()).toBe("inputs[0]");
        }
    }

    private static void naryNeverReturnsNonBitExhaustive() {
        int[] alphabet = {-1, 0, 1, 2};
        for (int g = 0; g < 3; g++) {
            final NaryGate gate = NARY[g];
            for (int len = 0; len <= 8; len++) {
                long total = 1L << (2 * len);
                for (long code = 0; code < total; code++) {
                    int[] in = new int[len];
                    boolean valid = true;
                    int ones = 0;
                    for (int i = 0; i < len; i++) {
                        in[i] = alphabet[(int) ((code >> (2 * i)) & 3)];
                        if (in[i] != 0 && in[i] != 1) valid = false;
                        ones += in[i] == 1 ? 1 : 0;
                    }
                    int[] before = in.clone();
                    boolean tooShort = g < 2 && len < 2;
                    if (!valid || tooShort) {
                        expectThrown(() -> gate.apply(in)).toThrow(IllegalArgumentException.class);
                    } else {
                        int expected = g == 0 ? (ones == len ? 1 : 0) : g == 1 ? (ones > 0 ? 1 : 0) : ones & 1;
                        expect(gate.apply(in)).toBe(expected);
                    }
                    if (!Arrays.equals(before, in)) {
                        throw new BootstrapAssertionError("input array must not be mutated");
                    }
                }
            }
        }
    }
}
