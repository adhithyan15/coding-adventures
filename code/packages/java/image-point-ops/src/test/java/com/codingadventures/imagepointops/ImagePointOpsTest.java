package com.codingadventures.imagepointops;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

import com.codingadventures.pixelcontainer.PixelContainer;
import com.codingadventures.pixelcontainer.PixelOps;

/**
 * Cases run on test-bootstrap's L0 runner (no JUnit).
 */
public final class ImagePointOpsTest {

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    static void register(Suite suite) {
        add(suite, "invertBasic", ImagePointOpsTest::invertBasic);
        add(suite, "invertExtremes", ImagePointOpsTest::invertExtremes);
        add(suite, "invertPreservesDimensions", ImagePointOpsTest::invertPreservesDimensions);
        add(suite, "thresholdBelow", ImagePointOpsTest::thresholdBelow);
        add(suite, "thresholdAbove", ImagePointOpsTest::thresholdAbove);
        add(suite, "thresholdLuminanceIsPerceptual", ImagePointOpsTest::thresholdLuminanceIsPerceptual);
        add(suite, "thresholdLuminanceBlueFails", ImagePointOpsTest::thresholdLuminanceBlueFails);
        add(suite, "posterizeTwoLevels", ImagePointOpsTest::posterizeTwoLevels);
        add(suite, "posterizeIdentityAt256Levels", ImagePointOpsTest::posterizeIdentityAt256Levels);
        add(suite, "posterizeMinimumLevels", ImagePointOpsTest::posterizeMinimumLevels);
        add(suite, "swapRgbBgr", ImagePointOpsTest::swapRgbBgr);
        add(suite, "extractChannelRed", ImagePointOpsTest::extractChannelRed);
        add(suite, "extractChannelGreen", ImagePointOpsTest::extractChannelGreen);
        add(suite, "extractChannelBlue", ImagePointOpsTest::extractChannelBlue);
        add(suite, "extractChannelAlpha", ImagePointOpsTest::extractChannelAlpha);
        add(suite, "extractChannelInvalidReturnsZero", ImagePointOpsTest::extractChannelInvalidReturnsZero);
        add(suite, "brightnessPositiveClamps", ImagePointOpsTest::brightnessPositiveClamps);
        add(suite, "brightnessNegativeClamps", ImagePointOpsTest::brightnessNegativeClamps);
        add(suite, "contrastIdentityAtZero", ImagePointOpsTest::contrastIdentityAtZero);
        add(suite, "contrastIncreaseStretchesAwayFrom128", ImagePointOpsTest::contrastIncreaseStretchesAwayFrom128);
        add(suite, "gammaIdentity", ImagePointOpsTest::gammaIdentity);
        add(suite, "gammaDarkenMidtones", ImagePointOpsTest::gammaDarkenMidtones);
        add(suite, "exposureZeroIsIdentity", ImagePointOpsTest::exposureZeroIsIdentity);
        add(suite, "exposurePositiveBrightens", ImagePointOpsTest::exposurePositiveBrightens);
        add(suite, "exposurePositiveClamps", ImagePointOpsTest::exposurePositiveClamps);
        add(suite, "greyscaleRec709", ImagePointOpsTest::greyscaleRec709);
        add(suite, "greyscaleBt601DifferentFromRec709", ImagePointOpsTest::greyscaleBt601DifferentFromRec709);
        add(suite, "greyscaleAverage", ImagePointOpsTest::greyscaleAverage);
        add(suite, "sepiaWhiteBecomesWarm", ImagePointOpsTest::sepiaWhiteBecomesWarm);
        add(suite, "colourMatrixIdentity", ImagePointOpsTest::colourMatrixIdentity);
        add(suite, "saturateZeroGivesGrey", ImagePointOpsTest::saturateZeroGivesGrey);
        add(suite, "saturateIdentityAtOne", ImagePointOpsTest::saturateIdentityAtOne);
        add(suite, "hueRotate360IsIdentity", ImagePointOpsTest::hueRotate360IsIdentity);
        add(suite, "hueRotate180InvertsHue", ImagePointOpsTest::hueRotate180InvertsHue);
        add(suite, "hueRotateNegative", ImagePointOpsTest::hueRotateNegative);
        add(suite, "hueRotateGreyscaleUnchanged", ImagePointOpsTest::hueRotateGreyscaleUnchanged);
        add(suite, "srgbToLinearRoundTripApproximate", ImagePointOpsTest::srgbToLinearRoundTripApproximate);
        add(suite, "applyLut1dU8Identity", ImagePointOpsTest::applyLut1dU8Identity);
        add(suite, "applyLut1dU8Inverts", ImagePointOpsTest::applyLut1dU8Inverts);
        add(suite, "buildLut1dU8Monotone", ImagePointOpsTest::buildLut1dU8Monotone);
        add(suite, "buildGammaLutIsDecreasing", ImagePointOpsTest::buildGammaLutIsDecreasing);
        add(suite, "appliesToEveryPixel", ImagePointOpsTest::appliesToEveryPixel);
        add(suite, "doesNotMutateInput", ImagePointOpsTest::doesNotMutateInput);
    }

    private static void add(Suite suite, String id, Expect.ThrowingRunnable body) {
        suite.add(id, ctx -> {
            try {
                body.run();
                return Verdict.PASS;
            } catch (BootstrapAssertionError e) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
            } catch (Throwable t) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "unexpected " + t);
            }
        });
    }

    /**
     * Element-wise array comparison (any array type, nested arrays included).
     * The bootstrap's deep equality covers byte[] only, so the arrays are
     * compared through their exact textual form; Double.toString round-trips,
     * so distinct values (including -0.0 and +0.0) stay distinct.
     */
    private static void arrayEquals(Object expected, Object actual) {
        expect(java.util.Arrays.deepToString(new Object[] {actual}))
            .toBe(java.util.Arrays.deepToString(new Object[] {expected}));
    }

    /** Helper: a single-pixel container for tight checks. */
    private static PixelContainer single(int r, int g, int b, int a) {
        PixelContainer c = PixelOps.create(1, 1);
        PixelOps.setPixel(c, 0, 0, r, g, b, a);
        return c;
    }

    private static int[] px(PixelContainer c, int x, int y) {
        return PixelOps.pixelAt(c, x, y);
    }

    /* ---------------- u8-domain ---------------- */

    static void invertBasic() {
        PixelContainer out = ImagePointOps.invert(single(10, 20, 30, 128));
        arrayEquals(new int[]{245, 235, 225, 128}, px(out, 0, 0));
    }

    static void invertExtremes() {
        PixelContainer out = ImagePointOps.invert(single(0, 255, 128, 255));
        arrayEquals(new int[]{255, 0, 127, 255}, px(out, 0, 0));
    }

    static void invertPreservesDimensions() {
        PixelContainer src = PixelOps.create(4, 3);
        PixelContainer out = ImagePointOps.invert(src);
        expect(out.width).toBe(4);
        expect(out.height).toBe(3);
    }

    static void thresholdBelow() {
        PixelContainer out = ImagePointOps.threshold(single(50, 50, 50, 255), 128);
        arrayEquals(new int[]{0, 0, 0, 255}, px(out, 0, 0));
    }

    static void thresholdAbove() {
        PixelContainer out = ImagePointOps.threshold(single(200, 200, 200, 255), 128);
        arrayEquals(new int[]{255, 255, 255, 255}, px(out, 0, 0));
    }

    static void thresholdLuminanceIsPerceptual() {
        // Pure green is brighter perceptually (Y=0.7152*255≈182) than mean-equivalent.
        PixelContainer out = ImagePointOps.thresholdLuminance(single(0, 255, 0, 255), 150);
        arrayEquals(new int[]{255, 255, 255, 255}, px(out, 0, 0));
    }

    static void thresholdLuminanceBlueFails() {
        // Pure blue has very low luminance (Y=0.0722*255≈18).
        PixelContainer out = ImagePointOps.thresholdLuminance(single(0, 0, 255, 255), 50);
        arrayEquals(new int[]{0, 0, 0, 255}, px(out, 0, 0));
    }

    static void posterizeTwoLevels() {
        PixelContainer out = ImagePointOps.posterize(single(100, 200, 10, 255), 2);
        // step = 255, so each channel rounds to 0 or 255
        int[] p = px(out, 0, 0);
        for (int i = 0; i < 3; i++) expect(p[i] == 0 || p[i] == 255).toBeTrue();
    }

    static void posterizeIdentityAt256Levels() {
        PixelContainer out = ImagePointOps.posterize(single(42, 142, 242, 255), 256);
        arrayEquals(new int[]{42, 142, 242, 255}, px(out, 0, 0));
    }

    static void posterizeMinimumLevels() {
        // levels < 2 should clamp to 2.
        PixelContainer out = ImagePointOps.posterize(single(100, 200, 10, 255), 1);
        int[] p = px(out, 0, 0);
        for (int i = 0; i < 3; i++) expect(p[i] == 0 || p[i] == 255).toBeTrue();
    }

    static void swapRgbBgr() {
        PixelContainer out = ImagePointOps.swapRgbBgr(single(1, 2, 3, 4));
        arrayEquals(new int[]{3, 2, 1, 4}, px(out, 0, 0));
    }

    static void extractChannelRed() {
        PixelContainer out = ImagePointOps.extractChannel(single(10, 20, 30, 40), 0);
        arrayEquals(new int[]{10, 10, 10, 255}, px(out, 0, 0));
    }

    static void extractChannelGreen() {
        PixelContainer out = ImagePointOps.extractChannel(single(10, 20, 30, 40), 1);
        arrayEquals(new int[]{20, 20, 20, 255}, px(out, 0, 0));
    }

    static void extractChannelBlue() {
        PixelContainer out = ImagePointOps.extractChannel(single(10, 20, 30, 40), 2);
        arrayEquals(new int[]{30, 30, 30, 255}, px(out, 0, 0));
    }

    static void extractChannelAlpha() {
        PixelContainer out = ImagePointOps.extractChannel(single(10, 20, 30, 40), 3);
        arrayEquals(new int[]{40, 40, 40, 255}, px(out, 0, 0));
    }

    static void extractChannelInvalidReturnsZero() {
        PixelContainer out = ImagePointOps.extractChannel(single(10, 20, 30, 40), 9);
        arrayEquals(new int[]{0, 0, 0, 255}, px(out, 0, 0));
    }

    static void brightnessPositiveClamps() {
        PixelContainer out = ImagePointOps.brightness(single(200, 100, 50, 255), 100);
        arrayEquals(new int[]{255, 200, 150, 255}, px(out, 0, 0));
    }

    static void brightnessNegativeClamps() {
        PixelContainer out = ImagePointOps.brightness(single(200, 100, 50, 255), -100);
        arrayEquals(new int[]{100, 0, 0, 255}, px(out, 0, 0));
    }

    /* ---------------- linear-light ---------------- */

    static void contrastIdentityAtZero() {
        PixelContainer out = ImagePointOps.contrast(single(100, 128, 200, 255), 0);
        int[] p = px(out, 0, 0);
        // f=1 so output equals input for each channel.
        expect(p[0]).toBe(100);
        expect(p[1]).toBe(128);
        expect(p[2]).toBe(200);
    }

    static void contrastIncreaseStretchesAwayFrom128() {
        PixelContainer out = ImagePointOps.contrast(single(100, 128, 200, 255), 100);
        int[] p = px(out, 0, 0);
        expect(p[0] < 100).toBeTrue();   // darks get darker
        expect(p[1]).toBe(128);  // midpoint unchanged
        expect(p[2] > 200).toBeTrue();   // brights get brighter
    }

    static void gammaIdentity() {
        PixelContainer out = ImagePointOps.gamma(single(100, 150, 200, 255), 1.0);
        int[] p = px(out, 0, 0);
        for (int i = 0; i < 3; i++) expect(Math.abs(p[i] - new int[]{100,150,200,255}[i]) <= 1).toBeTrue();
    }

    static void gammaDarkenMidtones() {
        PixelContainer out = ImagePointOps.gamma(single(128, 128, 128, 255), 2.0);
        // g>1 in linear space darkens midtones.
        expect(px(out, 0, 0)[0] < 128).toBeTrue();
    }

    static void exposureZeroIsIdentity() {
        PixelContainer out = ImagePointOps.exposure(single(100, 150, 200, 255), 0);
        int[] p = px(out, 0, 0);
        for (int i = 0; i < 3; i++) expect(Math.abs(p[i] - new int[]{100,150,200,255}[i]) <= 1).toBeTrue();
    }

    static void exposurePositiveBrightens() {
        PixelContainer out = ImagePointOps.exposure(single(50, 50, 50, 255), 1.0);
        expect(px(out, 0, 0)[0] > 50).toBeTrue();
    }

    static void exposurePositiveClamps() {
        PixelContainer out = ImagePointOps.exposure(single(200, 200, 200, 255), 5.0);
        arrayEquals(new int[]{255, 255, 255, 255}, px(out, 0, 0));
    }

    static void greyscaleRec709() {
        // Pure red: Y = 0.2126, encoded back ~ small value.
        PixelContainer out = ImagePointOps.greyscale(single(255, 0, 0, 255), GreyscaleMethod.REC709);
        int[] p = px(out, 0, 0);
        expect(p[1]).toBe(p[0]);
        expect(p[2]).toBe(p[1]);
        expect(p[0] > 50 && p[0] < 170).toBeTrue();
    }

    static void greyscaleBt601DifferentFromRec709() {
        PixelContainer r1 = ImagePointOps.greyscale(single(255, 0, 0, 255), GreyscaleMethod.REC709);
        PixelContainer r2 = ImagePointOps.greyscale(single(255, 0, 0, 255), GreyscaleMethod.BT601);
        expect(px(r2, 0, 0)[0]).not().toBe(px(r1, 0, 0)[0]);
    }

    static void greyscaleAverage() {
        PixelContainer out = ImagePointOps.greyscale(single(255, 255, 255, 255), GreyscaleMethod.AVERAGE);
        expect(px(out, 0, 0)[0]).toBe(255);
    }

    static void sepiaWhiteBecomesWarm() {
        PixelContainer out = ImagePointOps.sepia(single(255, 255, 255, 255));
        int[] p = px(out, 0, 0);
        // sepia matrix rows sum: r=1.351, g=1.203, b=0.937 → R clamps, G clamps, B doesn't.
        expect(p[0]).toBe(255);
        expect(p[1]).toBe(255);
        expect(p[2] < 255).toBeTrue();
    }

    static void colourMatrixIdentity() {
        double[][] id = { {1,0,0}, {0,1,0}, {0,0,1} };
        PixelContainer out = ImagePointOps.colourMatrix(single(100, 150, 200, 255), id);
        int[] p = px(out, 0, 0);
        for (int i = 0; i < 3; i++) expect(Math.abs(p[i] - new int[]{100,150,200,255}[i]) <= 1).toBeTrue();
    }

    static void saturateZeroGivesGrey() {
        PixelContainer out = ImagePointOps.saturate(single(200, 50, 10, 255), 0.0);
        int[] p = px(out, 0, 0);
        expect(p[1]).toBe(p[0]);
        expect(p[2]).toBe(p[1]);
    }

    static void saturateIdentityAtOne() {
        PixelContainer out = ImagePointOps.saturate(single(100, 150, 200, 255), 1.0);
        int[] p = px(out, 0, 0);
        for (int i = 0; i < 3; i++) expect(Math.abs(p[i] - new int[]{100,150,200,255}[i]) <= 1).toBeTrue();
    }

    static void hueRotate360IsIdentity() {
        PixelContainer out = ImagePointOps.hueRotate(single(200, 50, 10, 255), 360);
        int[] p = px(out, 0, 0);
        for (int i = 0; i < 3; i++) expect(Math.abs(p[i] - new int[]{200,50,10,255}[i]) <= 2).toBeTrue();
    }

    static void hueRotate180InvertsHue() {
        // Red rotated 180 → cyan-ish.
        PixelContainer out = ImagePointOps.hueRotate(single(255, 0, 0, 255), 180);
        int[] p = px(out, 0, 0);
        expect(p[0] < p[1] || p[0] < p[2]).toBeTrue();
    }

    static void hueRotateNegative() {
        // -120 should wrap to 240 and produce same result as +240.
        PixelContainer a = ImagePointOps.hueRotate(single(255, 0, 0, 255), -120);
        PixelContainer b = ImagePointOps.hueRotate(single(255, 0, 0, 255), 240);
        int[] pa = px(a, 0, 0), pb = px(b, 0, 0);
        for (int i = 0; i < 3; i++) expect(Math.abs(pa[i] - pb[i]) <= 2).toBeTrue();
    }

    static void hueRotateGreyscaleUnchanged() {
        // Saturation 0 → hue rotation should not change the colour.
        PixelContainer out = ImagePointOps.hueRotate(single(128, 128, 128, 255), 90);
        int[] p = px(out, 0, 0);
        expect(p[1]).toBe(p[0]);
        expect(p[2]).toBe(p[1]);
    }

    /* ---------------- whole-image sRGB ↔ linear ---------------- */

    static void srgbToLinearRoundTripApproximate() {
        PixelContainer src = single(100, 150, 200, 255);
        PixelContainer lin = ImagePointOps.srgbToLinearImage(src);
        PixelContainer back = ImagePointOps.linearToSrgbImage(lin);
        int[] p = px(back, 0, 0);
        // Quantisation through 8-bit midtones loses a little precision.
        for (int i = 0; i < 3; i++) expect(Math.abs(p[i] - new int[]{100,150,200,255}[i]) <= 3).toBeTrue();
    }

    /* ---------------- LUTs ---------------- */

    static void applyLut1dU8Identity() {
        byte[] lut = new byte[256];
        for (int i = 0; i < 256; i++) lut[i] = (byte) i;
        PixelContainer out = ImagePointOps.applyLut1dU8(single(10, 20, 30, 40), lut, lut, lut);
        arrayEquals(new int[]{10, 20, 30, 40}, px(out, 0, 0));
    }

    static void applyLut1dU8Inverts() {
        byte[] lut = new byte[256];
        for (int i = 0; i < 256; i++) lut[i] = (byte) (255 - i);
        PixelContainer out = ImagePointOps.applyLut1dU8(single(10, 20, 30, 40), lut, lut, lut);
        arrayEquals(new int[]{245, 235, 225, 40}, px(out, 0, 0));
    }

    static void buildLut1dU8Monotone() {
        byte[] lut = ImagePointOps.buildLut1dU8(x -> x); // identity in linear
        // Identity through decode/encode should approximately round-trip.
        for (int i = 0; i < 256; i++) {
            int v = lut[i] & 0xFF;
            expect(Math.abs(v - i) <= 1).toBeTrue();
        }
    }

    static void buildGammaLutIsDecreasing() {
        byte[] lut = ImagePointOps.buildGammaLut(2.0);
        // Gamma 2.0 in linear darkens, so LUT values should mostly be below input.
        int below = 0;
        for (int i = 1; i < 256; i++) if ((lut[i] & 0xFF) <= i) below++;
        expect(below > 200).toBeTrue();
    }

    /* ---------------- multi-pixel correctness ---------------- */

    static void appliesToEveryPixel() {
        PixelContainer src = PixelOps.create(3, 2);
        for (int y = 0; y < 2; y++)
            for (int x = 0; x < 3; x++)
                PixelOps.setPixel(src, x, y, 10, 20, 30, 255);
        PixelContainer out = ImagePointOps.invert(src);
        for (int y = 0; y < 2; y++)
            for (int x = 0; x < 3; x++)
                arrayEquals(new int[]{245, 235, 225, 255}, px(out, x, y));
    }

    static void doesNotMutateInput() {
        PixelContainer src = single(10, 20, 30, 40);
        ImagePointOps.invert(src);
        arrayEquals(new int[]{10, 20, 30, 40}, px(src, 0, 0));
    }
}
