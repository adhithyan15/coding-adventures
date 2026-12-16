package com.codingadventures.aztec;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect.ThrowingRunnable;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import static com.codingadventures.aztec.Assertions.*;

import com.codingadventures.barcode2d.ModuleGrid;

import java.util.List;


/**
 * Tests for the Java Aztec Code encoder (ISO/IEC 24778:2008).
 *
 * <p>Coverage goals:
 * <ul>
 *   <li>VERSION constant</li>
 *   <li>Error hierarchy: AztecException, InputTooLongException</li>
 *   <li>Compact symbol sizes (15×15 for single byte)</li>
 *   <li>Symbol grows with data</li>
 *   <li>Bullseye center module</li>
 *   <li>All encode() overloads</li>
 *   <li>AztecOptions with custom ECC percentage</li>
 *   <li>Determinism and uniqueness</li>
 * </ul>
 */
// Runs on test-bootstrap's L0 runner (no JUnit); main() below builds the Suite.
public class AztecCodeTest {

    // =========================================================================
    // Version
    // =========================================================================

    void versionIs010() {
        assertEquals("0.1.0", AztecCode.VERSION);
    }

    // =========================================================================
    // Error hierarchy
    // =========================================================================

    class ErrorHierarchy {
        void aztecExceptionIsRuntimeException() {
            AztecCode.AztecException e = new AztecCode.AztecException("test");
            assertInstanceOf(RuntimeException.class, e);
            assertEquals("test", e.getMessage());
        }

        void inputTooLongExtendsAztecException() {
            AztecCode.InputTooLongException e = new AztecCode.InputTooLongException("big");
            assertInstanceOf(AztecCode.AztecException.class, e);
        }

        void hugeInputThrowsInputTooLong() {
            assertThrows(AztecCode.InputTooLongException.class,
                () -> AztecCode.encode("x".repeat(3000)));
        }
    }

    // =========================================================================
    // Symbol size selection
    // =========================================================================

    class SymbolSizes {
        void singleByteIsCompact1_15x15() {
            ModuleGrid grid = AztecCode.encode("A");
            assertEquals(15, grid.rows);
            assertEquals(15, grid.cols);
        }

        void symbolIsAlwaysSquare() {
            for (String data : new String[]{"X", "Hello", "Hello, World!", "A".repeat(100)}) {
                ModuleGrid grid = AztecCode.encode(data);
                assertEquals(grid.rows, grid.cols,
                    "Not square for input length " + data.length());
            }
        }

        void largerInputGrowsSymbol() {
            ModuleGrid small = AztecCode.encode("A");
            ModuleGrid large = AztecCode.encode("A".repeat(200));
            assertTrue(large.rows > small.rows,
                "Larger input should produce bigger symbol");
        }
    }

    // =========================================================================
    // Bullseye structure
    // =========================================================================

    class BullseyeStructure {
        void centerModuleIsDark() {
            ModuleGrid grid = AztecCode.encode("A");
            int cx = grid.rows / 2;
            int cy = grid.cols / 2;
            assertTrue(grid.modules.get(cx).get(cy),
                "Center module must be dark (compact-1 bullseye)");
        }

        void compact1Has15x15Modules() {
            ModuleGrid grid = AztecCode.encode("A");
            assertEquals(15, grid.modules.size(), "row count");
            assertEquals(15, grid.modules.get(0).size(), "col count");
        }
    }

    // =========================================================================
    // encode() overloads
    // =========================================================================

    class EncodeOverloads {
        void encodeStringDefault() {
            ModuleGrid grid = AztecCode.encode("Hello");
            assertNotNull(grid);
            assertTrue(grid.rows >= 15);
        }

        void encodeStringWithOptions() {
            AztecCode.AztecOptions opts = new AztecCode.AztecOptions(33);
            ModuleGrid grid = AztecCode.encode("Hello", opts);
            assertNotNull(grid);
        }

        void encodeBytesDefault() {
            ModuleGrid grid = AztecCode.encode(new byte[]{65, 66, 67}); // "ABC"
            assertNotNull(grid);
            assertTrue(grid.rows >= 15);
        }

        void encodeBytesWithOptions() {
            AztecCode.AztecOptions opts = new AztecCode.AztecOptions();
            ModuleGrid grid = AztecCode.encode(new byte[]{72, 101, 108, 108, 111}, opts);
            assertNotNull(grid);
        }

        void nullStringEncodesEmpty() {
            ModuleGrid grid = AztecCode.encode((String) null);
            assertNotNull(grid);
            assertTrue(grid.rows >= 15);
        }

        void nullBytesEncodesEmpty() {
            ModuleGrid grid = AztecCode.encode((byte[]) null);
            assertNotNull(grid);
        }
    }

    // =========================================================================
    // AztecOptions — ECC control
    // =========================================================================

    class AztecOptionsTest {
        void higherECCMayProduceLargerSymbol() {
            ModuleGrid low = AztecCode.encode("A");
            AztecCode.AztecOptions opts = new AztecCode.AztecOptions(80);
            ModuleGrid high = AztecCode.encode("A", opts);
            // Higher ECC forces a larger symbol or equal (never smaller).
            assertTrue(high.rows >= low.rows);
        }
    }

    // =========================================================================
    // Determinism and uniqueness
    // =========================================================================

    class Determinism {
        void sameInputSameOutput() {
            ModuleGrid g1 = AztecCode.encode("Hello!");
            ModuleGrid g2 = AztecCode.encode("Hello!");
            assertEquals(g1.rows, g2.rows);
            assertEquals(g1.cols, g2.cols);
            for (int r = 0; r < g1.rows; r++) {
                assertEquals(g1.modules.get(r), g2.modules.get(r),
                    "Row " + r + " differs");
            }
        }

        void differentInputsDifferentOutput() {
            ModuleGrid g1 = AztecCode.encode("ABC");
            ModuleGrid g2 = AztecCode.encode("XYZ");
            boolean same = g1.rows == g2.rows && g1.cols == g2.cols
                && g1.modules.equals(g2.modules);
            assertFalse(same, "Different inputs must produce different grids");
        }
    }

    // =========================================================================
    // test-bootstrap L0 entry point
    // =========================================================================

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "versionIs010", () -> new AztecCodeTest().versionIs010());
        add(suite, "ErrorHierarchy.aztecExceptionIsRuntimeException", () -> new AztecCodeTest().new ErrorHierarchy().aztecExceptionIsRuntimeException());
        add(suite, "ErrorHierarchy.inputTooLongExtendsAztecException", () -> new AztecCodeTest().new ErrorHierarchy().inputTooLongExtendsAztecException());
        add(suite, "ErrorHierarchy.hugeInputThrowsInputTooLong", () -> new AztecCodeTest().new ErrorHierarchy().hugeInputThrowsInputTooLong());
        add(suite, "SymbolSizes.singleByteIsCompact1_15x15", () -> new AztecCodeTest().new SymbolSizes().singleByteIsCompact1_15x15());
        add(suite, "SymbolSizes.symbolIsAlwaysSquare", () -> new AztecCodeTest().new SymbolSizes().symbolIsAlwaysSquare());
        add(suite, "SymbolSizes.largerInputGrowsSymbol", () -> new AztecCodeTest().new SymbolSizes().largerInputGrowsSymbol());
        add(suite, "BullseyeStructure.centerModuleIsDark", () -> new AztecCodeTest().new BullseyeStructure().centerModuleIsDark());
        add(suite, "BullseyeStructure.compact1Has15x15Modules", () -> new AztecCodeTest().new BullseyeStructure().compact1Has15x15Modules());
        add(suite, "EncodeOverloads.encodeStringDefault", () -> new AztecCodeTest().new EncodeOverloads().encodeStringDefault());
        add(suite, "EncodeOverloads.encodeStringWithOptions", () -> new AztecCodeTest().new EncodeOverloads().encodeStringWithOptions());
        add(suite, "EncodeOverloads.encodeBytesDefault", () -> new AztecCodeTest().new EncodeOverloads().encodeBytesDefault());
        add(suite, "EncodeOverloads.encodeBytesWithOptions", () -> new AztecCodeTest().new EncodeOverloads().encodeBytesWithOptions());
        add(suite, "EncodeOverloads.nullStringEncodesEmpty", () -> new AztecCodeTest().new EncodeOverloads().nullStringEncodesEmpty());
        add(suite, "EncodeOverloads.nullBytesEncodesEmpty", () -> new AztecCodeTest().new EncodeOverloads().nullBytesEncodesEmpty());
        add(suite, "AztecOptionsTest.higherECCMayProduceLargerSymbol", () -> new AztecCodeTest().new AztecOptionsTest().higherECCMayProduceLargerSymbol());
        add(suite, "Determinism.sameInputSameOutput", () -> new AztecCodeTest().new Determinism().sameInputSameOutput());
        add(suite, "Determinism.differentInputsDifferentOutput", () -> new AztecCodeTest().new Determinism().differentInputsDifferentOutput());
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
