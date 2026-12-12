package com.codingadventures.matrix;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

final class MatrixTest {

    private static final double EPS = 1e-10;

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    static void register(Suite suite) {
        addCheck(suite, "matrix/fromScalar", MatrixTest::fromScalar);
        addCheck(suite, "matrix/fromArray", MatrixTest::fromArray);
        addCheck(suite, "matrix/from2DArray", MatrixTest::from2DArray);
        addCheck(suite, "matrix/zeros", MatrixTest::zeros);
        addCheck(suite, "matrix/raggedArrayThrows", MatrixTest::raggedArrayThrows);
        addCheck(suite, "matrix/addMatrices", MatrixTest::addMatrices);
        addCheck(suite, "matrix/addScalar", MatrixTest::addScalar);
        addCheck(suite, "matrix/addDimensionMismatch", MatrixTest::addDimensionMismatch);
        addCheck(suite, "matrix/subtractMatrices", MatrixTest::subtractMatrices);
        addCheck(suite, "matrix/subtractSelf", MatrixTest::subtractSelf);
        addCheck(suite, "matrix/subtractScalar", MatrixTest::subtractScalar);
        addCheck(suite, "matrix/scale", MatrixTest::scale);
        addCheck(suite, "matrix/scaleByZero", MatrixTest::scaleByZero);
        addCheck(suite, "matrix/transposeRectangular", MatrixTest::transposeRectangular);
        addCheck(suite, "matrix/doubleTranspose", MatrixTest::doubleTranspose);
        addCheck(suite, "matrix/dot2x2", MatrixTest::dot2x2);
        addCheck(suite, "matrix/dotNonSquare", MatrixTest::dotNonSquare);
        addCheck(suite, "matrix/dotIdentity", MatrixTest::dotIdentity);
        addCheck(suite, "matrix/dotDimensionMismatch", MatrixTest::dotDimensionMismatch);
        addCheck(suite, "matrix/equality", MatrixTest::equality);
        addCheck(suite, "matrix/inequality", MatrixTest::inequality);
        addCheck(suite, "matrix/immutability", MatrixTest::immutability);
        addCheck(suite, "matrix/getDataReturnsCopy", MatrixTest::getDataReturnsCopy);
    }

    private static void addCheck(Suite suite, String id, Runnable body) {
        suite.add(
                id,
                ctx -> {
                    try {
                        body.run();
                        return Verdict.PASS;
                    } catch (BootstrapAssertionError e) {
                        return Verdict.fail(
                                FailureIds.NOT_DEEP_EQUAL,
                                e.getMessage() == null ? "assertion failed" : e.getMessage());
                    }
                });
    }

    // ========================================================================
    // Initialization
    // ========================================================================

    static void fromScalar() {
        Matrix m = Matrix.fromScalar(5.0);
        expect(m.getRows()).toBe(1);
        expect(m.getCols()).toBe(1);
        expect(m.get(0, 0)).toBe(5.0);
    }

    static void fromArray() {
        Matrix m = Matrix.fromArray(new double[]{1, 2, 3});
        expect(m.getRows()).toBe(1);
        expect(m.getCols()).toBe(3);
        expect(m.get(0, 1)).toBe(2.0);
    }

    static void from2DArray() {
        Matrix m = new Matrix(new double[][]{{1, 2}, {3, 4}});
        expect(m.getRows()).toBe(2);
        expect(m.getCols()).toBe(2);
        expect(m.get(1, 0)).toBe(3.0);
    }

    static void zeros() {
        Matrix m = Matrix.zeros(3, 2);
        expect(m.getRows()).toBe(3);
        expect(m.getCols()).toBe(2);
        for (int i = 0; i < 3; i++)
            for (int j = 0; j < 2; j++)
                expect(m.get(i, j)).toBe(0.0);
    }

    static void raggedArrayThrows() {
        expectThrown(() -> new Matrix(new double[][]{{1, 2}, {3}}))
                .toThrow(IllegalArgumentException.class);
    }

    // ========================================================================
    // Addition
    // ========================================================================

    static void addMatrices() {
        Matrix a = new Matrix(new double[][]{{1, 2}, {3, 4}});
        Matrix b = new Matrix(new double[][]{{5, 6}, {7, 8}});
        Matrix c = a.add(b);
        expect(c).toBe(new Matrix(new double[][]{{6, 8}, {10, 12}}));
    }

    static void addScalar() {
        Matrix m = new Matrix(new double[][]{{1, 2}, {3, 4}});
        expect(m.addScalar(10)).toBe(new Matrix(new double[][]{{11, 12}, {13, 14}}));
    }

    static void addDimensionMismatch() {
        expectThrown(() ->
                new Matrix(new double[][]{{1, 2}}).add(new Matrix(new double[][]{{1}, {2}})))
                .toThrow(IllegalArgumentException.class);
    }

    // ========================================================================
    // Subtraction
    // ========================================================================

    static void subtractMatrices() {
        Matrix a = new Matrix(new double[][]{{5, 6}, {7, 8}});
        Matrix b = new Matrix(new double[][]{{1, 2}, {3, 4}});
        expect(a.subtract(b)).toBe(new Matrix(new double[][]{{4, 4}, {4, 4}}));
    }

    static void subtractSelf() {
        Matrix a = new Matrix(new double[][]{{1, 2}, {3, 4}});
        expect(a.subtract(a)).toBe(Matrix.zeros(2, 2));
    }

    static void subtractScalar() {
        Matrix m = new Matrix(new double[][]{{10, 20}});
        expect(m.subtractScalar(5)).toBe(new Matrix(new double[][]{{5, 15}}));
    }

    // ========================================================================
    // Scale
    // ========================================================================

    static void scale() {
        Matrix m = new Matrix(new double[][]{{1, 2}, {3, 4}});
        expect(m.scale(2)).toBe(new Matrix(new double[][]{{2, 4}, {6, 8}}));
    }

    static void scaleByZero() {
        Matrix m = new Matrix(new double[][]{{1, 2}});
        expect(m.scale(0)).toBe(Matrix.zeros(1, 2));
    }

    // ========================================================================
    // Transpose
    // ========================================================================

    static void transposeRectangular() {
        Matrix m = new Matrix(new double[][]{{1, 2, 3}, {4, 5, 6}});
        Matrix t = m.transpose();
        expect(t.getRows()).toBe(3);
        expect(t.getCols()).toBe(2);
        expect(t).toBe(new Matrix(new double[][]{{1, 4}, {2, 5}, {3, 6}}));
    }

    static void doubleTranspose() {
        Matrix m = new Matrix(new double[][]{{1, 2, 3}, {4, 5, 6}});
        expect(m.transpose().transpose()).toBe(m);
    }

    // ========================================================================
    // Dot Product
    // ========================================================================

    static void dot2x2() {
        Matrix a = new Matrix(new double[][]{{1, 2}, {3, 4}});
        Matrix b = new Matrix(new double[][]{{5, 6}, {7, 8}});
        expect(a.dot(b)).toBe(new Matrix(new double[][]{{19, 22}, {43, 50}}));
    }

    static void dotNonSquare() {
        Matrix a = new Matrix(new double[][]{{1, 2, 3}});
        Matrix b = new Matrix(new double[][]{{4}, {5}, {6}});
        Matrix c = a.dot(b);
        expect(c.getRows()).toBe(1);
        expect(c.getCols()).toBe(1);
        expect(Math.abs(c.get(0, 0) - 32.0) <= EPS).toBeTrue();
    }

    static void dotIdentity() {
        Matrix a = new Matrix(new double[][]{{1, 2}, {3, 4}});
        Matrix eye = new Matrix(new double[][]{{1, 0}, {0, 1}});
        expect(a.dot(eye)).toBe(a);
        expect(eye.dot(a)).toBe(a);
    }

    static void dotDimensionMismatch() {
        expectThrown(() ->
                new Matrix(new double[][]{{1, 2}}).dot(new Matrix(new double[][]{{1, 2}})))
                .toThrow(IllegalArgumentException.class);
    }

    // ========================================================================
    // Equality & Immutability
    // ========================================================================

    static void equality() {
        Matrix a = new Matrix(new double[][]{{1, 2}, {3, 4}});
        Matrix b = new Matrix(new double[][]{{1, 2}, {3, 4}});
        expect(a).toBe(b);
        expect(a.hashCode()).toBe(b.hashCode());
    }

    static void inequality() {
        expect(new Matrix(new double[][]{{1, 2}}))
                .not()
                .toBe(new Matrix(new double[][]{{1, 3}}));
    }

    static void immutability() {
        Matrix a = new Matrix(new double[][]{{1, 2}, {3, 4}});
        a.add(new Matrix(new double[][]{{10, 20}, {30, 40}}));
        expect(a.get(0, 0)).toBe(1.0);
    }

    static void getDataReturnsCopy() {
        Matrix m = new Matrix(new double[][]{{1, 2}});
        double[][] copy = m.getData();
        copy[0][0] = 999;
        expect(m.get(0, 0)).toBe(1.0);
    }
}
