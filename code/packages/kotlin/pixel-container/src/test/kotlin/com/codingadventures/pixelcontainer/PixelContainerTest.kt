package com.codingadventures.pixelcontainer

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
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

object PixelContainerTest {

    @JvmStatic
    fun main(args: Array<String>) {
        val suite = Suite()
        register(suite)
        exitProcess(L0Runner.runMain(suite, args))
    }

    fun register(suite: Suite) {
        suite.registerTest("PixelContainerTest/defaultConstructorAllocatesCorrectlySizedBuffer", ::defaultConstructorAllocatesCorrectlySizedBuffer)
        suite.registerTest("PixelContainerTest/defaultConstructorZeroesAllPixels", ::defaultConstructorZeroesAllPixels)
        suite.registerTest("PixelContainerTest/explicitBufferIsRetainedByReference", ::explicitBufferIsRetainedByReference)
        suite.registerTest("PixelContainerTest/zeroSizedContainerHasEmptyBuffer", ::zeroSizedContainerHasEmptyBuffer)
        suite.registerTest("PixelContainerTest/oneByOneContainerHasFourBytes", ::oneByOneContainerHasFourBytes)
        suite.registerTest("PixelContainerTest/setPixelAndReadBack", ::setPixelAndReadBack)
        suite.registerTest("PixelContainerTest/setPixelAllChannelsFull", ::setPixelAllChannelsFull)
        suite.registerTest("PixelContainerTest/setPixelTruncatesHighBits", ::setPixelTruncatesHighBits)
        suite.registerTest("PixelContainerTest/pixelAtOutOfBoundsReturnsTransparentBlack", ::pixelAtOutOfBoundsReturnsTransparentBlack)
        suite.registerTest("PixelContainerTest/setPixelOutOfBoundsIsNoOp", ::setPixelOutOfBoundsIsNoOp)
        suite.registerTest("PixelContainerTest/fillPixelsOverwritesEveryPixel", ::fillPixelsOverwritesEveryPixel)
        suite.registerTest("PixelContainerTest/fillPixelsHandlesZeroSizeContainer", ::fillPixelsHandlesZeroSizeContainer)
        suite.registerTest("PixelContainerTest/rowMajorLayout", ::rowMajorLayout)
        suite.registerTest("PixelContainerTest/channelInterleaveOrderIsRGBA", ::channelInterleaveOrderIsRGBA)
        suite.registerTest("PixelContainerTest/independentPixelWritesDoNotCorrupt", ::independentPixelWritesDoNotCorrupt)
        suite.registerTest("PixelContainerTest/fillThenOverwriteSinglePixel", ::fillThenOverwriteSinglePixel)
        suite.registerTest("PixelContainerTest/explicitBufferPreservesContent", ::explicitBufferPreservesContent)
        suite.registerTest("PixelContainerTest/imageCodecInterfaceContractShape", ::imageCodecInterfaceContractShape)
        suite.registerTest("PixelContainerTest/largeContainerAllocationSucceeds", ::largeContainerAllocationSucceeds)
        suite.registerTest("PixelContainerTest/sequentialWritesInScanOrder", ::sequentialWritesInScanOrder)
        suite.registerTest("PixelContainerTest/nonSquareDimensions", ::nonSquareDimensions)
        suite.registerTest("PixelContainerTest/alphaChannelIndependenceFromRGB", ::alphaChannelIndependenceFromRGB)
        suite.registerTest("PixelContainerTest/containersAreIndependent", ::containersAreIndependent)
        suite.registerTest("PixelContainerTest/pixelOpsSingletonIsStateless", ::pixelOpsSingletonIsStateless)
        suite.registerTest("PixelContainerTest/imageCodecImplementsMimeType", ::imageCodecImplementsMimeType)
    }

    private fun defaultConstructorAllocatesCorrectlySizedBuffer() {
        val c = PixelContainer(4, 3)
        expect(c.width).toBe(4)
        expect(c.height).toBe(3)
        expect(c.data.size).toBe(4 * 3 * 4)
    }

    private fun defaultConstructorZeroesAllPixels() {
        val c = PixelContainer(5, 5)
        expect(c.data.all { it == 0.toByte() }).toBeTrue()
    }

    private fun explicitBufferIsRetainedByReference() {
        val buf = ByteArray(2 * 2 * 4)
        val c = PixelContainer(2, 2, buf)
        expect(c.data).toBeSameAs(buf)
    }

    private fun zeroSizedContainerHasEmptyBuffer() {
        val c = PixelContainer(0, 0)
        expect(c.data.size).toBe(0)
    }

    private fun oneByOneContainerHasFourBytes() {
        val c = PixelContainer(1, 1)
        expect(c.data.size).toBe(4)
    }

    private fun setPixelAndReadBack() {
        val c = PixelContainer(3, 3)
        PixelOps.setPixel(c, 1, 1, 10, 20, 30, 40)
        val px = PixelOps.pixelAt(c, 1, 1)
        expect(px).toEqual(intArrayOf(10, 20, 30, 40))
    }

    private fun setPixelAllChannelsFull() {
        val c = PixelContainer(1, 1)
        PixelOps.setPixel(c, 0, 0, 255, 255, 255, 255)
        expect(PixelOps.pixelAt(c, 0, 0)).toEqual(intArrayOf(255, 255, 255, 255))
    }

    private fun setPixelTruncatesHighBits() {
        val c = PixelContainer(1, 1)
        PixelOps.setPixel(c, 0, 0, 0x1FF, 0x2AA, -1, 0x100)
        val px = PixelOps.pixelAt(c, 0, 0)
        expect(px).toEqual(intArrayOf(255, 0xAA, 255, 0))
    }

    private fun pixelAtOutOfBoundsReturnsTransparentBlack() {
        val c = PixelContainer(2, 2)
        PixelOps.fillPixels(c, 100, 100, 100, 100)
        expect(PixelOps.pixelAt(c, -1, 0)).toEqual(intArrayOf(0, 0, 0, 0))
        expect(PixelOps.pixelAt(c, 0, -1)).toEqual(intArrayOf(0, 0, 0, 0))
        expect(PixelOps.pixelAt(c, 2, 0)).toEqual(intArrayOf(0, 0, 0, 0))
        expect(PixelOps.pixelAt(c, 0, 2)).toEqual(intArrayOf(0, 0, 0, 0))
        expect(PixelOps.pixelAt(c, 100, 100)).toEqual(intArrayOf(0, 0, 0, 0))
    }

    private fun setPixelOutOfBoundsIsNoOp() {
        val c = PixelContainer(2, 2)
        PixelOps.fillPixels(c, 5, 6, 7, 8)
        val before = c.data.copyOf()
        PixelOps.setPixel(c, -1, 0, 99, 99, 99, 99)
        PixelOps.setPixel(c, 0, -1, 99, 99, 99, 99)
        PixelOps.setPixel(c, 2, 0, 99, 99, 99, 99)
        PixelOps.setPixel(c, 0, 2, 99, 99, 99, 99)
        expect(c.data).toEqual(before)
    }

    private fun fillPixelsOverwritesEveryPixel() {
        val c = PixelContainer(3, 4)
        PixelOps.fillPixels(c, 1, 2, 3, 4)
        for (y in 0 until 4) {
            for (x in 0 until 3) {
                expect(PixelOps.pixelAt(c, x, y)).toEqual(intArrayOf(1, 2, 3, 4))
            }
        }
    }

    private fun fillPixelsHandlesZeroSizeContainer() {
        val c = PixelContainer(0, 0)
        PixelOps.fillPixels(c, 1, 2, 3, 4)
        expect(c.data.size).toBe(0)
    }

    private fun rowMajorLayout() {
        val c = PixelContainer(3, 2)
        // pixel (0,1) should be at byte offset (1*3+0)*4 = 12
        PixelOps.setPixel(c, 0, 1, 11, 22, 33, 44)
        expect(c.data[12].toInt() and 0xFF).toBe(11)
        expect(c.data[13].toInt() and 0xFF).toBe(22)
        expect(c.data[14].toInt() and 0xFF).toBe(33)
        expect(c.data[15].toInt() and 0xFF).toBe(44)
    }

    private fun channelInterleaveOrderIsRGBA() {
        val c = PixelContainer(1, 1)
        PixelOps.setPixel(c, 0, 0, 0x11, 0x22, 0x33, 0x44)
        expect(c.data[0]).toBe(0x11.toByte())
        expect(c.data[1]).toBe(0x22.toByte())
        expect(c.data[2]).toBe(0x33.toByte())
        expect(c.data[3]).toBe(0x44.toByte())
    }

    private fun independentPixelWritesDoNotCorrupt() {
        val c = PixelContainer(4, 4)
        PixelOps.setPixel(c, 0, 0, 1, 2, 3, 4)
        PixelOps.setPixel(c, 3, 3, 9, 8, 7, 6)
        expect(PixelOps.pixelAt(c, 0, 0)).toEqual(intArrayOf(1, 2, 3, 4))
        expect(PixelOps.pixelAt(c, 3, 3)).toEqual(intArrayOf(9, 8, 7, 6))
        for (y in 0 until 4) {
            for (x in 0 until 4) {
                if (!((x == 0 && y == 0) || (x == 3 && y == 3))) {
                    expect(PixelOps.pixelAt(c, x, y)).toEqual(intArrayOf(0, 0, 0, 0))
                }
            }
        }
    }

    private fun fillThenOverwriteSinglePixel() {
        val c = PixelContainer(2, 2)
        PixelOps.fillPixels(c, 10, 20, 30, 40)
        PixelOps.setPixel(c, 1, 1, 200, 150, 100, 50)
        expect(PixelOps.pixelAt(c, 1, 1)).toEqual(intArrayOf(200, 150, 100, 50))
        expect(PixelOps.pixelAt(c, 0, 0)).toEqual(intArrayOf(10, 20, 30, 40))
    }

    private fun explicitBufferPreservesContent() {
        val buf = ByteArray(4)
        buf[0] = 50
        buf[1] = 60
        buf[2] = 70
        buf[3] = 80
        val c = PixelContainer(1, 1, buf)
        expect(PixelOps.pixelAt(c, 0, 0)).toEqual(intArrayOf(50, 60, 70, 80))
    }

    private fun imageCodecInterfaceContractShape() {
        val codec = object : ImageCodec {
            override val mimeType = "image/test"
            override fun encode(container: PixelContainer): ByteArray = container.data.copyOf()
            override fun decode(data: ByteArray): PixelContainer =
                PixelContainer(1, data.size / 4, data.copyOf())
        }
        val src = PixelContainer(1, 2)
        PixelOps.setPixel(src, 0, 0, 1, 2, 3, 4)
        PixelOps.setPixel(src, 0, 1, 5, 6, 7, 8)
        val enc = codec.encode(src)
        val dec = codec.decode(enc)
        expect(codec.mimeType).toBe("image/test")
        expect(dec.width).toBe(1)
        expect(dec.height).toBe(2)
        expect(PixelOps.pixelAt(dec, 0, 0)).toEqual(intArrayOf(1, 2, 3, 4))
        expect(PixelOps.pixelAt(dec, 0, 1)).toEqual(intArrayOf(5, 6, 7, 8))
    }

    private fun largeContainerAllocationSucceeds() {
        val c = PixelContainer(256, 256)
        expect(c.data.size).toBe(256 * 256 * 4)
    }

    private fun sequentialWritesInScanOrder() {
        val c = PixelContainer(2, 2)
        var k = 0
        for (y in 0 until 2) {
            for (x in 0 until 2) {
                PixelOps.setPixel(c, x, y, k++, k++, k++, k++)
            }
        }
        expect(PixelOps.pixelAt(c, 0, 0)[0]).toBe(0)
        expect(PixelOps.pixelAt(c, 1, 0)[0]).toBe(4)
        expect(PixelOps.pixelAt(c, 0, 1)[0]).toBe(8)
        expect(PixelOps.pixelAt(c, 1, 1)[0]).toBe(12)
    }

    private fun nonSquareDimensions() {
        val c = PixelContainer(7, 3)
        expect(c.data.size).toBe(7 * 3 * 4)
        PixelOps.setPixel(c, 6, 2, 100, 100, 100, 100)
        expect(PixelOps.pixelAt(c, 6, 2)).toEqual(intArrayOf(100, 100, 100, 100))
    }

    private fun alphaChannelIndependenceFromRGB() {
        val c = PixelContainer(1, 1)
        PixelOps.setPixel(c, 0, 0, 0, 0, 0, 128)
        expect(PixelOps.pixelAt(c, 0, 0)).toEqual(intArrayOf(0, 0, 0, 128))
    }

    private fun containersAreIndependent() {
        val a = PixelContainer(2, 2)
        val b = PixelContainer(2, 2)
        PixelOps.fillPixels(a, 1, 1, 1, 1)
        expect(b.data.all { it == 0.toByte() }).toBeTrue()
    }

    private fun pixelOpsSingletonIsStateless() {
        val c = PixelContainer(1, 1)
        PixelOps.setPixel(c, 0, 0, 10, 20, 30, 40)
        val first = PixelOps.pixelAt(c, 0, 0)
        val second = PixelOps.pixelAt(c, 0, 0)
        expect(first).toEqual(second)
    }

    private fun imageCodecImplementsMimeType() {
        val codec = object : ImageCodec {
            override val mimeType = "image/png"
            override fun encode(container: PixelContainer) = ByteArray(0)
            override fun decode(data: ByteArray) = PixelContainer(0, 0)
        }
        expect(codec.mimeType).toBeNotNull()
        expect(codec.mimeType).toBe("image/png")
    }
}
