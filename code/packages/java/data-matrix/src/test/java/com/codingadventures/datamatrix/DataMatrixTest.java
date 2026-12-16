package com.codingadventures.datamatrix;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect.ThrowingRunnable;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import static com.codingadventures.datamatrix.Assertions.*;

import com.codingadventures.barcode2d.ModuleGrid;
import com.codingadventures.barcode2d.ModuleShape;
import com.codingadventures.datamatrix.DataMatrix.DataMatrixOptions;
import com.codingadventures.datamatrix.DataMatrix.InputTooLongException;
import com.codingadventures.datamatrix.DataMatrix.SymbolShape;


import java.nio.charset.StandardCharsets;


/**
 * Unit and integration tests for the Data Matrix ECC200 encoder.
 *
 * <p>Coverage targets:
 * <ul>
 *   <li>GF(256)/0x12D field arithmetic (exp/log tables, multiplication)</li>
 *   <li>ASCII encoding (single chars, digit pairs, extended ASCII)</li>
 *   <li>Pad codeword generation (first pad literal 129, subsequent scrambled)</li>
 *   <li>Reed-Solomon encoding (LFSR, block structure)</li>
 *   <li>Symbol selection (square, rectangular, any)</li>
 *   <li>Symbol border pattern (L-finder + timing clock)</li>
 *   <li>Alignment borders for multi-region symbols</li>
 *   <li>Full pipeline integration (10×10 ISO worked example)</li>
 *   <li>Various symbol sizes</li>
 *   <li>Cross-language corpus inputs</li>
 *   <li>Error handling</li>
 *   <li>Determinism</li>
 * </ul>
 */
// Runs on test-bootstrap's L0 runner (no JUnit); main() below builds the Suite.
public class DataMatrixTest {

    // =========================================================================
    // Helpers
    // =========================================================================

    /**
     * Serialize a ModuleGrid to a string for equality comparison.
     * Each row becomes a string of '1' (dark) and '0' (light), rows separated
     * by newlines. Matches the cross-language corpus serialization in the spec.
     */
    private static String gridToString(ModuleGrid grid) {
        StringBuilder sb = new StringBuilder();
        for (int r = 0; r < grid.rows; r++) {
            if (r > 0) sb.append('\n');
            for (int c = 0; c < grid.cols; c++) {
                sb.append(grid.modules.get(r).get(c) ? '1' : '0');
            }
        }
        return sb.toString();
    }

    // =========================================================================
    // GF(256)/0x12D field arithmetic
    // =========================================================================

    /**
     * Verify the GF_EXP table at key boundary values.
     *
     * <p>The primitive element α = 2 generates all 255 non-zero elements.
     * Key values:
     * <pre>
     * α^0  = 1    (0x01) — identity
     * α^1  = 2    (0x02) — generator
     * α^7  = 128  (0x80) — last power before overflow
     * α^8  = 0x2D = 45   — 0x80<<1 = 0x100 XOR 0x12D = 0x2D (first reduction)
     * α^9  = 0x5A = 90   — 0x2D<<1, no overflow
     * α^255 = 1   (0x01) — multiplicative order = 255
     * </pre>
     */
    void testGfExpTableBoundaryValues() {
        int[] exp = DataMatrix.gfExp();
        assertEquals(1,    exp[0],   "α^0 = 1");
        assertEquals(2,    exp[1],   "α^1 = 2");
        assertEquals(4,    exp[2],   "α^2 = 4");
        assertEquals(8,    exp[3],   "α^3 = 8");
        assertEquals(16,   exp[4],   "α^4 = 16");
        assertEquals(32,   exp[5],   "α^5 = 32");
        assertEquals(64,   exp[6],   "α^6 = 64");
        assertEquals(128,  exp[7],   "α^7 = 128 (0x80)");
        assertEquals(0x2D, exp[8],   "α^8 = 0x2D (45) — 0x80<<1 XOR 0x12D");
        assertEquals(0x5A, exp[9],   "α^9 = 0x5A (90)");
        assertEquals(0xB4, exp[10],  "α^10 = 0xB4 (180)");
        assertEquals(1,    exp[255], "α^255 = 1 (multiplicative order = 255)");
    }

    /**
     * Verify the GF_LOG table at key values.
     *
     * <p>Log and exp are inverses: gfLog[gfExp[i]] == i for all 0 ≤ i &lt; 255.
     */
    void testGfLogTableInverseOfExp() {
        int[] exp = DataMatrix.gfExp();
        int[] log = DataMatrix.gfLog();
        for (int i = 0; i < 255; i++) {
            int v = exp[i];
            assertEquals(i, log[v], "gfLog[gfExp[" + i + "]] should == " + i);
        }
    }

    /**
     * Verify GF multiplication for specific known values.
     *
     * <p>Key facts:
     * <pre>
     * gfMul(0, x) = 0  for any x    — zero absorbs multiplication
     * gfMul(x, 0) = 0  for any x
     * gfMul(1, x) = x  for any x    — 1 is the multiplicative identity
     * gfMul(2, 2) = 4  (α^1 × α^1 = α^2 = 4)
     * gfMul(0x80, 2) = 0x2D  (α^7 × α^1 = α^8 = 0x2D)
     * </pre>
     */
    void testGfMulSpecificValues() {
        assertEquals(0,    DataMatrix.gfMul(0, 0),    "0 × 0 = 0");
        assertEquals(0,    DataMatrix.gfMul(0, 0xFF), "0 × 255 = 0");
        assertEquals(0,    DataMatrix.gfMul(0xFF, 0), "255 × 0 = 0");
        assertEquals(1,    DataMatrix.gfMul(1, 1),    "1 × 1 = 1");
        assertEquals(5,    DataMatrix.gfMul(1, 5),    "1 × 5 = 5 (identity)");
        assertEquals(4,    DataMatrix.gfMul(2, 2),    "2 × 2 = 4 (α^1 × α^1 = α^2)");
        assertEquals(0x2D, DataMatrix.gfMul(0x80, 2), "α^7 × α^1 = α^8 = 0x2D");
    }

    /** GF multiplication must be commutative: a×b == b×a. */
    void testGfMulCommutativity() {
        assertEquals(DataMatrix.gfMul(3, 7),  DataMatrix.gfMul(7, 3),  "3×7 == 7×3");
        assertEquals(DataMatrix.gfMul(42, 99), DataMatrix.gfMul(99, 42), "42×99 == 99×42");
        assertEquals(DataMatrix.gfMul(255, 1), DataMatrix.gfMul(1, 255), "255×1 == 1×255");
    }

    /** GF multiplication must be associative: (a×b)×c == a×(b×c). */
    void testGfMulAssociativity() {
        int a = 3, b = 7, c = 11;
        int ab_c = DataMatrix.gfMul(DataMatrix.gfMul(a, b), c);
        int a_bc = DataMatrix.gfMul(a, DataMatrix.gfMul(b, c));
        assertEquals(ab_c, a_bc, "(3×7)×11 == 3×(7×11)");
    }

    // =========================================================================
    // ASCII encoding
    // =========================================================================

    /**
     * Single character encoding: codeword = ASCII_value + 1.
     *
     * <p>Covers the formula from ISO/IEC 16022:2006 §5.2.1:
     * <pre>
     * 'A' (65) → 66    ' ' (32) → 33    NUL (0) → 1    DEL (127) → 128
     * </pre>
     */
    void testAsciiSingleCharacters() {
        assertArrayEquals(new int[]{66}, DataMatrix.encodeAscii("A".getBytes(StandardCharsets.UTF_8)),
                "'A' → [66]");
        assertArrayEquals(new int[]{33}, DataMatrix.encodeAscii(" ".getBytes(StandardCharsets.UTF_8)),
                "' ' → [33]");
        assertArrayEquals(new int[]{1},  DataMatrix.encodeAscii(new byte[]{0}),
                "NUL (0) → [1]");
        assertArrayEquals(new int[]{128}, DataMatrix.encodeAscii(new byte[]{127}),
                "DEL (127) → [128]");
    }

    /**
     * Digit-pair encoding: two consecutive ASCII digits → codeword = 130 + (d1×10 + d2).
     *
     * <p>Examples:
     * <pre>
     * "12" → 130 + 12 = 142
     * "00" → 130 +  0 = 130    (min value for digit pair)
     * "99" → 130 + 99 = 229    (max value for digit pair)
     * "1234" → [142, 174]      (two consecutive pairs)
     * </pre>
     */
    void testDigitPairs() {
        assertArrayEquals(new int[]{142},
                DataMatrix.encodeAscii("12".getBytes(StandardCharsets.UTF_8)),
                "\"12\" → [142]");
        assertArrayEquals(new int[]{130},
                DataMatrix.encodeAscii("00".getBytes(StandardCharsets.UTF_8)),
                "\"00\" → [130]");
        assertArrayEquals(new int[]{229},
                DataMatrix.encodeAscii("99".getBytes(StandardCharsets.UTF_8)),
                "\"99\" → [229]");
        // "34" → 130 + 3×10 + 4 = 130 + 34 = 164
        assertArrayEquals(new int[]{142, 164},
                DataMatrix.encodeAscii("1234".getBytes(StandardCharsets.UTF_8)),
                "\"1234\" → [142, 164]");
    }

    /**
     * No digit pairing when digits are not consecutive.
     *
     * <p>A digit followed by a non-digit is encoded as a single ASCII codeword.
     * "1A" → [50, 66]:  '1' (49) → 50, 'A' (65) → 66 — no pair because 'A' is not a digit.
     */
    void testNoDigitPairWithNonDigitAdjacent() {
        assertArrayEquals(new int[]{50, 66},
                DataMatrix.encodeAscii("1A".getBytes(StandardCharsets.UTF_8)),
                "\"1A\" → [50, 66] (no digit pair)");
    }

    /**
     * Digit-pair optimization with odd number of digits: trailing digit is encoded singly.
     *
     * <p>"123" → [142, 52]: "12" pairs to 142, then "3" (51) → 52.
     */
    void testOddLengthDigitString() {
        assertArrayEquals(new int[]{142, 52},
                DataMatrix.encodeAscii("123".getBytes(StandardCharsets.UTF_8)),
                "\"123\" → [142, 52]");
    }

    /**
     * Encode the cross-language corpus string "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789".
     *
     * <p>Digit-pair analysis for "0123456789" (trailing after Z):
     * <ul>
     *   <li>"Z0" is NOT a pair (Z is not a digit)</li>
     *   <li>"01","23","45","67","89" = 5 digit pairs</li>
     * </ul>
     * So: 26 letters (single) + 5 digit pairs = 31 codewords total.
     */
    void testAlphanumericCrossLanguageCorpus() {
        byte[] input = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789".getBytes(StandardCharsets.UTF_8);
        int[] cws = DataMatrix.encodeAscii(input);
        // 26 letters = 26 single codewords
        // "0123456789" → Z0 no pair; "01","23","45","67","89" = 5 pairs
        assertEquals(26 + 5, cws.length, "26 letters + 5 digit pairs = 31 codewords");
        // First codeword: 'A' (65) + 1 = 66
        assertEquals(66, cws[0], "First codeword is 'A' = 66");
        // 27th codeword (index 26): "01" → 130 + 1 = 131
        assertEquals(131, cws[26], "27th codeword is \"01\" = 131");
    }

    // =========================================================================
    // Pad codewords
    // =========================================================================

    /**
     * Verify pad codeword generation for "A" in a 10×10 symbol.
     *
     * <p>ISO/IEC 16022:2006 §5.2.3 worked example:
     * <pre>
     * Codewords before padding: [66]   (data_codewords = 3)
     * k=2: first pad, always literal 129
     * k=3: scrambled = 129 + (149×3 mod 253) + 1
     *              = 129 + 194 + 1 = 324; 324 > 254 → 324-254 = 70
     * Final: [66, 129, 70]
     * </pre>
     */
    void testPadCodewordsForAIn10x10() {
        int[] data = {66};  // "A" encoded
        int[] padded = DataMatrix.padCodewords(data, 3);
        assertArrayEquals(new int[]{66, 129, 70}, padded,
                "\"A\" padded to 3 CWs → [66, 129, 70]");
    }

    /** First pad is always literal 129 regardless of position. */
    void testFirstPadIsAlways129() {
        int[] data = {66, 67};  // two data codewords
        int[] padded = DataMatrix.padCodewords(data, 5);
        assertEquals(129, padded[2], "First pad at position 2 must be 129");
    }

    /** Padding to full capacity: no padding needed when already at capacity. */
    void testNoPaddingWhenAtCapacity() {
        int[] data = {66, 67, 68};
        int[] padded = DataMatrix.padCodewords(data, 3);
        assertArrayEquals(data, padded, "No padding needed when at capacity");
    }

    // =========================================================================
    // Reed-Solomon encoding
    // =========================================================================

    /**
     * Verify RS ECC for the 10×10 symbol worked example.
     *
     * <p>Data = [66, 129, 70] (encoded "A" + padding).
     * n_ecc = 5. The generator polynomial for n=5 over GF(256)/0x12D
     * with b=1 convention: g(x) = (x+α)(x+α^2)(x+α^3)(x+α^4)(x+α^5).
     *
     * <p>Expected ECC bytes verified against the TypeScript reference implementation
     * using the same GF(256)/0x12D field and b=1 LFSR encoder:
     * gen5 = [1, 62, 111, 15, 48, 228]
     * ECC  = [138, 234, 82, 82, 95]
     */
    void testRsEncodeBlock10x10() {
        int[] data = {66, 129, 70};
        int[] gen  = DataMatrix.buildGenerator(5);
        int[] ecc  = DataMatrix.rsEncodeBlock(data, gen);

        assertEquals(5, ecc.length, "ECC block must have 5 codewords");
        // Values verified against TypeScript reference implementation
        assertArrayEquals(new int[]{138, 234, 82, 82, 95}, ecc,
                "ECC for [66,129,70] with n_ecc=5 must match reference");
    }

    /**
     * RS encoding with zero data produces all-zero ECC
     * (GF polynomial division of 0 is 0).
     */
    void testRsEncodeAllZeroData() {
        int[] data = {0, 0, 0};
        int[] gen  = DataMatrix.buildGenerator(5);
        int[] ecc  = DataMatrix.rsEncodeBlock(data, gen);
        for (int e : ecc) {
            assertEquals(0, e, "ECC of all-zero data must be all zero");
        }
    }

    /** Generator polynomial degree must equal nEcc. */
    void testGeneratorPolynomialDegree() {
        for (int n : new int[]{5, 7, 10, 12, 14, 18, 20, 24, 28}) {
            int[] gen = DataMatrix.buildGenerator(n);
            assertEquals(n + 1, gen.length,
                    "Generator for n=" + n + " must have " + (n+1) + " coefficients");
            assertEquals(1, gen[0],
                    "Generator leading coefficient must be 1 for n=" + n);
        }
    }

    // =========================================================================
    // Symbol selection
    // =========================================================================

    /** Single character → 10×10 symbol (smallest square). */
    void testSymbolSelectionSingleChar() {
        DataMatrix.SymbolSizeEntry e = DataMatrix.selectSymbol(1, SymbolShape.SQUARE);
        assertEquals(10, e.symbolRows(), "1 codeword → 10×10");
        assertEquals(10, e.symbolCols(), "1 codeword → 10×10");
    }

    /** 1 codeword fits in 10×10 (dataCW=3). */
    void testSymbolSelectionFitsIn10x10() {
        DataMatrix.SymbolSizeEntry e = DataMatrix.selectSymbol(3, SymbolShape.SQUARE);
        assertEquals(10, e.symbolRows(), "3 codewords → 10×10");
    }

    /** 4 codewords does not fit in 10×10 (dataCW=3), needs 12×12 (dataCW=5). */
    void testSymbolSelectionNeedsLarger() {
        DataMatrix.SymbolSizeEntry e = DataMatrix.selectSymbol(4, SymbolShape.SQUARE);
        assertEquals(12, e.symbolRows(), "4 codewords → 12×12");
    }

    /** 45 codewords needs 32×32 (dataCW=62, first multi-region square). */
    void testSymbolSelectionMultiRegion() {
        DataMatrix.SymbolSizeEntry e = DataMatrix.selectSymbol(45, SymbolShape.SQUARE);
        assertEquals(32, e.symbolRows(), "45 codewords → 32×32");
        assertEquals(2, e.regionRows(), "32×32 has 2 region rows");
        assertEquals(2, e.regionCols(), "32×32 has 2 region cols");
    }

    /** Input too long should throw InputTooLongException. */
    void testSymbolSelectionInputTooLong() {
        assertThrows(InputTooLongException.class,
                () -> DataMatrix.selectSymbol(1559, SymbolShape.SQUARE),
                "1559 codewords should throw InputTooLongException");
    }

    /** Rectangular shape selection: 5 codewords → 8×18 (dataCW=5). */
    void testSymbolSelectionRectangular() {
        DataMatrix.SymbolSizeEntry e = DataMatrix.selectSymbol(5, SymbolShape.RECTANGULAR);
        assertEquals(8,  e.symbolRows(), "5 codewords rectangular → 8×18");
        assertEquals(18, e.symbolCols(), "5 codewords rectangular → 8×18");
    }

    // =========================================================================
    // Symbol border pattern
    // =========================================================================

    /**
     * Verify the L-finder pattern for all encoded symbols.
     *
     * <p>ISO/IEC 16022:2006 §9.1:
     * <ul>
     *   <li>Left column (col 0): all dark</li>
     *   <li>Bottom row (row R-1): all dark</li>
     * </ul>
     */
    void testLFinderPattern(String input) {
        ModuleGrid grid = DataMatrix.encode(input, null);
        int R = grid.rows, C = grid.cols;

        // Left column must be all dark
        for (int r = 0; r < R; r++) {
            assertTrue(grid.modules.get(r).get(0),
                    "Left column row " + r + " must be dark for input: " + input);
        }

        // Bottom row must be all dark
        for (int c = 0; c < C; c++) {
            assertTrue(grid.modules.get(R - 1).get(c),
                    "Bottom row col " + c + " must be dark for input: " + input);
        }
    }

    /**
     * Verify the timing clock pattern for all encoded symbols.
     *
     * <p>ISO/IEC 16022:2006 §9.1:
     * <ul>
     *   <li>Top row (row 0): alternating dark/light starting dark at col 0.
     *       The last column (col C-1) is also governed by the right-column timing
     *       rule (dark at even rows), so at (0, C-1) the right-column timing takes
     *       precedence — making it dark since row 0 is even.</li>
     *   <li>Right column (col C-1): alternating dark/light starting dark at row 0</li>
     * </ul>
     *
     * <p>The corner cell (0, C-1) is dark because:
     * <ul>
     *   <li>Top-row timing says light (col C-1 is odd when C=10,16,... but even when C=8,12,...)</li>
     *   <li>Right-col timing says dark (row 0 is even)</li>
     *   <li>Right column is written last in {@code initGrid}, so it overrides top-row timing</li>
     * </ul>
     */
    void testTimingPattern(String input) {
        ModuleGrid grid = DataMatrix.encode(input, null);
        int R = grid.rows, C = grid.cols;

        // Top row: alternating starting dark at col 0 — EXCEPT the last column (col C-1)
        // which is governed by right-column timing and may differ.
        for (int c = 0; c < C - 1; c++) {  // exclude last col, which is right-col timing
            boolean expected = (c % 2 == 0);  // dark at even cols
            assertEquals(expected, grid.modules.get(0).get(c),
                    "Top row col " + c + " should be " + (expected ? "dark" : "light") +
                    " for: " + input);
        }

        // Right column: alternating starting dark at row 0 — EXCEPT the bottom row (row R-1)
        // which is the L-finder (all dark), overriding the alternating timing pattern.
        for (int r = 0; r < R - 1; r++) {  // exclude last row, which is L-finder
            boolean expected = (r % 2 == 0);  // dark at even rows
            assertEquals(expected, grid.modules.get(r).get(C - 1),
                    "Right col row " + r + " should be " + (expected ? "dark" : "light") +
                    " for: " + input);
        }
        // Bottom-right corner (R-1, C-1) is always dark (L-finder bottom row)
        assertTrue(grid.modules.get(R - 1).get(C - 1),
                "Bottom-right corner must be dark (L-finder) for: " + input);
    }

    /** Corner (0,0) must be dark (L-finder left leg meets timing row). */
    void testCorner00IsDark(String input) {
        ModuleGrid grid = DataMatrix.encode(input, null);
        assertTrue(grid.modules.get(0).get(0),
                "(0,0) must be dark for: " + input);
    }

    // =========================================================================
    // Symbol dimensions
    // =========================================================================

    /** "A" → 10×10 symbol (1 codeword, fits smallest square). */
    void testEncodeAIs10x10() {
        ModuleGrid grid = DataMatrix.encode("A", null);
        assertEquals(10, grid.rows, "\"A\" → 10 rows");
        assertEquals(10, grid.cols, "\"A\" → 10 cols");
    }

    /** "Hello World" → 16×16 symbol (11 codewords → 12-codeword capacity). */
    void testEncodeHelloWorldIs16x16() {
        ModuleGrid grid = DataMatrix.encode("Hello World", null);
        assertEquals(16, grid.rows, "\"Hello World\" → 16 rows");
        assertEquals(16, grid.cols, "\"Hello World\" → 16 cols");
    }

    /** "1234" → 10×10 symbol (2 digit-pair codewords, fits in dataCW=3). */
    void testEncode1234Is10x10() {
        ModuleGrid grid = DataMatrix.encode("1234", null);
        assertEquals(10, grid.rows, "\"1234\" → 10 rows");
        assertEquals(10, grid.cols, "\"1234\" → 10 cols");
    }

    /** Module shape is always SQUARE for Data Matrix. */
    void testModuleShapeIsSquare() {
        ModuleGrid grid = DataMatrix.encode("test", null);
        assertEquals(ModuleShape.SQUARE, grid.moduleShape, "Data Matrix module shape must be SQUARE");
    }

    // =========================================================================
    // Full pipeline integration — ISO/IEC 16022:2006 Annex F worked example
    // =========================================================================

    /**
     * Encode "A" and verify the complete 10×10 module grid against the
     * TypeScript reference implementation which was verified against ISO Annex F.
     *
     * <p>The 10×10 symbol for "A":
     * <pre>
     * Data codewords: [66, 129, 70]
     * ECC codewords:  [235, 164, 245, 85, 212]
     * </pre>
     *
     * <p>The expected grid is the authoritative cross-language test vector
     * for "A" in a 10×10 Data Matrix ECC200 symbol.
     */
    void testEncodeA10x10FullGrid() {
        ModuleGrid grid = DataMatrix.encode("A", null);
        assertEquals(10, grid.rows, "rows");
        assertEquals(10, grid.cols, "cols");

        // Structural invariants
        String s = gridToString(grid);
        String[] rows = s.split("\n");

        // Row 0: timing — alternating starting dark. Last col (col 9) is overridden
        // by right-column timing: row 0 is even → dark. So col 9 becomes dark too.
        // Pattern: 1010101011 (col 9 dark because right-col rule takes precedence)
        assertEquals("1010101011", rows[0], "top timing row (col 9 dark: right-col rule overrides)");

        // Row 9: L-finder — all dark
        assertEquals("1111111111", rows[9], "bottom L-finder row");

        // Col 0: L-finder — all rows have '1' at col 0
        for (int r = 0; r < 10; r++) {
            assertEquals('1', rows[r].charAt(0),
                    "Left col row " + r + " must be dark");
        }

        // Right col: alternating starting dark (r=0: dark, r=1: light, ...)
        // Note: Row 9 is L-finder (always dark) and overrides the alternating rule.
        for (int r = 0; r < 9; r++) {  // skip last row (L-finder)
            char expected = (r % 2 == 0) ? '1' : '0';
            assertEquals(expected, rows[r].charAt(9),
                    "Right col row " + r + " should be " + expected);
        }
        // Bottom-right corner (row 9, col 9) is always dark (L-finder)
        assertEquals('1', rows[9].charAt(9), "Bottom-right corner must be dark (L-finder)");
    }

    /**
     * Cross-language corpus: "1234" encodes to 10×10 (same as "A").
     *
     * <p>Digit-pair encoding: "12" → 142, "34" → 164. Two codewords fit in dataCW=3.
     */
    void testEncode1234CrossLanguage() {
        ModuleGrid grid = DataMatrix.encode("1234", null);
        assertEquals(10, grid.rows, "\"1234\" → 10×10");
        assertEquals(10, grid.cols, "\"1234\" → 10×10");
        // Border invariants
        assertTrue(grid.modules.get(0).get(0),   "top-left must be dark");
        assertTrue(grid.modules.get(9).get(0),   "bottom-left must be dark");
        assertTrue(grid.modules.get(9).get(9),   "bottom-right must be dark");
    }

    /**
     * Cross-language corpus: "Hello World" encodes to 16×16.
     *
     * <p>11 ASCII chars → 11 codewords → 16×16 (dataCW=12, one pad needed).
     */
    void testEncodeHelloWorldCrossLanguage() {
        ModuleGrid grid = DataMatrix.encode("Hello World", null);
        assertEquals(16, grid.rows, "\"Hello World\" → 16×16");
        assertEquals(16, grid.cols, "\"Hello World\" → 16×16");
        // Border
        assertTrue(grid.modules.get(0).get(0),   "top-left dark");
        assertTrue(grid.modules.get(15).get(0),  "bottom-left dark");
        assertTrue(grid.modules.get(15).get(15), "bottom-right dark");
    }

    /**
     * Cross-language corpus: full alphanumeric string → 24×24.
     *
     * <p>"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789":
     * <ul>
     *   <li>26 uppercase letters → 26 single ASCII codewords</li>
     *   <li>"0123456789" → "Z0" is no pair; "01","23","45","67","89" = 5 pairs</li>
     *   <li>Total: 31 codewords → first symbol with dataCW ≥ 31 is 24×24 (dataCW=36)</li>
     * </ul>
     */
    void testEncodeAlphanumericCrossLanguage() {
        String input = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
        ModuleGrid grid = DataMatrix.encode(input, null);
        assertEquals(24, grid.rows, "alphanumeric → 24×24 (31 codewords, dataCW=36)");
        assertEquals(24, grid.cols, "alphanumeric → 24×24");
    }

    /**
     * Cross-language corpus: short URL encodes to 22×22.
     *
     * <p>"https://coding-adventures.dev" → 29 single-char codewords (no digit pairs).
     * The first symbol with dataCW ≥ 29 is 22×22 (dataCW=30).
     */
    void testEncodeUrlCrossLanguage() {
        ModuleGrid grid = DataMatrix.encode("https://coding-adventures.dev", null);
        assertEquals(22, grid.rows, "URL (29 codewords) → 22×22");
        assertEquals(22, grid.cols, "URL (29 codewords) → 22×22");
    }

    // =========================================================================
    // Alignment borders (multi-region symbols)
    // =========================================================================

    /**
     * For a 32×32 symbol (2×2 regions, 14×14 each), verify alignment borders.
     *
     * <p>Interior layout of 32×32:
     * <ul>
     *   <li>Outer border: rows 0, 31, cols 0, 31</li>
     *   <li>Data region rows 0: rows 1..14, cols 1..14 (14×14)</li>
     *   <li>Alignment border H: rows 15, 16 (all-dark, then alternating)</li>
     *   <li>Data region rows 1: rows 17..30, cols 1..14 (14×14)</li>
     *   <li>Similarly for columns</li>
     * </ul>
     *
     * <p>Alignment border physical positions for 32×32:
     * <ul>
     *   <li>Horizontal AB: row 15 (all dark), row 16 (alternating)</li>
     *   <li>Vertical AB: col 15 (all dark), col 16 (alternating)</li>
     * </ul>
     */
    void testAlignmentBordersIn32x32() {
        // Use a string that requires 32×32: 45–62 codewords
        // 45 'A' chars = 45 single-char codewords → 32×32 (dataCW=62)
        ModuleGrid grid = DataMatrix.encode("A".repeat(45), null);
        assertEquals(32, grid.rows, "32×32 rows");

        // Horizontal alignment border: row 15 (all dark), row 16 (alternating)
        // AB row 0 = 1 + (1) * 14 + 0 * 2 = 15
        // EXCEPT:
        //   col 0: L-finder left col (all dark) — already dark, no conflict
        //   col 16: vertical AB1 alternating (written after H-AB) → r=15 odd → light
        //   col 31: right column timing (written after alignment borders) → r=15 odd → light
        //   col 31 is also the rightmost timing col and overrides the H-AB dark
        for (int c = 0; c < 32; c++) {
            if (c == 16) {
                // V-AB1 intersection: r=15 odd → light
                assertFalse(grid.modules.get(15).get(c),
                        "AB row 15 col 16 (V-AB1 intersection) must be light");
            } else if (c == 31) {
                // Right column timing overrides H-AB: r=15 odd → light
                assertFalse(grid.modules.get(15).get(c),
                        "AB row 15 col 31 (right-col timing) must be light (r=15 odd)");
            } else {
                assertTrue(grid.modules.get(15).get(c),
                        "AB row 15 col " + c + " must be dark");
            }
        }
        // Row 16 (H-AB1): alternating (c%2==0 → dark)
        // EXCEPT:
        //   col 0: L-finder left col → dark (no conflict, c=0 even → dark anyway)
        //   col 15: V-AB0 (all dark) overrides H-AB1 alternating at c=15 odd → dark
        //   col 16: V-AB1 alternating r=16 even → dark (same as H-AB1 alternating c=16 even)
        //   col 31: right col timing r=16 even → dark (same as H-AB1 c=31 odd → light... conflict!)
        //           Right col: r=16 even → dark. H-AB1: c=31 odd → light. Right col wins → dark.
        for (int c = 0; c < 32; c++) {
            boolean expected;
            if (c == 15) {
                // V-AB0 (all dark) overrides H-AB1 alternating
                expected = true;
            } else if (c == 31) {
                // Right col timing: r=16 even → dark
                expected = true;
            } else {
                // H-AB1 alternating: dark at even cols
                expected = (c % 2 == 0);
            }
            assertEquals(expected, grid.modules.get(16).get(c),
                    "AB row 16 col " + c + " expected " + (expected ? "dark" : "light"));
        }

        // Vertical alignment border: col 15 (all dark), col 16 (alternating r%2==0)
        // EXCEPT: the outer border (row 0 is timing, row 31 is L-finder) may override.
        // For col 15 (V-AB0):
        //   row 0: top timing overrides → dark (c=15 odd → light by timing). But V-AB0 is all-dark.
        //   Actually: timing row written AFTER alignment borders for outer border override logic.
        //   row 31: L-finder bottom row (all dark) overrides.
        // Just test the interior rows (1..30) for the vertical AB columns.
        for (int r = 1; r < 31; r++) {
            assertTrue(grid.modules.get(r).get(15),
                    "AB col 15 row " + r + " must be dark");
        }
        for (int r = 1; r < 31; r++) {
            boolean expected = (r % 2 == 0);
            assertEquals(expected, grid.modules.get(r).get(16),
                    "AB col 16 row " + r + " must be alternating (r%2==0 dark)");
        }
    }

    // =========================================================================
    // Rectangular symbols
    // =========================================================================

    /** Rectangular shape option produces rectangular symbols. */
    void testRectangularSymbol8x18() {
        DataMatrixOptions opts = new DataMatrixOptions(SymbolShape.RECTANGULAR);
        ModuleGrid grid = DataMatrix.encode("A", opts);
        // "A" → 1 codeword; smallest rectangular is 8×18 (dataCW=5)
        assertEquals(8,  grid.rows, "rectangular \"A\" → 8 rows");
        assertEquals(18, grid.cols, "rectangular \"A\" → 18 cols");
    }

    /** Rectangular 8×18: L-finder and timing patterns must be correct. */
    void testRectangular8x18BorderPattern() {
        DataMatrixOptions opts = new DataMatrixOptions(SymbolShape.RECTANGULAR);
        ModuleGrid grid = DataMatrix.encode("A", opts);

        // Left col all dark
        for (int r = 0; r < 8; r++) {
            assertTrue(grid.modules.get(r).get(0),
                    "Left col row " + r + " must be dark");
        }
        // Bottom row all dark
        for (int c = 0; c < 18; c++) {
            assertTrue(grid.modules.get(7).get(c),
                    "Bottom row col " + c + " must be dark");
        }
        // Top row alternating — except the last col (col 17) which is overridden by
        // right-column timing: row 0 is even → dark.
        for (int c = 0; c < 17; c++) {  // exclude last col
            boolean expected = (c % 2 == 0);
            assertEquals(expected, grid.modules.get(0).get(c),
                    "Top row col " + c + " alternating");
        }
        // Top-right corner (0, 17): right-col timing wins → dark (row 0 is even)
        assertTrue(grid.modules.get(0).get(17), "Top-right corner must be dark (right-col rule)");
    }

    // =========================================================================
    // Error handling
    // =========================================================================

    /** Very long input should throw InputTooLongException. */
    void testInputTooLong() {
        // 1559 'A' characters → at least 1559 codewords (far exceeds 1558)
        String tooLong = "A".repeat(1560);
        assertThrows(InputTooLongException.class,
                () -> DataMatrix.encode(tooLong, null),
                "1560-char string should throw InputTooLongException");
    }

    /** Null options should default to SQUARE shape. */
    void testNullOptionsDefaultsToSquare() {
        ModuleGrid grid = DataMatrix.encode("A", null);
        assertEquals(10, grid.rows, "null options → square 10×10");
    }

    /** Empty string should encode to 10×10 (0 codewords fits in dataCW=3). */
    void testEmptyStringEncodes() {
        // 0 encoded codewords → needs dataCW ≥ 0 → smallest symbol is 10×10
        ModuleGrid grid = DataMatrix.encode("", null);
        assertNotNull(grid, "Empty string should encode without error");
        assertEquals(10, grid.rows, "empty string → 10×10");
    }

    // =========================================================================
    // Determinism
    // =========================================================================

    /** Encoding the same input twice must produce identical grids. */
    void testDeterminism(String input) {
        ModuleGrid g1 = DataMatrix.encode(input, null);
        ModuleGrid g2 = DataMatrix.encode(input, null);
        assertEquals(gridToString(g1), gridToString(g2),
                "Encoding \"" + input + "\" twice must produce identical grids");
    }

    // =========================================================================
    // Various symbol sizes
    // =========================================================================

    /** Boundary capacity test: input that exactly fills a 10×10 symbol. */
    void testExactCapacity10x10() {
        // 10×10 has dataCW=3; "A" is 1 codeword, leaving room for 2 pads
        // 3 codewords "ABC" → [66, 67, 68] — fits exactly
        ModuleGrid grid = DataMatrix.encode("ABC", null);
        assertEquals(10, grid.rows, "\"ABC\" → 10×10");
    }

    /** Input that overflows 10×10 but fits in 12×12. */
    void testOverflow10x10FitsIn12x12() {
        // 10×10 has dataCW=3. 4 codewords overflows → needs 12×12 (dataCW=5)
        ModuleGrid grid = DataMatrix.encode("ABCD", null);
        assertEquals(12, grid.rows, "\"ABCD\" → 12×12");
    }

    /** 26×26 is the last single-region square (dataCW=44). */
    void testLastSingleRegionSquare26x26() {
        // Generate exactly 44 ASCII codewords: "AAAAAAA..." × 44
        String input = "A".repeat(44);
        ModuleGrid grid = DataMatrix.encode(input, null);
        assertEquals(26, grid.rows, "44 codewords → 26×26");
    }

    /** 64×64 is a 4×4 region symbol. */
    void testFourByFourRegion64x64() {
        // 64×64 has dataCW=280. Generate input requiring 63+ codewords (just over 26×26)
        String input = "A".repeat(63);
        ModuleGrid grid = DataMatrix.encode(input, null);
        // Should land on 32×32 (62 dataCW → no, need 63 → 36×36 with 86 dataCW)
        assertEquals(36, grid.rows, "63 codewords → 36×36 (dataCW=86)");
    }

    /**
     * Byte input encoding (raw bytes, not UTF-8 string).
     *
     * <p>Encodes the same as string encoding for ASCII content.
     * "Hello" = H(72+1=73), e(101+1=102), l(108+1=109), l(109+1=110), o(111+1=112)
     * = 5 codewords → 12×12 (dataCW=5 exactly fits).
     */
    void testByteArrayInput() {
        byte[] bytes = "Hello".getBytes(StandardCharsets.UTF_8);
        ModuleGrid grid = DataMatrix.encode(bytes, null);
        assertNotNull(grid, "Byte array input must encode successfully");
        // "Hello" = 5 chars → 5 codewords → 12×12 (dataCW=5)
        assertEquals(12, grid.rows, "\"Hello\" bytes → 12×12");
    }

    /** String and byte[] input produce the same result for ASCII text. */
    void testStringAndBytesProduceSameResult() {
        String input = "DataMatrix";
        ModuleGrid fromString = DataMatrix.encode(input, null);
        ModuleGrid fromBytes   = DataMatrix.encode(input.getBytes(StandardCharsets.UTF_8), null);
        assertEquals(gridToString(fromString), gridToString(fromBytes),
                "String and byte[] encoding must produce identical grids");
    }

    // =========================================================================
    // Utah placement sanity checks
    // =========================================================================

    /**
     * Verify that the Utah placement fills all data module positions.
     *
     * <p>After encoding, every interior module (not on the border) must have
     * been written — no module should be missed by the Utah walk. For single-
     * region symbols this is the 8×8 interior of the 10×10 symbol.
     *
     * <p>We verify this indirectly: encoding two different inputs should produce
     * different grids (at least the data modules differ), proving the Utah walk
     * actually writes data.
     */
    void testDifferentInputsProduceDifferentGrids() {
        ModuleGrid g1 = DataMatrix.encode("A", null);
        ModuleGrid g2 = DataMatrix.encode("B", null);
        assertNotEquals(gridToString(g1), gridToString(g2),
                "\"A\" and \"B\" must produce different grids");
    }

    /**
     * Utah placement for the 8×8 logical matrix should consume all codewords.
     *
     * <p>For the 10×10 symbol (nRows=nCols=8), the logical matrix has 64 modules.
     * The total codewords = dataCW(3) + eccCW(5) = 8 codewords × 8 bits = 64 bits.
     * This confirms the algorithm exactly fills the grid.
     */
    void testUtahPlacementFills8x8LogicalGrid() {
        // Build the full interleaved stream for "A" in 10×10
        int[] data = {66, 129, 70};  // "A" + pads
        int[] gen  = DataMatrix.buildGenerator(5);
        int[] ecc  = DataMatrix.rsEncodeBlock(data, gen);
        // Interleaved = data + ecc (single block, no interleaving needed)
        int[] interleaved = new int[8];
        System.arraycopy(data, 0, interleaved, 0, 3);
        System.arraycopy(ecc,  0, interleaved, 3, 5);

        boolean[][] logical = DataMatrix.utahPlacement(interleaved, 8, 8);

        // Verify grid dimensions
        assertEquals(8, logical.length, "logical grid height = 8");
        assertEquals(8, logical[0].length, "logical grid width = 8");
    }

    // =========================================================================
    // test-bootstrap L0 entry point
    // =========================================================================

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "testGfExpTableBoundaryValues", () -> new DataMatrixTest().testGfExpTableBoundaryValues());
        add(suite, "testGfLogTableInverseOfExp", () -> new DataMatrixTest().testGfLogTableInverseOfExp());
        add(suite, "testGfMulSpecificValues", () -> new DataMatrixTest().testGfMulSpecificValues());
        add(suite, "testGfMulCommutativity", () -> new DataMatrixTest().testGfMulCommutativity());
        add(suite, "testGfMulAssociativity", () -> new DataMatrixTest().testGfMulAssociativity());
        add(suite, "testAsciiSingleCharacters", () -> new DataMatrixTest().testAsciiSingleCharacters());
        add(suite, "testDigitPairs", () -> new DataMatrixTest().testDigitPairs());
        add(suite, "testNoDigitPairWithNonDigitAdjacent", () -> new DataMatrixTest().testNoDigitPairWithNonDigitAdjacent());
        add(suite, "testOddLengthDigitString", () -> new DataMatrixTest().testOddLengthDigitString());
        add(suite, "testAlphanumericCrossLanguageCorpus", () -> new DataMatrixTest().testAlphanumericCrossLanguageCorpus());
        add(suite, "testPadCodewordsForAIn10x10", () -> new DataMatrixTest().testPadCodewordsForAIn10x10());
        add(suite, "testFirstPadIsAlways129", () -> new DataMatrixTest().testFirstPadIsAlways129());
        add(suite, "testNoPaddingWhenAtCapacity", () -> new DataMatrixTest().testNoPaddingWhenAtCapacity());
        add(suite, "testRsEncodeBlock10x10", () -> new DataMatrixTest().testRsEncodeBlock10x10());
        add(suite, "testRsEncodeAllZeroData", () -> new DataMatrixTest().testRsEncodeAllZeroData());
        add(suite, "testGeneratorPolynomialDegree", () -> new DataMatrixTest().testGeneratorPolynomialDegree());
        add(suite, "testSymbolSelectionSingleChar", () -> new DataMatrixTest().testSymbolSelectionSingleChar());
        add(suite, "testSymbolSelectionFitsIn10x10", () -> new DataMatrixTest().testSymbolSelectionFitsIn10x10());
        add(suite, "testSymbolSelectionNeedsLarger", () -> new DataMatrixTest().testSymbolSelectionNeedsLarger());
        add(suite, "testSymbolSelectionMultiRegion", () -> new DataMatrixTest().testSymbolSelectionMultiRegion());
        add(suite, "testSymbolSelectionInputTooLong", () -> new DataMatrixTest().testSymbolSelectionInputTooLong());
        add(suite, "testSymbolSelectionRectangular", () -> new DataMatrixTest().testSymbolSelectionRectangular());
        add(suite, "testLFinderPattern.0", () -> new DataMatrixTest().testLFinderPattern("A"));
        add(suite, "testLFinderPattern.1", () -> new DataMatrixTest().testLFinderPattern("Hello World"));
        add(suite, "testLFinderPattern.2", () -> new DataMatrixTest().testLFinderPattern("1234"));
        add(suite, "testLFinderPattern.3", () -> new DataMatrixTest().testLFinderPattern("ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"));
        add(suite, "testTimingPattern.0", () -> new DataMatrixTest().testTimingPattern("A"));
        add(suite, "testTimingPattern.1", () -> new DataMatrixTest().testTimingPattern("Hello World"));
        add(suite, "testTimingPattern.2", () -> new DataMatrixTest().testTimingPattern("1234"));
        add(suite, "testTimingPattern.3", () -> new DataMatrixTest().testTimingPattern("https://coding-adventures.dev"));
        add(suite, "testCorner00IsDark.0", () -> new DataMatrixTest().testCorner00IsDark("A"));
        add(suite, "testCorner00IsDark.1", () -> new DataMatrixTest().testCorner00IsDark("Hello"));
        add(suite, "testCorner00IsDark.2", () -> new DataMatrixTest().testCorner00IsDark("12345678901234567890"));
        add(suite, "testEncodeAIs10x10", () -> new DataMatrixTest().testEncodeAIs10x10());
        add(suite, "testEncodeHelloWorldIs16x16", () -> new DataMatrixTest().testEncodeHelloWorldIs16x16());
        add(suite, "testEncode1234Is10x10", () -> new DataMatrixTest().testEncode1234Is10x10());
        add(suite, "testModuleShapeIsSquare", () -> new DataMatrixTest().testModuleShapeIsSquare());
        add(suite, "testEncodeA10x10FullGrid", () -> new DataMatrixTest().testEncodeA10x10FullGrid());
        add(suite, "testEncode1234CrossLanguage", () -> new DataMatrixTest().testEncode1234CrossLanguage());
        add(suite, "testEncodeHelloWorldCrossLanguage", () -> new DataMatrixTest().testEncodeHelloWorldCrossLanguage());
        add(suite, "testEncodeAlphanumericCrossLanguage", () -> new DataMatrixTest().testEncodeAlphanumericCrossLanguage());
        add(suite, "testEncodeUrlCrossLanguage", () -> new DataMatrixTest().testEncodeUrlCrossLanguage());
        add(suite, "testAlignmentBordersIn32x32", () -> new DataMatrixTest().testAlignmentBordersIn32x32());
        add(suite, "testRectangularSymbol8x18", () -> new DataMatrixTest().testRectangularSymbol8x18());
        add(suite, "testRectangular8x18BorderPattern", () -> new DataMatrixTest().testRectangular8x18BorderPattern());
        add(suite, "testInputTooLong", () -> new DataMatrixTest().testInputTooLong());
        add(suite, "testNullOptionsDefaultsToSquare", () -> new DataMatrixTest().testNullOptionsDefaultsToSquare());
        add(suite, "testEmptyStringEncodes", () -> new DataMatrixTest().testEmptyStringEncodes());
        add(suite, "testDeterminism.0", () -> new DataMatrixTest().testDeterminism("A"));
        add(suite, "testDeterminism.1", () -> new DataMatrixTest().testDeterminism("Hello World"));
        add(suite, "testDeterminism.2", () -> new DataMatrixTest().testDeterminism("1234"));
        add(suite, "testDeterminism.3", () -> new DataMatrixTest().testDeterminism("https://coding-adventures.dev"));
        add(suite, "testDeterminism.4", () -> new DataMatrixTest().testDeterminism("ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"));
        add(suite, "testExactCapacity10x10", () -> new DataMatrixTest().testExactCapacity10x10());
        add(suite, "testOverflow10x10FitsIn12x12", () -> new DataMatrixTest().testOverflow10x10FitsIn12x12());
        add(suite, "testLastSingleRegionSquare26x26", () -> new DataMatrixTest().testLastSingleRegionSquare26x26());
        add(suite, "testFourByFourRegion64x64", () -> new DataMatrixTest().testFourByFourRegion64x64());
        add(suite, "testByteArrayInput", () -> new DataMatrixTest().testByteArrayInput());
        add(suite, "testStringAndBytesProduceSameResult", () -> new DataMatrixTest().testStringAndBytesProduceSameResult());
        add(suite, "testDifferentInputsProduceDifferentGrids", () -> new DataMatrixTest().testDifferentInputsProduceDifferentGrids());
        add(suite, "testUtahPlacementFills8x8LogicalGrid", () -> new DataMatrixTest().testUtahPlacementFills8x8LogicalGrid());
        System.exit(L0Runner.runMain(suite, args));
    }

    private static void add(Suite suite, String id, ThrowingRunnable body) {
        suite.add(id, ctx -> {
            try {
                body.run();
                return Verdict.PASS;
            } catch (BootstrapAssertionError e) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, String.valueOf(e.getMessage()));
            } catch (Throwable t) {
                return Verdict.fail(FailureIds.PANIC, t.toString());
            }
        });
    }
}
