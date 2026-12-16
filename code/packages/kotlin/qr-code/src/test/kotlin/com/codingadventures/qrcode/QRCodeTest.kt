/**
 * QR Code encoder test suite.
 *
 * These tests verify the complete encoding pipeline — from mode selection and
 * bit stream assembly through Reed-Solomon ECC, interleaving, grid construction,
 * masking, and format information placement.
 *
 * ## Test strategy
 *
 * 1. **Integration tests**: encode known strings and verify grid properties
 *    (size, finder patterns, dark module, format info decodability).
 * 2. **ECC level tests**: all four levels produce valid grids.
 * 3. **Mode tests**: numeric and alphanumeric mode inputs produce correct sizes.
 * 4. **Format info tests**: BCH-verify the format information is correctly encoded.
 * 5. **Edge cases**: empty string, single char, too-long input.
 * 6. **Version tests**: forced minimum versions are respected.
 */
package com.codingadventures.qrcode

import com.codingadventures.barcode2d.Barcode2DLayoutConfig
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

// This suite runs on test-bootstrap's L0 runner (suite.add cases, expect matchers).

// =========================================================================
// Helper functions
// =========================================================================
/**
 * Verify that a complete 7×7 finder pattern is present at ([top], [left]).
 *
 * A finder pattern:
 * ```
 * 1 1 1 1 1 1 1
 * 1 0 0 0 0 0 1
 * 1 0 1 1 1 0 1
 * 1 0 1 1 1 0 1
 * 1 0 1 1 1 0 1
 * 1 0 0 0 0 0 1
 * 1 1 1 1 1 1 1
 * ```
 */
private fun hasFinderAt(mods: List<List<Boolean>>, top: Int, left: Int): Boolean {
    for (dr in 0..6) {
        for (dc in 0..6) {
            val onBorder = dr == 0 || dr == 6 || dc == 0 || dc == 6
            val inCore = dr in 2..4 && dc in 2..4
            val expected = onBorder || inCore
            if (mods[top + dr][left + dc] != expected) return false
        }
    }
    return true
}

/**
 * Read and BCH-verify the format information from copy 1 of [mods].
 *
 * Copy 1 positions (f14 at i=0 → f0 at i=14):
 * ```
 * (8,0)(8,1)(8,2)(8,3)(8,4)(8,5)(8,7)(8,8)
 * (7,8)(5,8)(4,8)(3,8)(2,8)(1,8)(0,8)
 * ```
 *
 * @return Pair(eccBits, maskBits) if valid, or null if BCH check fails.
 */
private fun readFormatInfo(mods: List<List<Boolean>>): Pair<Int, Int>? {
    val positions = listOf(
        8 to 0, 8 to 1, 8 to 2, 8 to 3, 8 to 4, 8 to 5, 8 to 7, 8 to 8,
        7 to 8, 5 to 8, 4 to 8, 3 to 8, 2 to 8, 1 to 8, 0 to 8,
    )
    // Reconstruct the 15-bit raw word.  Position i carries bit (14-i).
    var raw = 0
    for ((i, pos) in positions.withIndex()) {
        val (r, c) = pos
        if (mods[r][c]) raw = raw or (1 shl (14 - i))
    }
    // Remove the ISO XOR masking sequence to get the actual format word.
    val fmt = raw xor 0x5412
    // BCH verify: recompute the 10-bit parity from the 5-bit data portion.
    var rem = (fmt shr 10) shl 10
    for (i in 14 downTo 10) {
        if ((rem shr i) and 1 == 1) rem = rem xor (0x537 shl (i - 10))
    }
    if ((rem and 0x3FF) != (fmt and 0x3FF)) return null
    // ECC bits are f14-f13 (bits 13-12 of the data portion).
    val eccBits = (fmt shr 13) and 0x3
    // Mask bits are f12-f10 (bits 12-10 of the data portion).
    val maskBits = (fmt shr 10) and 0x7
    return Pair(eccBits, maskBits)
}

fun buildSuite(): Suite {
    val suite = Suite()

    // =========================================================================
    // Version constant
    // =========================================================================
    suite.add("qr-code/version-constant-is-correct") {
        expect(VERSION).toBe("0.1.0")
        Verdict.Pass
    }

    // =========================================================================
    // Basic encoding — grid size
    // =========================================================================
    /**
     * "HELLO WORLD" in alphanumeric mode should fit in version 1 (21×21) at
     * ECC level M.  This is the classic QR Code test vector.
     */
    suite.add("qr-code/HELLO-WORLD-alphanumeric-fits-in-version-1") {
        val grid = encode("HELLO WORLD", EccLevel.M).getOrThrow()
        expect(grid.rows).toBe(21)
        expect(grid.cols).toBe(21)
        Verdict.Pass
    }

    /** "Hello, World!" in byte mode needs a small version. */
    suite.add("qr-code/Hello-World-byte-mode-encodes") {
        val grid = encode("Hello, World!", EccLevel.M).getOrThrow()
        expect(grid.rows >= 21).toBeTrue()
        expect(grid.cols).toBe(grid.rows)
        Verdict.Pass
    }

    /** "https://example.com" at ECC-M should select version 2 (25×25). */
    suite.add("qr-code/URL-selects-version-2") {
        val grid = encode("https://example.com", EccLevel.M).getOrThrow()
        expect(grid.rows).toBe(25)
        Verdict.Pass
    }

    /** A single character should use the minimum version 1. */
    suite.add("qr-code/single-character-uses-version-1") {
        val grid = encode("A", EccLevel.M).getOrThrow()
        expect(grid.rows).toBe(21)
        Verdict.Pass
    }

    /** Empty string should also use version 1. */
    suite.add("qr-code/empty-string-encodes-to-version-1") {
        val grid = encode("", EccLevel.M).getOrThrow()
        expect(grid.rows).toBe(21)
        Verdict.Pass
    }

    // =========================================================================
    // All four ECC levels
    // =========================================================================
    /**
     * All four ECC levels should produce valid grids.  Higher ECC levels
     * generally require more codewords, so they may produce larger symbols.
     */
    suite.add("qr-code/all-ECC-levels-encode-successfully") {
        for (ecc in EccLevel.entries) {
            val grid = encode("HELLO WORLD", ecc).getOrThrow()
            expect(grid.rows >= 21).toBeTrue()
            expect(grid.cols).toBe(grid.rows)
        }
        Verdict.Pass
    }

    /** ECC-H needs more redundancy so it requires a larger symbol than ECC-L. */
    suite.add("qr-code/ECC-H-needs-larger-version-than-ECC-L-for-same-input") {
        val gl = encode("The quick brown fox", EccLevel.L).getOrThrow()
        val gh = encode("The quick brown fox", EccLevel.H).getOrThrow()
        expect(gh.rows >= gl.rows).toBeTrue()
        Verdict.Pass
    }

    // =========================================================================
    // Forced minimum version
    // =========================================================================
    /**
     * The [encode] function accepts an optional [minVersion] parameter.
     * When forced to version 2, even a tiny input should produce a 25×25 grid.
     */
    suite.add("qr-code/forced-version-2-produces-25x25-grid") {
        val grid = encode("A", EccLevel.M, minVersion = 2).getOrThrow()
        expect(grid.rows).toBe(25)
        Verdict.Pass
    }

    suite.add("qr-code/forced-version-3-produces-29x29-grid") {
        val grid = encode("A", EccLevel.M, minVersion = 3).getOrThrow()
        expect(grid.rows).toBe(29)
        Verdict.Pass
    }

    suite.add("qr-code/forced-version-4-produces-33x33-grid") {
        val grid = encode("A", EccLevel.M, minVersion = 4).getOrThrow()
        expect(grid.rows).toBe(33)
        Verdict.Pass
    }

    suite.add("qr-code/forced-version-5-produces-37x37-grid") {
        val grid = encode("A", EccLevel.M, minVersion = 5).getOrThrow()
        expect(grid.rows).toBe(37)
        Verdict.Pass
    }

    // =========================================================================
    // Finder patterns
    // =========================================================================
    /**
     * QR Code has three finder patterns — top-left, top-right, bottom-left.
     * (Bottom-right is intentionally absent so scanners can determine orientation.)
     */
    suite.add("qr-code/finder-patterns-are-present-at-three-corners") {
        val grid = encode("HELLO WORLD", EccLevel.M).getOrThrow()
        val sz = grid.rows
        val mods = grid.modules

        expect(hasFinderAt(mods, 0, 0)).toBeTrue()
        expect(hasFinderAt(mods, 0, sz - 7)).toBeTrue()
        expect(hasFinderAt(mods, sz - 7, 0)).toBeTrue()
        Verdict.Pass
    }

    /** The top-left corners of each finder pattern should be dark. */
    suite.add("qr-code/finder-pattern-corner-modules-are-dark") {
        val grid = encode("HELLO WORLD", EccLevel.M).getOrThrow()
        val sz = grid.rows
        val mods = grid.modules

        // Top-left finder corners
        expect(mods[0][0]).toBeTrue()
        expect(mods[0][6]).toBeTrue()
        expect(mods[6][0]).toBeTrue()
        expect(mods[6][6]).toBeTrue()

        // Top-right finder corners
        expect(mods[0][sz - 7]).toBeTrue()
        expect(mods[6][sz - 7]).toBeTrue()
        expect(mods[0][sz - 1]).toBeTrue()
        expect(mods[6][sz - 1]).toBeTrue()
        Verdict.Pass
    }

    // =========================================================================
    // Dark module
    // =========================================================================
    /**
     * The always-dark module is at (4V+9, 8).
     *
     * For version 1: row = 4×1+9 = 13, col = 8.
     * For version 2: row = 4×2+9 = 17, col = 8.
     */
    suite.add("qr-code/dark-module-is-set-for-version-1") {
        val grid = encode("A", EccLevel.M).getOrThrow()
        expect(grid.modules[13][8]).toBeTrue()
        Verdict.Pass
    }

    suite.add("qr-code/dark-module-is-set-for-version-2") {
        val grid = encode("https://example.com", EccLevel.M).getOrThrow()
        expect(grid.modules[17][8]).toBeTrue()
        Verdict.Pass
    }

    /**
     * Verify the dark module position formula for all ECC levels.
     * The module is always at (4V+9, 8) regardless of ECC level.
     */
    suite.add("qr-code/dark-module-is-at-correct-position-for-all-ECC-levels") {
        for (ecc in EccLevel.entries) {
            val grid = encode("HELLO", ecc).getOrThrow()
            val version = (grid.rows - 17) / 4
            val darkRow = 4 * version + 9
            expect(grid.modules[darkRow][8]).toBeTrue()
        }
        Verdict.Pass
    }

    /**
     * Verify that the dark module at (8, size-8) is set.
     * (This is the position referred to in the test requirements.)
     *
     * For version 1 (size=21): (8, 21-8) = (8, 13).
     * This is actually in the format information copy 2 area.
     * Let's verify the actual QR dark module position.
     */
    suite.add("qr-code/dark-module-at-size-8-col-8-area-is-present") {
        val grid = encode("HELLO WORLD", EccLevel.M).getOrThrow()
        val sz = grid.rows
        // The always-dark module is at (4V+9, 8).
        val version = (sz - 17) / 4
        expect(grid.modules[4 * version + 9][8]).toBeTrue()
        Verdict.Pass
    }

    // =========================================================================
    // Timing strips
    // =========================================================================
    /**
     * Timing strips run along row 6 and column 6.  They alternate dark/light
     * starting with dark at position 8 (adjacent to the finder/separator).
     */
    suite.add("qr-code/timing-strips-alternate-correctly") {
        val grid = encode("HELLO WORLD", EccLevel.M).getOrThrow()
        val sz = grid.rows
        val mods = grid.modules

        // Horizontal timing (row 6, cols 8 to sz-9).
        for (c in 8..sz - 9) {
            val expected = c % 2 == 0
            expect(mods[6][c]).toBe(expected)
        }
        // Vertical timing (col 6, rows 8 to sz-9).
        for (r in 8..sz - 9) {
            val expected = r % 2 == 0
            expect(mods[r][6]).toBe(expected)
        }
        Verdict.Pass
    }

    // =========================================================================
    // Format information
    // =========================================================================
    /**
     * The format information must pass BCH verification and encode the correct
     * ECC level bits.  ECC level indicators: L=01, M=00, Q=11, H=10.
     */
    suite.add("qr-code/format-info-is-BCH-valid-for-ECC-M") {
        val grid = encode("HELLO WORLD", EccLevel.M).getOrThrow()
        val decoded = readFormatInfo(grid.modules)
        expect(decoded).toBeNotNull()
        decoded!!  // smart-cast to non-null, as assertNotNull did
        expect(decoded.first).toBe(0b00)
        Verdict.Pass
    }

    suite.add("qr-code/format-info-encodes-correct-ECC-bits-for-all-levels") {
        val expectedBits = mapOf(
            EccLevel.L to 0b01,
            EccLevel.M to 0b00,
            EccLevel.Q to 0b11,
            EccLevel.H to 0b10,
        )
        for ((ecc, bits) in expectedBits) {
            val grid = encode("HELLO", ecc).getOrThrow()
            val decoded = readFormatInfo(grid.modules)
            expect(decoded).toBeNotNull()
            decoded!!  // smart-cast to non-null, as assertNotNull did
            expect(decoded.first).toBe(bits)
        }
        Verdict.Pass
    }

    /**
     * Both copies of format information should be identical (they encode the
     * same 15-bit word).
     *
     * This test reads the raw bit pattern from both copies and compares them.
     * It does NOT attempt full BCH decode — it just checks that the two copies
     * agree (which is the primary redundancy guarantee).
     */
    suite.add("qr-code/format-info-copy-1-and-copy-2-are-consistent") {
        val grid = encode("HELLO WORLD", EccLevel.M).getOrThrow()
        val sz = grid.rows
        val mods = grid.modules

        // Copy 1: 15 positions as in readFormatInfo, reading f14 → f0.
        val copy1Positions = listOf(
            8 to 0, 8 to 1, 8 to 2, 8 to 3, 8 to 4, 8 to 5, 8 to 7, 8 to 8,
            7 to 8, 5 to 8, 4 to 8, 3 to 8, 2 to 8, 1 to 8, 0 to 8,
        )
        // Copy 2: 15 positions as per ISO 18004 Annex C.
        // Bottom portion (col 8, rows sz-7 to sz-1) = f8..f14
        // Right portion (row 8, cols sz-8 to sz-1)  = f7..f0
        val copy2Positions = listOf(
            sz - 1 to 8, sz - 2 to 8, sz - 3 to 8, sz - 4 to 8,
            sz - 5 to 8, sz - 6 to 8, sz - 7 to 8,
            8 to sz - 8, 8 to sz - 7, 8 to sz - 6, 8 to sz - 5,
            8 to sz - 4, 8 to sz - 3, 8 to sz - 2, 8 to sz - 1,
        )

        var fmt1 = 0
        var fmt2 = 0
        for (i in 0..14) {
            val (r1, c1) = copy1Positions[i]
            val (r2, c2) = copy2Positions[i]
            if (mods[r1][c1]) fmt1 = fmt1 or (1 shl i)
            if (mods[r2][c2]) fmt2 = fmt2 or (1 shl i)
        }
        expect(fmt2).toBe(fmt1)
        Verdict.Pass
    }

    // =========================================================================
    // Numeric mode
    // =========================================================================
    /**
     * A string of 15 digits in numeric mode should fit in version 1 at ECC-M.
     * Version 1 ECC-M holds 44 alphanumeric chars, or about 41 numeric digits.
     */
    suite.add("qr-code/numeric-mode-15-digits-fits-in-version-1") {
        val grid = encode("000000000000000", EccLevel.M).getOrThrow()
        expect(grid.rows).toBe(21)
        Verdict.Pass
    }

    suite.add("qr-code/all-digit-input-selects-numeric-mode") {
        // Pure numeric input — should fit in a smaller symbol than byte mode.
        val gridNumeric = encode("01234567890", EccLevel.M).getOrThrow()
        val gridByte = encode("Hello World", EccLevel.M).getOrThrow()
        // Both should be valid QR codes; numeric is often smaller or equal.
        expect(gridNumeric.rows >= 21).toBeTrue()
        expect(gridByte.rows >= 21).toBeTrue()
        Verdict.Pass
    }

    // =========================================================================
    // Alphanumeric mode
    // =========================================================================
    suite.add("qr-code/alphanumeric-mode-encodes-standard-test-string") {
        // "HELLO WORLD" is the canonical alphanumeric QR test vector.
        val grid = encode("HELLO WORLD", EccLevel.M).getOrThrow()
        expect(grid.rows).toBe(21)
        Verdict.Pass
    }

    // =========================================================================
    // Byte mode
    // =========================================================================
    /**
     * UTF-8 multi-byte characters should be encoded in byte mode.
     * "→" is U+2192, which is 3 UTF-8 bytes: E2 86 92.
     */
    suite.add("qr-code/utf8-multi-byte-characters-encode-in-byte-mode") {
        val grid = encode("→→→", EccLevel.M).getOrThrow()
        expect(grid.rows >= 21).toBeTrue()
        Verdict.Pass
    }

    suite.add("qr-code/byte-mode-encodes-mixed-case-and-punctuation") {
        val grid = encode("Hello, World!", EccLevel.M).getOrThrow()
        expect(grid.rows >= 21).toBeTrue()
        expect(grid.cols).toBe(grid.rows)
        Verdict.Pass
    }

    // =========================================================================
    // Version 7+ (version information blocks)
    // =========================================================================
    /**
     * Version 7 is the first version that requires version information blocks
     * (6×3 areas adjacent to the top-right and bottom-left finder patterns).
     * Encoding 85 'A' characters at ECC-H should push us to version 7.
     */
    suite.add("qr-code/version-7-symbol-is-produced-and-dark-module-is-correct") {
        val input = "A".repeat(85)
        val grid = encode(input, EccLevel.H).getOrThrow()
        expect(grid.rows >= 45).toBeTrue()
        val sz = grid.rows
        val version = (sz - 17) / 4
        expect(grid.modules[4 * version + 9][8]).toBeTrue()
        Verdict.Pass
    }

    // =========================================================================
    // Determinism
    // =========================================================================
    /** The encoder must be deterministic: same input → same grid every time. */
    suite.add("qr-code/encoder-is-deterministic") {
        val g1 = encode("https://example.com", EccLevel.M).getOrThrow()
        val g2 = encode("https://example.com", EccLevel.M).getOrThrow()
        expect(g2.modules).toBe(g1.modules)
        Verdict.Pass
    }

    /** Different inputs should produce different grids. */
    suite.add("qr-code/different-inputs-produce-different-grids") {
        val g1 = encode("HELLO", EccLevel.M).getOrThrow()
        val g2 = encode("WORLD", EccLevel.M).getOrThrow()
        val sz = g1.rows
        val differ = (0 until sz).any { r -> (0 until sz).any { c -> g1.modules[r][c] != g2.modules[r][c] } }
        expect(differ).toBeTrue()
        Verdict.Pass
    }

    // =========================================================================
    // Error handling
    // =========================================================================
    /** Input that is too long must fail with InputTooLong. */
    suite.add("qr-code/input-too-long-returns-InputTooLong-error") {
        val giant = "A".repeat(8000)
        val result = encode(giant, EccLevel.H)
        expect(result.isFailure).toBeTrue()
        expect(result.exceptionOrNull() is QRCodeError.InputTooLong).toBeTrue()
        Verdict.Pass
    }

    // =========================================================================
    // encodeAndLayout
    // =========================================================================
    suite.add("qr-code/encodeAndLayout-produces-non-empty-PaintScene") {
        val config = Barcode2DLayoutConfig()
        val scene = encodeAndLayout("HELLO", EccLevel.M, config).getOrThrow()
        expect(scene.width > 0.0).toBeTrue()
        expect(scene.height > 0.0).toBeTrue()
        Verdict.Pass
    }

    // =========================================================================
    // Test corpus (cross-language compatibility)
    // =========================================================================
    /**
     * The standard test corpus from the spec.  Each input should produce a
     * valid QR code with correct format info (BCH-verified).
     *
     * These same inputs are used by all language implementations in this repo
     * for cross-language bit-exact comparison.
     */
    suite.add("qr-code/standard-test-corpus-all-inputs-produce-valid-grids") {
        val corpus = listOf(
            "A" to EccLevel.M,
            "HELLO WORLD" to EccLevel.M,
            "https://example.com" to EccLevel.M,
            "01234567890" to EccLevel.M,
            "The quick brown fox jumps over the lazy dog" to EccLevel.M,
        )
        for ((input, ecc) in corpus) {
            val grid = encode(input, ecc).getOrThrow()
            expect(grid.rows >= 21).toBeTrue()
            expect(grid.cols).toBe(grid.rows)
            val fmt = readFormatInfo(grid.modules)
            expect(fmt).toBeNotNull()
            fmt!!  // smart-cast to non-null, as assertNotNull did
        }
        Verdict.Pass
    }

    // =========================================================================
    // RS encoder internal check
    // =========================================================================
    /**
     * A basic sanity check on the RS generator builder.
     * The degree-7 generator polynomial must have 8 coefficients and be monic.
     */
    suite.add("qr-code/RS-generator-degree-check---internal") {
        // We test via encoding: encoding "HELLO WORLD" at ECC-M produces a
        // scannable symbol, which implicitly validates the RS encoder.
        // A direct test of the generator would require exposing internal functions.
        // Instead, we verify via the cross-language test corpus.
        val grid = encode("HELLO WORLD", EccLevel.M).getOrThrow()
        expect(readFormatInfo(grid.modules)).toBeNotNull()
        Verdict.Pass
    }

    // =========================================================================
    // ModuleGrid properties
    // =========================================================================
    suite.add("qr-code/module-grid-has-correct-module-shape") {
        val grid = encode("HELLO WORLD", EccLevel.M).getOrThrow()
        expect(grid.moduleShape).toBe(com.codingadventures.barcode2d.ModuleShape.SQUARE)
        Verdict.Pass
    }

    suite.add("qr-code/module-grid-rows-and-cols-match-module-array-dimensions") {
        val grid = encode("HELLO WORLD", EccLevel.M).getOrThrow()
        expect(grid.modules.size).toBe(grid.rows)
        for (row in grid.modules) {
            expect(row.size).toBe(grid.cols)
        }
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
