package com.codingadventures.imagegeometrictransforms

import com.codingadventures.pixelcontainer.PixelContainer
import com.codingadventures.pixelcontainer.PixelOps
import com.codingadventures.imagegeometrictransforms.ImageGeometricTransforms as IGT
import kotlin.math.PI
import kotlin.math.abs
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

// This suite runs on test-bootstrap's L0 runner (suite.add cases, expect matchers).

// ---- helpers --------------------------------------------------------
/**
 * Build a 3x3 image with a distinct colour at each pixel so we can
 * spot-check geometric operations by inspecting specific locations.
 *
 * Values are chosen so each channel is `10 * x + y + offset` — low
 * enough to stay inside the sRGB "dark" (linear) region where decode is
 * exactly `c / 12.92`, which lets us reason about linear-light
 * operations without dragging pow() in.
 */
private fun grid3x3(): PixelContainer {
    val c = PixelContainer(3, 3)
    for (y in 0 until 3)
        for (x in 0 until 3)
            PixelOps.setPixel(c, x, y, 10 * x + y, 10 * x + y + 1, 10 * x + y + 2, 255)
    return c
}

private fun solid(w: Int, h: Int, r: Int, g: Int, b: Int, a: Int = 255): PixelContainer {
    val c = PixelContainer(w, h)
    PixelOps.fillPixels(c, r, g, b, a)
    return c
}

private fun assertNear(actual: Int, expected: Int, tol: Int = 2) {
    expect(abs(actual - expected) <= tol).toBeTrue()
}

fun buildSuite(): Suite {
    val suite = Suite()

    // ---- flips ---------------------------------------------------------
    suite.add("image-geometric-transforms/flipHorizontalReversesRows") {
        val src = grid3x3()
        val out = IGT.flipHorizontal(src)
        expect((PixelOps.pixelAt(out, 2, 1)).toList()).toBe((PixelOps.pixelAt(src, 0, 1)).toList())
        expect((PixelOps.pixelAt(out, 0, 1)).toList()).toBe((PixelOps.pixelAt(src, 2, 1)).toList())
        Verdict.Pass
    }

    suite.add("image-geometric-transforms/flipHorizontalTwiceIsIdentity") {
        val src = grid3x3()
        val out = IGT.flipHorizontal(IGT.flipHorizontal(src))
        for (y in 0 until 3) for (x in 0 until 3)
            expect((PixelOps.pixelAt(out, x, y)).toList()).toBe((PixelOps.pixelAt(src, x, y)).toList())
        Verdict.Pass
    }

    suite.add("image-geometric-transforms/flipVerticalReversesColumns") {
        val src = grid3x3()
        val out = IGT.flipVertical(src)
        expect((PixelOps.pixelAt(out, 1, 2)).toList()).toBe((PixelOps.pixelAt(src, 1, 0)).toList())
        Verdict.Pass
    }

    suite.add("image-geometric-transforms/flipVerticalTwiceIsIdentity") {
        val src = grid3x3()
        val out = IGT.flipVertical(IGT.flipVertical(src))
        for (y in 0 until 3) for (x in 0 until 3)
            expect((PixelOps.pixelAt(out, x, y)).toList()).toBe((PixelOps.pixelAt(src, x, y)).toList())
        Verdict.Pass
    }

    // ---- 90° rotations -------------------------------------------------
    suite.add("image-geometric-transforms/rotate90CWSwapsDimensions") {
        val src = PixelContainer(4, 3)
        val out = IGT.rotate90CW(src)
        expect(out.width).toBe(3)
        expect(out.height).toBe(4)
        Verdict.Pass
    }

    suite.add("image-geometric-transforms/rotate90CWMovesTopLeftToTopRight") {
        val src = PixelContainer(3, 3)
        PixelOps.setPixel(src, 0, 0, 255, 0, 0, 255)
        val out = IGT.rotate90CW(src)
        // top-left of source goes to top-right of output
        expect((PixelOps.pixelAt(out, 2, 0)).toList()).toBe((intArrayOf(255, 0, 0, 255)).toList())
        Verdict.Pass
    }

    suite.add("image-geometric-transforms/fourRotate90CWIsIdentity") {
        val src = grid3x3()
        var out = src
        repeat(4) { out = IGT.rotate90CW(out) }
        for (y in 0 until 3) for (x in 0 until 3)
            expect((PixelOps.pixelAt(out, x, y)).toList()).toBe((PixelOps.pixelAt(src, x, y)).toList())
        Verdict.Pass
    }

    suite.add("image-geometric-transforms/rotate90CCWMovesTopLeftToBottomLeft") {
        val src = PixelContainer(3, 3)
        PixelOps.setPixel(src, 0, 0, 255, 0, 0, 255)
        val out = IGT.rotate90CCW(src)
        expect((PixelOps.pixelAt(out, 0, 2)).toList()).toBe((intArrayOf(255, 0, 0, 255)).toList())
        Verdict.Pass
    }

    suite.add("image-geometric-transforms/fourRotate90CCWIsIdentity") {
        val src = grid3x3()
        var out = src
        repeat(4) { out = IGT.rotate90CCW(out) }
        for (y in 0 until 3) for (x in 0 until 3)
            expect((PixelOps.pixelAt(out, x, y)).toList()).toBe((PixelOps.pixelAt(src, x, y)).toList())
        Verdict.Pass
    }

    suite.add("image-geometric-transforms/rotate90CWAndCCWAreInverses") {
        val src = grid3x3()
        val out = IGT.rotate90CCW(IGT.rotate90CW(src))
        for (y in 0 until 3) for (x in 0 until 3)
            expect((PixelOps.pixelAt(out, x, y)).toList()).toBe((PixelOps.pixelAt(src, x, y)).toList())
        Verdict.Pass
    }

    suite.add("image-geometric-transforms/rotate180Twice") {
        val src = grid3x3()
        val out = IGT.rotate180(IGT.rotate180(src))
        for (y in 0 until 3) for (x in 0 until 3)
            expect((PixelOps.pixelAt(out, x, y)).toList()).toBe((PixelOps.pixelAt(src, x, y)).toList())
        Verdict.Pass
    }

    suite.add("image-geometric-transforms/rotate180MovesTopLeftToBottomRight") {
        val src = PixelContainer(3, 3)
        PixelOps.setPixel(src, 0, 0, 200, 100, 50, 255)
        val out = IGT.rotate180(src)
        expect((PixelOps.pixelAt(out, 2, 2)).toList()).toBe((intArrayOf(200, 100, 50, 255)).toList())
        Verdict.Pass
    }

    // ---- crop ----------------------------------------------------------
    suite.add("image-geometric-transforms/cropProducesRequestedDimensions") {
        val src = PixelContainer(10, 10)
        val out = IGT.crop(src, 2, 3, 4, 5)
        expect(out.width).toBe(4)
        expect(out.height).toBe(5)
        Verdict.Pass
    }

    suite.add("image-geometric-transforms/cropPreservesContent") {
        val src = grid3x3()
        val out = IGT.crop(src, 1, 1, 2, 2)
        expect((PixelOps.pixelAt(out, 0, 0)).toList()).toBe((PixelOps.pixelAt(src, 1, 1)).toList())
        expect((PixelOps.pixelAt(out, 1, 1)).toList()).toBe((PixelOps.pixelAt(src, 2, 2)).toList())
        Verdict.Pass
    }

    suite.add("image-geometric-transforms/cropOutsideSourceFillsZero") {
        val src = solid(2, 2, 255, 255, 255)
        val out = IGT.crop(src, 0, 0, 4, 4)
        expect((PixelOps.pixelAt(out, 0, 0)).toList()).toBe((intArrayOf(255, 255, 255, 255)).toList())
        expect((PixelOps.pixelAt(out, 3, 3)).toList()).toBe((intArrayOf(0, 0, 0, 0)).toList())
        Verdict.Pass
    }

    // ---- scale ---------------------------------------------------------
    suite.add("image-geometric-transforms/scaleIdentityPreservesImage") {
        val src = grid3x3()
        val out = IGT.scale(src, 3, 3, IGT.Interpolation.NEAREST)
        for (y in 0 until 3) for (x in 0 until 3)
            expect((PixelOps.pixelAt(out, x, y)).toList()).toBe((PixelOps.pixelAt(src, x, y)).toList())
        Verdict.Pass
    }

    suite.add("image-geometric-transforms/scaleDoublesSize") {
        val src = solid(2, 2, 100, 150, 200)
        val out = IGT.scale(src, 4, 4, IGT.Interpolation.NEAREST)
        expect(out.width).toBe(4)
        expect(out.height).toBe(4)
        expect((PixelOps.pixelAt(out, 2, 2)).toList()).toBe((intArrayOf(100, 150, 200, 255)).toList())
        Verdict.Pass
    }

    suite.add("image-geometric-transforms/scaleHalvesSize") {
        val src = solid(4, 4, 80, 120, 160)
        val out = IGT.scale(src, 2, 2, IGT.Interpolation.BILINEAR)
        expect(out.width).toBe(2)
        val p = PixelOps.pixelAt(out, 0, 0)
        assertNear(p[0], 80, 3)
        assertNear(p[1], 120, 3)
        assertNear(p[2], 160, 3)
        Verdict.Pass
    }

    suite.add("image-geometric-transforms/scaleBicubicProducesValidImage") {
        val src = solid(4, 4, 100, 100, 100)
        val out = IGT.scale(src, 8, 8, IGT.Interpolation.BICUBIC)
        expect(out.width).toBe(8); expect(out.height).toBe(8)
        // Interior pixel should be close to source colour.
        val p = PixelOps.pixelAt(out, 4, 4)
        assertNear(p[0], 100, 5)
        Verdict.Pass
    }

    // ---- rotate (arbitrary angle) --------------------------------------
    suite.add("image-geometric-transforms/rotateZeroIsNearIdentity") {
        val src = grid3x3()
        val out = IGT.rotate(src, 0.0, IGT.Interpolation.NEAREST, IGT.RotateBounds.CROP)
        for (y in 0 until 3) for (x in 0 until 3) {
            val sp = PixelOps.pixelAt(src, x, y)
            val op = PixelOps.pixelAt(out, x, y)
            assertNear(sp[0], op[0], 2)
        }
        Verdict.Pass
    }

    suite.add("image-geometric-transforms/rotateFitEnlarges45Deg") {
        val src = PixelContainer(10, 10)
        val out = IGT.rotate(src, PI / 4, IGT.Interpolation.NEAREST, IGT.RotateBounds.FIT)
        expect(out.width >= 14 && out.height >= 14).toBeTrue()
        Verdict.Pass
    }

    suite.add("image-geometric-transforms/rotateCropPreservesDimensions") {
        val src = PixelContainer(10, 10)
        val out = IGT.rotate(src, PI / 4, IGT.Interpolation.NEAREST, IGT.RotateBounds.CROP)
        expect(out.width).toBe(10)
        expect(out.height).toBe(10)
        Verdict.Pass
    }

    suite.add("image-geometric-transforms/rotateOutsideIsTransparent") {
        val src = solid(4, 4, 255, 0, 0)
        val out = IGT.rotate(src, PI / 4, IGT.Interpolation.NEAREST, IGT.RotateBounds.FIT)
        // Corner of the output bounding box should be outside the rotated square.
        val p = PixelOps.pixelAt(out, 0, 0)
        expect(p[3]).toBe(0)
        Verdict.Pass
    }

    // ---- translate -----------------------------------------------------
    suite.add("image-geometric-transforms/translateShiftsPixels") {
        val src = PixelContainer(4, 4)
        PixelOps.setPixel(src, 1, 1, 200, 100, 50, 255)
        val out = IGT.translate(src, 1.0, 1.0, IGT.Interpolation.NEAREST)
        val p = PixelOps.pixelAt(out, 2, 2)
        expect(p.toList()).toBe((intArrayOf(200, 100, 50, 255)).toList())
        Verdict.Pass
    }

    suite.add("image-geometric-transforms/translateZeroIsIdentity") {
        val src = grid3x3()
        val out = IGT.translate(src, 0.0, 0.0, IGT.Interpolation.NEAREST)
        for (y in 0 until 3) for (x in 0 until 3)
            expect((PixelOps.pixelAt(out, x, y)).toList()).toBe((PixelOps.pixelAt(src, x, y)).toList())
        Verdict.Pass
    }

    // ---- affine --------------------------------------------------------
    suite.add("image-geometric-transforms/affineIdentityIsIdentity") {
        val src = grid3x3()
        val id = arrayOf(doubleArrayOf(1.0, 0.0, 0.0), doubleArrayOf(0.0, 1.0, 0.0))
        val out = IGT.affine(src, id, IGT.Interpolation.NEAREST)
        for (y in 0 until 3) for (x in 0 until 3)
            expect((PixelOps.pixelAt(out, x, y)).toList()).toBe((PixelOps.pixelAt(src, x, y)).toList())
        Verdict.Pass
    }

    suite.add("image-geometric-transforms/affineTranslationMatchesTranslate") {
        val src = PixelContainer(5, 5)
        PixelOps.setPixel(src, 2, 2, 100, 150, 200, 255)
        // Forward translate by (1, 1): m = [[1,0,1],[0,1,1]]
        val m = arrayOf(doubleArrayOf(1.0, 0.0, 1.0), doubleArrayOf(0.0, 1.0, 1.0))
        val out = IGT.affine(src, m, IGT.Interpolation.NEAREST)
        expect((PixelOps.pixelAt(out, 3, 3)).toList()).toBe((intArrayOf(100, 150, 200, 255)).toList())
        Verdict.Pass
    }

    suite.add("image-geometric-transforms/affineRejectsBadShape") {
        val src = PixelContainer(2, 2)
        val bad = arrayOf(doubleArrayOf(1.0, 0.0))
        expectThrown { IGT.affine(src, bad) }.toThrow()
        Verdict.Pass
    }

    suite.add("image-geometric-transforms/affineRejectsSingular") {
        val src = PixelContainer(2, 2)
        val singular = arrayOf(doubleArrayOf(0.0, 0.0, 0.0), doubleArrayOf(0.0, 0.0, 0.0))
        expectThrown { IGT.affine(src, singular) }.toThrow()
        Verdict.Pass
    }

    // ---- perspectiveWarp ----------------------------------------------
    suite.add("image-geometric-transforms/perspectiveIdentityIsIdentity") {
        val src = grid3x3()
        val id = arrayOf(
            doubleArrayOf(1.0, 0.0, 0.0),
            doubleArrayOf(0.0, 1.0, 0.0),
            doubleArrayOf(0.0, 0.0, 1.0)
        )
        val out = IGT.perspectiveWarp(src, id, IGT.Interpolation.NEAREST)
        for (y in 0 until 3) for (x in 0 until 3)
            expect((PixelOps.pixelAt(out, x, y)).toList()).toBe((PixelOps.pixelAt(src, x, y)).toList())
        Verdict.Pass
    }

    suite.add("image-geometric-transforms/perspectiveDoublesWhenScalingHomographyUsed") {
        val src = solid(4, 4, 90, 90, 90)
        // Scale by 0.5 from output to source (inverse map): out coord -> out*0.5
        val h = arrayOf(
            doubleArrayOf(0.5, 0.0, 0.0),
            doubleArrayOf(0.0, 0.5, 0.0),
            doubleArrayOf(0.0, 0.0, 1.0)
        )
        val out = IGT.perspectiveWarp(src, h, IGT.Interpolation.NEAREST)
        val p = PixelOps.pixelAt(out, 1, 1)
        assertNear(p[0], 90, 5)
        Verdict.Pass
    }

    suite.add("image-geometric-transforms/perspectiveRejectsBadShape") {
        val src = PixelContainer(2, 2)
        val bad = arrayOf(doubleArrayOf(1.0))
        expectThrown { IGT.perspectiveWarp(src, bad) }.toThrow()
        Verdict.Pass
    }

    suite.add("image-geometric-transforms/perspectiveHandlesZeroW") {
        val src = solid(2, 2, 100, 100, 100)
        // Degenerate row 3 produces w == 0 for every output pixel.
        val h = arrayOf(
            doubleArrayOf(1.0, 0.0, 0.0),
            doubleArrayOf(0.0, 1.0, 0.0),
            doubleArrayOf(0.0, 0.0, 0.0)
        )
        val out = IGT.perspectiveWarp(src, h, IGT.Interpolation.NEAREST)
        expect((PixelOps.pixelAt(out, 0, 0)).toList()).toBe((intArrayOf(0, 0, 0, 0)).toList())
        Verdict.Pass
    }

    // ---- invert3x3 -----------------------------------------------------
    suite.add("image-geometric-transforms/invert3x3OfIdentityIsIdentity") {
        val id = arrayOf(
            doubleArrayOf(1.0, 0.0, 0.0),
            doubleArrayOf(0.0, 1.0, 0.0),
            doubleArrayOf(0.0, 0.0, 1.0)
        )
        val inv = IGT.invert3x3(id)
        for (r in 0 until 3) for (c in 0 until 3)
            expect(abs(inv[r][c] - id[r][c]) < 1e-9).toBeTrue()
        Verdict.Pass
    }

    suite.add("image-geometric-transforms/invert3x3Roundtrip") {
        val m = arrayOf(
            doubleArrayOf(2.0, 0.0, 1.0),
            doubleArrayOf(0.0, 3.0, 2.0),
            doubleArrayOf(0.0, 0.0, 1.0)
        )
        val inv = IGT.invert3x3(m)
        // m * inv ≈ identity
        for (r in 0 until 3) for (c in 0 until 3) {
            var s = 0.0
            for (k in 0 until 3) s += m[r][k] * inv[k][c]
            val expected = if (r == c) 1.0 else 0.0
            expect(abs(s - expected) < 1e-9).toBeTrue()
        }
        Verdict.Pass
    }

    suite.add("image-geometric-transforms/invert3x3RejectsSingular") {
        val singular = arrayOf(
            doubleArrayOf(1.0, 2.0, 3.0),
            doubleArrayOf(2.0, 4.0, 6.0),   // row2 = 2 * row1
            doubleArrayOf(3.0, 6.0, 9.0)
        )
        expectThrown { IGT.invert3x3(singular) }.toThrow()
        Verdict.Pass
    }

    // ---- OOB policies indirectly via rotate/perspective ---------------
    suite.add("image-geometric-transforms/rotateReplicateDiffersFromZero") {
        val src = solid(4, 4, 255, 0, 0)
        // Build a homography that shifts way out: inverse map sends (0,0) to (-10,-10)
        val shiftOut = arrayOf(
            doubleArrayOf(1.0, 0.0, -10.0),
            doubleArrayOf(0.0, 1.0, -10.0),
            doubleArrayOf(0.0, 0.0,   1.0)
        )
        val zero = IGT.perspectiveWarp(src, shiftOut, IGT.Interpolation.NEAREST, IGT.OutOfBounds.ZERO)
        val repl = IGT.perspectiveWarp(src, shiftOut, IGT.Interpolation.NEAREST, IGT.OutOfBounds.REPLICATE)
        expect(PixelOps.pixelAt(zero, 0, 0)[3]).toBe(0)
        expect(PixelOps.pixelAt(repl, 0, 0)[0]).toBe(255)
        Verdict.Pass
    }

    suite.add("image-geometric-transforms/oobReflectAndWrapStayInBounds") {
        // Use perspectiveWarp with a pure shift so we hit OOB and check that
        // reflect/wrap produce valid (non-zero) pixels from the original.
        val src = solid(4, 4, 50, 100, 150)
        val shift = arrayOf(
            doubleArrayOf(1.0, 0.0, -2.0),
            doubleArrayOf(0.0, 1.0, -2.0),
            doubleArrayOf(0.0, 0.0,  1.0)
        )
        val reflect = IGT.perspectiveWarp(src, shift, IGT.Interpolation.NEAREST, IGT.OutOfBounds.REFLECT)
        val wrap    = IGT.perspectiveWarp(src, shift, IGT.Interpolation.NEAREST, IGT.OutOfBounds.WRAP)
        // All pixels in a uniform image should come back as the original colour.
        expect((PixelOps.pixelAt(reflect, 0, 0)).toList()).toBe((intArrayOf(50, 100, 150, 255)).toList())
        expect((PixelOps.pixelAt(wrap, 0, 0)).toList()).toBe((intArrayOf(50, 100, 150, 255)).toList())
        Verdict.Pass
    }

    // ---- interpolation selection --------------------------------------
    suite.add("image-geometric-transforms/allInterpolationModesProduceValidOutputs") {
        val src = solid(8, 8, 120, 60, 30)
        for (interp in IGT.Interpolation.entries) {
            val out = IGT.scale(src, 4, 4, interp)
            expect(out.width).toBe(4); expect(out.height).toBe(4)
        }
        Verdict.Pass
    }

    suite.add("image-geometric-transforms/transformsProduceCorrectOutputDimensions") {
        val src = PixelContainer(5, 7)
        expect(IGT.flipHorizontal(src).let { it.width to it.height }).toBe(5 to 7)
        expect(IGT.flipVertical(src).let { it.width to it.height }).toBe(5 to 7)
        expect(IGT.rotate90CW(src).let { it.width to it.height }).toBe(7 to 5)
        expect(IGT.rotate90CCW(src).let { it.width to it.height }).toBe(7 to 5)
        expect(IGT.rotate180(src).let { it.width to it.height }).toBe(5 to 7)
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
