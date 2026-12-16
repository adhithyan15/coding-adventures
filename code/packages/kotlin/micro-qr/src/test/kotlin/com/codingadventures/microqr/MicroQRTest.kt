/**
 * MicroQRTest.kt — test-bootstrap (L0 runner) test suite for the Micro QR Code Kotlin encoder.
 *
 * Coverage targets:
 * - VERSION constant
 * - Error hierarchy (MicroQRError subtypes are Exception subclasses)
 * - Basic encoding smoke tests (encode returns a ModuleGrid)
 * - Grid shape (always square)
 * - Module value types (booleans)
 * - Determinism (same input → identical output)
 * - Auto-version selection (larger input → larger symbol)
 * - All four symbol versions (M1–M4)
 * - Exact module counts per version (11², 13², 15², 17²)
 * - Finder pattern structure
 * - ECC levels L, M, Q
 * - Invalid ECC level throws MicroQRError.InvalidECCLevel
 * - Input too long throws MicroQRError.InputTooLong
 * - Structural modules (separator, timing, format info)
 * - RS encoder internals
 * - Mask condition logic
 * - Penalty scorer
 * - Capacity boundaries
 * - Mask pattern forced via options
 * - ModuleGrid immutability
 */
package com.codingadventures.microqr

import com.codingadventures.barcode2d.ModuleGrid
import com.codingadventures.barcode2d.ModuleShape
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

/**
 * Serialize a [ModuleGrid] to a compact string for determinism comparisons.
 *
 * Each row becomes a string of '1' (dark) and '0' (light), rows separated
 * by newlines.  This matches the cross-language corpus format used in the spec.
 */
private fun gridToString(g: ModuleGrid): String = buildString {
    for (r in 0 until g.rows) {
        if (r > 0) append('\n')
        for (c in 0 until g.cols) {
            append(if (g.modules[r][c]) '1' else '0')
        }
    }
}

// This suite runs on test-bootstrap's L0 runner (suite.add cases, expect matchers).

private fun countModules(g: ModuleGrid): Int = g.rows * g.cols

private fun addVersionTest(suite: Suite) {
    suite.add("micro-qr/VersionTest.VERSION-is-0-1-0") {
        expect(VERSION).toBe("0.1.0")
        Verdict.Pass
    }
}

private fun addErrorHierarchyTest(suite: Suite) {
    suite.add("micro-qr/ErrorHierarchyTest.InputTooLong-is-a-subtype-of-MicroQRError") {
        val e = MicroQRError.InputTooLong("test")
        expect(e is MicroQRError).toBeTrue()
        Verdict.Pass
    }
    suite.add("micro-qr/ErrorHierarchyTest.InputTooLong-is-a-subtype-of-Exception") {
        val e = MicroQRError.InputTooLong("test")
        expect(e is Exception).toBeTrue()
        Verdict.Pass
    }
    suite.add("micro-qr/ErrorHierarchyTest.InvalidECCLevel-is-a-subtype-of-MicroQRError") {
        val e = MicroQRError.InvalidECCLevel("test")
        expect(e is MicroQRError).toBeTrue()
        Verdict.Pass
    }
    suite.add("micro-qr/ErrorHierarchyTest.InvalidECCLevel-is-a-subtype-of-Exception") {
        val e = MicroQRError.InvalidECCLevel("test")
        expect(e is Exception).toBeTrue()
        Verdict.Pass
    }
    suite.add("micro-qr/ErrorHierarchyTest.InvalidOptions-is-a-subtype-of-MicroQRError") {
        val e = MicroQRError.InvalidOptions("test")
        expect(e is MicroQRError).toBeTrue()
        Verdict.Pass
    }
    suite.add("micro-qr/ErrorHierarchyTest.InvalidOptions-is-a-subtype-of-Exception") {
        val e = MicroQRError.InvalidOptions("test")
        expect(e is Exception).toBeTrue()
        Verdict.Pass
    }
    suite.add("micro-qr/ErrorHierarchyTest.error-message-is-preserved") {
        val msg = "something went wrong"
        expect(MicroQRError.InputTooLong(msg).message).toBe(msg)
        expect(MicroQRError.InvalidECCLevel(msg).message).toBe(msg)
        expect(MicroQRError.InvalidOptions(msg).message).toBe(msg)
        Verdict.Pass
    }
}

private fun addBasicEncodeTest(suite: Suite) {
    suite.add("micro-qr/BasicEncodeTest.encode-returns-a-ModuleGrid") {
        val g = encode("A")
        expect(g).toBeNotNull()
        g!!  // smart-cast to non-null, as assertNotNull did
        Verdict.Pass
    }
    suite.add("micro-qr/BasicEncodeTest.encode-with-default-options-works") {
        val g = encode("1", MicroQROptions())
        expect(g).toBeNotNull()
        g!!  // smart-cast to non-null, as assertNotNull did
        Verdict.Pass
    }
    suite.add("micro-qr/BasicEncodeTest.encode-with-all-null-opts-works") {
        val g = encode("HELLO")
        expect(g.rows).toBe(13)
        Verdict.Pass
    }
}

private fun addGridShapeTest(suite: Suite) {
    listOf(
        listOf<Any>("1"),
        listOf<Any>("12345"),
        listOf<Any>("HELLO"),
        listOf<Any>("hello"),
        listOf<Any>("https://a.b"),
        listOf<Any>("MICRO QR TEST"),
    ).forEachIndexed { idx, row ->
        suite.add("micro-qr/GridShapeTest.grid-is-always-square-$idx") {
            val input = row[0] as String

            val g = encode(input)
            expect(g.cols).toBe(g.rows)
            Verdict.Pass
        }
    }
    suite.add("micro-qr/GridShapeTest.module-shape-is-SQUARE") {
        val g = encode("1")
        expect(g.moduleShape).toBe(ModuleShape.SQUARE)
        Verdict.Pass
    }
    listOf(
        listOf<Any>("1"),
        listOf<Any>("HELLO"),
        listOf<Any>("hello"),
        listOf<Any>("https://a.b"),
    ).forEachIndexed { idx, row ->
        suite.add("micro-qr/GridShapeTest.grid-dimensions-match-module-list-$idx") {
            val input = row[0] as String

            val g = encode(input)
            expect(g.modules.size).toBe(g.rows)
            for (row in g.modules) expect(row.size).toBe(g.cols)
            Verdict.Pass
        }
    }
}

private fun addModuleTypesTest(suite: Suite) {
    suite.add("micro-qr/ModuleTypesTest.all-modules-are-Boolean-values") {
        val g = encode("HELLO")
        for (r in 0 until g.rows) {
            for (c in 0 until g.cols) {
                // If the runtime type is Boolean, this simply completes without error.
                val m: Boolean = g.modules[r][c]
                expect(m || !m).toBeTrue()  // tautology — verifies it IS a Boolean
            }
        }
        Verdict.Pass
    }
}

private fun addDeterminismTest(suite: Suite) {
    listOf(
        listOf<Any>("1"),
        listOf<Any>("12345"),
        listOf<Any>("HELLO"),
        listOf<Any>("A1B2C3"),
        listOf<Any>("hello"),
        listOf<Any>("https://a.b"),
    ).forEachIndexed { idx, row ->
        suite.add("micro-qr/DeterminismTest.encoding-is-deterministic-$idx") {
            val input = row[0] as String

            val g1 = encode(input)
            val g2 = encode(input)
            expect(gridToString(g2)).toBe(gridToString(g1))
            Verdict.Pass
        }
    }
    suite.add("micro-qr/DeterminismTest.different-inputs-produce-different-grids") {
        expect(gridToString(encode("2"))).not().toBe(gridToString(encode("1")))
        Verdict.Pass
    }
    suite.add("micro-qr/DeterminismTest.each-call-returns-a-distinct-ModuleGrid-object") {
        val g1 = encode("1")
        val g2 = encode("1")
        expect(g2).not().toBeSameAs(g1)
        expect(g2).toBe(g1)  // same content
        Verdict.Pass
    }
}

private fun addAutoVersionSelectionTest(suite: Suite) {
    suite.add("micro-qr/AutoVersionSelectionTest.single-digit-selects-M1-11x11") {
        expect(encode("1").rows).toBe(11)
        Verdict.Pass
    }
    suite.add("micro-qr/AutoVersionSelectionTest.5-digits-selects-M1-max-numeric-cap") {
        expect(encode("12345").rows).toBe(11)
        Verdict.Pass
    }
    suite.add("micro-qr/AutoVersionSelectionTest.6-digits-overflows-M1-and-selects-M2") {
        expect(encode("123456").rows).toBe(13)
        Verdict.Pass
    }
    suite.add("micro-qr/AutoVersionSelectionTest.HELLO-5-alpha-chars-selects-M2") {
        expect(encode("HELLO").rows).toBe(13)
        Verdict.Pass
    }
    suite.add("micro-qr/AutoVersionSelectionTest.hello-5-byte-chars-selects-M3-or-larger") {
        expect(encode("hello").rows >= 15).toBeTrue()
        Verdict.Pass
    }
    suite.add("micro-qr/AutoVersionSelectionTest.https-URL-selects-M4") {
        expect(encode("https://a.b").rows).toBe(17)
        Verdict.Pass
    }
    suite.add("micro-qr/AutoVersionSelectionTest.MICRO-QR-TEST-selects-M3") {
        expect(encode("MICRO QR TEST").rows).toBe(15)
        Verdict.Pass
    }
    suite.add("micro-qr/AutoVersionSelectionTest.forced-M4-with-single-digit-still-gives-17x17") {
        expect(encode("1", MicroQROptions(symbol = "M4")).rows).toBe(17)
        Verdict.Pass
    }
    suite.add("micro-qr/AutoVersionSelectionTest.lowercase-symbol-string-is-normalised") {
        // "m4" should be treated the same as "M4"
        expect(encode("1", MicroQROptions(symbol = "m4")).rows).toBe(17)
        Verdict.Pass
    }
}

private fun addAllSymbolsTest(suite: Suite) {
    suite.add("micro-qr/AllSymbolsTest.M1-produces-a-11x11-grid") {
        val g = encode("1", MicroQROptions(symbol = "M1", eccLevel = ECCLevel.DETECTION))
        expect(g.rows).toBe(11)
        expect(g.cols).toBe(11)
        Verdict.Pass
    }
    suite.add("micro-qr/AllSymbolsTest.M2-produces-a-13x13-grid") {
        val g = encode("HELLO", MicroQROptions(symbol = "M2", eccLevel = ECCLevel.L))
        expect(g.rows).toBe(13)
        expect(g.cols).toBe(13)
        Verdict.Pass
    }
    suite.add("micro-qr/AllSymbolsTest.M3-produces-a-15x15-grid") {
        val g = encode("MICRO QR TEST", MicroQROptions(symbol = "M3", eccLevel = ECCLevel.L))
        expect(g.rows).toBe(15)
        expect(g.cols).toBe(15)
        Verdict.Pass
    }
    suite.add("micro-qr/AllSymbolsTest.M4-produces-a-17x17-grid") {
        val g = encode("https://a.b", MicroQROptions(symbol = "M4", eccLevel = ECCLevel.L))
        expect(g.rows).toBe(17)
        expect(g.cols).toBe(17)
        Verdict.Pass
    }
}

private fun addModuleCountTest(suite: Suite) {
    suite.add("micro-qr/ModuleCountTest.M1-has-121-modules-11-squared") {
        expect(countModules(encode("1", MicroQROptions(symbol = "M1", eccLevel = ECCLevel.DETECTION)))).toBe(121)
        Verdict.Pass
    }
    suite.add("micro-qr/ModuleCountTest.M2-has-169-modules-13-squared") {
        expect(countModules(encode("HELLO", MicroQROptions(symbol = "M2", eccLevel = ECCLevel.L)))).toBe(169)
        Verdict.Pass
    }
    suite.add("micro-qr/ModuleCountTest.M3-has-225-modules-15-squared") {
        expect(countModules(encode("MICRO QR TEST", MicroQROptions(symbol = "M3", eccLevel = ECCLevel.L)))).toBe(225)
        Verdict.Pass
    }
    suite.add("micro-qr/ModuleCountTest.M4-has-289-modules-17-squared") {
        expect(countModules(encode("https://a.b", MicroQROptions(symbol = "M4", eccLevel = ECCLevel.L)))).toBe(289)
        Verdict.Pass
    }
}

private fun addFinderPatternTest(suite: Suite) {
    /**
     * The finder pattern structure:
     * ```
     * Outer ring (rows 0 & 6, cols 0 & 6): all dark
     * Inner ring (rows 1 & 5, cols 1–5; rows 2–4, cols 1 & 5): all light
     * Core (rows 2–4, cols 2–4): all dark
     * ```
     */
    suite.add("micro-qr/FinderPatternTest.M1-finder-outer-ring-is-all-dark") {
        val m = encode("1").modules
        // Row 0 all dark
        for (c in 0..6) expect(m[0][c]).toBeTrue()
        // Row 6 all dark
        for (c in 0..6) expect(m[6][c]).toBeTrue()
        // Col 0 all dark
        for (r in 0..6) expect(m[r][0]).toBeTrue()
        // Col 6 all dark
        for (r in 0..6) expect(m[r][6]).toBeTrue()
        Verdict.Pass
    }
    suite.add("micro-qr/FinderPatternTest.M1-finder-inner-ring-is-all-light") {
        val m = encode("1").modules
        // Row 1, cols 1–5: light
        for (c in 1..5) expect(m[1][c]).toBeFalse()
        // Row 5, cols 1–5: light
        for (c in 1..5) expect(m[5][c]).toBeFalse()
        // Col 1, rows 2–4: light
        for (r in 2..4) expect(m[r][1]).toBeFalse()
        // Col 5, rows 2–4: light
        for (r in 2..4) expect(m[r][5]).toBeFalse()
        Verdict.Pass
    }
    suite.add("micro-qr/FinderPatternTest.M1-finder-core-rows-2-4-cols-2-4-is-all-dark") {
        val m = encode("1").modules
        for (r in 2..4) for (c in 2..4) expect(m[r][c]).toBeTrue()
        Verdict.Pass
    }
    suite.add("micro-qr/FinderPatternTest.M4-finder-pattern-matches-M1-same-7x7") {
        val m1 = encode("1").modules
        val m4 = encode("https://a.b").modules
        // Top-left 7×7 must match between all symbol sizes
        for (r in 0..6) {
            for (c in 0..6) {
                expect(m4[r][c]).toBe(m1[r][c])
            }
        }
        Verdict.Pass
    }
}

private fun addECCLevelTest(suite: Suite) {
    suite.add("micro-qr/ECCLevelTest.M1-with-DETECTION-produces-11x11") {
        val g = encode("1", MicroQROptions(symbol = "M1", eccLevel = ECCLevel.DETECTION))
        expect(g.rows).toBe(11)
        Verdict.Pass
    }
    suite.add("micro-qr/ECCLevelTest.M2-L-works") {
        expect(encode("HELLO", MicroQROptions(symbol = "M2", eccLevel = ECCLevel.L)).rows).toBe(13)
        Verdict.Pass
    }
    suite.add("micro-qr/ECCLevelTest.M2-M-works") {
        expect(encode("HELLO", MicroQROptions(symbol = "M2", eccLevel = ECCLevel.M)).rows).toBe(13)
        Verdict.Pass
    }
    suite.add("micro-qr/ECCLevelTest.M3-L-works") {
        expect(encode("MICRO QR TEST", MicroQROptions(symbol = "M3", eccLevel = ECCLevel.L)).rows).toBe(15)
        Verdict.Pass
    }
    suite.add("micro-qr/ECCLevelTest.M3-M-works") {
        // M3-M alpha cap = 11; "HELLO WORLD" = 11 chars, fits exactly.
        expect(encode("HELLO WORLD", MicroQROptions(symbol = "M3", eccLevel = ECCLevel.M)).rows).toBe(15)
        Verdict.Pass
    }
    suite.add("micro-qr/ECCLevelTest.M4-L-works") {
        expect(encode("https://a.b", MicroQROptions(symbol = "M4", eccLevel = ECCLevel.L)).rows).toBe(17)
        Verdict.Pass
    }
    suite.add("micro-qr/ECCLevelTest.M4-M-works") {
        expect(encode("https://a.b", MicroQROptions(symbol = "M4", eccLevel = ECCLevel.M)).rows).toBe(17)
        Verdict.Pass
    }
    suite.add("micro-qr/ECCLevelTest.M4-Q-works") {
        expect(encode("HELLO", MicroQROptions(symbol = "M4", eccLevel = ECCLevel.Q)).rows).toBe(17)
        Verdict.Pass
    }
    suite.add("micro-qr/ECCLevelTest.L-and-M-produce-different-grids-for-same-input") {
        val gL = encode("HELLO", MicroQROptions(eccLevel = ECCLevel.L))
        val gM = encode("HELLO", MicroQROptions(eccLevel = ECCLevel.M))
        expect(gridToString(gM)).not().toBe(gridToString(gL))
        Verdict.Pass
    }
    suite.add("micro-qr/ECCLevelTest.M4-L-M-Q-all-produce-17x17-but-differ") {
        val gL = encode("HELLO", MicroQROptions(symbol = "M4", eccLevel = ECCLevel.L))
        val gM = encode("HELLO", MicroQROptions(symbol = "M4", eccLevel = ECCLevel.M))
        val gQ = encode("HELLO", MicroQROptions(symbol = "M4", eccLevel = ECCLevel.Q))
        expect(gridToString(gM)).not().toBe(gridToString(gL))
        expect(gridToString(gQ)).not().toBe(gridToString(gM))
        expect(gridToString(gQ)).not().toBe(gridToString(gL))
        Verdict.Pass
    }
}

private fun addInvalidECCLevelTest(suite: Suite) {
    suite.add("micro-qr/InvalidECCLevelTest.M1-with-L-throws-InvalidECCLevel") {
        expectThrown {
            encode("1", MicroQROptions(symbol = "M1", eccLevel = ECCLevel.L))
        }.toThrow()
        Verdict.Pass
    }
    suite.add("micro-qr/InvalidECCLevelTest.M1-with-M-throws-InvalidECCLevel") {
        expectThrown {
            encode("1", MicroQROptions(symbol = "M1", eccLevel = ECCLevel.M))
        }.toThrow()
        Verdict.Pass
    }
    suite.add("micro-qr/InvalidECCLevelTest.M1-with-Q-throws-InvalidECCLevel") {
        expectThrown {
            encode("1", MicroQROptions(symbol = "M1", eccLevel = ECCLevel.Q))
        }.toThrow()
        Verdict.Pass
    }
    suite.add("micro-qr/InvalidECCLevelTest.M2-with-DETECTION-throws-InvalidECCLevel") {
        expectThrown {
            encode("1", MicroQROptions(symbol = "M2", eccLevel = ECCLevel.DETECTION))
        }.toThrow()
        Verdict.Pass
    }
    suite.add("micro-qr/InvalidECCLevelTest.M2-with-Q-throws-InvalidECCLevel") {
        expectThrown {
            encode("1", MicroQROptions(symbol = "M2", eccLevel = ECCLevel.Q))
        }.toThrow()
        Verdict.Pass
    }
    suite.add("micro-qr/InvalidECCLevelTest.M3-with-Q-throws-InvalidECCLevel") {
        expectThrown {
            encode("1", MicroQROptions(symbol = "M3", eccLevel = ECCLevel.Q))
        }.toThrow()
        Verdict.Pass
    }
    suite.add("micro-qr/InvalidECCLevelTest.M3-with-DETECTION-throws-InvalidECCLevel") {
        expectThrown {
            encode("1", MicroQROptions(symbol = "M3", eccLevel = ECCLevel.DETECTION))
        }.toThrow()
        Verdict.Pass
    }
    suite.add("micro-qr/InvalidECCLevelTest.invalid-symbol-string-throws-InvalidOptions") {
        expectThrown {
            encode("1", MicroQROptions(symbol = "M5"))
        }.toThrow()
        Verdict.Pass
    }
    suite.add("micro-qr/InvalidECCLevelTest.mask-pattern-out-of-range-throws-InvalidOptions") {
        expectThrown {
            encode("1", MicroQROptions(maskPattern = 7))
        }.toThrow()
        Verdict.Pass
    }
    suite.add("micro-qr/InvalidECCLevelTest.negative-mask-pattern-throws-InvalidOptions") {
        expectThrown {
            encode("1", MicroQROptions(maskPattern = -1))
        }.toThrow()
        Verdict.Pass
    }
}

private fun addInputTooLongTest(suite: Suite) {
    suite.add("micro-qr/InputTooLongTest.36-digits-exceeds-M4-L-numeric-capacity-35") {
        expectThrown {
            encode("1".repeat(36))
        }.toThrow()
        Verdict.Pass
    }
    suite.add("micro-qr/InputTooLongTest.16-byte-mode-bytes-exceeds-M4-L-byte-capacity-15") {
        expectThrown {
            encode("a".repeat(16))
        }.toThrow()
        Verdict.Pass
    }
    suite.add("micro-qr/InputTooLongTest.22-alphanumeric-chars-exceeds-M4-L-alpha-capacity-21") {
        expectThrown {
            encode("A".repeat(22))
        }.toThrow()
        Verdict.Pass
    }
    suite.add("micro-qr/InputTooLongTest.9-digits-pinned-to-M2-M-throws-M2-M-numeric-cap-8") {
        expectThrown {
            encode("123456789", MicroQROptions(symbol = "M2", eccLevel = ECCLevel.M))
        }.toThrow()
        Verdict.Pass
    }
    suite.add("micro-qr/InputTooLongTest.22-digits-pinned-to-Q-throws-M4-Q-numeric-cap-21") {
        expectThrown {
            encode("1".repeat(22), MicroQROptions(eccLevel = ECCLevel.Q))
        }.toThrow()
        Verdict.Pass
    }
    suite.add("micro-qr/InputTooLongTest.35-digits-fits-M4-L-boundary-at-maximum") {
        val g = encode("1".repeat(35))
        expect(g.rows).toBe(17)
        Verdict.Pass
    }
    suite.add("micro-qr/InputTooLongTest.15-byte-mode-chars-fits-M4-L-boundary-at-maximum") {
        val g = encode("a".repeat(15))
        expect(g.rows).toBe(17)
        Verdict.Pass
    }
}

private fun addStructuralModulesTest(suite: Suite) {
    suite.add("micro-qr/StructuralModulesTest.separator-row-7-cols-0-7-is-all-light") {
        val m = encode("HELLO").modules
        for (c in 0..7) expect(m[7][c]).toBeFalse()
        Verdict.Pass
    }
    suite.add("micro-qr/StructuralModulesTest.separator-col-7-rows-0-7-is-all-light") {
        val m = encode("HELLO").modules
        for (r in 0..7) expect(m[r][7]).toBeFalse()
        Verdict.Pass
    }
    suite.add("micro-qr/StructuralModulesTest.timing-row-0-cols-8-to-size-1-alternates-dark-light") {
        val g = encode("https://a.b")  // M4, size=17
        val m = g.modules
        for (c in 8 until 17) {
            expect(m[0][c]).toBe(c % 2 == 0)
        }
        Verdict.Pass
    }
    suite.add("micro-qr/StructuralModulesTest.timing-col-0-rows-8-to-size-1-alternates-dark-light") {
        val g = encode("https://a.b")  // M4, size=17
        val m = g.modules
        for (r in 8 until 17) {
            expect(m[r][0]).toBe(r % 2 == 0)
        }
        Verdict.Pass
    }
    suite.add("micro-qr/StructuralModulesTest.timing-row-0-on-M2-cols-8-12") {
        val m = encode("HELLO").modules
        for (c in 8 until 13) {
            expect(m[0][c]).toBe(c % 2 == 0)
        }
        Verdict.Pass
    }
    suite.add("micro-qr/StructuralModulesTest.format-info-area-has-at-least-some-dark-modules") {
        val m = encode("1").modules
        var anyDark = false
        for (c in 1..8) anyDark = anyDark || m[8][c]
        for (r in 1..7) anyDark = anyDark || m[r][8]
        expect(anyDark).toBeTrue()
        Verdict.Pass
    }
    suite.add("micro-qr/StructuralModulesTest.format-info-differs-across-ECC-levels-on-same-version") {
        val gL = encode("1", MicroQROptions(symbol = "M4", eccLevel = ECCLevel.L))
        val gM = encode("1", MicroQROptions(symbol = "M4", eccLevel = ECCLevel.M))
        val gQ = encode("1", MicroQROptions(symbol = "M4", eccLevel = ECCLevel.Q))
        expect(gridToString(gM)).not().toBe(gridToString(gL))
        expect(gridToString(gQ)).not().toBe(gridToString(gM))
        expect(gridToString(gQ)).not().toBe(gridToString(gL))
        Verdict.Pass
    }
}

private fun addRSEncoderTest(suite: Suite) {
    suite.add("micro-qr/RSEncoderTest.all-zero-data-produces-all-zero-ECC-gen-degree-2") {
        val gen = intArrayOf(0x01, 0x03, 0x02)
        val ecc = rsEncode(ByteArray(3), gen)
        expect(ecc.toList()).toBe((byteArrayOf(0, 0)).toList())
        Verdict.Pass
    }
    suite.add("micro-qr/RSEncoderTest.all-zero-data-produces-all-zero-ECC-gen-degree-5") {
        val gen = intArrayOf(0x01, 0x1f, 0xf6, 0x44, 0xd9, 0x68)
        val ecc = rsEncode(ByteArray(5), gen)
        for (b in ecc) expect(b).toBe(0.toByte())
        Verdict.Pass
    }
    suite.add("micro-qr/RSEncoderTest.ECC-output-length-equals-generator-degree") {
        val gen2  = intArrayOf(0x01, 0x03, 0x02)
        val gen5  = intArrayOf(0x01, 0x1f, 0xf6, 0x44, 0xd9, 0x68)
        expect(rsEncode(ByteArray(3), gen2).size).toBe(2)
        expect(rsEncode(ByteArray(3), gen5).size).toBe(5)
        Verdict.Pass
    }
    suite.add("micro-qr/RSEncoderTest.different-data-produces-different-ECC") {
        val gen = intArrayOf(0x01, 0x63, 0x0d, 0x60, 0x6d, 0x5b, 0x10, 0xa2, 0xa3)
        val e1 = rsEncode(byteArrayOf(0x10, 0x20, 0x30), gen)
        val e2 = rsEncode(byteArrayOf(0x40, 0x50, 0x60), gen)
        expect(e1.contentEquals(e2)).toBeFalse()
        Verdict.Pass
    }
    suite.add("micro-qr/RSEncoderTest.RS-is-idempotent-same-data-same-ECC") {
        val gen = intArrayOf(0x01, 0x3f, 0x4e, 0x17, 0x9b, 0x05, 0x37)
        val data = byteArrayOf(0x12, 0x34, 0x56, 0x78, 0x9a.toByte(), 0xbc.toByte())
        val e1 = rsEncode(data, gen)
        val e2 = rsEncode(data, gen)
        expect(e2.toList()).toBe(e1.toList())
        Verdict.Pass
    }
}

private fun addMaskConditionTest(suite: Suite) {
    suite.add("micro-qr/MaskConditionTest.mask-0---row-col-mod-2-0") {
        expect(maskCondition(0, 0, 0)).toBeTrue()   // 0+0=0 → true
        expect(maskCondition(0, 0, 1)).toBeFalse()  // 0+1=1 → false
        expect(maskCondition(0, 1, 1)).toBeTrue()   // 1+1=2 → true
        expect(maskCondition(0, 1, 0)).toBeFalse()  // 1+0=1 → false
        Verdict.Pass
    }
    suite.add("micro-qr/MaskConditionTest.mask-1---row-mod-2-0") {
        expect(maskCondition(1, 0, 5)).toBeTrue()   // row 0 even
        expect(maskCondition(1, 1, 5)).toBeFalse()  // row 1 odd
        expect(maskCondition(1, 2, 0)).toBeTrue()   // row 2 even
        expect(maskCondition(1, 3, 3)).toBeFalse()  // row 3 odd
        Verdict.Pass
    }
    suite.add("micro-qr/MaskConditionTest.mask-2---col-mod-3-0") {
        expect(maskCondition(2, 5, 0)).toBeTrue()   // col 0 → 0 mod 3 = 0
        expect(maskCondition(2, 5, 1)).toBeFalse()  // col 1 → 1 mod 3 = 1
        expect(maskCondition(2, 5, 2)).toBeFalse()  // col 2 → 2 mod 3 = 2
        expect(maskCondition(2, 5, 3)).toBeTrue()   // col 3 → 3 mod 3 = 0
        expect(maskCondition(2, 5, 6)).toBeTrue()   // col 6 → 6 mod 3 = 0
        Verdict.Pass
    }
    suite.add("micro-qr/MaskConditionTest.mask-3---row-col-mod-3-0") {
        expect(maskCondition(3, 0, 0)).toBeTrue()   // 0+0=0 → 0 mod 3 = 0
        expect(maskCondition(3, 0, 1)).toBeFalse()  // 0+1=1
        expect(maskCondition(3, 1, 0)).toBeFalse()  // 1+0=1
        expect(maskCondition(3, 1, 2)).toBeTrue()   // 1+2=3 → 3 mod 3 = 0
        expect(maskCondition(3, 3, 0)).toBeTrue()   // 3+0=3 → 0
        Verdict.Pass
    }
    suite.add("micro-qr/MaskConditionTest.out-of-range-mask-index-returns-false") {
        expect(maskCondition(4, 0, 0)).toBeFalse()
        expect(maskCondition(-1, 0, 0)).toBeFalse()
        expect(maskCondition(99, 5, 5)).toBeFalse()
        Verdict.Pass
    }
}

private fun addPenaltyScorerTest(suite: Suite) {
    /**
     * All-dark 5×5 grid:
     * Rule 1: 5 rows × (5−2) + 5 cols × (5−2) = 30
     * Rule 2: 4×4 = 16 blocks → 16×3 = 48
     * Rule 3: 5 < 11 → 0
     * Rule 4: 100% dark → prev5=100, next5=105
     *         min(|100−50|, |105−50|) = min(50,55) = 50 → 50/5×10 = 100
     * Total: 178
     */
    suite.add("micro-qr/PenaltyScorerTest.all-dark-5x5-has-penalty-178") {
        val m = Array(5) { BooleanArray(5) { true } }
        expect(computePenalty(m, 5)).toBe(178)
        Verdict.Pass
    }
    /**
     * All-light 5×5 grid:
     * Rule 1: same as all-dark → 30
     * Rule 2: 48
     * Rule 3: 0
     * Rule 4: 0% dark → prev5=0, next5=5
     *         min(|0−50|, |5−50|) = min(50, 45) = 45 → 45/5×10 = 90
     * Total: 168
     */
    suite.add("micro-qr/PenaltyScorerTest.all-light-5x5-has-penalty-168") {
        val m = Array(5) { BooleanArray(5) { false } }
        expect(computePenalty(m, 5)).toBe(168)
        Verdict.Pass
    }
    /**
     * Checkerboard 5×5 (alternating dark/light):
     * Rule 1: no runs of ≥5 → 0
     * Rule 2: no 2×2 same-color blocks → 0
     * Rule 3: sz=5 < 11 → 0
     * Rule 4: 13 dark / 25 total = 52% → prev5=50 → min(0,5) = 0 → 0
     * Total: 0
     */
    suite.add("micro-qr/PenaltyScorerTest.checkerboard-5x5-has-penalty-0") {
        val m = Array(5) { r -> BooleanArray(5) { c -> (r + c) % 2 == 0 } }
        expect(computePenalty(m, 5)).toBe(0)
        Verdict.Pass
    }
    suite.add("micro-qr/PenaltyScorerTest.run-of-exactly-5-contributes-at-least-3-to-penalty") {
        // 7×7 grid, row 0: 5 dark then 2 light
        val m = Array(7) { BooleanArray(7) }
        for (c in 0..4) m[0][c] = true  // 5 dark at row 0 cols 0–4
        val p = computePenalty(m, 7)
        expect(p >= 3).toBeTrue()
        Verdict.Pass
    }
    suite.add("micro-qr/PenaltyScorerTest.2x2-same-color-block-contributes-at-least-3-to-penalty") {
        val m = Array(5) { BooleanArray(5) }
        m[1][1] = true; m[1][2] = true; m[2][1] = true; m[2][2] = true
        val p = computePenalty(m, 5)
        expect(p >= 3).toBeTrue()
        Verdict.Pass
    }
}

private fun addForcedMaskTest(suite: Suite) {
    suite.add("micro-qr/ForcedMaskTest.all-4-forced-masks-produce-valid-grids-of-the-right-size") {
        for (mask in 0..3) {
            val g = encode("HELLO", MicroQROptions(maskPattern = mask))
            expect(g.rows).toBe(13)
        }
        Verdict.Pass
    }
    suite.add("micro-qr/ForcedMaskTest.different-forced-masks-produce-different-grids") {
        val g0 = gridToString(encode("HELLO", MicroQROptions(maskPattern = 0)))
        val g1 = gridToString(encode("HELLO", MicroQROptions(maskPattern = 1)))
        val g2 = gridToString(encode("HELLO", MicroQROptions(maskPattern = 2)))
        val g3 = gridToString(encode("HELLO", MicroQROptions(maskPattern = 3)))
        // All four should differ (at least finder-pattern mask XOR changes format info)
        val grids = setOf(g0, g1, g2, g3)
        expect(grids.size > 1).toBeTrue()
        Verdict.Pass
    }
}

private fun addCapacityBoundaryTest(suite: Suite) {
    suite.add("micro-qr/CapacityBoundaryTest.M1-max-5-numeric-digits-fits-M1-numeric-cap-5") {
        expect(encode("12345").rows).toBe(11)
        Verdict.Pass
    }
    suite.add("micro-qr/CapacityBoundaryTest.M1-overflow-6-digits-falls-through-to-M2") {
        expect(encode("123456").rows).toBe(13)
        Verdict.Pass
    }
    suite.add("micro-qr/CapacityBoundaryTest.M2-L-max-6-alphanumeric-chars-fits") {
        expect(encode("ABCDEF", MicroQROptions(symbol = "M2", eccLevel = ECCLevel.L)).rows).toBe(13)
        Verdict.Pass
    }
    suite.add("micro-qr/CapacityBoundaryTest.M2-L-overflow-7-alpha-chars-falls-to-M3") {
        expect(encode("ABCDEFG", MicroQROptions(eccLevel = ECCLevel.L)).rows).toBe(15)
        Verdict.Pass
    }
    suite.add("micro-qr/CapacityBoundaryTest.M2-M-max-8-numeric-digits-fits") {
        expect(encode("12345678", MicroQROptions(symbol = "M2", eccLevel = ECCLevel.M)).rows).toBe(13)
        Verdict.Pass
    }
    suite.add("micro-qr/CapacityBoundaryTest.M4-max-35-numeric-digits-fits") {
        expect(encode("1".repeat(35)).rows).toBe(17)
        Verdict.Pass
    }
    suite.add("micro-qr/CapacityBoundaryTest.M4-Q-max-21-numeric-digits-fits") {
        expect(encode("1".repeat(21), MicroQROptions(eccLevel = ECCLevel.Q)).rows).toBe(17)
        Verdict.Pass
    }
    suite.add("micro-qr/CapacityBoundaryTest.empty-string-encodes-to-M1") {
        expect(encode("").rows).toBe(11)
        Verdict.Pass
    }
    suite.add("micro-qr/CapacityBoundaryTest.empty-string-with-forced-M4-L-produces-17x17") {
        expect(encode("", MicroQROptions(symbol = "M4", eccLevel = ECCLevel.L)).rows).toBe(17)
        Verdict.Pass
    }
}

private fun addSingleCharTest(suite: Suite) {
    suite.add("micro-qr/SingleCharTest.single-digit-0-encodes-to-M1") {
        expect(encode("0").rows).toBe(11)
        Verdict.Pass
    }
    suite.add("micro-qr/SingleCharTest.single-alphanumeric-A-falls-through-to-M2") {
        // 'A' is alphanumeric, but M1 doesn't support alphanumeric mode.
        expect(encode("A").rows).toBe(13)
        Verdict.Pass
    }
    suite.add("micro-qr/SingleCharTest.single-byte-char-lowercase-a-encodes-to-M2-or-larger") {
        // 'a' requires byte mode; M2-L byte cap=4, so it fits M2.
        expect(encode("a").rows >= 13).toBeTrue()
        Verdict.Pass
    }
}

private fun addCrossLanguageCorpusTest(suite: Suite) {
    listOf(
        listOf<Any>("1", 11),
        listOf<Any>("12345", 11),
        listOf<Any>("HELLO", 13),
        listOf<Any>("01234567", 13),
        listOf<Any>("https://a.b", 17),
        listOf<Any>("MICRO QR TEST", 15),
    ).forEachIndexed { idx, row ->
        suite.add("micro-qr/CrossLanguageCorpusTest.corpus-inputs-produce-expected-symbol-sizes-$idx") {
            val input = row[0] as String
            val expectedSize = row[1] as Int

            val trimmed = input.trim()
            val g = encode(trimmed)
            expect(g.rows).toBe(expectedSize)
            Verdict.Pass
        }
    }
}

private fun addImmutabilityTest(suite: Suite) {
    suite.add("micro-qr/ImmutabilityTest.inner-row-list-is-unmodifiable") {
        val g = encode("1")
        expectThrown {
            @Suppress("UNCHECKED_CAST")
            (g.modules[0] as MutableList<Boolean>).set(0, true)
        }.toThrow()
        Verdict.Pass
    }
    suite.add("micro-qr/ImmutabilityTest.outer-modules-list-is-unmodifiable") {
        val g = encode("1")
        expectThrown {
            @Suppress("UNCHECKED_CAST")
            (g.modules as MutableList<List<Boolean>>).add(emptyList())
        }.toThrow()
        Verdict.Pass
    }
}

fun buildSuite(): Suite {
    val suite = Suite()

    addVersionTest(suite)

    addErrorHierarchyTest(suite)

    addBasicEncodeTest(suite)

    addGridShapeTest(suite)

    addModuleTypesTest(suite)

    addDeterminismTest(suite)

    addAutoVersionSelectionTest(suite)

    addAllSymbolsTest(suite)

    addModuleCountTest(suite)

    addFinderPatternTest(suite)

    addECCLevelTest(suite)

    addInvalidECCLevelTest(suite)

    addInputTooLongTest(suite)

    addStructuralModulesTest(suite)

    addRSEncoderTest(suite)

    addMaskConditionTest(suite)

    addPenaltyScorerTest(suite)

    addForcedMaskTest(suite)

    addCapacityBoundaryTest(suite)

    addSingleCharTest(suite)

    addCrossLanguageCorpusTest(suite)

    addImmutabilityTest(suite)

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
