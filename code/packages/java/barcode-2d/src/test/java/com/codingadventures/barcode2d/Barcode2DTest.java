package com.codingadventures.barcode2d;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect.ThrowingRunnable;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import static com.codingadventures.barcode2d.Assertions.*;

import com.codingadventures.paintinstructions.PaintInstruction;
import com.codingadventures.paintinstructions.PaintScene;
import com.codingadventures.paintinstructions.PathCommand;

import java.util.List;


/**
 * Unit tests for the barcode-2d package.
 *
 * <p>Tests cover:
 * <ul>
 *   <li>{@link ModuleShape} — SQUARE and HEX enum values.</li>
 *   <li>{@link ModuleGrid} — construction, immutability, toString.</li>
 *   <li>{@link Barcode2D#makeModuleGrid} — all-light grid creation.</li>
 *   <li>{@link Barcode2D#setModule} — immutable single-module update, bounds checking.</li>
 *   <li>{@link Barcode2DLayoutConfig} — defaults, builder, equality.</li>
 *   <li>{@link Barcode2D#layout} — validation, square layout, hex layout.</li>
 *   <li>{@link Barcode2D#buildFlatTopHexPath} — hex geometry.</li>
 * </ul>
 *
 * <p>Cross-validated against the TypeScript and Kotlin reference implementations.
 */
// Runs on test-bootstrap's L0 runner (no JUnit); main() below builds the Suite.
public class Barcode2DTest {

    // =========================================================================
    // Version
    // =========================================================================

    void testVersion() {
        assertNotNull(Barcode2D.VERSION);
        assertFalse(Barcode2D.VERSION.isBlank());
        assertEquals("0.1.0", Barcode2D.VERSION);
    }

    // =========================================================================
    // ModuleShape
    // =========================================================================

    class ModuleShapeTests {

        void onlyTwoValues() {
            assertEquals(2, ModuleShape.values().length);
        }

        void squareName() {
            assertEquals("SQUARE", ModuleShape.SQUARE.name());
        }

        void hexName() {
            assertEquals("HEX", ModuleShape.HEX.name());
        }
    }

    // =========================================================================
    // ModuleGrid construction
    // =========================================================================

    class ModuleGridConstructionTests {

        void storesRowsCols() {
            var grid = Barcode2D.makeModuleGrid(5, 7);
            assertEquals(5, grid.rows);
            assertEquals(7, grid.cols);
        }

        void defaultModuleShapeIsSquare() {
            var grid = Barcode2D.makeModuleGrid(3, 3);
            assertEquals(ModuleShape.SQUARE, grid.moduleShape);
        }

        void hexGrid() {
            var grid = Barcode2D.makeModuleGrid(33, 30, ModuleShape.HEX);
            assertEquals(ModuleShape.HEX, grid.moduleShape);
            assertEquals(33, grid.rows);
            assertEquals(30, grid.cols);
        }

        void allModulesLight() {
            var grid = Barcode2D.makeModuleGrid(3, 3);
            for (int r = 0; r < 3; r++) {
                for (int c = 0; c < 3; c++) {
                    assertFalse(grid.modules.get(r).get(c),
                            "module at (" + r + "," + c + ") should be light");
                }
            }
        }

        void modulesImmutable() {
            var grid = Barcode2D.makeModuleGrid(3, 3);
            assertThrows(UnsupportedOperationException.class,
                    () -> grid.modules.add(List.of()));
        }

        void innerRowImmutable() {
            var grid = Barcode2D.makeModuleGrid(3, 3);
            assertThrows(UnsupportedOperationException.class,
                    () -> grid.modules.get(0).set(0, true));
        }

        void nullModuleShapeThrows() {
            var modules = List.of(List.of(false));
            assertThrows(NullPointerException.class,
                    () -> new ModuleGrid(1, 1, modules, null));
        }

        void equalityEqual() {
            var g1 = Barcode2D.makeModuleGrid(3, 3);
            var g2 = Barcode2D.makeModuleGrid(3, 3);
            assertEquals(g1, g2);
            assertEquals(g1.hashCode(), g2.hashCode());
        }

        void equalityDifferentSize() {
            var g1 = Barcode2D.makeModuleGrid(3, 3);
            var g2 = Barcode2D.makeModuleGrid(4, 4);
            assertNotEquals(g1, g2);
        }

        void toStringFormat() {
            var grid = Barcode2D.makeModuleGrid(5, 7);
            String s = grid.toString();
            assertTrue(s.contains("5"));
            assertTrue(s.contains("7"));
        }
    }

    // =========================================================================
    // setModule
    // =========================================================================

    class SetModuleTests {

        void setsDarkModule() {
            var g = Barcode2D.makeModuleGrid(3, 3);
            var g2 = Barcode2D.setModule(g, 1, 1, true);
            assertTrue(g2.modules.get(1).get(1));
        }

        void originalUnchanged() {
            var g = Barcode2D.makeModuleGrid(3, 3);
            var g2 = Barcode2D.setModule(g, 1, 1, true);
            assertFalse(g.modules.get(1).get(1), "original should still be false");
            assertTrue(g2.modules.get(1).get(1), "new grid should be true");
        }

        void topLeftCorner() {
            var g = Barcode2D.makeModuleGrid(5, 5);
            var g2 = Barcode2D.setModule(g, 0, 0, true);
            assertTrue(g2.modules.get(0).get(0));
        }

        void bottomRightCorner() {
            var g = Barcode2D.makeModuleGrid(5, 5);
            var g2 = Barcode2D.setModule(g, 4, 4, true);
            assertTrue(g2.modules.get(4).get(4));
        }

        void setLightModule() {
            var g = Barcode2D.makeModuleGrid(3, 3);
            var g2 = Barcode2D.setModule(g, 1, 1, true);
            var g3 = Barcode2D.setModule(g2, 1, 1, false);
            assertFalse(g3.modules.get(1).get(1));
        }

        void preservesModuleShape() {
            var g = Barcode2D.makeModuleGrid(3, 3, ModuleShape.HEX);
            var g2 = Barcode2D.setModule(g, 0, 0, true);
            assertEquals(ModuleShape.HEX, g2.moduleShape);
        }

        void rowOutOfBounds() {
            var g = Barcode2D.makeModuleGrid(3, 3);
            assertThrows(IndexOutOfBoundsException.class,
                    () -> Barcode2D.setModule(g, 3, 0, true));
            assertThrows(IndexOutOfBoundsException.class,
                    () -> Barcode2D.setModule(g, -1, 0, true));
        }

        void colOutOfBounds() {
            var g = Barcode2D.makeModuleGrid(3, 3);
            assertThrows(IndexOutOfBoundsException.class,
                    () -> Barcode2D.setModule(g, 0, 3, true));
            assertThrows(IndexOutOfBoundsException.class,
                    () -> Barcode2D.setModule(g, 0, -1, true));
        }

        void nullGridThrows() {
            assertThrows(NullPointerException.class,
                    () -> Barcode2D.setModule(null, 0, 0, true));
        }

        void chaining() {
            var g = Barcode2D.makeModuleGrid(3, 3);
            var g2 = Barcode2D.setModule(g, 0, 0, true);
            var g3 = Barcode2D.setModule(g2, 1, 1, true);
            var g4 = Barcode2D.setModule(g3, 2, 2, true);

            assertTrue(g4.modules.get(0).get(0));
            assertTrue(g4.modules.get(1).get(1));
            assertTrue(g4.modules.get(2).get(2));
            assertFalse(g4.modules.get(0).get(1));
        }
    }

    // =========================================================================
    // Barcode2DLayoutConfig
    // =========================================================================

    class LayoutConfigTests {

        void defaultValues() {
            var config = Barcode2DLayoutConfig.defaults();
            assertEquals(10, config.moduleSizePx);
            assertEquals(4, config.quietZoneModules);
            assertEquals("#000000", config.foreground);
            assertEquals("#ffffff", config.background);
            assertEquals(ModuleShape.SQUARE, config.moduleShape);
        }

        void builderModuleSizePx() {
            var config = new Barcode2DLayoutConfig.Builder().moduleSizePx(5).build();
            assertEquals(5, config.moduleSizePx);
            // Other fields stay at defaults
            assertEquals(4, config.quietZoneModules);
        }

        void builderQuietZone() {
            var config = new Barcode2DLayoutConfig.Builder().quietZoneModules(1).build();
            assertEquals(1, config.quietZoneModules);
        }

        void builderForeground() {
            var config = new Barcode2DLayoutConfig.Builder().foreground("#112233").build();
            assertEquals("#112233", config.foreground);
        }

        void builderBackground() {
            var config = new Barcode2DLayoutConfig.Builder().background("#aabbcc").build();
            assertEquals("#aabbcc", config.background);
        }

        void builderModuleShapeHex() {
            var config = new Barcode2DLayoutConfig.Builder().moduleShape(ModuleShape.HEX).build();
            assertEquals(ModuleShape.HEX, config.moduleShape);
        }

        void equalityEqual() {
            var a = Barcode2DLayoutConfig.defaults();
            var b = Barcode2DLayoutConfig.defaults();
            assertEquals(a, b);
            assertEquals(a.hashCode(), b.hashCode());
        }

        void equalityDifferent() {
            var a = Barcode2DLayoutConfig.defaults();
            var b = new Barcode2DLayoutConfig.Builder().moduleSizePx(5).build();
            assertNotEquals(a, b);
        }

        void nullForegroundThrows() {
            assertThrows(NullPointerException.class,
                    () -> new Barcode2DLayoutConfig.Builder().foreground(null));
        }

        void toStringFormat() {
            var config = Barcode2DLayoutConfig.defaults();
            assertTrue(config.toString().contains("10"));
            assertTrue(config.toString().contains("SQUARE"));
        }
    }

    // =========================================================================
    // layout() — validation
    // =========================================================================

    class LayoutValidationTests {

        void throwsOnZeroModuleSize() {
            var grid = Barcode2D.makeModuleGrid(5, 5);
            var config = new Barcode2DLayoutConfig.Builder().moduleSizePx(0).build();
            assertThrows(InvalidBarcode2DConfigException.class,
                    () -> Barcode2D.layout(grid, config));
        }

        void throwsOnNegativeModuleSize() {
            var grid = Barcode2D.makeModuleGrid(5, 5);
            var config = new Barcode2DLayoutConfig.Builder().moduleSizePx(-1).build();
            assertThrows(InvalidBarcode2DConfigException.class,
                    () -> Barcode2D.layout(grid, config));
        }

        void throwsOnNegativeQuietZone() {
            var grid = Barcode2D.makeModuleGrid(5, 5);
            var config = new Barcode2DLayoutConfig.Builder().quietZoneModules(-1).build();
            assertThrows(InvalidBarcode2DConfigException.class,
                    () -> Barcode2D.layout(grid, config));
        }

        void throwsOnShapeMismatch() {
            var grid = Barcode2D.makeModuleGrid(5, 5, ModuleShape.SQUARE);
            var config = new Barcode2DLayoutConfig.Builder().moduleShape(ModuleShape.HEX).build();
            assertThrows(InvalidBarcode2DConfigException.class,
                    () -> Barcode2D.layout(grid, config));
        }

        void zeroQuietZoneIsValid() {
            var grid = Barcode2D.makeModuleGrid(3, 3);
            var config = new Barcode2DLayoutConfig.Builder().quietZoneModules(0).build();
            assertDoesNotThrow(() -> Barcode2D.layout(grid, config));
        }

        void nullGridThrows() {
            assertThrows(NullPointerException.class,
                    () -> Barcode2D.layout(null, Barcode2DLayoutConfig.defaults()));
        }

        void nullConfigThrows() {
            var grid = Barcode2D.makeModuleGrid(3, 3);
            assertThrows(NullPointerException.class,
                    () -> Barcode2D.layout(grid, null));
        }
    }

    // =========================================================================
    // layout() — square modules
    // =========================================================================

    class LayoutSquareTests {

        void allLightProducesBackgroundOnly() {
            var grid = Barcode2D.makeModuleGrid(3, 3);
            var config = new Barcode2DLayoutConfig.Builder()
                    .moduleSizePx(10).quietZoneModules(0).build();
            var scene = Barcode2D.layout(grid, config);

            // Only the background rect — no dark modules.
            assertEquals(1, scene.instructions.size());
            assertInstanceOf(PaintInstruction.PaintRect.class, scene.instructions.get(0));
        }

        void canvasSize() {
            var grid = Barcode2D.makeModuleGrid(21, 21);
            var config = new Barcode2DLayoutConfig.Builder()
                    .moduleSizePx(10).quietZoneModules(4).build();
            var scene = Barcode2D.layout(grid, config);

            // totalWidth  = (21 + 2*4) * 10 = 29 * 10 = 290
            // totalHeight = (21 + 2*4) * 10 = 290
            assertEquals(290, scene.width);
            assertEquals(290, scene.height);
        }

        void singleDarkModule() {
            var grid = Barcode2D.makeModuleGrid(3, 3);
            grid = Barcode2D.setModule(grid, 1, 1, true);
            var config = new Barcode2DLayoutConfig.Builder()
                    .moduleSizePx(10).quietZoneModules(0).build();
            var scene = Barcode2D.layout(grid, config);

            // background + 1 dark module
            assertEquals(2, scene.instructions.size());
        }

        void darkModulePosition() {
            var grid = Barcode2D.makeModuleGrid(3, 3);
            grid = Barcode2D.setModule(grid, 1, 2, true);  // row=1, col=2
            var config = new Barcode2DLayoutConfig.Builder()
                    .moduleSizePx(10).quietZoneModules(4).build();
            var scene = Barcode2D.layout(grid, config);

            // Expected position of dark module rect:
            // quietZonePx = 4 * 10 = 40
            // x = 40 + 2 * 10 = 60
            // y = 40 + 1 * 10 = 50
            var darkRect = (PaintInstruction.PaintRect) scene.instructions.get(1);
            assertEquals(60, darkRect.x);
            assertEquals(50, darkRect.y);
            assertEquals(10, darkRect.width);
            assertEquals(10, darkRect.height);
        }

        void backgroundFill() {
            var grid = Barcode2D.makeModuleGrid(3, 3);
            var config = new Barcode2DLayoutConfig.Builder()
                    .background("#ffeecc").build();
            var scene = Barcode2D.layout(grid, config);

            assertEquals("#ffeecc", scene.background);
            var bgRect = (PaintInstruction.PaintRect) scene.instructions.get(0);
            assertEquals("#ffeecc", bgRect.fill);
        }

        void foregroundFill() {
            var grid = Barcode2D.makeModuleGrid(3, 3);
            grid = Barcode2D.setModule(grid, 0, 0, true);
            var config = new Barcode2DLayoutConfig.Builder()
                    .foreground("#112233").quietZoneModules(0).build();
            var scene = Barcode2D.layout(grid, config);

            var darkRect = (PaintInstruction.PaintRect) scene.instructions.get(1);
            assertEquals("#112233", darkRect.fill);
        }

        void defaultLayoutUsesDefaults() {
            var grid = Barcode2D.makeModuleGrid(5, 5);
            var scene = Barcode2D.layout(grid);
            // (5 + 2*4) * 10 = 130
            assertEquals(130, scene.width);
            assertEquals(130, scene.height);
            assertEquals("#ffffff", scene.background);
        }

        void multipleDarkModules() {
            var grid = Barcode2D.makeModuleGrid(5, 5);
            grid = Barcode2D.setModule(grid, 0, 0, true);
            grid = Barcode2D.setModule(grid, 1, 1, true);
            grid = Barcode2D.setModule(grid, 2, 2, true);
            var config = new Barcode2DLayoutConfig.Builder().quietZoneModules(0).build();
            var scene = Barcode2D.layout(grid, config);

            // background + 3 dark rects
            assertEquals(4, scene.instructions.size());
        }

        void instructionOrder() {
            var grid = Barcode2D.makeModuleGrid(3, 3);
            grid = Barcode2D.setModule(grid, 0, 0, true);
            var config = new Barcode2DLayoutConfig.Builder()
                    .background("#ffffff").foreground("#000000")
                    .quietZoneModules(0).build();
            var scene = Barcode2D.layout(grid, config);

            // First instruction is background (white)
            var bg = (PaintInstruction.PaintRect) scene.instructions.get(0);
            assertEquals("#ffffff", bg.fill);
            // Second instruction is the dark module (black)
            var dark = (PaintInstruction.PaintRect) scene.instructions.get(1);
            assertEquals("#000000", dark.fill);
        }
    }

    // =========================================================================
    // layout() — hex modules
    // =========================================================================

    class LayoutHexTests {

        void allLightHexGrid() {
            var grid = Barcode2D.makeModuleGrid(5, 5, ModuleShape.HEX);
            var config = new Barcode2DLayoutConfig.Builder()
                    .moduleShape(ModuleShape.HEX).quietZoneModules(0).build();
            var scene = Barcode2D.layout(grid, config);
            assertEquals(1, scene.instructions.size());
        }

        void singleDarkHexModule() {
            var grid = Barcode2D.makeModuleGrid(5, 5, ModuleShape.HEX);
            grid = Barcode2D.setModule(grid, 2, 2, true);
            var config = new Barcode2DLayoutConfig.Builder()
                    .moduleShape(ModuleShape.HEX).quietZoneModules(0).build();
            var scene = Barcode2D.layout(grid, config);

            assertEquals(2, scene.instructions.size());
            assertInstanceOf(PaintInstruction.PaintPath.class, scene.instructions.get(1));
        }

        void hexPathHas7Commands() {
            var grid = Barcode2D.makeModuleGrid(3, 3, ModuleShape.HEX);
            grid = Barcode2D.setModule(grid, 0, 0, true);
            var config = new Barcode2DLayoutConfig.Builder()
                    .moduleShape(ModuleShape.HEX).quietZoneModules(0).build();
            var scene = Barcode2D.layout(grid, config);

            var path = (PaintInstruction.PaintPath) scene.instructions.get(1);
            assertEquals(7, path.commands.size());
        }

        void hexPathStartsAndEnds() {
            var grid = Barcode2D.makeModuleGrid(3, 3, ModuleShape.HEX);
            grid = Barcode2D.setModule(grid, 0, 0, true);
            var config = new Barcode2DLayoutConfig.Builder()
                    .moduleShape(ModuleShape.HEX).quietZoneModules(0).build();
            var scene = Barcode2D.layout(grid, config);

            var path = (PaintInstruction.PaintPath) scene.instructions.get(1);
            assertInstanceOf(PathCommand.MoveTo.class, path.commands.get(0));
            assertInstanceOf(PathCommand.ClosePath.class, path.commands.get(6));
        }

        void hexPathCommandTypes() {
            var grid = Barcode2D.makeModuleGrid(3, 3, ModuleShape.HEX);
            grid = Barcode2D.setModule(grid, 1, 1, true);
            var config = new Barcode2DLayoutConfig.Builder()
                    .moduleShape(ModuleShape.HEX).quietZoneModules(0).build();
            var scene = Barcode2D.layout(grid, config);

            var path = (PaintInstruction.PaintPath) scene.instructions.get(1);
            long moveTos = path.commands.stream().filter(c -> c instanceof PathCommand.MoveTo).count();
            long lineTos = path.commands.stream().filter(c -> c instanceof PathCommand.LineTo).count();
            long closes = path.commands.stream().filter(c -> c instanceof PathCommand.ClosePath).count();

            assertEquals(1, moveTos);
            assertEquals(5, lineTos);
            assertEquals(1, closes);
        }
    }

    // =========================================================================
    // buildFlatTopHexPath
    // =========================================================================

    class BuildFlatTopHexPathTests {

        void returns7Commands() {
            var cmds = Barcode2D.buildFlatTopHexPath(50.0, 50.0, 6.0);
            assertEquals(7, cmds.size());
        }

        void firstIsMoveTo() {
            var cmds = Barcode2D.buildFlatTopHexPath(50.0, 50.0, 6.0);
            assertInstanceOf(PathCommand.MoveTo.class, cmds.get(0));
        }

        void lastIsClosePath() {
            var cmds = Barcode2D.buildFlatTopHexPath(50.0, 50.0, 6.0);
            assertInstanceOf(PathCommand.ClosePath.class, cmds.get(6));
        }

        void middleAreLineTo() {
            var cmds = Barcode2D.buildFlatTopHexPath(50.0, 50.0, 6.0);
            for (int i = 1; i <= 5; i++) {
                assertInstanceOf(PathCommand.LineTo.class, cmds.get(i),
                        "command " + i + " should be LineTo");
            }
        }

        void vertex0AtAngle0() {
            double cx = 100.0;
            double cy = 100.0;
            double circumR = 10.0;
            var cmds = Barcode2D.buildFlatTopHexPath(cx, cy, circumR);

            var v0 = (PathCommand.MoveTo) cmds.get(0);
            // angle 0°: cos=1, sin=0  → (cx + circumR, cy)
            assertEquals(cx + circumR, v0.x, 1e-9);
            assertEquals(cy, v0.y, 1e-9);
        }

        void allVerticesAtCircumR() {
            double cx = 50.0;
            double cy = 60.0;
            double circumR = 8.0;
            var cmds = Barcode2D.buildFlatTopHexPath(cx, cy, circumR);

            for (int i = 0; i < 6; i++) {
                double vx, vy;
                if (i == 0) {
                    var m = (PathCommand.MoveTo) cmds.get(0);
                    vx = m.x; vy = m.y;
                } else {
                    var l = (PathCommand.LineTo) cmds.get(i);
                    vx = l.x; vy = l.y;
                }
                double dist = Math.sqrt((vx - cx) * (vx - cx) + (vy - cy) * (vy - cy));
                assertEquals(circumR, dist, 1e-9,
                        "vertex " + i + " should be at distance circumR from centre");
            }
        }

        void returnedListUnmodifiable() {
            var cmds = Barcode2D.buildFlatTopHexPath(50.0, 50.0, 6.0);
            assertThrows(UnsupportedOperationException.class,
                    () -> cmds.add(PathCommand.ClosePath.INSTANCE));
        }
    }

    // =========================================================================
    // Full pipeline integration
    // =========================================================================

    class FullPipelineTests {

        void qrLikeGrid() {
            // A minimal QR-like grid with 4 dark modules (corners of finder pattern top-left)
            var grid = Barcode2D.makeModuleGrid(21, 21);
            grid = Barcode2D.setModule(grid, 0, 0, true);
            grid = Barcode2D.setModule(grid, 0, 6, true);
            grid = Barcode2D.setModule(grid, 6, 0, true);
            grid = Barcode2D.setModule(grid, 6, 6, true);

            var scene = Barcode2D.layout(grid);

            // background + 4 dark rects
            assertEquals(5, scene.instructions.size());
            assertEquals(290, scene.width);
            assertEquals(290, scene.height);
        }

        void maxiCodeLikeGrid() {
            var grid = Barcode2D.makeModuleGrid(33, 30, ModuleShape.HEX);
            grid = Barcode2D.setModule(grid, 0, 0, true);
            grid = Barcode2D.setModule(grid, 16, 15, true);

            var config = new Barcode2DLayoutConfig.Builder()
                    .moduleShape(ModuleShape.HEX)
                    .moduleSizePx(10)
                    .quietZoneModules(1)
                    .build();
            var scene = Barcode2D.layout(grid, config);

            // background + 2 hex modules
            assertEquals(3, scene.instructions.size());
            assertInstanceOf(PaintInstruction.PaintRect.class, scene.instructions.get(0)); // bg
            assertInstanceOf(PaintInstruction.PaintPath.class, scene.instructions.get(1)); // hex
            assertInstanceOf(PaintInstruction.PaintPath.class, scene.instructions.get(2)); // hex
        }

        void sceneDimensions5x5() {
            var grid = Barcode2D.makeModuleGrid(5, 5);
            var config = new Barcode2DLayoutConfig.Builder()
                    .moduleSizePx(10).quietZoneModules(2).build();
            var scene = Barcode2D.layout(grid, config);

            // (5 + 2*2) * 10 = 9 * 10 = 90
            assertEquals(90, scene.width);
            assertEquals(90, scene.height);
        }
    }

    // =========================================================================
    // test-bootstrap L0 entry point
    // =========================================================================

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "testVersion", () -> new Barcode2DTest().testVersion());
        add(suite, "ModuleShapeTests.onlyTwoValues", () -> new Barcode2DTest().new ModuleShapeTests().onlyTwoValues());
        add(suite, "ModuleShapeTests.squareName", () -> new Barcode2DTest().new ModuleShapeTests().squareName());
        add(suite, "ModuleShapeTests.hexName", () -> new Barcode2DTest().new ModuleShapeTests().hexName());
        add(suite, "ModuleGridConstructionTests.storesRowsCols", () -> new Barcode2DTest().new ModuleGridConstructionTests().storesRowsCols());
        add(suite, "ModuleGridConstructionTests.defaultModuleShapeIsSquare", () -> new Barcode2DTest().new ModuleGridConstructionTests().defaultModuleShapeIsSquare());
        add(suite, "ModuleGridConstructionTests.hexGrid", () -> new Barcode2DTest().new ModuleGridConstructionTests().hexGrid());
        add(suite, "ModuleGridConstructionTests.allModulesLight", () -> new Barcode2DTest().new ModuleGridConstructionTests().allModulesLight());
        add(suite, "ModuleGridConstructionTests.modulesImmutable", () -> new Barcode2DTest().new ModuleGridConstructionTests().modulesImmutable());
        add(suite, "ModuleGridConstructionTests.innerRowImmutable", () -> new Barcode2DTest().new ModuleGridConstructionTests().innerRowImmutable());
        add(suite, "ModuleGridConstructionTests.nullModuleShapeThrows", () -> new Barcode2DTest().new ModuleGridConstructionTests().nullModuleShapeThrows());
        add(suite, "ModuleGridConstructionTests.equalityEqual", () -> new Barcode2DTest().new ModuleGridConstructionTests().equalityEqual());
        add(suite, "ModuleGridConstructionTests.equalityDifferentSize", () -> new Barcode2DTest().new ModuleGridConstructionTests().equalityDifferentSize());
        add(suite, "ModuleGridConstructionTests.toStringFormat", () -> new Barcode2DTest().new ModuleGridConstructionTests().toStringFormat());
        add(suite, "SetModuleTests.setsDarkModule", () -> new Barcode2DTest().new SetModuleTests().setsDarkModule());
        add(suite, "SetModuleTests.originalUnchanged", () -> new Barcode2DTest().new SetModuleTests().originalUnchanged());
        add(suite, "SetModuleTests.topLeftCorner", () -> new Barcode2DTest().new SetModuleTests().topLeftCorner());
        add(suite, "SetModuleTests.bottomRightCorner", () -> new Barcode2DTest().new SetModuleTests().bottomRightCorner());
        add(suite, "SetModuleTests.setLightModule", () -> new Barcode2DTest().new SetModuleTests().setLightModule());
        add(suite, "SetModuleTests.preservesModuleShape", () -> new Barcode2DTest().new SetModuleTests().preservesModuleShape());
        add(suite, "SetModuleTests.rowOutOfBounds", () -> new Barcode2DTest().new SetModuleTests().rowOutOfBounds());
        add(suite, "SetModuleTests.colOutOfBounds", () -> new Barcode2DTest().new SetModuleTests().colOutOfBounds());
        add(suite, "SetModuleTests.nullGridThrows", () -> new Barcode2DTest().new SetModuleTests().nullGridThrows());
        add(suite, "SetModuleTests.chaining", () -> new Barcode2DTest().new SetModuleTests().chaining());
        add(suite, "LayoutConfigTests.defaultValues", () -> new Barcode2DTest().new LayoutConfigTests().defaultValues());
        add(suite, "LayoutConfigTests.builderModuleSizePx", () -> new Barcode2DTest().new LayoutConfigTests().builderModuleSizePx());
        add(suite, "LayoutConfigTests.builderQuietZone", () -> new Barcode2DTest().new LayoutConfigTests().builderQuietZone());
        add(suite, "LayoutConfigTests.builderForeground", () -> new Barcode2DTest().new LayoutConfigTests().builderForeground());
        add(suite, "LayoutConfigTests.builderBackground", () -> new Barcode2DTest().new LayoutConfigTests().builderBackground());
        add(suite, "LayoutConfigTests.builderModuleShapeHex", () -> new Barcode2DTest().new LayoutConfigTests().builderModuleShapeHex());
        add(suite, "LayoutConfigTests.equalityEqual", () -> new Barcode2DTest().new LayoutConfigTests().equalityEqual());
        add(suite, "LayoutConfigTests.equalityDifferent", () -> new Barcode2DTest().new LayoutConfigTests().equalityDifferent());
        add(suite, "LayoutConfigTests.nullForegroundThrows", () -> new Barcode2DTest().new LayoutConfigTests().nullForegroundThrows());
        add(suite, "LayoutConfigTests.toStringFormat", () -> new Barcode2DTest().new LayoutConfigTests().toStringFormat());
        add(suite, "LayoutValidationTests.throwsOnZeroModuleSize", () -> new Barcode2DTest().new LayoutValidationTests().throwsOnZeroModuleSize());
        add(suite, "LayoutValidationTests.throwsOnNegativeModuleSize", () -> new Barcode2DTest().new LayoutValidationTests().throwsOnNegativeModuleSize());
        add(suite, "LayoutValidationTests.throwsOnNegativeQuietZone", () -> new Barcode2DTest().new LayoutValidationTests().throwsOnNegativeQuietZone());
        add(suite, "LayoutValidationTests.throwsOnShapeMismatch", () -> new Barcode2DTest().new LayoutValidationTests().throwsOnShapeMismatch());
        add(suite, "LayoutValidationTests.zeroQuietZoneIsValid", () -> new Barcode2DTest().new LayoutValidationTests().zeroQuietZoneIsValid());
        add(suite, "LayoutValidationTests.nullGridThrows", () -> new Barcode2DTest().new LayoutValidationTests().nullGridThrows());
        add(suite, "LayoutValidationTests.nullConfigThrows", () -> new Barcode2DTest().new LayoutValidationTests().nullConfigThrows());
        add(suite, "LayoutSquareTests.allLightProducesBackgroundOnly", () -> new Barcode2DTest().new LayoutSquareTests().allLightProducesBackgroundOnly());
        add(suite, "LayoutSquareTests.canvasSize", () -> new Barcode2DTest().new LayoutSquareTests().canvasSize());
        add(suite, "LayoutSquareTests.singleDarkModule", () -> new Barcode2DTest().new LayoutSquareTests().singleDarkModule());
        add(suite, "LayoutSquareTests.darkModulePosition", () -> new Barcode2DTest().new LayoutSquareTests().darkModulePosition());
        add(suite, "LayoutSquareTests.backgroundFill", () -> new Barcode2DTest().new LayoutSquareTests().backgroundFill());
        add(suite, "LayoutSquareTests.foregroundFill", () -> new Barcode2DTest().new LayoutSquareTests().foregroundFill());
        add(suite, "LayoutSquareTests.defaultLayoutUsesDefaults", () -> new Barcode2DTest().new LayoutSquareTests().defaultLayoutUsesDefaults());
        add(suite, "LayoutSquareTests.multipleDarkModules", () -> new Barcode2DTest().new LayoutSquareTests().multipleDarkModules());
        add(suite, "LayoutSquareTests.instructionOrder", () -> new Barcode2DTest().new LayoutSquareTests().instructionOrder());
        add(suite, "LayoutHexTests.allLightHexGrid", () -> new Barcode2DTest().new LayoutHexTests().allLightHexGrid());
        add(suite, "LayoutHexTests.singleDarkHexModule", () -> new Barcode2DTest().new LayoutHexTests().singleDarkHexModule());
        add(suite, "LayoutHexTests.hexPathHas7Commands", () -> new Barcode2DTest().new LayoutHexTests().hexPathHas7Commands());
        add(suite, "LayoutHexTests.hexPathStartsAndEnds", () -> new Barcode2DTest().new LayoutHexTests().hexPathStartsAndEnds());
        add(suite, "LayoutHexTests.hexPathCommandTypes", () -> new Barcode2DTest().new LayoutHexTests().hexPathCommandTypes());
        add(suite, "BuildFlatTopHexPathTests.returns7Commands", () -> new Barcode2DTest().new BuildFlatTopHexPathTests().returns7Commands());
        add(suite, "BuildFlatTopHexPathTests.firstIsMoveTo", () -> new Barcode2DTest().new BuildFlatTopHexPathTests().firstIsMoveTo());
        add(suite, "BuildFlatTopHexPathTests.lastIsClosePath", () -> new Barcode2DTest().new BuildFlatTopHexPathTests().lastIsClosePath());
        add(suite, "BuildFlatTopHexPathTests.middleAreLineTo", () -> new Barcode2DTest().new BuildFlatTopHexPathTests().middleAreLineTo());
        add(suite, "BuildFlatTopHexPathTests.vertex0AtAngle0", () -> new Barcode2DTest().new BuildFlatTopHexPathTests().vertex0AtAngle0());
        add(suite, "BuildFlatTopHexPathTests.allVerticesAtCircumR", () -> new Barcode2DTest().new BuildFlatTopHexPathTests().allVerticesAtCircumR());
        add(suite, "BuildFlatTopHexPathTests.returnedListUnmodifiable", () -> new Barcode2DTest().new BuildFlatTopHexPathTests().returnedListUnmodifiable());
        add(suite, "FullPipelineTests.qrLikeGrid", () -> new Barcode2DTest().new FullPipelineTests().qrLikeGrid());
        add(suite, "FullPipelineTests.maxiCodeLikeGrid", () -> new Barcode2DTest().new FullPipelineTests().maxiCodeLikeGrid());
        add(suite, "FullPipelineTests.sceneDimensions5x5", () -> new Barcode2DTest().new FullPipelineTests().sceneDimensions5x5());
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
