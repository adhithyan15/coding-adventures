package com.codingadventures.matrix

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

internal fun Suite.registerTest(id: String, body: () -> Unit) {
    add(id) { _ ->
        try {
            body()
            Verdict.PASS
        } catch (e: BootstrapAssertionError) {
            Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.message)
        }
    }
}

object MatrixTest {

    @JvmStatic
    fun main(args: Array<String>) {
        val suite = Suite()
        register(suite)
        exitProcess(L0Runner.runMain(suite, args))
    }

    fun register(suite: Suite) {
        // Initialization
        suite.registerTest("MatrixTest/from_scalar", ::fromScalar)
        suite.registerTest("MatrixTest/from_array", ::fromArray)
        suite.registerTest("MatrixTest/from_2D_array", ::from2DArray)
        suite.registerTest("MatrixTest/zeros", ::zeros)
        suite.registerTest("MatrixTest/ragged_array_throws", ::raggedArrayThrows)

        // Addition
        suite.registerTest("MatrixTest/add_matrices", ::addMatrices)
        suite.registerTest("MatrixTest/add_scalar", ::addScalar)

        // Subtraction
        suite.registerTest("MatrixTest/subtract_matrices", ::subtractMatrices)
        suite.registerTest("MatrixTest/subtract_self", ::subtractSelf)

        // Scale
        suite.registerTest("MatrixTest/scale", ::scale)
        suite.registerTest("MatrixTest/scale_by_zero", ::scaleByZero)

        // Transpose
        suite.registerTest("MatrixTest/transpose_rectangular", ::transposeRectangular)
        suite.registerTest("MatrixTest/double_transpose", ::doubleTranspose)

        // Dot Product
        suite.registerTest("MatrixTest/dot_2x2", ::dot2x2)
        suite.registerTest("MatrixTest/dot_non_square", ::dotNonSquare)
        suite.registerTest("MatrixTest/dot_identity", ::dotIdentity)
        suite.registerTest("MatrixTest/dot_dimension_mismatch", ::dotDimensionMismatch)

        // Equality & Immutability
        suite.registerTest("MatrixTest/equality", ::equality)
        suite.registerTest("MatrixTest/inequality", ::inequality)
        suite.registerTest("MatrixTest/immutability", ::immutability)
        suite.registerTest("MatrixTest/getData_returns_copy", ::getDataReturnsCopy)
    }

    // ========================================================================
    // Initialization
    // ========================================================================

    private fun fromScalar() {
        val m = Matrix.fromScalar(5.0)
        expect(m.rows).toBe(1)
        expect(m.cols).toBe(1)
        expect(m[0, 0]).toBe(5.0)
    }

    private fun fromArray() {
        val m = Matrix.fromArray(doubleArrayOf(1.0, 2.0, 3.0))
        expect(m.rows).toBe(1)
        expect(m.cols).toBe(3)
        expect(m[0, 1]).toBe(2.0)
    }

    private fun from2DArray() {
        val m = Matrix.of(arrayOf(doubleArrayOf(1.0, 2.0), doubleArrayOf(3.0, 4.0)))
        expect(m.rows).toBe(2)
        expect(m.cols).toBe(2)
        expect(m[1, 0]).toBe(3.0)
    }

    private fun zeros() {
        val m = Matrix.zeros(3, 2)
        expect(m.rows).toBe(3)
        expect(m.cols).toBe(2)
        for (i in 0 until 3) for (j in 0 until 2) expect(m[i, j]).toBe(0.0)
    }

    private fun raggedArrayThrows() {
        expectThrown {
            Matrix.of(arrayOf(doubleArrayOf(1.0, 2.0), doubleArrayOf(3.0)))
        }.toThrow<IllegalArgumentException>()
    }

    // ========================================================================
    // Addition
    // ========================================================================

    private fun addMatrices() {
        val a = Matrix.of(arrayOf(doubleArrayOf(1.0, 2.0), doubleArrayOf(3.0, 4.0)))
        val b = Matrix.of(arrayOf(doubleArrayOf(5.0, 6.0), doubleArrayOf(7.0, 8.0)))
        expect(a + b).toBe(Matrix.of(arrayOf(doubleArrayOf(6.0, 8.0), doubleArrayOf(10.0, 12.0))))
    }

    private fun addScalar() {
        val m = Matrix.of(arrayOf(doubleArrayOf(1.0, 2.0), doubleArrayOf(3.0, 4.0)))
        expect(m + 10.0).toBe(Matrix.of(arrayOf(doubleArrayOf(11.0, 12.0), doubleArrayOf(13.0, 14.0))))
    }

    // ========================================================================
    // Subtraction
    // ========================================================================

    private fun subtractMatrices() {
        val a = Matrix.of(arrayOf(doubleArrayOf(5.0, 6.0), doubleArrayOf(7.0, 8.0)))
        val b = Matrix.of(arrayOf(doubleArrayOf(1.0, 2.0), doubleArrayOf(3.0, 4.0)))
        expect(a - b).toBe(Matrix.of(arrayOf(doubleArrayOf(4.0, 4.0), doubleArrayOf(4.0, 4.0))))
    }

    private fun subtractSelf() {
        val a = Matrix.of(arrayOf(doubleArrayOf(1.0, 2.0), doubleArrayOf(3.0, 4.0)))
        expect(a - a).toBe(Matrix.zeros(2, 2))
    }

    // ========================================================================
    // Scale
    // ========================================================================

    private fun scale() {
        val m = Matrix.of(arrayOf(doubleArrayOf(1.0, 2.0), doubleArrayOf(3.0, 4.0)))
        expect(m * 2.0).toBe(Matrix.of(arrayOf(doubleArrayOf(2.0, 4.0), doubleArrayOf(6.0, 8.0))))
    }

    private fun scaleByZero() {
        val m = Matrix.of(arrayOf(doubleArrayOf(1.0, 2.0)))
        expect(m * 0.0).toBe(Matrix.zeros(1, 2))
    }

    // ========================================================================
    // Transpose
    // ========================================================================

    private fun transposeRectangular() {
        val m = Matrix.of(arrayOf(doubleArrayOf(1.0, 2.0, 3.0), doubleArrayOf(4.0, 5.0, 6.0)))
        val t = m.transpose()
        expect(t.rows).toBe(3)
        expect(t.cols).toBe(2)
        expect(t).toBe(Matrix.of(arrayOf(doubleArrayOf(1.0, 4.0), doubleArrayOf(2.0, 5.0), doubleArrayOf(3.0, 6.0))))
    }

    private fun doubleTranspose() {
        val m = Matrix.of(arrayOf(doubleArrayOf(1.0, 2.0, 3.0), doubleArrayOf(4.0, 5.0, 6.0)))
        expect(m.transpose().transpose()).toBe(m)
    }

    // ========================================================================
    // Dot Product
    // ========================================================================

    private fun dot2x2() {
        val a = Matrix.of(arrayOf(doubleArrayOf(1.0, 2.0), doubleArrayOf(3.0, 4.0)))
        val b = Matrix.of(arrayOf(doubleArrayOf(5.0, 6.0), doubleArrayOf(7.0, 8.0)))
        expect(a.dot(b)).toBe(Matrix.of(arrayOf(doubleArrayOf(19.0, 22.0), doubleArrayOf(43.0, 50.0))))
    }

    private fun dotNonSquare() {
        val a = Matrix.of(arrayOf(doubleArrayOf(1.0, 2.0, 3.0)))
        val b = Matrix.of(arrayOf(doubleArrayOf(4.0), doubleArrayOf(5.0), doubleArrayOf(6.0)))
        val c = a.dot(b)
        expect(c.rows).toBe(1)
        expect(c.cols).toBe(1)
        expect(c[0, 0]).toBeCloseTo(32.0, 10)
    }

    private fun dotIdentity() {
        val a = Matrix.of(arrayOf(doubleArrayOf(1.0, 2.0), doubleArrayOf(3.0, 4.0)))
        val eye = Matrix.of(arrayOf(doubleArrayOf(1.0, 0.0), doubleArrayOf(0.0, 1.0)))
        expect(a.dot(eye)).toBe(a)
        expect(eye.dot(a)).toBe(a)
    }

    private fun dotDimensionMismatch() {
        expectThrown {
            Matrix.of(arrayOf(doubleArrayOf(1.0, 2.0))).dot(Matrix.of(arrayOf(doubleArrayOf(1.0, 2.0))))
        }.toThrow<IllegalArgumentException>()
    }

    // ========================================================================
    // Equality & Immutability
    // ========================================================================

    private fun equality() {
        val a = Matrix.of(arrayOf(doubleArrayOf(1.0, 2.0), doubleArrayOf(3.0, 4.0)))
        val b = Matrix.of(arrayOf(doubleArrayOf(1.0, 2.0), doubleArrayOf(3.0, 4.0)))
        expect(a).toBe(b)
    }

    private fun inequality() {
        expect(Matrix.of(arrayOf(doubleArrayOf(1.0, 2.0))))
            .not()
            .toBe(Matrix.of(arrayOf(doubleArrayOf(1.0, 3.0))))
    }

    private fun immutability() {
        val a = Matrix.of(arrayOf(doubleArrayOf(1.0, 2.0), doubleArrayOf(3.0, 4.0)))
        a + Matrix.of(arrayOf(doubleArrayOf(10.0, 20.0), doubleArrayOf(30.0, 40.0)))
        expect(a[0, 0]).toBe(1.0)
    }

    private fun getDataReturnsCopy() {
        val m = Matrix.of(arrayOf(doubleArrayOf(1.0, 2.0)))
        val copy = m.getData()
        copy[0][0] = 999.0
        expect(m[0, 0]).toBe(1.0)
    }
}
