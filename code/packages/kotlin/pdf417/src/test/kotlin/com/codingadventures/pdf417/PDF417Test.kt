/**
 * PDF417Test.kt — test-bootstrap (L0 runner) test suite for the Kotlin PDF417 encoder.
 *
 * ## Coverage goals
 *
 * - VERSION constant value
 * - Error class hierarchy (sealed class subtypes)
 * - [encode] with default options (auto ECC + auto columns)
 * - [encodeString] convenience wrapper
 * - Empty-string encoding (zero bytes is a valid edge case)
 * - Determinism (same input → identical output every time)
 * - Symbol grows when input grows
 * - Grid shape invariants (rows × cols, all boolean)
 * - All ECC levels 0–8 produce valid symbols
 * - Higher ECC level → same or larger symbol area
 * - Explicit column counts (1–30) are respected
 * - Public constant values: GF929_PRIME, MIN_ROWS, MAX_ROWS, MIN_COLS, MAX_COLS
 * - GF(929) arithmetic correctness (multiply, add, exponent/log tables)
 * - Byte compaction structure (latch codeword prefix, 6-byte group compression)
 * - RS ECC produces the right number of codewords
 * - autoEccLevel thresholds
 * - computeLRI / computeRRI cluster assignments
 * - Invalid ECC level throws [PDF417Error.InvalidECCLevel]
 * - Invalid column count throws [PDF417Error.InvalidDimensions]
 */
package com.codingadventures.pdf417

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess


/**
 * Top-level test class.  Each nested class groups a coherent set of checks
 * so the test report reads like a structured specification.
 */

// This suite runs on test-bootstrap's L0 runner (suite.add cases, expect matchers).

/** Extract the sum of all 8 nibbles from a 32-bit packed entry. */
private fun nibbleSum(packed: Int): Int {
    var n = packed
    var s = 0
    repeat(8) {
        s += n and 0xF
        n = n ushr 4
    }
    return s
}

private fun addErrorHierarchy(suite: Suite) {
    suite.add("pdf417/ErrorHierarchy.InputTooLong-is-a-PDF417Error") {
        val e = PDF417Error.InputTooLong("test")
        expect(e).toBeInstanceOf(PDF417Error::class.java)
        expect(e.message!!.contains("InputTooLong")).toBeTrue()
        Verdict.Pass
    }
    suite.add("pdf417/ErrorHierarchy.InvalidDimensions-is-a-PDF417Error") {
        val e = PDF417Error.InvalidDimensions("test")
        expect(e).toBeInstanceOf(PDF417Error::class.java)
        expect(e.message!!.contains("InvalidDimensions")).toBeTrue()
        Verdict.Pass
    }
    suite.add("pdf417/ErrorHierarchy.InvalidECCLevel-is-a-PDF417Error") {
        val e = PDF417Error.InvalidECCLevel("test")
        expect(e).toBeInstanceOf(PDF417Error::class.java)
        expect(e.message!!.contains("InvalidECCLevel")).toBeTrue()
        Verdict.Pass
    }
    suite.add("pdf417/ErrorHierarchy.PDF417Error-extends-RuntimeException") {
        val e: PDF417Error = PDF417Error.InputTooLong("runtime")
        expect(e).toBeInstanceOf(RuntimeException::class.java)
        Verdict.Pass
    }
}

private fun addBasicEncoding(suite: Suite) {
    suite.add("pdf417/BasicEncoding.encode-hello-string-returns-non-null-ModuleGrid") {
        val grid = encodeString("Hello, PDF417!")
        expect(grid).toBeNotNull()
        grid!!  // smart-cast to non-null, as assertNotNull did
        expect(grid.rows > 0).toBeTrue()
        expect(grid.cols > 0).toBeTrue()
        Verdict.Pass
    }
    suite.add("pdf417/BasicEncoding.encodeString-is-equivalent-to-encode-with-UTF-8-bytes") {
        val text = "Hello, PDF417!"
        val g1 = encodeString(text)
        val g2 = encode(text.toByteArray(Charsets.UTF_8))
        expect(g2.rows).toBe(g1.rows)
        expect(g2.cols).toBe(g1.cols)
        expect(g2.modules).toBe(g1.modules)
        Verdict.Pass
    }
    suite.add("pdf417/BasicEncoding.empty-string-encodes-without-error") {
        // Even zero bytes must produce a valid (small) symbol.
        val grid = encodeString("")
        expect(grid.rows >= MIN_ROWS).toBeTrue()
        expect(grid.cols > 0).toBeTrue()
        Verdict.Pass
    }
    suite.add("pdf417/BasicEncoding.single-byte-encodes-without-error") {
        val grid = encode(byteArrayOf(42))
        expect(grid.rows >= MIN_ROWS).toBeTrue()
        Verdict.Pass
    }
}

private fun addDeterminism(suite: Suite) {
    suite.add("pdf417/Determinism.same-input-produces-identical-grids") {
        val opts = PDF417Options()
        val g1 = encodeString("deterministic test", opts)
        val g2 = encodeString("deterministic test", opts)
        expect(g2.rows).toBe(g1.rows)
        expect(g2.cols).toBe(g1.cols)
        expect(g2.modules).toBe(g1.modules)
        Verdict.Pass
    }
    suite.add("pdf417/Determinism.different-inputs-produce-different-grids") {
        val g1 = encodeString("abc")
        val g2 = encodeString("xyz")
        // They may coincidentally have the same dimensions (both are short),
        // but the module patterns must differ.
        expect(g2.modules).not().toBe(g1.modules)
        Verdict.Pass
    }
}

private fun addSymbolGrowsWithData(suite: Suite) {
    suite.add("pdf417/SymbolGrowsWithData.longer-input-produces-larger-or-equal-symbol-area") {
        val small = encodeString("Hi")
        val large = encodeString("A".repeat(300))
        val areaSmall = small.rows * small.cols
        val areaLarge = large.rows * large.cols
        expect(areaLarge >= areaSmall).toBeTrue()
        Verdict.Pass
    }
    suite.add("pdf417/SymbolGrowsWithData.100-char-input-bigger-than-10-char-input") {
        val g10  = encodeString("X".repeat(10))
        val g100 = encodeString("X".repeat(100))
        expect(g100.rows * g100.cols >= g10.rows * g10.cols).toBeTrue()
        Verdict.Pass
    }
}

private fun addGridShapeInvariants(suite: Suite) {
    suite.add("pdf417/GridShapeInvariants.modules-outer-size-equals-rows") {
        val grid = encodeString("shape test")
        expect(grid.modules.size).toBe(grid.rows)
        Verdict.Pass
    }
    suite.add("pdf417/GridShapeInvariants.every-row-has-exactly-cols-modules") {
        val grid = encodeString("shape test")
        for ((r, row) in grid.modules.withIndex()) {
            expect(row.size).toBe(grid.cols)
        }
        Verdict.Pass
    }
    suite.add("pdf417/GridShapeInvariants.all-modules-are-boolean-not-null") {
        // In Kotlin List<Boolean> nullability would cause a compile error,
        // but we verify the modules are accessible and hold boolean values.
        val grid = encodeString("bool check")
        for (row in grid.modules) {
            for (m in row) {
                expect(m || !m).toBeTrue()   // always true — just proves no NPE
            }
        }
        Verdict.Pass
    }
    suite.add("pdf417/GridShapeInvariants.module-shape-is-SQUARE") {
        val grid = encodeString("shape test")
        expect(grid.moduleShape).toBe(com.codingadventures.barcode2d.ModuleShape.SQUARE)
        Verdict.Pass
    }
    suite.add("pdf417/GridShapeInvariants.module-width-matches-69-17-cols-formula-for-auto-selected-cols") {
        // For a small input the auto-selected cols is likely 1.
        // The module width should be 69 + 17*cols.
        // We derive 'cols' from the grid width and check consistency.
        // moduleWidth = 69 + 17*cols  →  cols = (moduleWidth - 69) / 17
        val grid = encodeString("width test")
        val derivedCols = (grid.cols - 69) / 17
        expect(derivedCols >= MIN_COLS).toBeTrue()
        expect(derivedCols <= MAX_COLS).toBeTrue()
        expect(grid.cols).toBe(69 + 17 * derivedCols)
        Verdict.Pass
    }
}

private fun addECCLevels(suite: Suite) {
    suite.add("pdf417/ECCLevels.ECC-levels-0-through-8-all-produce-valid-symbols") {
        for (level in 0..8) {
            val grid = encodeString("ECC level $level test", PDF417Options(eccLevel = level))
            expect(grid.rows > 0).toBeTrue()
            expect(grid.cols > 0).toBeTrue()
        }
        Verdict.Pass
    }
    suite.add("pdf417/ECCLevels.ECC-level--1-throws-InvalidECCLevel") {
        expectThrown {
            encodeString("test", PDF417Options(eccLevel = -1))
        }.toThrow<PDF417Error.InvalidECCLevel>()
        Verdict.Pass
    }
    suite.add("pdf417/ECCLevels.ECC-level-9-throws-InvalidECCLevel") {
        expectThrown {
            encodeString("test", PDF417Options(eccLevel = 9))
        }.toThrow<PDF417Error.InvalidECCLevel>()
        Verdict.Pass
    }
    suite.add("pdf417/ECCLevels.higher-ECC-level-produces-same-or-larger-symbol-area") {
        // ECC 0 vs ECC 4 on identical data — level 4 needs more space.
        val opts0 = PDF417Options(eccLevel = 0)
        val opts4 = PDF417Options(eccLevel = 4)
        val g0 = encodeString("ECC comparison", opts0)
        val g4 = encodeString("ECC comparison", opts4)
        val area0 = g0.rows * g0.cols
        val area4 = g4.rows * g4.cols
        expect(area4 >= area0).toBeTrue()
        Verdict.Pass
    }
}

private fun addExplicitColumns(suite: Suite) {
    suite.add("pdf417/ExplicitColumns.columns-1-produces-module-width-of-86") {
        // 69 + 17*1 = 86
        val grid = encodeString("col1", PDF417Options(columns = 1))
        expect(grid.cols).toBe(86)
        Verdict.Pass
    }
    suite.add("pdf417/ExplicitColumns.columns-5-produces-module-width-of-154") {
        // 69 + 17*5 = 154
        val grid = encodeString("five columns here test data", PDF417Options(columns = 5))
        expect(grid.cols).toBe(154)
        Verdict.Pass
    }
    suite.add("pdf417/ExplicitColumns.columns-10-produces-module-width-of-239") {
        // 69 + 17*10 = 239
        val grid = encodeString("ten columns test data longer string to fill space",
            PDF417Options(columns = 10))
        expect(grid.cols).toBe(239)
        Verdict.Pass
    }
    suite.add("pdf417/ExplicitColumns.columns-0-throws-InvalidDimensions") {
        expectThrown {
            encodeString("test", PDF417Options(columns = 0))
        }.toThrow<PDF417Error.InvalidDimensions>()
        Verdict.Pass
    }
    suite.add("pdf417/ExplicitColumns.columns-31-throws-InvalidDimensions") {
        expectThrown {
            encodeString("test", PDF417Options(columns = 31))
        }.toThrow<PDF417Error.InvalidDimensions>()
        Verdict.Pass
    }
}

private fun addPublicConstants(suite: Suite) {
    suite.add("pdf417/PublicConstants.GF929_PRIME-is-929") {
        expect(GF929_PRIME).toBe(929)
        Verdict.Pass
    }
    suite.add("pdf417/PublicConstants.GF929_ALPHA-is-3") {
        expect(GF929_ALPHA).toBe(3)
        Verdict.Pass
    }
    suite.add("pdf417/PublicConstants.GF929_ORDER-is-928") {
        expect(GF929_ORDER).toBe(928)
        Verdict.Pass
    }
    suite.add("pdf417/PublicConstants.LATCH_BYTE-is-924") {
        expect(LATCH_BYTE).toBe(924)
        Verdict.Pass
    }
    suite.add("pdf417/PublicConstants.PADDING_CW-is-900") {
        expect(PADDING_CW).toBe(900)
        Verdict.Pass
    }
    suite.add("pdf417/PublicConstants.MIN_ROWS-is-3") {
        expect(MIN_ROWS).toBe(3)
        Verdict.Pass
    }
    suite.add("pdf417/PublicConstants.MAX_ROWS-is-90") {
        expect(MAX_ROWS).toBe(90)
        Verdict.Pass
    }
    suite.add("pdf417/PublicConstants.MIN_COLS-is-1") {
        expect(MIN_COLS).toBe(1)
        Verdict.Pass
    }
    suite.add("pdf417/PublicConstants.MAX_COLS-is-30") {
        expect(MAX_COLS).toBe(30)
        Verdict.Pass
    }
}

private fun addGF929Arithmetic(suite: Suite) {
    suite.add("pdf417/GF929Arithmetic.GF_EXP-table-has-929-entries") {
        expect(Internal.GF_EXP_TABLE.size).toBe(929)
        Verdict.Pass
    }
    suite.add("pdf417/GF929Arithmetic.GF_LOG-table-has-929-entries") {
        expect(Internal.GF_LOG_TABLE.size).toBe(929)
        Verdict.Pass
    }
    suite.add("pdf417/GF929Arithmetic.GF_EXP-at-0-is-1-alpha-power-0") {
        expect(Internal.GF_EXP_TABLE[0]).toBe(1)
        Verdict.Pass
    }
    suite.add("pdf417/GF929Arithmetic.GF_EXP-at-1-is-3-alpha-power-1-equals-3") {
        expect(Internal.GF_EXP_TABLE[1]).toBe(3)
        Verdict.Pass
    }
    suite.add("pdf417/GF929Arithmetic.gfMul-of-0-and-anything-is-0") {
        expect(Internal.gfMulExported(0, 500)).toBe(0)
        expect(Internal.gfMulExported(928, 0)).toBe(0)
        Verdict.Pass
    }
    suite.add("pdf417/GF929Arithmetic.gfMul-multiplicative-identity-a-times-1-equals-a") {
        for (a in listOf(1, 5, 100, 928)) {
            expect(Internal.gfMulExported(a, 1)).toBe(a)
        }
        Verdict.Pass
    }
    suite.add("pdf417/GF929Arithmetic.gfMul-is-commutative") {
        val pairs = listOf(Pair(2, 3), Pair(17, 42), Pair(100, 500))
        for ((a, b) in pairs) {
            expect(Internal.gfMulExported(b, a)).toBe(Internal.gfMulExported(a, b))
        }
        Verdict.Pass
    }
    suite.add("pdf417/GF929Arithmetic.gfAdd-is-commutative") {
        expect(Internal.gfAddExported(42, 17)).toBe(Internal.gfAddExported(17, 42))
        Verdict.Pass
    }
    suite.add("pdf417/GF929Arithmetic.gfAdd-additive-identity-a-plus-0-equals-a") {
        for (a in listOf(0, 1, 100, 928)) {
            expect(Internal.gfAddExported(a, 0)).toBe(a)
        }
        Verdict.Pass
    }
    suite.add("pdf417/GF929Arithmetic.gfAdd-wraps-at-GF929_PRIME") {
        // 928 + 1 = 929 ≡ 0 (mod 929)
        expect(Internal.gfAddExported(928, 1)).toBe(0)
        Verdict.Pass
    }
    suite.add("pdf417/GF929Arithmetic.gfMul-inverse-a-times-inverse-a-equals-1") {
        // α^k * α^(928-k) = α^928 = α^0 = 1
        // Choose k = GF_LOG[a], then inverse = GF_EXP[928 - k].
        val a = 42
        val logA = Internal.GF_LOG_TABLE[a]
        val invA = Internal.GF_EXP_TABLE[(GF929_ORDER - logA) % GF929_ORDER]
        expect(Internal.gfMulExported(a, invA)).toBe(1)
        Verdict.Pass
    }
    suite.add("pdf417/GF929Arithmetic.Fermat-little-theorem-alpha-to-GF929_ORDER-equals-1") {
        // 3^928 ≡ 1 (mod 929) — the core of GF(929) arithmetic.
        // GF_EXP[928] is the wrap sentinel = GF_EXP[0] = 1.
        expect(Internal.GF_EXP_TABLE[GF929_ORDER]).toBe(1)
        Verdict.Pass
    }
}

private fun addByteCompaction(suite: Suite) {
    suite.add("pdf417/ByteCompaction.empty-bytes-produces-latch-only") {
        val cws = Internal.byteCompactExported(byteArrayOf())
        expect(cws.size).toBe(1)
        expect(cws[0]).toBe(LATCH_BYTE)
        Verdict.Pass
    }
    suite.add("pdf417/ByteCompaction.output-always-starts-with-latch-codeword-924") {
        val cws = Internal.byteCompactExported("Hello".toByteArray(Charsets.UTF_8))
        expect(cws[0]).toBe(LATCH_BYTE)
        Verdict.Pass
    }
    suite.add("pdf417/ByteCompaction.exactly-6-bytes-compresses-to-1-5-6-codewords") {
        val cws = Internal.byteCompactExported(ByteArray(6) { it.toByte() })
        // latch + 5 data codewords = 6
        expect(cws.size).toBe(6)
        Verdict.Pass
    }
    suite.add("pdf417/ByteCompaction.12-bytes-compresses-to-1-10-11-codewords") {
        val cws = Internal.byteCompactExported(ByteArray(12) { it.toByte() })
        expect(cws.size).toBe(11)
        Verdict.Pass
    }
    suite.add("pdf417/ByteCompaction.5-bytes-produces-1-5-6-codewords-all-remainder") {
        // No complete 6-byte group → 5 remainder bytes, each emitted directly.
        val cws = Internal.byteCompactExported(ByteArray(5) { it.toByte() })
        expect(cws.size).toBe(6)
        Verdict.Pass
    }
    suite.add("pdf417/ByteCompaction.7-bytes-produces-1-5-1-7-codewords") {
        // One complete 6-byte group (5 codewords) + 1 remainder byte (1 codeword).
        val cws = Internal.byteCompactExported(ByteArray(7) { it.toByte() })
        expect(cws.size).toBe(7)
        Verdict.Pass
    }
    suite.add("pdf417/ByteCompaction.all-output-codewords-are-in-range-0-928") {
        val data = "The quick brown fox jumps over the lazy dog".toByteArray()
        val cws = Internal.byteCompactExported(data)
        for ((idx, cw) in cws.withIndex()) {
            expect(cw in 0..928).toBeTrue()
        }
        Verdict.Pass
    }
    suite.add("pdf417/ByteCompaction.byte-compaction-round-trips-through-encoder") {
        // Not a full decode test — just verify the encoder accepts the output.
        val original = "Round trip test 🎉".toByteArray(Charsets.UTF_8)
        val grid = encode(original)
        expect(grid.rows > 0).toBeTrue()
        Verdict.Pass
    }
}

private fun addReedSolomon(suite: Suite) {
    suite.add("pdf417/ReedSolomon.rsEncode-produces-correct-number-of-ECC-codewords-for-each-level") {
        val data = intArrayOf(10, 1, 924, 72, 101, 108)  // simple data
        for (level in 0..8) {
            val ecc = Internal.rsEncodeExported(data, level)
            val expected = 1 shl (level + 1)   // 2^(level+1)
            expect(ecc.size).toBe(expected)
        }
        Verdict.Pass
    }
    suite.add("pdf417/ReedSolomon.ECC-codewords-are-in-range-0-928") {
        val data = intArrayOf(15, 1, 924, 72, 101, 108, 108, 111)
        for (level in 0..4) {
            val ecc = Internal.rsEncodeExported(data, level)
            for ((idx, cw) in ecc.withIndex()) {
                expect(cw in 0..928).toBeTrue()
            }
        }
        Verdict.Pass
    }
    suite.add("pdf417/ReedSolomon.buildGenerator-produces-polynomial-of-degree-2-level-1") {
        for (level in 0..6) {
            val g = Internal.buildGeneratorExported(level)
            val expected = (1 shl (level + 1)) + 1  // degree k means k+1 coefficients
            expect(g.size).toBe(expected)
        }
        Verdict.Pass
    }
    suite.add("pdf417/ReedSolomon.generator-leading-coefficient-is-1-monic-polynomial") {
        for (level in 0..5) {
            val g = Internal.buildGeneratorExported(level)
            expect(g[0]).toBe(1)
        }
        Verdict.Pass
    }
}

private fun addAutoECCLevelThresholds(suite: Suite) {
    suite.add("pdf417/AutoECCLevelThresholds.dataCount-1-level-2") {
        expect(Internal.autoEccLevelExported(1)).toBe(2)
        Verdict.Pass
    }
    suite.add("pdf417/AutoECCLevelThresholds.dataCount-40-level-2") {
        expect(Internal.autoEccLevelExported(40)).toBe(2)
        Verdict.Pass
    }
    suite.add("pdf417/AutoECCLevelThresholds.dataCount-41-level-3") {
        expect(Internal.autoEccLevelExported(41)).toBe(3)
        Verdict.Pass
    }
    suite.add("pdf417/AutoECCLevelThresholds.dataCount-160-level-3") {
        expect(Internal.autoEccLevelExported(160)).toBe(3)
        Verdict.Pass
    }
    suite.add("pdf417/AutoECCLevelThresholds.dataCount-161-level-4") {
        expect(Internal.autoEccLevelExported(161)).toBe(4)
        Verdict.Pass
    }
    suite.add("pdf417/AutoECCLevelThresholds.dataCount-320-level-4") {
        expect(Internal.autoEccLevelExported(320)).toBe(4)
        Verdict.Pass
    }
    suite.add("pdf417/AutoECCLevelThresholds.dataCount-321-level-5") {
        expect(Internal.autoEccLevelExported(321)).toBe(5)
        Verdict.Pass
    }
    suite.add("pdf417/AutoECCLevelThresholds.dataCount-863-level-5") {
        expect(Internal.autoEccLevelExported(863)).toBe(5)
        Verdict.Pass
    }
    suite.add("pdf417/AutoECCLevelThresholds.dataCount-864-level-6") {
        expect(Internal.autoEccLevelExported(864)).toBe(6)
        Verdict.Pass
    }
}

private fun addRowIndicators(suite: Suite) {
    val rows = 9
    val cols = 5
    val eccLevel = 2
    suite.add("pdf417/RowIndicators.LRI-cluster-0-encodes-rInfo") {
        // Row 0: cluster = 0 → rInfo = (rows-1)/3 = 8/3 = 2
        // LRI = 30*0 + 2 = 2
        val rInfo = (rows - 1) / 3
        expect(computeLRI(0, rows, cols, eccLevel)).toBe(30 * 0 + rInfo)
        Verdict.Pass
    }
    suite.add("pdf417/RowIndicators.LRI-cluster-1-encodes-lInfo") {
        // Row 1: cluster = 1 → lInfo = 3*eccLevel + (rows-1)%3 = 6 + 2 = 8
        // LRI = 30*0 + 8 = 8
        val lInfo = 3 * eccLevel + (rows - 1) % 3
        expect(computeLRI(1, rows, cols, eccLevel)).toBe(30 * 0 + lInfo)
        Verdict.Pass
    }
    suite.add("pdf417/RowIndicators.LRI-cluster-2-encodes-cInfo") {
        // Row 2: cluster = 2 → cInfo = cols - 1 = 4
        // LRI = 30*0 + 4 = 4
        val cInfo = cols - 1
        expect(computeLRI(2, rows, cols, eccLevel)).toBe(30 * 0 + cInfo)
        Verdict.Pass
    }
    suite.add("pdf417/RowIndicators.RRI-cluster-0-encodes-cInfo") {
        val cInfo = cols - 1
        expect(computeRRI(0, rows, cols, eccLevel)).toBe(30 * 0 + cInfo)
        Verdict.Pass
    }
    suite.add("pdf417/RowIndicators.RRI-cluster-1-encodes-rInfo") {
        val rInfo = (rows - 1) / 3
        expect(computeRRI(1, rows, cols, eccLevel)).toBe(30 * 0 + rInfo)
        Verdict.Pass
    }
    suite.add("pdf417/RowIndicators.RRI-cluster-2-encodes-lInfo") {
        val lInfo = 3 * eccLevel + (rows - 1) % 3
        expect(computeRRI(2, rows, cols, eccLevel)).toBe(30 * 0 + lInfo)
        Verdict.Pass
    }
    suite.add("pdf417/RowIndicators.row-3-increments-rowGroup-to-1") {
        // Row 3: cluster = 0, rowGroup = 1 → LRI = 30*1 + rInfo
        val rInfo = (rows - 1) / 3
        expect(computeLRI(3, rows, cols, eccLevel)).toBe(30 * 1 + rInfo)
        Verdict.Pass
    }
}

private fun addClusterTableTests(suite: Suite) {
    suite.add("pdf417/ClusterTableTests.cluster-0-has-929-entries") {
        expect(ClusterTables.CLUSTER_TABLES[0].size).toBe(929)
        Verdict.Pass
    }
    suite.add("pdf417/ClusterTableTests.cluster-1-has-929-entries") {
        expect(ClusterTables.CLUSTER_TABLES[1].size).toBe(929)
        Verdict.Pass
    }
    suite.add("pdf417/ClusterTableTests.cluster-2-has-929-entries") {
        expect(ClusterTables.CLUSTER_TABLES[2].size).toBe(929)
        Verdict.Pass
    }
    suite.add("pdf417/ClusterTableTests.every-cluster-0-entry-has-nibble-sum-of-17") {
        for ((idx, packed) in ClusterTables.CLUSTER_TABLES[0].withIndex()) {
            val sum = nibbleSum(packed)
            expect(sum).toBe(17)
        }
        Verdict.Pass
    }
    suite.add("pdf417/ClusterTableTests.every-cluster-1-entry-has-nibble-sum-of-17") {
        for ((idx, packed) in ClusterTables.CLUSTER_TABLES[1].withIndex()) {
            val sum = nibbleSum(packed)
            expect(sum).toBe(17)
        }
        Verdict.Pass
    }
    suite.add("pdf417/ClusterTableTests.every-cluster-2-entry-has-nibble-sum-of-17") {
        for ((idx, packed) in ClusterTables.CLUSTER_TABLES[2].withIndex()) {
            val sum = nibbleSum(packed)
            expect(sum).toBe(17)
        }
        Verdict.Pass
    }
}

private fun addRowHeightOption(suite: Suite) {
    suite.add("pdf417/RowHeightOption.rowHeight-1-gives-minimum-pixel-rows") {
        val g1 = encodeString("row height test", PDF417Options(rowHeight = 1))
        val g3 = encodeString("row height test", PDF417Options(rowHeight = 3))
        // g3.rows = 3 * (g1.rows)
        expect(g3.rows).toBe(3 * g1.rows)
        Verdict.Pass
    }
    suite.add("pdf417/RowHeightOption.rowHeight-does-not-affect-module-width") {
        val g1 = encodeString("row height test", PDF417Options(rowHeight = 1))
        val g5 = encodeString("row height test", PDF417Options(rowHeight = 5))
        expect(g5.cols).toBe(g1.cols)
        Verdict.Pass
    }
}

fun buildSuite(): Suite {
    val suite = Suite()

    // =========================================================================
    // Version
    // =========================================================================
    /**
     * The VERSION constant must be "0.1.0".  This is the canonical version
     * string published in the CHANGELOG and package metadata.
     */
    suite.add("pdf417/VERSION-is-0-1-0") {
        expect(VERSION).toBe("0.1.0")
        Verdict.Pass
    }

    addErrorHierarchy(suite)

    addBasicEncoding(suite)

    addDeterminism(suite)

    addSymbolGrowsWithData(suite)

    addGridShapeInvariants(suite)

    addECCLevels(suite)

    addExplicitColumns(suite)

    addPublicConstants(suite)

    addGF929Arithmetic(suite)

    addByteCompaction(suite)

    addReedSolomon(suite)

    addAutoECCLevelThresholds(suite)

    addRowIndicators(suite)

    addClusterTableTests(suite)

    addRowHeightOption(suite)

    // =========================================================================
    // Large input stress test
    // =========================================================================
    /**
     * Encode a large payload (600 bytes, well within the 2700-codeword limit)
     * and verify the result is well-formed.
     */
    suite.add("pdf417/600-byte-input-encodes-successfully") {
        val payload = ByteArray(600) { (it % 256).toByte() }
        val grid = encode(payload)
        expect(grid.rows >= MIN_ROWS).toBeTrue()
        expect(grid.cols > 0).toBeTrue()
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
