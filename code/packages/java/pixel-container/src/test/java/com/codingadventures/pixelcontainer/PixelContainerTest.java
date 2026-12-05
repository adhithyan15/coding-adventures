package com.codingadventures.pixelcontainer;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.List;

/**
 * Tests cover container construction, the full read/write surface, edge
 * cases (out-of-bounds, zero-size, large values), and the {@link ImageCodec}
 * interface contract via a stub implementation.
 */
final class PixelContainerTest {

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    static void register(Suite suite) {
        addCheck(suite, "pixelContainer/constructorZeroesData", PixelContainerTest::constructorZeroesData);
        addCheck(suite, "pixelContainer/constructorWithDataWrapsArray", PixelContainerTest::constructorWithDataWrapsArray);
        addCheck(suite, "pixelContainer/factoryCreatesTransparentBlack", PixelContainerTest::factoryCreatesTransparentBlack);
        addCheck(suite, "pixelContainer/setPixelThenReadRoundTrip", PixelContainerTest::setPixelThenReadRoundTrip);
        addCheck(suite, "pixelContainer/setPixelMasksChannelValues", PixelContainerTest::setPixelMasksChannelValues);
        addCheck(suite, "pixelContainer/setPixelHandlesFullUnsignedRange", PixelContainerTest::setPixelHandlesFullUnsignedRange);
        addCheck(suite, "pixelContainer/pixelAtOutOfBoundsNegativeX", PixelContainerTest::pixelAtOutOfBoundsNegativeX);
        addCheck(suite, "pixelContainer/pixelAtOutOfBoundsNegativeY", PixelContainerTest::pixelAtOutOfBoundsNegativeY);
        addCheck(suite, "pixelContainer/pixelAtOutOfBoundsXTooLarge", PixelContainerTest::pixelAtOutOfBoundsXTooLarge);
        addCheck(suite, "pixelContainer/pixelAtOutOfBoundsYTooLarge", PixelContainerTest::pixelAtOutOfBoundsYTooLarge);
        addCheck(suite, "pixelContainer/setPixelOutOfBoundsIsNoOp", PixelContainerTest::setPixelOutOfBoundsIsNoOp);
        addCheck(suite, "pixelContainer/fillPixelsFillsEveryPixel", PixelContainerTest::fillPixelsFillsEveryPixel);
        addCheck(suite, "pixelContainer/fillPixelsMasksToByte", PixelContainerTest::fillPixelsMasksToByte);
        addCheck(suite, "pixelContainer/zeroSizeContainer", PixelContainerTest::zeroSizeContainer);
        addCheck(suite, "pixelContainer/writeDoesNotBleedIntoNeighbours", PixelContainerTest::writeDoesNotBleedIntoNeighbours);
        addCheck(suite, "pixelContainer/rowMajorOrdering", PixelContainerTest::rowMajorOrdering);
        addCheck(suite, "pixelContainer/overwriteExistingPixel", PixelContainerTest::overwriteExistingPixel);
        addCheck(suite, "pixelContainer/fillOverwritesPriorWrites", PixelContainerTest::fillOverwritesPriorWrites);
        addCheck(suite, "pixelContainer/dataLengthMatchesDimensions", PixelContainerTest::dataLengthMatchesDimensions);
        addCheck(suite, "pixelContainer/rectangularShapesWorkBothWays", PixelContainerTest::rectangularShapesWorkBothWays);
        addCheck(suite, "pixelContainer/imageCodecContract", PixelContainerTest::imageCodecContract);
        addCheck(suite, "pixelContainer/fillPixelsOnZeroSize", PixelContainerTest::fillPixelsOnZeroSize);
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

    private static void expectRgba(int[] actual, int r, int g, int b, int a) {
        expect(List.of(actual[0], actual[1], actual[2], actual[3])).toEqual(List.of(r, g, b, a));
        expect(actual).toHaveLength(4);
    }

    static void constructorZeroesData() {
        PixelContainer c = new PixelContainer(3, 2);
        expect(c.width).toBe(3);
        expect(c.height).toBe(2);
        expect(c.data.length).toBe(3 * 2 * 4);
        for (byte b : c.data) expect((int) b).toBe(0);
    }

    static void constructorWithDataWrapsArray() {
        byte[] raw = new byte[16];
        raw[0] = 1; raw[1] = 2; raw[2] = 3; raw[3] = 4;
        PixelContainer c = new PixelContainer(2, 2, raw);
        expect(c.data).toBeSameAs(raw);
        expect(c.width).toBe(2);
        expect(c.height).toBe(2);
    }

    static void factoryCreatesTransparentBlack() {
        PixelContainer c = PixelOps.create(4, 4);
        expect(c.data.length).toBe(64);
        int[] px = PixelOps.pixelAt(c, 0, 0);
        expectRgba(px, 0, 0, 0, 0);
    }

    static void setPixelThenReadRoundTrip() {
        PixelContainer c = PixelOps.create(2, 2);
        PixelOps.setPixel(c, 1, 1, 10, 20, 30, 40);
        expectRgba(PixelOps.pixelAt(c, 1, 1), 10, 20, 30, 40);
    }

    static void setPixelMasksChannelValues() {
        PixelContainer c = PixelOps.create(1, 1);
        PixelOps.setPixel(c, 0, 0, 0x1FF, 0x2AA, 0x355, 0xFFF);
        expectRgba(PixelOps.pixelAt(c, 0, 0), 0xFF, 0xAA, 0x55, 0xFF);
    }

    static void setPixelHandlesFullUnsignedRange() {
        PixelContainer c = PixelOps.create(1, 1);
        PixelOps.setPixel(c, 0, 0, 255, 255, 255, 255);
        expectRgba(PixelOps.pixelAt(c, 0, 0), 255, 255, 255, 255);
    }

    static void pixelAtOutOfBoundsNegativeX() {
        PixelContainer c = PixelOps.create(2, 2);
        expectRgba(PixelOps.pixelAt(c, -1, 0), 0, 0, 0, 0);
    }

    static void pixelAtOutOfBoundsNegativeY() {
        PixelContainer c = PixelOps.create(2, 2);
        expectRgba(PixelOps.pixelAt(c, 0, -1), 0, 0, 0, 0);
    }

    static void pixelAtOutOfBoundsXTooLarge() {
        PixelContainer c = PixelOps.create(2, 2);
        expectRgba(PixelOps.pixelAt(c, 2, 0), 0, 0, 0, 0);
    }

    static void pixelAtOutOfBoundsYTooLarge() {
        PixelContainer c = PixelOps.create(2, 2);
        expectRgba(PixelOps.pixelAt(c, 0, 2), 0, 0, 0, 0);
    }

    static void setPixelOutOfBoundsIsNoOp() {
        PixelContainer c = PixelOps.create(2, 2);
        PixelOps.setPixel(c, -1, 0, 1, 2, 3, 4);
        PixelOps.setPixel(c, 0, -1, 1, 2, 3, 4);
        PixelOps.setPixel(c, 2, 0, 1, 2, 3, 4);
        PixelOps.setPixel(c, 0, 2, 1, 2, 3, 4);
        for (byte b : c.data) expect((int) b).toBe(0);
    }

    static void fillPixelsFillsEveryPixel() {
        PixelContainer c = PixelOps.create(3, 3);
        PixelOps.fillPixels(c, 200, 100, 50, 255);
        for (int y = 0; y < 3; y++) {
            for (int x = 0; x < 3; x++) {
                expectRgba(PixelOps.pixelAt(c, x, y), 200, 100, 50, 255);
            }
        }
    }

    static void fillPixelsMasksToByte() {
        PixelContainer c = PixelOps.create(1, 1);
        PixelOps.fillPixels(c, 0x1FF, 0x200, 0x3AB, 0x4CD);
        expectRgba(PixelOps.pixelAt(c, 0, 0), 0xFF, 0x00, 0xAB, 0xCD);
    }

    static void zeroSizeContainer() {
        PixelContainer c = PixelOps.create(0, 0);
        expect(c.data.length).toBe(0);
        expectRgba(PixelOps.pixelAt(c, 0, 0), 0, 0, 0, 0);
    }

    static void writeDoesNotBleedIntoNeighbours() {
        PixelContainer c = PixelOps.create(3, 1);
        PixelOps.setPixel(c, 1, 0, 100, 150, 200, 250);
        expectRgba(PixelOps.pixelAt(c, 0, 0), 0, 0, 0, 0);
        expectRgba(PixelOps.pixelAt(c, 1, 0), 100, 150, 200, 250);
        expectRgba(PixelOps.pixelAt(c, 2, 0), 0, 0, 0, 0);
    }

    static void rowMajorOrdering() {
        PixelContainer c = PixelOps.create(2, 2);
        // byte indices 0..3 = pixel (0,0), 4..7 = (1,0), 8..11 = (0,1), 12..15 = (1,1)
        c.data[8] = (byte) 255;
        expectRgba(PixelOps.pixelAt(c, 0, 1), 255, 0, 0, 0);
    }

    static void overwriteExistingPixel() {
        PixelContainer c = PixelOps.create(1, 1);
        PixelOps.setPixel(c, 0, 0, 1, 2, 3, 4);
        PixelOps.setPixel(c, 0, 0, 10, 20, 30, 40);
        expectRgba(PixelOps.pixelAt(c, 0, 0), 10, 20, 30, 40);
    }

    static void fillOverwritesPriorWrites() {
        PixelContainer c = PixelOps.create(2, 2);
        PixelOps.setPixel(c, 0, 0, 1, 2, 3, 4);
        PixelOps.fillPixels(c, 9, 9, 9, 9);
        expectRgba(PixelOps.pixelAt(c, 0, 0), 9, 9, 9, 9);
    }

    static void dataLengthMatchesDimensions() {
        PixelContainer c = PixelOps.create(7, 5);
        expect(c.data.length).toBe(7 * 5 * 4);
    }

    static void rectangularShapesWorkBothWays() {
        PixelContainer wide = PixelOps.create(5, 1);
        PixelContainer tall = PixelOps.create(1, 5);
        PixelOps.setPixel(wide, 4, 0, 1, 2, 3, 4);
        PixelOps.setPixel(tall, 0, 4, 1, 2, 3, 4);
        expectRgba(PixelOps.pixelAt(wide, 4, 0), 1, 2, 3, 4);
        expectRgba(PixelOps.pixelAt(tall, 0, 4), 1, 2, 3, 4);
    }

    static void imageCodecContract() {
        ImageCodec codec = new ImageCodec() {
            public String mimeType() { return "image/test"; }
            public byte[] encode(PixelContainer c) { return c.data.clone(); }
            public PixelContainer decode(byte[] data) {
                return new PixelContainer(1, data.length / 4, data);
            }
        };
        PixelContainer c = PixelOps.create(1, 2);
        PixelOps.setPixel(c, 0, 1, 10, 20, 30, 40);
        byte[] bytes = codec.encode(c);
        PixelContainer round = codec.decode(bytes);
        expect(codec.mimeType()).toBe("image/test");
        expectRgba(PixelOps.pixelAt(round, 0, 1), 10, 20, 30, 40);
    }

    static void fillPixelsOnZeroSize() {
        PixelContainer c = PixelOps.create(0, 5);
        // Width*height == 0 → no bytes to fill; should not throw.
        PixelOps.fillPixels(c, 1, 2, 3, 4);
        expect(c.data.length).toBe(0);
    }
}
