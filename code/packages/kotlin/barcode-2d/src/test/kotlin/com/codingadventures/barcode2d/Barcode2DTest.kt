package com.codingadventures.barcode2d

import com.codingadventures.paintinstructions.PaintInstruction
import com.codingadventures.paintinstructions.PathCommand
import kotlin.math.sqrt
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import kotlin.math.abs
import kotlin.system.exitProcess

/**
 * Tests for the barcode-2d package.
 *
 * We aim for ≥ 90 % line coverage.  Every public API function, every sealed
 * class branch, and every error path is exercised.  Tests are grouped by
 * type and labelled with their equivalence class.
 *
 * ## Testing philosophy
 *
 * barcode-2d is the single layer that converts abstract module coordinates
 * into real pixel instructions.  Bugs here produce visually wrong barcodes
 * that scanners cannot read.  We test every formula exactly:
 *
 *   x = quietZonePx + col * moduleSizePx
 *   y = quietZonePx + row * moduleSizePx
 *   totalWidth  = (cols + 2 * quietZoneModules) * moduleSizePx
 *   totalHeight = (rows + 2 * quietZoneModules) * moduleSizePx
 *
 * and the hex-geometry formulas for MaxiCode.
 */

// This suite runs on test-bootstrap's L0 runner (suite.add cases, expect matchers).

fun buildSuite(): Suite {
    val suite = Suite()

    // =========================================================================
    // VERSION
    // =========================================================================
    suite.add("barcode-2d/VERSION-is-0_1_0") {
        expect(VERSION).toBe("0.1.0")
        Verdict.Pass
    }

    // =========================================================================
    // ModuleShape enum
    // =========================================================================
    suite.add("barcode-2d/ModuleShape-SQUARE-and-HEX-are-distinct") {
        expect(ModuleShape.HEX).not().toBe(ModuleShape.SQUARE)
        Verdict.Pass
    }

    suite.add("barcode-2d/ModuleShape-when-expression-is-exhaustive") {
        val shapes = listOf(ModuleShape.SQUARE, ModuleShape.HEX)
        val names = shapes.map { shape ->
            when (shape) {
                ModuleShape.SQUARE -> "square"
                ModuleShape.HEX    -> "hex"
            }
        }
        expect(names).toBe(listOf("square", "hex"))
        Verdict.Pass
    }

    // =========================================================================
    // ModuleGrid construction
    // =========================================================================
    suite.add("barcode-2d/makeModuleGrid-creates-grid-with-correct-dimensions") {
        val grid = makeModuleGrid(rows = 5, cols = 7)
        expect(grid.rows).toBe(5)
        expect(grid.cols).toBe(7)
        Verdict.Pass
    }

    suite.add("barcode-2d/makeModuleGrid-all-modules-are-false-by-default") {
        val grid = makeModuleGrid(rows = 3, cols = 4)
        for (row in 0 until grid.rows) {
            for (col in 0 until grid.cols) {
                expect(grid.modules[row][col]).toBeFalse()
            }
        }
        Verdict.Pass
    }

    suite.add("barcode-2d/makeModuleGrid-default-moduleShape-is-SQUARE") {
        val grid = makeModuleGrid(rows = 2, cols = 2)
        expect(grid.moduleShape).toBe(ModuleShape.SQUARE)
        Verdict.Pass
    }

    suite.add("barcode-2d/makeModuleGrid-HEX-shape-is-stored-correctly") {
        val grid = makeModuleGrid(rows = 33, cols = 30, moduleShape = ModuleShape.HEX)
        expect(grid.moduleShape).toBe(ModuleShape.HEX)
        Verdict.Pass
    }

    suite.add("barcode-2d/makeModuleGrid-1x1-grid") {
        val grid = makeModuleGrid(rows = 1, cols = 1)
        expect(grid.rows).toBe(1)
        expect(grid.cols).toBe(1)
        expect(grid.modules[0][0]).toBeFalse()
        Verdict.Pass
    }

    suite.add("barcode-2d/makeModuleGrid-21x21-QR-v1-grid-has-correct-module-count") {
        val grid = makeModuleGrid(rows = 21, cols = 21)
        expect(grid.modules.size).toBe(21)
        expect(grid.modules[0].size).toBe(21)
        Verdict.Pass
    }

    // =========================================================================
    // ModuleGrid equality
    // =========================================================================
    suite.add("barcode-2d/ModuleGrid-equality-uses-structural-equality") {
        val g1 = makeModuleGrid(rows = 2, cols = 2)
        val g2 = makeModuleGrid(rows = 2, cols = 2)
        expect(g2).toBe(g1)
        Verdict.Pass
    }

    suite.add("barcode-2d/ModuleGrid-inequality-on-different-dimensions") {
        val g1 = makeModuleGrid(rows = 2, cols = 2)
        val g2 = makeModuleGrid(rows = 3, cols = 2)
        expect(g2).not().toBe(g1)
        Verdict.Pass
    }

    // =========================================================================
    // setModule — immutability and correctness
    // =========================================================================
    suite.add("barcode-2d/setModule-sets-a-dark-module-correctly") {
        val grid = makeModuleGrid(rows = 3, cols = 3)
        val g2 = setModule(grid, row = 1, col = 1, dark = true)
        expect(g2.modules[1][1]).toBeTrue()
        Verdict.Pass
    }

    suite.add("barcode-2d/setModule-leaves-the-original-grid-unchanged") {
        val grid = makeModuleGrid(rows = 3, cols = 3)
        setModule(grid, row = 1, col = 1, dark = true)
        expect(grid.modules[1][1]).toBeFalse()
        Verdict.Pass
    }

    suite.add("barcode-2d/setModule-returns-a-new-object") {
        val grid = makeModuleGrid(rows = 3, cols = 3)
        val g2 = setModule(grid, row = 0, col = 0, dark = true)
        expect(g2).not().toBeSameAs(grid)
        Verdict.Pass
    }

    suite.add("barcode-2d/setModule-does-not-affect-other-modules") {
        val grid = makeModuleGrid(rows = 3, cols = 3)
        val g2 = setModule(grid, row = 1, col = 1, dark = true)
        // All modules except (1,1) should still be false.
        for (row in 0 until 3) {
            for (col in 0 until 3) {
                if (row == 1 && col == 1) continue
                expect(g2.modules[row][col]).toBeFalse()
            }
        }
        Verdict.Pass
    }

    suite.add("barcode-2d/setModule-shares-unchanged-rows-with-original") {
        val grid = makeModuleGrid(rows = 3, cols = 3)
        val g2 = setModule(grid, row = 0, col = 0, dark = true)
        // Rows 1 and 2 are not modified; Gradle should share the same list object.
        expect(g2.modules[1]).toBeSameAs(grid.modules[1])
        expect(g2.modules[2]).toBeSameAs(grid.modules[2])
        Verdict.Pass
    }

    suite.add("barcode-2d/setModule-sets-module-to-false-on-a-dark-module") {
        val grid = makeModuleGrid(rows = 3, cols = 3)
        val g1 = setModule(grid, row = 0, col = 0, dark = true)
        val g2 = setModule(g1, row = 0, col = 0, dark = false)
        expect(g2.modules[0][0]).toBeFalse()
        Verdict.Pass
    }

    suite.add("barcode-2d/setModule-top-left-corner") {
        val grid = makeModuleGrid(rows = 5, cols = 5)
        val g2 = setModule(grid, row = 0, col = 0, dark = true)
        expect(g2.modules[0][0]).toBeTrue()
        Verdict.Pass
    }

    suite.add("barcode-2d/setModule-bottom-right-corner") {
        val grid = makeModuleGrid(rows = 5, cols = 5)
        val g2 = setModule(grid, row = 4, col = 4, dark = true)
        expect(g2.modules[4][4]).toBeTrue()
        Verdict.Pass
    }

    suite.add("barcode-2d/setModule-throws-on-negative-row") {
        val grid = makeModuleGrid(rows = 3, cols = 3)
        expectThrown {
            setModule(grid, row = -1, col = 0, dark = true)
        }.toThrow<IndexOutOfBoundsException>()
        Verdict.Pass
    }

    suite.add("barcode-2d/setModule-throws-on-row-out-of-bounds") {
        val grid = makeModuleGrid(rows = 3, cols = 3)
        expectThrown {
            setModule(grid, row = 3, col = 0, dark = true)
        }.toThrow<IndexOutOfBoundsException>()
        Verdict.Pass
    }

    suite.add("barcode-2d/setModule-throws-on-negative-col") {
        val grid = makeModuleGrid(rows = 3, cols = 3)
        expectThrown {
            setModule(grid, row = 0, col = -1, dark = true)
        }.toThrow<IndexOutOfBoundsException>()
        Verdict.Pass
    }

    suite.add("barcode-2d/setModule-throws-on-col-out-of-bounds") {
        val grid = makeModuleGrid(rows = 3, cols = 3)
        expectThrown {
            setModule(grid, row = 0, col = 3, dark = true)
        }.toThrow<IndexOutOfBoundsException>()
        Verdict.Pass
    }

    // =========================================================================
    // Barcode2DLayoutConfig — defaults
    // =========================================================================
    suite.add("barcode-2d/Barcode2DLayoutConfig-default-moduleSizePx-is-10") {
        val cfg = Barcode2DLayoutConfig()
        expect(cfg.moduleSizePx).toBe(10)
        Verdict.Pass
    }

    suite.add("barcode-2d/Barcode2DLayoutConfig-default-quietZoneModules-is-4") {
        val cfg = Barcode2DLayoutConfig()
        expect(cfg.quietZoneModules).toBe(4)
        Verdict.Pass
    }

    suite.add("barcode-2d/Barcode2DLayoutConfig-default-foreground-is-black") {
        val cfg = Barcode2DLayoutConfig()
        expect(cfg.foreground).toBe("#000000")
        Verdict.Pass
    }

    suite.add("barcode-2d/Barcode2DLayoutConfig-default-background-is-white") {
        val cfg = Barcode2DLayoutConfig()
        expect(cfg.background).toBe("#ffffff")
        Verdict.Pass
    }

    suite.add("barcode-2d/Barcode2DLayoutConfig-default-showAnnotations-is-false") {
        val cfg = Barcode2DLayoutConfig()
        expect(cfg.showAnnotations).toBeFalse()
        Verdict.Pass
    }

    suite.add("barcode-2d/Barcode2DLayoutConfig-default-moduleShape-is-SQUARE") {
        val cfg = Barcode2DLayoutConfig()
        expect(cfg.moduleShape).toBe(ModuleShape.SQUARE)
        Verdict.Pass
    }

    suite.add("barcode-2d/Barcode2DLayoutConfig-custom-values-are-stored") {
        val cfg = Barcode2DLayoutConfig(
            moduleSizePx = 5,
            quietZoneModules = 2,
            foreground = "#ff0000",
            background = "#eeeeee",
            showAnnotations = true,
            moduleShape = ModuleShape.HEX,
        )
        expect(cfg.moduleSizePx).toBe(5)
        expect(cfg.quietZoneModules).toBe(2)
        expect(cfg.foreground).toBe("#ff0000")
        expect(cfg.background).toBe("#eeeeee")
        expect(cfg.showAnnotations).toBeTrue()
        expect(cfg.moduleShape).toBe(ModuleShape.HEX)
        Verdict.Pass
    }

    // =========================================================================
    // layout — validation errors
    // =========================================================================
    suite.add("barcode-2d/layout-throws-InvalidBarcode2DConfigException-when-moduleSizePx-is-0") {
        val grid = makeModuleGrid(rows = 5, cols = 5)
        val cfg = Barcode2DLayoutConfig(moduleSizePx = 0)
        expectThrown {
            layout(grid, cfg)
        }.toThrow<InvalidBarcode2DConfigException>()
        Verdict.Pass
    }

    suite.add("barcode-2d/layout-throws-when-moduleSizePx-is-negative") {
        val grid = makeModuleGrid(rows = 5, cols = 5)
        val cfg = Barcode2DLayoutConfig(moduleSizePx = -3)
        expectThrown {
            layout(grid, cfg)
        }.toThrow<InvalidBarcode2DConfigException>()
        Verdict.Pass
    }

    suite.add("barcode-2d/layout-throws-when-quietZoneModules-is-negative") {
        val grid = makeModuleGrid(rows = 5, cols = 5)
        val cfg = Barcode2DLayoutConfig(quietZoneModules = -1)
        expectThrown {
            layout(grid, cfg)
        }.toThrow<InvalidBarcode2DConfigException>()
        Verdict.Pass
    }

    suite.add("barcode-2d/layout-throws-when-moduleShape-mismatches-grid-shape") {
        // Grid is SQUARE but config says HEX
        val grid = makeModuleGrid(rows = 33, cols = 30, moduleShape = ModuleShape.SQUARE)
        val cfg = Barcode2DLayoutConfig(moduleShape = ModuleShape.HEX)
        expectThrown {
            layout(grid, cfg)
        }.toThrow<InvalidBarcode2DConfigException>()
        Verdict.Pass
    }

    suite.add("barcode-2d/layout-throws-when-config-is-HEX-but-grid-is-SQUARE") {
        val grid = makeModuleGrid(rows = 33, cols = 30, moduleShape = ModuleShape.HEX)
        val cfg = Barcode2DLayoutConfig(moduleShape = ModuleShape.SQUARE)
        expectThrown {
            layout(grid, cfg)
        }.toThrow<InvalidBarcode2DConfigException>()
        Verdict.Pass
    }

    suite.add("barcode-2d/InvalidBarcode2DConfigException-is-a-Barcode2DException") {
        val e = InvalidBarcode2DConfigException("test")
        expect(e is Barcode2DException).toBeTrue()
        Verdict.Pass
    }

    // =========================================================================
    // layoutSquare — canvas dimensions
    // =========================================================================
    suite.add("barcode-2d/layoutSquare-default-config-all-light-grid-produces-correct-canvas-size") {
        // 21×21 QR v1, default config: moduleSizePx=10, quietZoneModules=4
        // totalWidth  = (21 + 2*4) * 10 = 290
        // totalHeight = (21 + 2*4) * 10 = 290
        val grid = makeModuleGrid(rows = 21, cols = 21)
        val scene = layout(grid)
        expect(scene.width).toBe(290)
        expect(scene.height).toBe(290)
        Verdict.Pass
    }

    suite.add("barcode-2d/layoutSquare-1x1-grid-default-config-canvas-size") {
        // totalWidth  = (1 + 2*4) * 10 = 90
        // totalHeight = (1 + 2*4) * 10 = 90
        val grid = makeModuleGrid(rows = 1, cols = 1)
        val scene = layout(grid)
        expect(scene.width).toBe(90)
        expect(scene.height).toBe(90)
        Verdict.Pass
    }

    suite.add("barcode-2d/layoutSquare-custom-moduleSizePx-and-quietZone") {
        // 5×5 grid, moduleSizePx=5, quietZoneModules=2
        // totalWidth  = (5 + 2*2) * 5 = 45
        // totalHeight = (5 + 2*2) * 5 = 45
        val grid = makeModuleGrid(rows = 5, cols = 5)
        val cfg = Barcode2DLayoutConfig(moduleSizePx = 5, quietZoneModules = 2)
        val scene = layout(grid, cfg)
        expect(scene.width).toBe(45)
        expect(scene.height).toBe(45)
        Verdict.Pass
    }

    suite.add("barcode-2d/layoutSquare-zero-quietZone") {
        // 4×4 grid, moduleSizePx=10, quietZoneModules=0
        // totalWidth  = (4 + 0) * 10 = 40
        val grid = makeModuleGrid(rows = 4, cols = 4)
        val cfg = Barcode2DLayoutConfig(quietZoneModules = 0)
        val scene = layout(grid, cfg)
        expect(scene.width).toBe(40)
        expect(scene.height).toBe(40)
        Verdict.Pass
    }

    suite.add("barcode-2d/layoutSquare-non-square-grid-dimensions") {
        // 10 rows × 20 cols, moduleSizePx=10, quietZoneModules=4
        // totalWidth  = (20 + 8) * 10 = 280
        // totalHeight = (10 + 8) * 10 = 180
        val grid = makeModuleGrid(rows = 10, cols = 20)
        val scene = layout(grid)
        expect(scene.width).toBe(280)
        expect(scene.height).toBe(180)
        Verdict.Pass
    }

    // =========================================================================
    // layoutSquare — instruction count and background
    // =========================================================================
    suite.add("barcode-2d/layoutSquare-all-light-grid-produces-only-background-instruction") {
        val grid = makeModuleGrid(rows = 5, cols = 5)
        val scene = layout(grid)
        // Only the background rect; no dark modules.
        expect(scene.instructions.size).toBe(1)
        Verdict.Pass
    }

    suite.add("barcode-2d/layoutSquare-background-instruction-is-a-PaintRect") {
        val grid = makeModuleGrid(rows = 5, cols = 5)
        val scene = layout(grid)
        expect(scene.instructions[0]).toBeInstanceOf<PaintInstruction.PaintRect>()
        Verdict.Pass
    }

    suite.add("barcode-2d/layoutSquare-background-rect-covers-full-canvas") {
        val grid = makeModuleGrid(rows = 5, cols = 5)
        val scene = layout(grid)
        val bg = scene.instructions[0] as PaintInstruction.PaintRect
        expect(bg.x).toBe(0)
        expect(bg.y).toBe(0)
        expect(bg.width).toBe(scene.width)
        expect(bg.height).toBe(scene.height)
        Verdict.Pass
    }

    suite.add("barcode-2d/layoutSquare-background-rect-uses-config-background-colour") {
        val grid = makeModuleGrid(rows = 3, cols = 3)
        val cfg = Barcode2DLayoutConfig(background = "#eeeeee")
        val scene = layout(grid, cfg)
        val bg = scene.instructions[0] as PaintInstruction.PaintRect
        expect(bg.fill).toBe("#eeeeee")
        Verdict.Pass
    }

    suite.add("barcode-2d/layoutSquare-scene-background-colour-matches-config") {
        val grid = makeModuleGrid(rows = 3, cols = 3)
        val cfg = Barcode2DLayoutConfig(background = "#ffffff")
        val scene = layout(grid, cfg)
        expect(scene.background).toBe("#ffffff")
        Verdict.Pass
    }

    suite.add("barcode-2d/layoutSquare-single-dark-module-produces-two-instructions") {
        val grid = makeModuleGrid(rows = 5, cols = 5)
        val g2 = setModule(grid, row = 0, col = 0, dark = true)
        val scene = layout(g2)
        // 1 background + 1 dark module
        expect(scene.instructions.size).toBe(2)
        Verdict.Pass
    }

    suite.add("barcode-2d/layoutSquare-dark-module-instruction-is-a-PaintRect") {
        val grid = makeModuleGrid(rows = 5, cols = 5)
        val g2 = setModule(grid, row = 0, col = 0, dark = true)
        val scene = layout(g2)
        expect(scene.instructions[1]).toBeInstanceOf<PaintInstruction.PaintRect>()
        Verdict.Pass
    }

    suite.add("barcode-2d/layoutSquare-dark-module-x-position-accounts-for-quiet-zone") {
        // row=0, col=2, moduleSizePx=10, quietZoneModules=4
        // x = 4*10 + 2*10 = 60
        val grid = makeModuleGrid(rows = 5, cols = 5)
        val g2 = setModule(grid, row = 0, col = 2, dark = true)
        val scene = layout(g2)
        val rect = scene.instructions[1] as PaintInstruction.PaintRect
        expect(rect.x).toBe(60)
        Verdict.Pass
    }

    suite.add("barcode-2d/layoutSquare-dark-module-y-position-accounts-for-quiet-zone") {
        // row=3, col=0, moduleSizePx=10, quietZoneModules=4
        // y = 4*10 + 3*10 = 70
        val grid = makeModuleGrid(rows = 5, cols = 5)
        val g2 = setModule(grid, row = 3, col = 0, dark = true)
        val scene = layout(g2)
        val rect = scene.instructions[1] as PaintInstruction.PaintRect
        expect(rect.y).toBe(70)
        Verdict.Pass
    }

    suite.add("barcode-2d/layoutSquare-dark-module-has-correct-width-and-height") {
        // moduleSizePx=10
        val grid = makeModuleGrid(rows = 5, cols = 5)
        val g2 = setModule(grid, row = 0, col = 0, dark = true)
        val scene = layout(g2)
        val rect = scene.instructions[1] as PaintInstruction.PaintRect
        expect(rect.width).toBe(10)
        expect(rect.height).toBe(10)
        Verdict.Pass
    }

    suite.add("barcode-2d/layoutSquare-dark-module-uses-config-foreground-colour") {
        val grid = makeModuleGrid(rows = 5, cols = 5)
        val g2 = setModule(grid, row = 0, col = 0, dark = true)
        val cfg = Barcode2DLayoutConfig(foreground = "#000000")
        val scene = layout(g2, cfg)
        val rect = scene.instructions[1] as PaintInstruction.PaintRect
        expect(rect.fill).toBe("#000000")
        Verdict.Pass
    }

    suite.add("barcode-2d/layoutSquare-multiple-dark-modules-produce-correct-instruction-count") {
        var grid = makeModuleGrid(rows = 5, cols = 5)
        grid = setModule(grid, row = 0, col = 0, dark = true)
        grid = setModule(grid, row = 1, col = 1, dark = true)
        grid = setModule(grid, row = 2, col = 2, dark = true)
        val scene = layout(grid)
        // 1 background + 3 dark modules
        expect(scene.instructions.size).toBe(4)
        Verdict.Pass
    }

    suite.add("barcode-2d/layoutSquare-instructions-are-in-row-major-scan-order") {
        // Dark modules at (0,1) and (1,0): row-major means (0,1) comes first
        var grid = makeModuleGrid(rows = 5, cols = 5)
        grid = setModule(grid, row = 0, col = 1, dark = true)
        grid = setModule(grid, row = 1, col = 0, dark = true)
        val scene = layout(grid)
        val r1 = scene.instructions[1] as PaintInstruction.PaintRect
        val r2 = scene.instructions[2] as PaintInstruction.PaintRect
        // (0,1) → x=50, y=40; (1,0) → x=40, y=50
        // quietZonePx=40, so (0,1): x=40+1*10=50, y=40+0*10=40
        expect(r1.x).toBe(50)
        expect(r1.y).toBe(40)
        // (1,0): x=40+0*10=40, y=40+1*10=50
        expect(r2.x).toBe(40)
        expect(r2.y).toBe(50)
        Verdict.Pass
    }

    suite.add("barcode-2d/layoutSquare-first-module-at-row-0-col-0-has-coordinates-at-quietZonePx") {
        // x = y = quietZoneModules * moduleSizePx = 4 * 10 = 40
        val grid = makeModuleGrid(rows = 5, cols = 5)
        val g2 = setModule(grid, row = 0, col = 0, dark = true)
        val scene = layout(g2)
        val rect = scene.instructions[1] as PaintInstruction.PaintRect
        expect(rect.x).toBe(40)
        expect(rect.y).toBe(40)
        Verdict.Pass
    }

    suite.add("barcode-2d/layoutSquare-custom-moduleSizePx-affects-dark-module-position") {
        // row=1, col=2, moduleSizePx=5, quietZoneModules=4
        // x = 4*5 + 2*5 = 30
        // y = 4*5 + 1*5 = 25
        val grid = makeModuleGrid(rows = 5, cols = 5)
        val g2 = setModule(grid, row = 1, col = 2, dark = true)
        val cfg = Barcode2DLayoutConfig(moduleSizePx = 5)
        val scene = layout(g2, cfg)
        val rect = scene.instructions[1] as PaintInstruction.PaintRect
        expect(rect.x).toBe(30)
        expect(rect.y).toBe(25)
        Verdict.Pass
    }

    // =========================================================================
    // layoutHex — canvas dimensions
    // =========================================================================
    suite.add("barcode-2d/layoutHex-33x30-grid-with-default-config-produces-non-zero-canvas") {
        val grid = makeModuleGrid(rows = 33, cols = 30, moduleShape = ModuleShape.HEX)
        val cfg = Barcode2DLayoutConfig(moduleShape = ModuleShape.HEX)
        val scene = layout(grid, cfg)
        expect(scene.width > 0).toBeTrue()
        expect(scene.height > 0).toBeTrue()
        Verdict.Pass
    }

    suite.add("barcode-2d/layoutHex-canvas-width-accounts-for-odd-row-offset") {
        // hexWidth = 10
        // totalWidth = ((30 + 2*4) * 10 + 10/2.0).toInt() = (380 + 5).toInt() = 385
        val grid = makeModuleGrid(rows = 33, cols = 30, moduleShape = ModuleShape.HEX)
        val cfg = Barcode2DLayoutConfig(moduleShape = ModuleShape.HEX)
        val scene = layout(grid, cfg)
        val hexWidth = 10.0
        val expected = ((30 + 2 * 4) * hexWidth + hexWidth / 2.0).toInt()
        expect(scene.width).toBe(expected)
        Verdict.Pass
    }

    suite.add("barcode-2d/layoutHex-canvas-height-uses-hexHeight-row-step") {
        // hexHeight = moduleSizePx * (sqrt(3)/2) ≈ 8.66
        // totalHeight = ((33 + 2*4) * hexHeight).toInt()
        val grid = makeModuleGrid(rows = 33, cols = 30, moduleShape = ModuleShape.HEX)
        val cfg = Barcode2DLayoutConfig(moduleShape = ModuleShape.HEX)
        val scene = layout(grid, cfg)
        val hexHeight = 10.0 * (sqrt(3.0) / 2.0)
        val expected = ((33 + 2 * 4) * hexHeight).toInt()
        expect(scene.height).toBe(expected)
        Verdict.Pass
    }

    // =========================================================================
    // layoutHex — instruction types and hex geometry
    // =========================================================================
    suite.add("barcode-2d/layoutHex-all-light-grid-produces-only-background-instruction") {
        val grid = makeModuleGrid(rows = 33, cols = 30, moduleShape = ModuleShape.HEX)
        val cfg = Barcode2DLayoutConfig(moduleShape = ModuleShape.HEX)
        val scene = layout(grid, cfg)
        expect(scene.instructions.size).toBe(1)
        expect(scene.instructions[0]).toBeInstanceOf<PaintInstruction.PaintRect>()
        Verdict.Pass
    }

    suite.add("barcode-2d/layoutHex-single-dark-module-produces-PaintPath-instruction") {
        val grid = makeModuleGrid(rows = 33, cols = 30, moduleShape = ModuleShape.HEX)
        var g2 = setModule(grid, row = 0, col = 0, dark = true)
        val cfg = Barcode2DLayoutConfig(moduleShape = ModuleShape.HEX)
        val scene = layout(g2, cfg)
        expect(scene.instructions.size).toBe(2)
        expect(scene.instructions[1]).toBeInstanceOf<PaintInstruction.PaintPath>()
        Verdict.Pass
    }

    suite.add("barcode-2d/layoutHex-PaintPath-has-7-commands-for-a-hexagon") {
        // A flat-top hexagon: MoveTo + 5 LineTo + ClosePath = 7 commands
        val grid = makeModuleGrid(rows = 33, cols = 30, moduleShape = ModuleShape.HEX)
        var g2 = setModule(grid, row = 0, col = 0, dark = true)
        val cfg = Barcode2DLayoutConfig(moduleShape = ModuleShape.HEX)
        val scene = layout(g2, cfg)
        val path = scene.instructions[1] as PaintInstruction.PaintPath
        expect(path.commands.size).toBe(7)
        Verdict.Pass
    }

    suite.add("barcode-2d/layoutHex-PaintPath-starts-with-MoveTo") {
        val grid = makeModuleGrid(rows = 33, cols = 30, moduleShape = ModuleShape.HEX)
        var g2 = setModule(grid, row = 0, col = 0, dark = true)
        val cfg = Barcode2DLayoutConfig(moduleShape = ModuleShape.HEX)
        val scene = layout(g2, cfg)
        val path = scene.instructions[1] as PaintInstruction.PaintPath
        expect(path.commands[0]).toBeInstanceOf<PathCommand.MoveTo>()
        Verdict.Pass
    }

    suite.add("barcode-2d/layoutHex-PaintPath-ends-with-ClosePath") {
        val grid = makeModuleGrid(rows = 33, cols = 30, moduleShape = ModuleShape.HEX)
        var g2 = setModule(grid, row = 0, col = 0, dark = true)
        val cfg = Barcode2DLayoutConfig(moduleShape = ModuleShape.HEX)
        val scene = layout(g2, cfg)
        val path = scene.instructions[1] as PaintInstruction.PaintPath
        expect(path.commands[6]).toBeInstanceOf<PathCommand.ClosePath>()
        Verdict.Pass
    }

    suite.add("barcode-2d/layoutHex-PaintPath-commands-1-5-are-LineTo") {
        val grid = makeModuleGrid(rows = 33, cols = 30, moduleShape = ModuleShape.HEX)
        var g2 = setModule(grid, row = 0, col = 0, dark = true)
        val cfg = Barcode2DLayoutConfig(moduleShape = ModuleShape.HEX)
        val scene = layout(g2, cfg)
        val path = scene.instructions[1] as PaintInstruction.PaintPath
        for (i in 1..5) {
            expect(path.commands[i]).toBeInstanceOf<PathCommand.LineTo>()
        }
        Verdict.Pass
    }

    suite.add("barcode-2d/layoutHex-odd-row-is-offset-by-half-hexWidth") {
        // For row=1 (odd), cx should include an extra hexWidth/2
        // row=1, col=0, moduleSizePx=10, quietZoneModules=4
        // hexWidth=10, hexHeight=10*sqrt(3)/2
        // cx(row=0,col=0) = 4*10 + 0*10 + 0   = 40
        // cx(row=1,col=0) = 4*10 + 0*10 + 10/2 = 45
        val grid = makeModuleGrid(rows = 33, cols = 30, moduleShape = ModuleShape.HEX)
        var g1 = setModule(grid, row = 0, col = 0, dark = true)
        var g2 = setModule(grid, row = 1, col = 0, dark = true)
        val cfg = Barcode2DLayoutConfig(moduleShape = ModuleShape.HEX)
        val scene1 = layout(g1, cfg)
        val scene2 = layout(g2, cfg)

        val path1 = scene1.instructions[1] as PaintInstruction.PaintPath
        val path2 = scene2.instructions[1] as PaintInstruction.PaintPath

        // Check the x component of the first MoveTo vertex
        val move1 = path1.commands[0] as PathCommand.MoveTo
        val move2 = path2.commands[0] as PathCommand.MoveTo

        // Row 0 center x ≈ 40 + R*cos(0) = 40 + circumR
        // Row 1 center x ≈ 45 + R*cos(0) = 45 + circumR
        // So move2.x should be 5 more than move1.x
        val diff = move2.x - move1.x
        expect(abs((diff) - (5.0)) <= 1e-9).toBeTrue()
        Verdict.Pass
    }

    // =========================================================================
    // buildFlatTopHexPath — geometry helper
    // =========================================================================
    suite.add("barcode-2d/buildFlatTopHexPath-returns-7-commands") {
        val cmds = buildFlatTopHexPath(cx = 50.0, cy = 50.0, circumR = 10.0)
        expect(cmds.size).toBe(7)
        Verdict.Pass
    }

    suite.add("barcode-2d/buildFlatTopHexPath-first-command-is-MoveTo") {
        val cmds = buildFlatTopHexPath(cx = 50.0, cy = 50.0, circumR = 10.0)
        expect(cmds[0]).toBeInstanceOf<PathCommand.MoveTo>()
        Verdict.Pass
    }

    suite.add("barcode-2d/buildFlatTopHexPath-last-command-is-ClosePath") {
        val cmds = buildFlatTopHexPath(cx = 50.0, cy = 50.0, circumR = 10.0)
        expect(cmds[6]).toBeInstanceOf<PathCommand.ClosePath>()
        Verdict.Pass
    }

    suite.add("barcode-2d/buildFlatTopHexPath-vertex-0-is-at-angle-0-from-center") {
        val cx = 100.0
        val cy = 100.0
        val r = 20.0
        val cmds = buildFlatTopHexPath(cx, cy, r)
        val v0 = cmds[0] as PathCommand.MoveTo
        // angle=0: x=cx+r*cos(0)=cx+r, y=cy+r*sin(0)=cy
        expect(abs((v0.x) - (cx + r)) <= 1e-9).toBeTrue()
        expect(abs((v0.y) - (cy)) <= 1e-9).toBeTrue()
        Verdict.Pass
    }

    suite.add("barcode-2d/buildFlatTopHexPath-vertex-1-is-at-angle-60-degrees") {
        val cx = 0.0
        val cy = 0.0
        val r = 10.0
        val cmds = buildFlatTopHexPath(cx, cy, r)
        val v1 = cmds[1] as PathCommand.LineTo
        val angle = Math.PI / 3.0  // 60 degrees
        expect(abs((v1.x) - (r * Math.cos(angle))) <= 1e-9).toBeTrue()
        expect(abs((v1.y) - (r * Math.sin(angle))) <= 1e-9).toBeTrue()
        Verdict.Pass
    }

    suite.add("barcode-2d/buildFlatTopHexPath-all-vertices-are-at-circumRadius-from-center") {
        val cx = 50.0
        val cy = 50.0
        val r = 15.0
        val cmds = buildFlatTopHexPath(cx, cy, r)
        for (i in 0..5) {
            val (vx, vy) = when (val cmd = cmds[i]) {
                is PathCommand.MoveTo -> Pair(cmd.x, cmd.y)
                is PathCommand.LineTo -> Pair(cmd.x, cmd.y)
                else                  -> continue
            }
            val dist = Math.sqrt((vx - cx) * (vx - cx) + (vy - cy) * (vy - cy))
            expect(abs((dist) - (r)) <= 1e-9).toBeTrue()
        }
        Verdict.Pass
    }

    // =========================================================================
    // ModuleRole enum
    // =========================================================================
    suite.add("barcode-2d/ModuleRole-all-values-are-distinct") {
        val roles = ModuleRole.values()
        expect(roles.size).toBe(8)
        expect(roles.toSet().size).toBe(8)
        Verdict.Pass
    }

    suite.add("barcode-2d/ModuleRole-when-expression-is-exhaustive") {
        val role = ModuleRole.DATA
        val name = when (role) {
            ModuleRole.FINDER    -> "finder"
            ModuleRole.SEPARATOR -> "separator"
            ModuleRole.TIMING    -> "timing"
            ModuleRole.ALIGNMENT -> "alignment"
            ModuleRole.FORMAT    -> "format"
            ModuleRole.DATA      -> "data"
            ModuleRole.ECC       -> "ecc"
            ModuleRole.PADDING   -> "padding"
        }
        expect(name).toBe("data")
        Verdict.Pass
    }

    // =========================================================================
    // ModuleAnnotation
    // =========================================================================
    suite.add("barcode-2d/ModuleAnnotation-stores-role-and-dark-flag") {
        val ann = ModuleAnnotation(role = ModuleRole.DATA, dark = true)
        expect(ann.role).toBe(ModuleRole.DATA)
        expect(ann.dark).toBeTrue()
        Verdict.Pass
    }

    suite.add("barcode-2d/ModuleAnnotation-optional-fields-default-to-null") {
        val ann = ModuleAnnotation(role = ModuleRole.ECC, dark = false)
        expect(ann.codewordIndex).toBe(null)
        expect(ann.bitIndex).toBe(null)
        Verdict.Pass
    }

    suite.add("barcode-2d/ModuleAnnotation-stores-codeword-and-bit-indices") {
        val ann = ModuleAnnotation(
            role = ModuleRole.DATA,
            dark = true,
            codewordIndex = 3,
            bitIndex = 7,
        )
        expect(ann.codewordIndex).toBe(3)
        expect(ann.bitIndex).toBe(7)
        Verdict.Pass
    }

    suite.add("barcode-2d/ModuleAnnotation-metadata-is-empty-by-default") {
        val ann = ModuleAnnotation(role = ModuleRole.FINDER, dark = true)
        expect(ann.metadata).toBe(emptyMap<String, String>())
        Verdict.Pass
    }

    suite.add("barcode-2d/ModuleAnnotation-stores-metadata") {
        val ann = ModuleAnnotation(
            role = ModuleRole.FORMAT,
            dark = false,
            metadata = mapOf("qr:mask" to "3"),
        )
        expect(ann.metadata["qr:mask"]).toBe("3")
        Verdict.Pass
    }

    // =========================================================================
    // AnnotatedModuleGrid
    // =========================================================================
    suite.add("barcode-2d/AnnotatedModuleGrid-stores-grid-and-annotations") {
        val grid = makeModuleGrid(rows = 2, cols = 2)
        val anns: List<List<ModuleAnnotation?>> = listOf(
            listOf(null, null),
            listOf(null, null),
        )
        val ag = AnnotatedModuleGrid(grid = grid, annotations = anns)
        expect(ag.grid).toBe(grid)
        expect(ag.annotations).toBe(anns)
        Verdict.Pass
    }

    suite.add("barcode-2d/AnnotatedModuleGrid-annotation-at-0_0-is-accessible") {
        val grid = makeModuleGrid(rows = 2, cols = 2)
        val ann = ModuleAnnotation(role = ModuleRole.FINDER, dark = true)
        val anns: List<List<ModuleAnnotation?>> = listOf(
            listOf(ann, null),
            listOf(null, null),
        )
        val ag = AnnotatedModuleGrid(grid = grid, annotations = anns)
        expect(ag.annotations[0][0]).toBe(ann)
        Verdict.Pass
    }

    // =========================================================================
    // Exception hierarchy
    // =========================================================================
    suite.add("barcode-2d/Barcode2DException-extends-Exception") {
        val e = Barcode2DException("msg")
        expect(e is Exception).toBeTrue()
        expect(e.message).toBe("msg")
        Verdict.Pass
    }

    suite.add("barcode-2d/InvalidBarcode2DConfigException-message-is-preserved") {
        val e = InvalidBarcode2DConfigException("moduleSizePx must be > 0")
        expect(e.message).toBe("moduleSizePx must be > 0")
        Verdict.Pass
    }

    suite.add("barcode-2d/layout-error-message-mentions-moduleSizePx-when-moduleSizePx-is-0") {
        val grid = makeModuleGrid(rows = 5, cols = 5)
        val cfg = Barcode2DLayoutConfig(moduleSizePx = 0)
        val e = try {
            layout(grid, cfg)
        
        throw BootstrapAssertionError("expected InvalidBarcode2DConfigException to be thrown")
    } catch (caught: InvalidBarcode2DConfigException) {
        caught
    }
        expect(e.message!!.contains("moduleSizePx")).toBeTrue()
        Verdict.Pass
    }

    suite.add("barcode-2d/layout-error-message-mentions-quietZoneModules-when-negative") {
        val grid = makeModuleGrid(rows = 5, cols = 5)
        val cfg = Barcode2DLayoutConfig(quietZoneModules = -1)
        val e = try {
            layout(grid, cfg)
        
        throw BootstrapAssertionError("expected InvalidBarcode2DConfigException to be thrown")
    } catch (caught: InvalidBarcode2DConfigException) {
        caught
    }
        expect(e.message!!.contains("quietZoneModules")).toBeTrue()
        Verdict.Pass
    }

    suite.add("barcode-2d/layout-error-message-mentions-moduleShape-on-mismatch") {
        val grid = makeModuleGrid(rows = 5, cols = 5, moduleShape = ModuleShape.SQUARE)
        val cfg = Barcode2DLayoutConfig(moduleShape = ModuleShape.HEX)
        val e = try {
            layout(grid, cfg)
        
        throw BootstrapAssertionError("expected InvalidBarcode2DConfigException to be thrown")
    } catch (caught: InvalidBarcode2DConfigException) {
        caught
    }
        expect(e.message!!.contains("moduleShape")).toBeTrue()
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
