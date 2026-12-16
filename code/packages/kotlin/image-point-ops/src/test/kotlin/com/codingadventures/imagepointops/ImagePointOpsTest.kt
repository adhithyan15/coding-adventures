// Test suite for image-point-ops.
//
// This suite runs on test-bootstrap's L0 runner (TAP v14), not on JUnit or
// kotlin.test: `gradle test` delegates to the `runTests` JavaExec task,
// which calls main() below.
package com.codingadventures.imagepointops

import com.codingadventures.pixelcontainer.PixelContainer
import com.codingadventures.pixelcontainer.PixelOps
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.math.abs
import kotlin.system.exitProcess

// --- small helpers ---------------------------------------------------

private fun pix(r: Int, g: Int, b: Int, a: Int = 255): PixelContainer {
    val c = PixelContainer(1, 1)
    PixelOps.setPixel(c, 0, 0, r, g, b, a)
    return c
}

private fun get(c: PixelContainer) = PixelOps.pixelAt(c, 0, 0)

private fun assertNear(a: Int, b: Int, tol: Int = 2) {
    expect(abs(a - b) <= tol).toBeTrue()  // expected ~b, tolerance tol
}

// --- invert ----------------------------------------------------------

// --- threshold -------------------------------------------------------

// --- posterize -------------------------------------------------------

// --- channel ops -----------------------------------------------------

// --- brightness / contrast ------------------------------------------

// --- gamma / exposure -----------------------------------------------

// --- greyscale -------------------------------------------------------

// --- matrix / sepia --------------------------------------------------

// --- saturate --------------------------------------------------------

// --- hue rotate ------------------------------------------------------

// --- srgb<->linear image --------------------------------------------

// --- LUTs ------------------------------------------------------------

// --- multi-pixel shape ----------------------------------------------

fun buildSuite(): Suite {
    val suite = Suite()

    suite.add("image-point-ops/invertInvertsRGB") {
        val out = ImagePointOps.invert(pix(10, 20, 30, 128))
        expect((intArrayOf(245, 235, 225, 128)).contentEquals(get(out))).toBeTrue()
        Verdict.Pass
    }

    suite.add("image-point-ops/invertTwiceIsIdentity") {
        val once = ImagePointOps.invert(pix(50, 100, 150, 255))
        val twice = ImagePointOps.invert(once)
        expect((intArrayOf(50, 100, 150, 255)).contentEquals(get(twice))).toBeTrue()
        Verdict.Pass
    }

    suite.add("image-point-ops/thresholdBelow") {
        val out = ImagePointOps.threshold(pix(10, 10, 10), 100)
        expect((intArrayOf(0, 0, 0, 255)).contentEquals(get(out))).toBeTrue()
        Verdict.Pass
    }

    suite.add("image-point-ops/thresholdAbove") {
        val out = ImagePointOps.threshold(pix(200, 200, 200), 100)
        expect((intArrayOf(255, 255, 255, 255)).contentEquals(get(out))).toBeTrue()
        Verdict.Pass
    }

    suite.add("image-point-ops/thresholdLuminanceWeightsGreenMost") {
        // pure green above threshold — white; pure red below — black
        val g = ImagePointOps.thresholdLuminance(pix(0, 200, 0), 100)
        val r = ImagePointOps.thresholdLuminance(pix(200, 0, 0), 100)
        expect(get(g)[0]).toBe(255)
        expect(get(r)[0]).toBe(0)
        Verdict.Pass
    }

    suite.add("image-point-ops/posterizeTwoLevelsGivesBlackOrWhite") {
        val dark = ImagePointOps.posterize(pix(10, 10, 10), 2)
        val light = ImagePointOps.posterize(pix(250, 250, 250), 2)
        expect(get(dark)[0]).toBe(0)
        expect(get(light)[0]).toBe(255)
        Verdict.Pass
    }

    suite.add("image-point-ops/posterizeRejectsOneLevel") {
        expectThrown { ImagePointOps.posterize(pix(0, 0, 0), 1) }.toThrow()
        Verdict.Pass
    }

    suite.add("image-point-ops/swapRgbBgr") {
        val out = ImagePointOps.swapRgbBgr(pix(10, 20, 30))
        expect((intArrayOf(30, 20, 10, 255)).contentEquals(get(out))).toBeTrue()
        Verdict.Pass
    }

    suite.add("image-point-ops/extractChannelRed") {
        val out = ImagePointOps.extractChannel(pix(100, 200, 50, 200), 0)
        expect((intArrayOf(100, 100, 100, 255)).contentEquals(get(out))).toBeTrue()
        Verdict.Pass
    }

    suite.add("image-point-ops/extractChannelAlpha") {
        val out = ImagePointOps.extractChannel(pix(100, 200, 50, 77), 3)
        expect((intArrayOf(77, 77, 77, 255)).contentEquals(get(out))).toBeTrue()
        Verdict.Pass
    }

    suite.add("image-point-ops/extractChannelRejectsBadIndex") {
        expectThrown { ImagePointOps.extractChannel(pix(0, 0, 0), 4) }.toThrow()
        Verdict.Pass
    }

    suite.add("image-point-ops/brightnessPositiveSaturates") {
        val out = ImagePointOps.brightness(pix(250, 250, 250), 50)
        expect((intArrayOf(255, 255, 255, 255)).contentEquals(get(out))).toBeTrue()
        Verdict.Pass
    }

    suite.add("image-point-ops/brightnessNegativeSaturates") {
        val out = ImagePointOps.brightness(pix(10, 10, 10), -50)
        expect((intArrayOf(0, 0, 0, 255)).contentEquals(get(out))).toBeTrue()
        Verdict.Pass
    }

    suite.add("image-point-ops/contrastOneIsIdentity") {
        val out = ImagePointOps.contrast(pix(40, 80, 200), 1.0)
        expect((intArrayOf(40, 80, 200, 255)).contentEquals(get(out))).toBeTrue()
        Verdict.Pass
    }

    suite.add("image-point-ops/contrastZeroCollapsesToMidGrey") {
        val out = ImagePointOps.contrast(pix(0, 128, 255), 0.0)
        expect((intArrayOf(128, 128, 128, 255)).contentEquals(get(out))).toBeTrue()
        Verdict.Pass
    }

    suite.add("image-point-ops/gammaOneIsNearIdentity") {
        val out = ImagePointOps.gamma(pix(50, 100, 150), 1.0)
        val p = get(out)
        assertNear(p[0], 50); assertNear(p[1], 100); assertNear(p[2], 150)
        Verdict.Pass
    }

    suite.add("image-point-ops/gammaDarkensWithG2") {
        val p = get(ImagePointOps.gamma(pix(128, 128, 128), 2.0))
        expect(p[0] < 128).toBeTrue()
        Verdict.Pass
    }

    suite.add("image-point-ops/exposureZeroIsNearIdentity") {
        val out = ImagePointOps.exposure(pix(50, 100, 150), 0.0)
        val p = get(out)
        assertNear(p[0], 50); assertNear(p[1], 100); assertNear(p[2], 150)
        Verdict.Pass
    }

    suite.add("image-point-ops/exposurePositiveBrightens") {
        val p = get(ImagePointOps.exposure(pix(50, 50, 50), 1.0))
        expect(p[0] > 50).toBeTrue()
        Verdict.Pass
    }

    suite.add("image-point-ops/exposureNegativeDarkens") {
        val p = get(ImagePointOps.exposure(pix(200, 200, 200), -1.0))
        expect(p[0] < 200).toBeTrue()
        Verdict.Pass
    }

    suite.add("image-point-ops/greyscaleRec709PureWhite") {
        val p = get(ImagePointOps.greyscale(pix(255, 255, 255), ImagePointOps.GreyscaleMethod.REC709))
        assertNear(p[0], 255, 1); expect(p[1]).toBe(p[0]); expect(p[2]).toBe(p[1])
        Verdict.Pass
    }

    suite.add("image-point-ops/greyscaleBt601GivesEqualChannels") {
        val p = get(ImagePointOps.greyscale(pix(200, 100, 50), ImagePointOps.GreyscaleMethod.BT601))
        expect(p[1]).toBe(p[0]); expect(p[2]).toBe(p[1])
        Verdict.Pass
    }

    suite.add("image-point-ops/greyscaleAverageGivesEqualChannels") {
        val p = get(ImagePointOps.greyscale(pix(10, 20, 30), ImagePointOps.GreyscaleMethod.AVERAGE))
        expect(p[1]).toBe(p[0]); expect(p[2]).toBe(p[1])
        Verdict.Pass
    }

    suite.add("image-point-ops/sepiaShiftsTowardsBrown") {
        val p = get(ImagePointOps.sepia(pix(255, 255, 255)))
        // R > G > B is the sepia signature
        expect(p[0] >= p[1] && p[1] >= p[2]).toBeTrue()
        Verdict.Pass
    }

    suite.add("image-point-ops/identityColourMatrixIsIdentity") {
        val id = arrayOf(
            doubleArrayOf(1.0, 0.0, 0.0),
            doubleArrayOf(0.0, 1.0, 0.0),
            doubleArrayOf(0.0, 0.0, 1.0)
        )
        val p = get(ImagePointOps.colourMatrix(pix(50, 100, 150), id))
        assertNear(p[0], 50); assertNear(p[1], 100); assertNear(p[2], 150)
        Verdict.Pass
    }

    suite.add("image-point-ops/colourMatrixRejectsBadShape") {
        val bad = arrayOf(doubleArrayOf(1.0, 0.0))
        expectThrown { ImagePointOps.colourMatrix(pix(0, 0, 0), bad) }.toThrow()
        Verdict.Pass
    }

    suite.add("image-point-ops/saturateZeroGivesGrey") {
        val p = get(ImagePointOps.saturate(pix(200, 50, 50), 0.0))
        expect(p[1]).toBe(p[0]); expect(p[2]).toBe(p[1])
        Verdict.Pass
    }

    suite.add("image-point-ops/saturateOneIsNearIdentity") {
        val p = get(ImagePointOps.saturate(pix(100, 50, 20), 1.0))
        assertNear(p[0], 100); assertNear(p[1], 50); assertNear(p[2], 20)
        Verdict.Pass
    }

    suite.add("image-point-ops/hueRotate360IsNearIdentity") {
        val p = get(ImagePointOps.hueRotate(pix(200, 100, 50), 360.0))
        assertNear(p[0], 200); assertNear(p[1], 100); assertNear(p[2], 50)
        Verdict.Pass
    }

    suite.add("image-point-ops/hueRotate120PermutesPrimaries") {
        // red at 0° rotates to green at 120°
        val p = get(ImagePointOps.hueRotate(pix(255, 0, 0), 120.0))
        expect(p[1] > p[0] && p[1] > p[2]).toBeTrue()
        Verdict.Pass
    }

    suite.add("image-point-ops/srgbToLinearRoundTripApproximate") {
        val src = pix(128, 64, 200)
        val lin = ImagePointOps.srgbToLinearImage(src)
        val back = ImagePointOps.linearToSrgbImage(lin)
        val p = get(back)
        assertNear(p[0], 128, 3); assertNear(p[1], 64, 3); assertNear(p[2], 200, 3)
        Verdict.Pass
    }

    suite.add("image-point-ops/buildIdentityLutThenApplyIsNoOp") {
        val id = ImagePointOps.buildLut1dU8 { it }
        val out = ImagePointOps.applyLut1dU8(pix(10, 20, 30), id, id, id)
        val p = get(out)
        assertNear(p[0], 10, 1); assertNear(p[1], 20, 1); assertNear(p[2], 30, 1)
        Verdict.Pass
    }

    suite.add("image-point-ops/gammaLutProducesReasonableValues") {
        val lut = ImagePointOps.buildGammaLut(2.0)
        expect(lut[0].toInt() and 0xFF).toBe(0)
        expect(lut[255].toInt() and 0xFF).toBe(255)
        // gamma 2.0 darkens mids
        expect((lut[128].toInt() and 0xFF) < 128).toBeTrue()
        Verdict.Pass
    }

    suite.add("image-point-ops/applyLutRejectsShortLut") {
        expectThrown {
            ImagePointOps.applyLut1dU8(pix(0,0,0), ByteArray(10), ByteArray(256), ByteArray(256))
        }.toThrow()
        Verdict.Pass
    }

    suite.add("image-point-ops/operationsProduceSameShape") {
        val src = PixelContainer(3, 2)
        PixelOps.fillPixels(src, 10, 20, 30, 40)
        val out = ImagePointOps.invert(src)
        expect(out.width).toBe(src.width)
        expect(out.height).toBe(src.height)
        Verdict.Pass
    }

    suite.add("image-point-ops/operationsDoNotMutateSource") {
        val src = pix(10, 20, 30, 40)
        val before = src.data.copyOf()
        ImagePointOps.invert(src)
        ImagePointOps.gamma(src, 2.0)
        expect((before).contentEquals(src.data)).toBeTrue()
        Verdict.Pass
    }

    suite.add("image-point-ops/invertVsOriginalDiffers") {
        val src = pix(10, 20, 30)
        expect(get(ImagePointOps.invert(src)).toList()).not().toBe(get(src).toList())
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
