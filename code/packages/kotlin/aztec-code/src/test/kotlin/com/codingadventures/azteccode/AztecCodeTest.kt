/**
 * AztecCodeTest.kt — test-bootstrap (L0 runner) test suite for the Aztec Code Kotlin encoder.
 *
 * Coverage targets:
 * - VERSION constant
 * - AztecError sealed class hierarchy
 * - GF(16) arithmetic (mul, generator, RS encode)
 * - GF(256)/0x12D arithmetic (mul, RS encode)
 * - Bit stuffing correctness
 * - Binary-Shift bit encoding
 * - Mode message encoding (compact and full)
 * - Symbol size selection
 * - Full encode pipeline (smoke, determinism, cross-language corpus)
 * - Bullseye pattern validation
 * - Grid dimensions vs. layer count
 * - AztecError.InputTooLong thrown for oversized input
 */
package com.codingadventures.azteccode

import com.codingadventures.barcode2d.ModuleGrid
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

// ---------------------------------------------------------------------------
// Helper: serialize a ModuleGrid to a compact string for determinism checks
// ---------------------------------------------------------------------------

private fun gridToString(g: ModuleGrid): String = buildString {
    for (r in 0 until g.rows) {
        if (r > 0) append('\n')
        for (c in 0 until g.cols) {
            append(if (g.modules[r][c]) '1' else '0')
        }
    }
}

// This suite runs on test-bootstrap's L0 runner (suite.add cases, expect matchers).

private fun addVersionTest(suite: Suite) {
    suite.add("aztec-code/VersionTest.VERSION-is-0_1_0") {
        expect(VERSION).toBe("0.1.0")
        Verdict.Pass
    }
}

private fun addErrorHierarchyTest(suite: Suite) {
    suite.add("aztec-code/ErrorHierarchyTest.InputTooLong-is-an-AztecError") {
        val err = AztecError.InputTooLong("too long")
        expect(err).toBeInstanceOf(AztecError::class.java)
        Verdict.Pass
    }
    suite.add("aztec-code/ErrorHierarchyTest.InputTooLong-is-an-Exception") {
        val err = AztecError.InputTooLong("too long")
        expect(err).toBeInstanceOf(Exception::class.java)
        Verdict.Pass
    }
    suite.add("aztec-code/ErrorHierarchyTest.InputTooLong-has-the-correct-message") {
        val err = AztecError.InputTooLong("test msg")
        expect(err.message).toBe("test msg")
        Verdict.Pass
    }
}

private fun addGf16ArithmeticTest(suite: Suite) {
    suite.add("aztec-code/Gf16ArithmeticTest.gf16Mul-returns-0-if-either-operand-is-0") {
        expect(gf16Mul(0, 7)).toBe(0)
        expect(gf16Mul(7, 0)).toBe(0)
        expect(gf16Mul(0, 0)).toBe(0)
        Verdict.Pass
    }
    suite.add("aztec-code/Gf16ArithmeticTest.gf16Mul-1-times-x-equals-x-multiplicative-identity") {
        for (x in 1..15) {
            expect(gf16Mul(1, x)).toBe(x)
        }
        Verdict.Pass
    }
    suite.add("aztec-code/Gf16ArithmeticTest.gf16Mul-commutative") {
        for (a in 1..15) {
            for (b in 1..15) {
                expect(gf16Mul(b, a)).toBe(gf16Mul(a, b))
            }
        }
        Verdict.Pass
    }
    suite.add("aztec-code/Gf16ArithmeticTest.alpha-15-equals-1-period-15-confirms-table-correctness") {
        // alpha^1 = 2 in GF(16), so alpha^15 = 2^15 mod p(x)
        // This verifies the primitive element has the expected order.
        var x = 1
        for (i in 0 until 15) {
            x = gf16Mul(x, 2)
        }
        expect(x).toBe(1)
        Verdict.Pass
    }
    suite.add("aztec-code/Gf16ArithmeticTest.buildGf16Generator-degree-equals-n") {
        val g = buildGf16Generator(5)
        expect(g.size).toBe(6)
        expect(g[5]).toBe(1)
        Verdict.Pass
    }
    suite.add("aztec-code/Gf16ArithmeticTest.gf16RsEncode-compact-mode-message-produces-5-nibbles") {
        val dataNibbles = intArrayOf(3, 0)  // m = (0<<6)|(4) = 4, nibbles = [4,0]
        val ecc = gf16RsEncode(dataNibbles, 5)
        expect(ecc.size).toBe(5)
        // All values must be in 0..15 (valid nibbles)
        for (n in ecc) expect(n in 0..15).toBeTrue()
        Verdict.Pass
    }
    suite.add("aztec-code/Gf16ArithmeticTest.gf16RsEncode-full-mode-message-produces-6-nibbles") {
        val dataNibbles = intArrayOf(1, 0, 0, 0)
        val ecc = gf16RsEncode(dataNibbles, 6)
        expect(ecc.size).toBe(6)
        Verdict.Pass
    }
    suite.add("aztec-code/Gf16ArithmeticTest.gf16RsEncode-all-zero-data-produces-deterministic-ECC") {
        val zeros = intArrayOf(0, 0)
        val ecc1 = gf16RsEncode(zeros, 5)
        val ecc2 = gf16RsEncode(zeros, 5)
        expect(ecc2.toList()).toBe(ecc1.toList())
        Verdict.Pass
    }
}

private fun addGf256ArithmeticTest(suite: Suite) {
    suite.add("aztec-code/Gf256ArithmeticTest.gf256Mul-returns-0-for-zero-inputs") {
        expect(gf256Mul(0, 7)).toBe(0)
        expect(gf256Mul(7, 0)).toBe(0)
        expect(gf256Mul(0, 0)).toBe(0)
        Verdict.Pass
    }
    suite.add("aztec-code/Gf256ArithmeticTest.gf256Mul-1-times-x-equals-x") {
        for (x in 1..255) {
            expect(gf256Mul(1, x)).toBe(x)
        }
        Verdict.Pass
    }
    suite.add("aztec-code/Gf256ArithmeticTest.gf256Mul-is-commutative") {
        // Spot-check 20 pairs
        val pairs = listOf(2 to 3, 5 to 7, 17 to 31, 127 to 200, 255 to 128)
        for ((a, b) in pairs) {
            expect(gf256Mul(b, a)).toBe(gf256Mul(a, b))
        }
        Verdict.Pass
    }
    suite.add("aztec-code/Gf256ArithmeticTest.gf256Mul-alpha-255-1-period-255") {
        var x = 1
        for (i in 0 until 255) x = gf256Mul(x, 2)
        expect(x).toBe(1)
        Verdict.Pass
    }
    suite.add("aztec-code/Gf256ArithmeticTest.gf256RsEncode-output-length-equals-nCheck") {
        val data = IntArray(10) { it + 1 }
        val ecc = gf256RsEncode(data, 4)
        expect(ecc.size).toBe(4)
        Verdict.Pass
    }
    suite.add("aztec-code/Gf256ArithmeticTest.gf256RsEncode-is-deterministic") {
        val data = IntArray(5) { 42 - it }
        val ecc1 = gf256RsEncode(data, 6)
        val ecc2 = gf256RsEncode(data, 6)
        expect(ecc2.toList()).toBe(ecc1.toList())
        Verdict.Pass
    }
    suite.add("aztec-code/Gf256ArithmeticTest.gf256RsEncode-different-data-produces-different-ECC") {
        val data1 = intArrayOf(1, 2, 3, 4, 5)
        val data2 = intArrayOf(1, 2, 3, 4, 6)
        expect(gf256RsEncode(data1, 4).contentEquals(gf256RsEncode(data2, 4))).toBeFalse()
        Verdict.Pass
    }
}

private fun addBitStuffingTest(suite: Suite) {
    suite.add("aztec-code/BitStuffingTest.alternating-bits-produce-no-stuffing") {
        val input = intArrayOf(1, 0, 1, 0, 1, 0, 1, 0)
        val result = stuffBits(input)
        expect(result.toList()).toBe(input.toList())
        Verdict.Pass
    }
    suite.add("aztec-code/BitStuffingTest.four-identical-bits-then-a-stuff-bit") {
        // Four 1s → insert one 0
        val input = intArrayOf(1, 1, 1, 1)
        val result = stuffBits(input)
        expect(result.size).toBe(5)
        expect(result.toList()).toBe((intArrayOf(1, 1, 1, 1, 0)).toList())
        Verdict.Pass
    }
    suite.add("aztec-code/BitStuffingTest.four-zeros-then-a-stuff-bit") {
        val input = intArrayOf(0, 0, 0, 0)
        val result = stuffBits(input)
        expect(result.size).toBe(5)
        expect(result.toList()).toBe((intArrayOf(0, 0, 0, 0, 1)).toList())
        Verdict.Pass
    }
    suite.add("aztec-code/BitStuffingTest.eight-identical-bits-produce-two-stuff-bits") {
        // 1 1 1 1 [0] 1 1 1 [0] is NOT right: the stuff resets the counter.
        // Actually after stuffing bit=0, runVal=0, runLen=1.
        // Then next three 1s: runLen=1,2,3 (not 4), so the 8th 1 gives runLen=4
        // but the stuff was after position 4 (value 0), so we won't stuff again.
        // Let's verify with 8 ones:
        // positions 1-4: 1111 → stuff 0, runLen=1 with val=0
        // positions 5-8: four 1s, but runLen restarted from 1 so at pos 8 runLen=4? no
        // After stuff, runVal=0, runLen=1. Position 5 is 1: runVal=1,runLen=1.
        // Position 6 is 1: runLen=2. Position 7 is 1: runLen=3. Position 8 is 1: runLen=4 → stuff.
        val input = IntArray(8) { 1 }
        val result = stuffBits(input)
        // 8 ones = 2 stuffed 0s inserted
        expect(result.size).toBe(10)
        expect(result[4]).toBe(0)  // first stuff bit
        expect(result[9]).toBe(0)  // second stuff bit
        Verdict.Pass
    }
    suite.add("aztec-code/BitStuffingTest.mixed-run-1111-0000-produces-two-stuff-bits") {
        // Input: [1,1,1,1, 0,0,0,0]
        //
        // Trace:
        //   bits 0-3: four 1s → runLen=4 → stuff 0 inserted.  runVal=0, runLen=1
        //   bit 4 (orig 0): runLen=2, push 0
        //   bit 5 (orig 0): runLen=3, push 0
        //   bit 6 (orig 0): runLen=4, push 0 → stuff 1 inserted.  runVal=1, runLen=1
        //   bit 7 (orig 0): bit≠runVal → runVal=0, runLen=1, push 0
        //
        // Output: [1,1,1,1, 0, 0,0,0, 1, 0]  → size 10
        val input = intArrayOf(1, 1, 1, 1, 0, 0, 0, 0)
        val result = stuffBits(input)
        expect(result.size).toBe(10)
        expect(result[4]).toBe(0)  // first stuff bit (after 4x1)
        expect(result[8]).toBe(1)  // second stuff bit (after 4x0 run that includes the first stuff)
        expect(result[9]).toBe(0)  // 4th original zero (starts a new run)
        Verdict.Pass
    }
    suite.add("aztec-code/BitStuffingTest.output-is-strictly-longer-for-run-of-5-identical-bits") {
        val input = IntArray(5) { 1 }
        val result = stuffBits(input)
        expect(result.size > input.size).toBeTrue()
        Verdict.Pass
    }
}

private fun addBinaryShiftTest(suite: Suite) {
    suite.add("aztec-code/BinaryShiftTest.encodeBytesAsBits-starts-with-11111-binary-shift-escape") {
        val result = encodeBytesAsBits(byteArrayOf(65)) // 'A'
        // First 5 bits should be 1,1,1,1,1
        expect((result.take(5).toIntArray()).toList()).toBe((intArrayOf(1, 1, 1, 1, 1)).toList())
        Verdict.Pass
    }
    suite.add("aztec-code/BinaryShiftTest.encodeBytesAsBits-for-single-byte-has-correct-length") {
        // 5 (escape) + 5 (len) + 8 (byte) = 18 bits
        val result = encodeBytesAsBits(byteArrayOf(65))
        expect(result.size).toBe(18)
        Verdict.Pass
    }
    suite.add("aztec-code/BinaryShiftTest.encodeBytesAsBits-for-empty-input") {
        // 5 (escape) + 5 (len=0) = 10 bits, no data bytes
        val result = encodeBytesAsBits(byteArrayOf())
        expect(result.size).toBe(10)
        expect((result.take(5).toIntArray()).toList()).toBe((intArrayOf(1, 1, 1, 1, 1)).toList())
        // length nibble should be 0
        expect((result.drop(5).toIntArray()).toList()).toBe((intArrayOf(0, 0, 0, 0, 0)).toList())
        Verdict.Pass
    }
    suite.add("aztec-code/BinaryShiftTest.encodeBytesAsBits-for-32-bytes-uses-11-bit-length") {
        // len > 31 → 5 escape + 5 (zero prefix) + 11 (length) + 32*8 bits
        val data = ByteArray(32) { it.toByte() }
        val result = encodeBytesAsBits(data)
        // 5 + 5 + 11 + 256 = 277
        expect(result.size).toBe(277)
        // The 6th..10th bits should be 00000 (zero-length prefix)
        expect((result.slice(5..9).toIntArray()).toList()).toBe((intArrayOf(0, 0, 0, 0, 0)).toList())
        Verdict.Pass
    }
    suite.add("aztec-code/BinaryShiftTest.encodeBytesAsBits-correctly-encodes-byte-value") {
        // 'A' = 0x41 = 0100 0001
        val result = encodeBytesAsBits(byteArrayOf(0x41))
        val bytePos = 10  // after 5-bit escape + 5-bit length
        val encoded = result.drop(bytePos).toIntArray()
        expect(encoded.toList()).toBe((intArrayOf(0, 1, 0, 0, 0, 0, 0, 1)).toList())
        Verdict.Pass
    }
}

private fun addSymbolSizeTest(suite: Suite) {
    suite.add("aztec-code/SymbolSizeTest.single-byte-selects-compact-1-layer") {
        // 18 raw bits -> compact layer 1 should fit
        val spec = selectSymbol(18, 23)
        expect(spec.compact).toBeTrue()
        expect(spec.layers).toBe(1)
        Verdict.Pass
    }
    suite.add("aztec-code/SymbolSizeTest.large-input-uses-full-symbol") {
        // Force a large bit count
        val spec = selectSymbol(1000, 23)
        expect(spec.compact).toBeFalse()
        Verdict.Pass
    }
    suite.add("aztec-code/SymbolSizeTest.extremely-large-input-throws-InputTooLong") {
        // 11496 * 8 bits = max capacity at 100%, so requesting 0% ECC doesn't
        // but with 23% ECC and dataBits >> totalBits it will fail
        expectThrown {
            selectSymbol(999_999, 23)
        }.toThrow()
        Verdict.Pass
    }
    suite.add("aztec-code/SymbolSizeTest.dataCwCount-plus-eccCwCount-equals-total-codewords") {
        val spec = selectSymbol(100, 23)
        // Look up capacity for the selected symbol
        val totalCw = if (spec.compact) {
            when (spec.layers) {
                1 -> 9; 2 -> 25; 3 -> 49; 4 -> 81; else -> 0
            }
        } else {
            // Full capacity maxBytes8 values
            val fullMax = listOf(0, 11, 27, 45, 65, 87, 111, 137, 165, 195, 227,
                261, 297, 335, 375, 417, 461, 507, 555, 605, 657, 711,
                767, 825, 885, 947, 1011, 1077, 1145, 1215, 1287, 1361, 1437)
            fullMax[spec.layers]
        }
        expect(spec.dataCwCount + spec.eccCwCount).toBe(totalCw)
        Verdict.Pass
    }
}

private fun addModeMessageTest(suite: Suite) {
    suite.add("aztec-code/ModeMessageTest.compact-mode-message-is-28-bits") {
        val bits = encodeModeMessage(compact = true, layers = 1, dataCwCount = 5)
        expect(bits.size).toBe(28)
        Verdict.Pass
    }
    suite.add("aztec-code/ModeMessageTest.full-mode-message-is-40-bits") {
        val bits = encodeModeMessage(compact = false, layers = 2, dataCwCount = 12)
        expect(bits.size).toBe(40)
        Verdict.Pass
    }
    suite.add("aztec-code/ModeMessageTest.mode-message-bits-are-all-0-or-1") {
        for (compact in listOf(true, false)) {
            val bits = encodeModeMessage(compact, layers = 1, dataCwCount = 1)
            for (b in bits) expect(b == 0 || b == 1).toBeTrue()
        }
        Verdict.Pass
    }
    suite.add("aztec-code/ModeMessageTest.different-layer-counts-produce-different-mode-messages") {
        val msg1 = encodeModeMessage(compact = true, layers = 1, dataCwCount = 5)
        val msg2 = encodeModeMessage(compact = true, layers = 2, dataCwCount = 5)
        expect(msg1.contentEquals(msg2)).toBeFalse()
        Verdict.Pass
    }
    suite.add("aztec-code/ModeMessageTest.different-codeword-counts-produce-different-mode-messages") {
        val msg1 = encodeModeMessage(compact = true, layers = 1, dataCwCount = 5)
        val msg2 = encodeModeMessage(compact = true, layers = 1, dataCwCount = 6)
        expect(msg1.contentEquals(msg2)).toBeFalse()
        Verdict.Pass
    }
    suite.add("aztec-code/ModeMessageTest.mode-message-is-deterministic") {
        val m1 = encodeModeMessage(compact = false, layers = 5, dataCwCount = 40)
        val m2 = encodeModeMessage(compact = false, layers = 5, dataCwCount = 40)
        expect(m2.toList()).toBe(m1.toList())
        Verdict.Pass
    }
}

private fun addGeometryTest(suite: Suite) {
    listOf(
        listOf<Any>(1, 15),
        listOf<Any>(2, 19),
        listOf<Any>(3, 23),
        listOf<Any>(4, 27),
    ).forEachIndexed { idx, row ->
        suite.add("aztec-code/GeometryTest.compact-symbol-size-equals-11-4-layers-$idx") {
            val layers = row[0] as Int
            val expected = row[1] as Int

            expect(symbolSize(compact = true, layers = layers)).toBe(expected)
            Verdict.Pass
        }
    }
    listOf(
        listOf<Any>(1, 19),
        listOf<Any>(2, 23),
        listOf<Any>(3, 27),
        listOf<Any>(4, 31),
        listOf<Any>(10, 55),
        listOf<Any>(32, 143),
    ).forEachIndexed { idx, row ->
        suite.add("aztec-code/GeometryTest.full-symbol-size-equals-15-4-layers-$idx") {
            val layers = row[0] as Int
            val expected = row[1] as Int

            expect(symbolSize(compact = false, layers = layers)).toBe(expected)
            Verdict.Pass
        }
    }
    suite.add("aztec-code/GeometryTest.compact-bullseye-radius-is-5") {
        expect(bullseyeRadius(true)).toBe(5)
        Verdict.Pass
    }
    suite.add("aztec-code/GeometryTest.full-bullseye-radius-is-7") {
        expect(bullseyeRadius(false)).toBe(7)
        Verdict.Pass
    }
}

private fun addEncodeSmoke(suite: Suite) {
    suite.add("aztec-code/EncodeSmoke.encode-single-character-returns-non-null-ModuleGrid") {
        val grid = encode("A")
        expect(grid).toBeNotNull()
        grid!!  // smart-cast to non-null, as assertNotNull did
        Verdict.Pass
    }
    suite.add("aztec-code/EncodeSmoke.encode-returns-square-grid") {
        val grid = encode("Hello")
        expect(grid.cols).toBe(grid.rows)
        Verdict.Pass
    }
    suite.add("aztec-code/EncodeSmoke.encode-returns-correct-module-dimensions") {
        val grid = encode("A")
        expect(grid.modules.size).toBe(grid.rows)
        for (row in grid.modules) {
            expect(row.size).toBe(grid.cols)
        }
        Verdict.Pass
    }
    suite.add("aztec-code/EncodeSmoke.encode-is-deterministic") {
        val g1 = encode("Hello World")
        val g2 = encode("Hello World")
        expect(gridToString(g2)).toBe(gridToString(g1))
        Verdict.Pass
    }
    suite.add("aztec-code/EncodeSmoke.encode-accepts-ByteArray-overload") {
        val byteGrid = encode("A".toByteArray(Charsets.UTF_8))
        val strGrid = encode("A")
        expect(gridToString(byteGrid)).toBe(gridToString(strGrid))
        Verdict.Pass
    }
    suite.add("aztec-code/EncodeSmoke.encode-AztecOptions-default-equals-no-options-overload") {
        val g1 = encode("test")
        val g2 = encode("test", AztecOptions())
        expect(gridToString(g2)).toBe(gridToString(g1))
        Verdict.Pass
    }
}

private fun addGridSizeTest(suite: Suite) {
    suite.add("aztec-code/GridSizeTest.single-character-gives-compact-1-layer-15x15-symbol") {
        val grid = encode("A")
        expect(grid.rows).toBe(15)
        expect(grid.cols).toBe(15)
        Verdict.Pass
    }
    suite.add("aztec-code/GridSizeTest.longer-input-gives-a-larger-symbol") {
        val small = encode("A")
        val large = encode("A".repeat(200))
        expect(large.rows > small.rows).toBeTrue()
        Verdict.Pass
    }
    listOf(
        listOf<Any>("A", 15),
        listOf<Any>("Hello World", 19),
    ).forEachIndexed { idx, row ->
        suite.add("aztec-code/GridSizeTest.expected-symbol-size-for-inputs-$idx") {
            val input = row[0] as String
            val expectedSize = row[1] as Int

            val grid = encode(input)
            expect(grid.rows).toBe(expectedSize)
            Verdict.Pass
        }
    }
}

private fun addBullseyeTest(suite: Suite) {
    /**
     * For a compact 1-layer 15×15 symbol, center = (7,7).
     * Bullseye radius = 5 → rows/cols 2..12, center 7..7.
     */
    suite.add("aztec-code/BullseyeTest.center-module-is-dark-d-0") {
        val grid = encode("A")
        val cx = grid.cols / 2
        val cy = grid.rows / 2
        expect(grid.modules[cy][cx]).toBeTrue()
        Verdict.Pass
    }
    suite.add("aztec-code/BullseyeTest.inner-3x3-core-d-at-most-1-is-fully-dark") {
        val grid = encode("A")
        val cx = grid.cols / 2
        val cy = grid.rows / 2
        for (row in cy - 1..cy + 1) {
            for (col in cx - 1..cx + 1) {
                expect(grid.modules[row][col]).toBeTrue()
            }
        }
        Verdict.Pass
    }
    suite.add("aztec-code/BullseyeTest.ring-at-d-2-is-light-gap-ring") {
        val grid = encode("A")
        val cx = grid.cols / 2
        val cy = grid.rows / 2
        // Sample the four cardinal points at d=2
        expect(grid.modules[cy - 2][cx]).toBeFalse()
        expect(grid.modules[cy + 2][cx]).toBeFalse()
        expect(grid.modules[cy][cx - 2]).toBeFalse()
        expect(grid.modules[cy][cx + 2]).toBeFalse()
        Verdict.Pass
    }
    suite.add("aztec-code/BullseyeTest.ring-at-d-3-is-dark") {
        val grid = encode("A")
        val cx = grid.cols / 2
        val cy = grid.rows / 2
        // d=3 ring is DARK
        expect(grid.modules[cy - 3][cx]).toBeTrue()
        expect(grid.modules[cy + 3][cx]).toBeTrue()
        expect(grid.modules[cy][cx - 3]).toBeTrue()
        expect(grid.modules[cy][cx + 3]).toBeTrue()
        Verdict.Pass
    }
    suite.add("aztec-code/BullseyeTest.ring-at-d-4-is-light") {
        val grid = encode("A")
        val cx = grid.cols / 2
        val cy = grid.rows / 2
        expect(grid.modules[cy - 4][cx]).toBeFalse()
        expect(grid.modules[cy + 4][cx]).toBeFalse()
        Verdict.Pass
    }
    suite.add("aztec-code/BullseyeTest.ring-at-d-5-outermost-bullseye-is-dark") {
        val grid = encode("A")
        val cx = grid.cols / 2
        val cy = grid.rows / 2
        expect(grid.modules[cy - 5][cx]).toBeTrue()
        expect(grid.modules[cy + 5][cx]).toBeTrue()
        expect(grid.modules[cy][cx - 5]).toBeTrue()
        expect(grid.modules[cy][cx + 5]).toBeTrue()
        Verdict.Pass
    }
}

private fun addOrientationMarkTest(suite: Suite) {
    suite.add("aztec-code/OrientationMarkTest.all-four-orientation-mark-corners-are-dark-in-compact-1-layer") {
        // Compact: bullseye radius = 5, mode ring radius = 6
        val grid = encode("A")
        val cx = grid.cols / 2
        val cy = grid.rows / 2
        val r = 6  // bullseyeRadius(compact=true) + 1
        expect(grid.modules[cy - r][cx - r]).toBeTrue()
        expect(grid.modules[cy - r][cx + r]).toBeTrue()
        expect(grid.modules[cy + r][cx + r]).toBeTrue()
        expect(grid.modules[cy + r][cx - r]).toBeTrue()
        Verdict.Pass
    }
}

private fun addErrorHandlingTest(suite: Suite) {
    suite.add("aztec-code/ErrorHandlingTest.oversized-input-throws-InputTooLong") {
        // 2000 bytes well exceeds any symbol capacity
        val bigInput = "X".repeat(2000)
        expectThrown {
            encode(bigInput)
        }.toThrow()
        Verdict.Pass
    }
    suite.add("aztec-code/ErrorHandlingTest.empty-string-encodes-successfully") {
        val grid = encode("")
        expect(grid).toBeNotNull()
        grid!!  // smart-cast to non-null, as assertNotNull did
        expect(grid.rows >= 15).toBeTrue()
        Verdict.Pass
    }
}

private fun addImmutabilityTest(suite: Suite) {
    suite.add("aztec-code/ImmutabilityTest.outer-module-list-is-unmodifiable") {
        val grid = encode("A")
        val mutableList = grid.modules as? MutableList<*>
        if (mutableList != null) {
            expectThrown {
                @Suppress("UNCHECKED_CAST")
                (grid.modules as MutableList<Any>).removeAt(0)
            }.toThrow()
        }
        // If not cast-able to MutableList, it's already immutable — pass.
        Verdict.Pass
    }
    suite.add("aztec-code/ImmutabilityTest.inner-row-lists-are-unmodifiable") {
        val grid = encode("A")
        val firstRow = grid.modules[0]
        val mutableRow = firstRow as? MutableList<*>
        if (mutableRow != null) {
            expectThrown {
                @Suppress("UNCHECKED_CAST")
                (firstRow as MutableList<Boolean>)[0] = !firstRow[0]
            }.toThrow()
        }
        Verdict.Pass
    }
}

private fun addCrossLanguageCorpus(suite: Suite) {
    listOf(
        listOf<Any>("A", 15),
        listOf<Any>("Hello World", 19),
        listOf<Any>("https://example.com", 23),
        listOf<Any>("01234567890123456789", 23),
    ).forEachIndexed { idx, row ->
        suite.add("aztec-code/CrossLanguageCorpus.corpus-inputs-produce-expected-symbol-sizes-$idx") {
            val input = row[0] as String
            val expectedSize = row[1] as Int

            val grid = encode(input)
            expect(grid.rows).toBe(expectedSize)
            Verdict.Pass
        }
    }
    suite.add("aztec-code/CrossLanguageCorpus.corpus-input-Hello-World-is-deterministic-across-calls") {
        val g1 = encode("Hello World")
        val g2 = encode("Hello World")
        expect(gridToString(g2)).toBe(gridToString(g1))
        Verdict.Pass
    }
    suite.add("aztec-code/CrossLanguageCorpus.corpus-URL-input-encodes-successfully") {
        val grid = encode("https://example.com")
        expect(grid).toBeNotNull()
        grid!!  // smart-cast to non-null, as assertNotNull did
        expect(grid.rows >= 15).toBeTrue()
        Verdict.Pass
    }
    suite.add("aztec-code/CrossLanguageCorpus.corpus-digit-heavy-string-encodes-successfully") {
        val grid = encode("01234567890123456789")
        expect(grid).toBeNotNull()
        grid!!  // smart-cast to non-null, as assertNotNull did
        expect(grid.rows >= 15).toBeTrue()
        Verdict.Pass
    }
}

private fun addVariantSelectionTest(suite: Suite) {
    suite.add("aztec-code/VariantSelectionTest.short-string-uses-compact-symbol") {
        // A single character should fit in compact 1-layer
        val spec = selectSymbol(encodeBytesAsBits("A".toByteArray()).size, 23)
        expect(spec.compact).toBeTrue()
        Verdict.Pass
    }
    suite.add("aztec-code/VariantSelectionTest.medium-string-may-use-compact-or-full") {
        // Just verify it encodes without error
        val grid = encode("The quick brown fox jumps over the lazy dog")
        expect(grid).toBeNotNull()
        grid!!  // smart-cast to non-null, as assertNotNull did
        expect(grid.rows >= 15).toBeTrue()
        Verdict.Pass
    }
    suite.add("aztec-code/VariantSelectionTest.very-long-string-uses-full-symbol") {
        // 100 bytes
        val input = "X".repeat(100)
        val grid = encode(input)
        // Full symbol minimum size is 19×19
        expect(grid.rows >= 19).toBeTrue()
        Verdict.Pass
    }
}

private fun addPaddingTest(suite: Suite) {
    suite.add("aztec-code/PaddingTest.padToBytes-produces-exactly-targetBytes-8-bits") {
        val bits = intArrayOf(1, 0, 1)
        val padded = padToBytes(bits, 3)
        expect(padded.size).toBe(24)
        Verdict.Pass
    }
    suite.add("aztec-code/PaddingTest.padToBytes-preserves-leading-bits") {
        val bits = intArrayOf(1, 0, 1)
        val padded = padToBytes(bits, 1)
        expect(padded[0]).toBe(1)
        expect(padded[1]).toBe(0)
        expect(padded[2]).toBe(1)
        Verdict.Pass
    }
    suite.add("aztec-code/PaddingTest.padToBytes-pads-with-zeros") {
        val bits = intArrayOf(1)
        val padded = padToBytes(bits, 1)
        expect(padded.size).toBe(8)
        expect(padded[0]).toBe(1)
        for (i in 1..7) expect(padded[i]).toBe(0)
        Verdict.Pass
    }
    suite.add("aztec-code/PaddingTest.padToBytes-truncates-if-bits-already-longer") {
        val bits = IntArray(100) { 1 }
        val padded = padToBytes(bits, 8)
        expect(padded.size).toBe(64)
        Verdict.Pass
    }
}

fun buildSuite(): Suite {
    val suite = Suite()

    addVersionTest(suite)

    addErrorHierarchyTest(suite)

    addGf16ArithmeticTest(suite)

    addGf256ArithmeticTest(suite)

    addBitStuffingTest(suite)

    addBinaryShiftTest(suite)

    addSymbolSizeTest(suite)

    addModeMessageTest(suite)

    addGeometryTest(suite)

    addEncodeSmoke(suite)

    addGridSizeTest(suite)

    addBullseyeTest(suite)

    addOrientationMarkTest(suite)

    addErrorHandlingTest(suite)

    addImmutabilityTest(suite)

    addCrossLanguageCorpus(suite)

    addVariantSelectionTest(suite)

    addPaddingTest(suite)

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
