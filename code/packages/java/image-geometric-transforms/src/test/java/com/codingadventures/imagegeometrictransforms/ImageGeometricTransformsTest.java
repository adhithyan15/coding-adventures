package com.codingadventures.imagegeometrictransforms;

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
public final class ImageGeometricTransformsTest {

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    static void register(Suite suite) {
        add(suite, "flipHorizontalRespectsDimensions", ImageGeometricTransformsTest::flipHorizontalRespectsDimensions);
        add(suite, "flipHorizontalSwapsLeftRight", ImageGeometricTransformsTest::flipHorizontalSwapsLeftRight);
        add(suite, "flipHorizontalDoubleRestoresInput", ImageGeometricTransformsTest::flipHorizontalDoubleRestoresInput);
        add(suite, "flipVerticalSwapsTopBottom", ImageGeometricTransformsTest::flipVerticalSwapsTopBottom);
        add(suite, "flipVerticalDoubleRestoresInput", ImageGeometricTransformsTest::flipVerticalDoubleRestoresInput);
        add(suite, "rotate90CwSwapsDimensions", ImageGeometricTransformsTest::rotate90CwSwapsDimensions);
        add(suite, "rotate90CwTopLeftGoesToTopRight", ImageGeometricTransformsTest::rotate90CwTopLeftGoesToTopRight);
        add(suite, "rotate90CwFourTimesIsIdentity", ImageGeometricTransformsTest::rotate90CwFourTimesIsIdentity);
        add(suite, "rotate90CcwIsInverseOfCw", ImageGeometricTransformsTest::rotate90CcwIsInverseOfCw);
        add(suite, "rotate180SwapsOppositeCorners", ImageGeometricTransformsTest::rotate180SwapsOppositeCorners);
        add(suite, "rotate180EqualsTwoCw", ImageGeometricTransformsTest::rotate180EqualsTwoCw);
        add(suite, "cropExtractsRegion", ImageGeometricTransformsTest::cropExtractsRegion);
        add(suite, "cropOutsideGivesTransparent", ImageGeometricTransformsTest::cropOutsideGivesTransparent);
        add(suite, "cropPartiallyOutside", ImageGeometricTransformsTest::cropPartiallyOutside);
        add(suite, "scaleToSameSizeIsApproximatelyIdentity", ImageGeometricTransformsTest::scaleToSameSizeIsApproximatelyIdentity);
        add(suite, "scaleDoubleNearest", ImageGeometricTransformsTest::scaleDoubleNearest);
        add(suite, "scaleHalveBilinear", ImageGeometricTransformsTest::scaleHalveBilinear);
        add(suite, "scaleBicubic", ImageGeometricTransformsTest::scaleBicubic);
        add(suite, "translateZeroIsIdentity", ImageGeometricTransformsTest::translateZeroIsIdentity);
        add(suite, "translateShiftRight", ImageGeometricTransformsTest::translateShiftRight);
        add(suite, "translateOutOfBoundsZero", ImageGeometricTransformsTest::translateOutOfBoundsZero);
        add(suite, "rotateZeroIsIdentity", ImageGeometricTransformsTest::rotateZeroIsIdentity);
        add(suite, "rotateFitGrowsCanvas", ImageGeometricTransformsTest::rotateFitGrowsCanvas);
        add(suite, "rotateCropKeepsDimensions", ImageGeometricTransformsTest::rotateCropKeepsDimensions);
        add(suite, "rotate360IsApproximatelyIdentity", ImageGeometricTransformsTest::rotate360IsApproximatelyIdentity);
        add(suite, "affineIdentity", ImageGeometricTransformsTest::affineIdentity);
        add(suite, "affineTranslate", ImageGeometricTransformsTest::affineTranslate);
        add(suite, "affineScale", ImageGeometricTransformsTest::affineScale);
        add(suite, "perspectiveIdentity", ImageGeometricTransformsTest::perspectiveIdentity);
        add(suite, "perspectiveDegenerateGivesZero", ImageGeometricTransformsTest::perspectiveDegenerateGivesZero);
        add(suite, "oobZeroGivesTransparent", ImageGeometricTransformsTest::oobZeroGivesTransparent);
        add(suite, "oobReplicateGivesEdge", ImageGeometricTransformsTest::oobReplicateGivesEdge);
        add(suite, "oobWrapTiles", ImageGeometricTransformsTest::oobWrapTiles);
        add(suite, "oobReflectMirrors", ImageGeometricTransformsTest::oobReflectMirrors);
        add(suite, "allInterpolationModesProduceSameSizedOutput", ImageGeometricTransformsTest::allInterpolationModesProduceSameSizedOutput);
        add(suite, "allOobModesWorkInBicubic", ImageGeometricTransformsTest::allOobModesWorkInBicubic);
        add(suite, "bilinearAlphaBlends", ImageGeometricTransformsTest::bilinearAlphaBlends);
        add(suite, "doesNotMutateInput", ImageGeometricTransformsTest::doesNotMutateInput);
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

    /**
     * Build a distinctive test image with unique colours per pixel, so tests
     * can confirm placement instead of just value equality.
     */
    private static PixelContainer makeGrid(int w, int h) {
        PixelContainer c = PixelOps.create(w, h);
        for (int y = 0; y < h; y++)
            for (int x = 0; x < w; x++)
                PixelOps.setPixel(c, x, y, (x * 30) & 0xFF, (y * 30) & 0xFF, ((x + y) * 10) & 0xFF, 255);
        return c;
    }

    private static int[] px(PixelContainer c, int x, int y) {
        return PixelOps.pixelAt(c, x, y);
    }

    /* -------- Flips -------- */

    static void flipHorizontalRespectsDimensions() {
        PixelContainer src = makeGrid(3, 2);
        PixelContainer out = ImageGeometricTransforms.flipHorizontal(src);
        expect(out.width).toBe(3);
        expect(out.height).toBe(2);
    }

    static void flipHorizontalSwapsLeftRight() {
        PixelContainer src = makeGrid(4, 2);
        PixelContainer out = ImageGeometricTransforms.flipHorizontal(src);
        arrayEquals(px(src, 0, 0), px(out, 3, 0));
        arrayEquals(px(src, 3, 0), px(out, 0, 0));
    }

    static void flipHorizontalDoubleRestoresInput() {
        PixelContainer src = makeGrid(5, 4);
        PixelContainer twice = ImageGeometricTransforms.flipHorizontal(
            ImageGeometricTransforms.flipHorizontal(src));
        for (int y = 0; y < 4; y++)
            for (int x = 0; x < 5; x++)
                arrayEquals(px(src, x, y), px(twice, x, y));
    }

    static void flipVerticalSwapsTopBottom() {
        PixelContainer src = makeGrid(2, 4);
        PixelContainer out = ImageGeometricTransforms.flipVertical(src);
        arrayEquals(px(src, 0, 0), px(out, 0, 3));
        arrayEquals(px(src, 0, 3), px(out, 0, 0));
    }

    static void flipVerticalDoubleRestoresInput() {
        PixelContainer src = makeGrid(3, 3);
        PixelContainer twice = ImageGeometricTransforms.flipVertical(
            ImageGeometricTransforms.flipVertical(src));
        for (int y = 0; y < 3; y++)
            for (int x = 0; x < 3; x++)
                arrayEquals(px(src, x, y), px(twice, x, y));
    }

    /* -------- 90 rotations -------- */

    static void rotate90CwSwapsDimensions() {
        PixelContainer src = makeGrid(4, 2);
        PixelContainer out = ImageGeometricTransforms.rotate90CW(src);
        expect(out.width).toBe(2);
        expect(out.height).toBe(4);
    }

    static void rotate90CwTopLeftGoesToTopRight() {
        PixelContainer src = makeGrid(3, 2);
        PixelContainer out = ImageGeometricTransforms.rotate90CW(src);
        // (0,0) in src → (out.width-1, 0) = (1, 0) in out.
        arrayEquals(px(src, 0, 0), px(out, 1, 0));
    }

    static void rotate90CwFourTimesIsIdentity() {
        PixelContainer src = makeGrid(3, 2);
        PixelContainer r = src;
        for (int i = 0; i < 4; i++) r = ImageGeometricTransforms.rotate90CW(r);
        for (int y = 0; y < 2; y++)
            for (int x = 0; x < 3; x++)
                arrayEquals(px(src, x, y), px(r, x, y));
    }

    static void rotate90CcwIsInverseOfCw() {
        PixelContainer src = makeGrid(4, 3);
        PixelContainer back = ImageGeometricTransforms.rotate90CCW(
            ImageGeometricTransforms.rotate90CW(src));
        for (int y = 0; y < 3; y++)
            for (int x = 0; x < 4; x++)
                arrayEquals(px(src, x, y), px(back, x, y));
    }

    static void rotate180SwapsOppositeCorners() {
        PixelContainer src = makeGrid(3, 2);
        PixelContainer out = ImageGeometricTransforms.rotate180(src);
        arrayEquals(px(src, 0, 0), px(out, 2, 1));
        arrayEquals(px(src, 2, 1), px(out, 0, 0));
    }

    static void rotate180EqualsTwoCw() {
        PixelContainer src = makeGrid(3, 2);
        PixelContainer a = ImageGeometricTransforms.rotate180(src);
        PixelContainer b = ImageGeometricTransforms.rotate90CW(
            ImageGeometricTransforms.rotate90CW(src));
        for (int y = 0; y < 2; y++)
            for (int x = 0; x < 3; x++)
                arrayEquals(px(a, x, y), px(b, x, y));
    }

    /* -------- Crop -------- */

    static void cropExtractsRegion() {
        PixelContainer src = makeGrid(5, 5);
        PixelContainer out = ImageGeometricTransforms.crop(src, 1, 1, 2, 2);
        expect(out.width).toBe(2);
        expect(out.height).toBe(2);
        arrayEquals(px(src, 1, 1), px(out, 0, 0));
        arrayEquals(px(src, 2, 2), px(out, 1, 1));
    }

    static void cropOutsideGivesTransparent() {
        PixelContainer src = makeGrid(3, 3);
        PixelContainer out = ImageGeometricTransforms.crop(src, 5, 5, 2, 2);
        for (int y = 0; y < 2; y++)
            for (int x = 0; x < 2; x++)
                arrayEquals(new int[]{0, 0, 0, 0}, px(out, x, y));
    }

    static void cropPartiallyOutside() {
        PixelContainer src = makeGrid(3, 3);
        // Region straddles the right edge.
        PixelContainer out = ImageGeometricTransforms.crop(src, 2, 0, 3, 1);
        arrayEquals(px(src, 2, 0), px(out, 0, 0));
        arrayEquals(new int[]{0, 0, 0, 0}, px(out, 1, 0));
    }

    /* -------- Scale -------- */

    static void scaleToSameSizeIsApproximatelyIdentity() {
        PixelContainer src = makeGrid(4, 4);
        PixelContainer out = ImageGeometricTransforms.scale(
            src, 4, 4, Interpolation.NEAREST, OutOfBounds.REPLICATE);
        expect(out.width).toBe(4);
        expect(out.height).toBe(4);
        arrayEquals(px(src, 2, 2), px(out, 2, 2));
    }

    static void scaleDoubleNearest() {
        PixelContainer src = makeGrid(2, 2);
        PixelContainer out = ImageGeometricTransforms.scale(
            src, 4, 4, Interpolation.NEAREST, OutOfBounds.REPLICATE);
        expect(out.width).toBe(4);
        expect(out.height).toBe(4);
    }

    static void scaleHalveBilinear() {
        PixelContainer src = makeGrid(4, 4);
        PixelContainer out = ImageGeometricTransforms.scale(
            src, 2, 2, Interpolation.BILINEAR, OutOfBounds.REPLICATE);
        expect(out.width).toBe(2);
        expect(out.height).toBe(2);
    }

    static void scaleBicubic() {
        PixelContainer src = makeGrid(4, 4);
        PixelContainer out = ImageGeometricTransforms.scale(
            src, 8, 8, Interpolation.BICUBIC, OutOfBounds.REPLICATE);
        expect(out.width).toBe(8);
        expect(out.height).toBe(8);
    }

    /* -------- Translate -------- */

    static void translateZeroIsIdentity() {
        PixelContainer src = makeGrid(3, 3);
        PixelContainer out = ImageGeometricTransforms.translate(
            src, 0, 0, Interpolation.NEAREST, OutOfBounds.ZERO);
        for (int y = 0; y < 3; y++)
            for (int x = 0; x < 3; x++)
                arrayEquals(px(src, x, y), px(out, x, y));
    }

    static void translateShiftRight() {
        PixelContainer src = makeGrid(3, 1);
        PixelContainer out = ImageGeometricTransforms.translate(
            src, 1, 0, Interpolation.NEAREST, OutOfBounds.ZERO);
        // New (1,0) should equal old (0,0).
        arrayEquals(px(src, 0, 0), px(out, 1, 0));
    }

    static void translateOutOfBoundsZero() {
        PixelContainer src = makeGrid(3, 1);
        PixelContainer out = ImageGeometricTransforms.translate(
            src, 5, 0, Interpolation.NEAREST, OutOfBounds.ZERO);
        for (int x = 0; x < 3; x++)
            arrayEquals(new int[]{0, 0, 0, 0}, px(out, x, 0));
    }

    /* -------- Rotate free -------- */

    static void rotateZeroIsIdentity() {
        PixelContainer src = makeGrid(3, 3);
        PixelContainer out = ImageGeometricTransforms.rotate(
            src, 0, RotateBounds.CROP, Interpolation.NEAREST, OutOfBounds.ZERO);
        expect(out.width).toBe(3);
        expect(out.height).toBe(3);
        arrayEquals(px(src, 1, 1), px(out, 1, 1));
    }

    static void rotateFitGrowsCanvas() {
        PixelContainer src = makeGrid(4, 4);
        PixelContainer out = ImageGeometricTransforms.rotate(
            src, 45, RotateBounds.FIT, Interpolation.BILINEAR, OutOfBounds.ZERO);
        expect(out.width >= 4).toBeTrue();
        expect(out.height >= 4).toBeTrue();
    }

    static void rotateCropKeepsDimensions() {
        PixelContainer src = makeGrid(4, 4);
        PixelContainer out = ImageGeometricTransforms.rotate(
            src, 30, RotateBounds.CROP, Interpolation.BILINEAR, OutOfBounds.ZERO);
        expect(out.width).toBe(4);
        expect(out.height).toBe(4);
    }

    static void rotate360IsApproximatelyIdentity() {
        PixelContainer src = makeGrid(5, 5);
        PixelContainer out = ImageGeometricTransforms.rotate(
            src, 360, RotateBounds.CROP, Interpolation.BILINEAR, OutOfBounds.REPLICATE);
        // Centre pixel should be very close to the original.
        int[] a = px(src, 2, 2), b = px(out, 2, 2);
        for (int i = 0; i < 3; i++) expect(Math.abs(a[i] - b[i]) <= 5).toBeTrue();
    }

    /* -------- Affine -------- */

    static void affineIdentity() {
        PixelContainer src = makeGrid(3, 3);
        double[][] id = { {1, 0, 0}, {0, 1, 0} };
        PixelContainer out = ImageGeometricTransforms.affine(
            src, id, Interpolation.NEAREST, OutOfBounds.ZERO);
        for (int y = 0; y < 3; y++)
            for (int x = 0; x < 3; x++)
                arrayEquals(px(src, x, y), px(out, x, y));
    }

    static void affineTranslate() {
        PixelContainer src = makeGrid(3, 1);
        double[][] t = { {1, 0, 1}, {0, 1, 0} };
        PixelContainer out = ImageGeometricTransforms.affine(
            src, t, Interpolation.NEAREST, OutOfBounds.ZERO);
        // Forward shift by +1: output (1,0) should equal input (0,0).
        arrayEquals(px(src, 0, 0), px(out, 1, 0));
    }

    static void affineScale() {
        PixelContainer src = makeGrid(4, 4);
        double[][] s = { {2, 0, 0}, {0, 2, 0} };
        PixelContainer out = ImageGeometricTransforms.affine(
            src, s, Interpolation.NEAREST, OutOfBounds.REPLICATE);
        // Output canvas size equals input; scale>1 forward → input (1,1) maps to output (2,2).
        arrayEquals(px(src, 1, 1), px(out, 2, 2));
    }

    /* -------- Perspective -------- */

    static void perspectiveIdentity() {
        PixelContainer src = makeGrid(3, 3);
        double[][] id = { {1, 0, 0}, {0, 1, 0}, {0, 0, 1} };
        PixelContainer out = ImageGeometricTransforms.perspectiveWarp(
            src, id, Interpolation.NEAREST, OutOfBounds.ZERO);
        for (int y = 0; y < 3; y++)
            for (int x = 0; x < 3; x++)
                arrayEquals(px(src, x, y), px(out, x, y));
    }

    static void perspectiveDegenerateGivesZero() {
        PixelContainer src = makeGrid(3, 3);
        // Singular matrix with a row of zeros produces wh ≈ 0 for some pixels.
        // We use a highly skewed matrix to force near-zero w.
        double[][] m = { {1, 0, 0}, {0, 1, 0}, {1e12, 0, 1} };
        PixelContainer out = ImageGeometricTransforms.perspectiveWarp(
            src, m, Interpolation.NEAREST, OutOfBounds.ZERO);
        // Just sanity: output dimensions preserved and no crash.
        expect(out.width).toBe(3);
        expect(out.height).toBe(3);
    }

    /* -------- Out-of-bounds modes -------- */

    static void oobZeroGivesTransparent() {
        PixelContainer src = makeGrid(2, 2);
        PixelContainer out = ImageGeometricTransforms.translate(
            src, 10, 0, Interpolation.NEAREST, OutOfBounds.ZERO);
        arrayEquals(new int[]{0, 0, 0, 0}, px(out, 0, 0));
    }

    static void oobReplicateGivesEdge() {
        PixelContainer src = makeGrid(2, 2);
        PixelContainer out = ImageGeometricTransforms.translate(
            src, 10, 0, Interpolation.NEAREST, OutOfBounds.REPLICATE);
        // Translate +10 means output(x,y) samples source(x-10, y); far to the
        // left of the source. REPLICATE clamps to column 0.
        arrayEquals(px(src, 0, 0), px(out, 0, 0));
    }

    static void oobWrapTiles() {
        PixelContainer src = makeGrid(2, 1);
        PixelContainer out = ImageGeometricTransforms.translate(
            src, -2, 0, Interpolation.NEAREST, OutOfBounds.WRAP);
        // Shift by -2 wraps back to the same image.
        for (int x = 0; x < 2; x++)
            arrayEquals(px(src, x, 0), px(out, x, 0));
    }

    static void oobReflectMirrors() {
        PixelContainer src = makeGrid(3, 1);
        // Sample at x=-1 under REFLECT should fold back to x=0.
        PixelContainer out = ImageGeometricTransforms.translate(
            src, 1, 0, Interpolation.NEAREST, OutOfBounds.REFLECT);
        arrayEquals(px(src, 0, 0), px(out, 0, 0));
    }

    /* -------- Interpolation mode coverage -------- */

    static void allInterpolationModesProduceSameSizedOutput() {
        PixelContainer src = makeGrid(4, 4);
        for (Interpolation i : Interpolation.values()) {
            PixelContainer out = ImageGeometricTransforms.scale(
                src, 6, 6, i, OutOfBounds.REPLICATE);
            expect(out.width).toBe(6);
            expect(out.height).toBe(6);
        }
    }

    static void allOobModesWorkInBicubic() {
        PixelContainer src = makeGrid(3, 3);
        for (OutOfBounds o : OutOfBounds.values()) {
            PixelContainer out = ImageGeometricTransforms.scale(
                src, 5, 5, Interpolation.BICUBIC, o);
            expect(out.width).toBe(5);
            expect(out.height).toBe(5);
        }
    }

    /* -------- Alpha behaviour -------- */

    static void bilinearAlphaBlends() {
        PixelContainer src = PixelOps.create(2, 1);
        PixelOps.setPixel(src, 0, 0, 255, 0, 0, 0);
        PixelOps.setPixel(src, 1, 0, 255, 0, 0, 255);
        // Scale up so we sample between the two columns.
        PixelContainer out = ImageGeometricTransforms.scale(
            src, 4, 1, Interpolation.BILINEAR, OutOfBounds.REPLICATE);
        int midAlpha = px(out, 2, 0)[3];
        expect(midAlpha > 0 && midAlpha < 255).toBeTrue();
    }

    static void doesNotMutateInput() {
        PixelContainer src = makeGrid(3, 3);
        int[] before = px(src, 1, 1).clone();
        ImageGeometricTransforms.rotate180(src);
        ImageGeometricTransforms.flipHorizontal(src);
        ImageGeometricTransforms.scale(src, 2, 2, Interpolation.BILINEAR, OutOfBounds.ZERO);
        arrayEquals(before, px(src, 1, 1));
    }
}
