package com.codingadventures.paintvmascii

import com.codingadventures.paintinstructions.PaintGlyphPlacement
import com.codingadventures.paintinstructions.PaintInstruction
import com.codingadventures.paintinstructions.PaintScene
import com.codingadventures.paintinstructions.Transform2D
import com.codingadventures.paintinstructions.paintClip
import com.codingadventures.paintinstructions.paintGlyphRun
import com.codingadventures.paintinstructions.paintGroup
import com.codingadventures.paintinstructions.paintLayer
import com.codingadventures.paintinstructions.paintLine
import com.codingadventures.paintinstructions.paintPath
import com.codingadventures.paintinstructions.paintRect
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.sign
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import kotlin.system.exitProcess

// This suite runs on test-bootstrap's L0 runner (suite.add cases, expect matchers).

private fun scene(width: Int, height: Int, background: String, instructions: List<PaintInstruction>): PaintScene = PaintScene(width, height, background, instructions)

private fun okText(result: PaintVmAsciiResult): String {
    val ok = (result as? PaintVmAsciiResult.Ok ?: throw BootstrapAssertionError("expected value to be instance of PaintVmAsciiResult.Ok"))
    return ok.text
}

private fun errorOf(result: PaintVmAsciiResult): PaintVmAsciiError {
    val err = (result as? PaintVmAsciiResult.Err ?: throw BootstrapAssertionError("expected value to be instance of PaintVmAsciiResult.Err"))
    return err.error
}

// -------------------------------------------------------------------
// line — Bresenham regression suite (issue #12093)
// -------------------------------------------------------------------
//
// The diagonal-line loop used to seed its error term with 0 instead of
// deltaCol - deltaRow, which made slopes such as (dx=1, dy=3) or
// (dx=3, dy=1) overshoot the endpoint and spin forever.
//
// These tests drive the public render() API with scale 1x1, so one scene
// unit is exactly one character cell, then read the drawn cells back out
// of the text grid. render() only trims trailing blanks, so the
// (row, col) of every non-space character is its true cell coordinate.
//
// Because a Bresenham walk advances its major axis by exactly one cell
// per step, sorting the drawn cells along the major axis in the
// direction of travel recovers the walk's order. That lets us check the
// path property without reaching into the private loop:
//
//   * it starts at p0 and ends at p1,
//   * it has exactly max(|dx|, |dy|) + 1 cells,
//   * consecutive cells differ by exactly 1 on the major axis and by at
//     most 1 on the minor axis (an 8-connected path with no gaps or
//     doubled-up cells).
//
// No timeout is used. The fixed loop provably terminates after
// max(|dx|, |dy|) + 1 cells (see the invariant in renderLine); a
// regression of the seed would hang these tests rather than fail them,
// which is still unmistakable in CI.
data class GridCell(val row: Int, val col: Int)

/** Every non-space character in the rendered text, as (row, col). */
private fun drawnCells(text: String): List<GridCell> = text.split("\n").flatMapIndexed { row, line ->
        line.mapIndexedNotNull { col, ch -> if (ch != ' ') GridCell(row, col) else null }
    }

/** A 16x16-cell scene holding one line, rendered at one unit per cell. */
private fun renderLineCells(row0: Int, col0: Int, row1: Int, col1: Int): String {
    val line = paintLine(col0.toDouble(), row0.toDouble(), col1.toDouble(), row1.toDouble(), "#000000", 1.0)
    return okText(render(scene(16, 16, "transparent", listOf(line)), AsciiOptions(1, 1)))
}

/** Render p0 -> p1 and assert the full Bresenham path property. */
private fun assertBresenhamPath(row0: Int, col0: Int, row1: Int, col1: Int) {
    val label = "($row0,$col0) -> ($row1,$col1)"
    val dRow = row1 - row0
    val dCol = col1 - col0
    val colMajor = abs(dCol) >= abs(dRow)
    val majorSign = if (colMajor) dCol.sign else dRow.sign
    fun major(c: GridCell) = if (colMajor) c.col else c.row
    fun minor(c: GridCell) = if (colMajor) c.row else c.col

    val path = drawnCells(renderLineCells(row0, col0, row1, col1)).sortedBy { majorSign * major(it) }

    expect(path.size).toBe(max(abs(dRow), abs(dCol)) + 1)
    expect(path.first()).toBe(GridCell(row0, col0))
    expect(path.last()).toBe(GridCell(row1, col1))
    for ((a, b) in path.zipWithNext()) {
        expect(abs(major(b) - major(a))).toBe(abs(majorSign))
        expect(abs(minor(b) - minor(a)) <= 1).toBeTrue()
    }
}

fun buildSuite(): Suite {
    val suite = Suite()

    // -------------------------------------------------------------------
    // metadata
    // -------------------------------------------------------------------
    suite.add("paint-vm-ascii/reports-the-shared-package-version") {
        expect(VERSION).toBe("0.1.0")
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/default-options-use-the-shared-8x16-cell-scale") {
        expect(AsciiOptions.DEFAULT.scaleX).toBe(8)
        expect(AsciiOptions.DEFAULT.scaleY).toBe(16)
        Verdict.Pass
    }

    // -------------------------------------------------------------------
    // render - rect
    // -------------------------------------------------------------------
    suite.add("paint-vm-ascii/renders-a-filled-rectangle-inclusively") {
        val s = scene(4, 3, "#ffffff", listOf(paintRect(0, 0, 2, 1, "#000000")))
        expect(okText(render(s, AsciiOptions(1, 1)))).toBe("███\n███")
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/uses-painter-order-while-clipping-rectangles-to-the-buffer") {
        val s = scene(3, 2, "transparent", listOf(paintRect(-2, -2, 3, 3, "red"), paintRect(2, 1, 4, 4, "blue")))
        expect(okText(render(s, AsciiOptions(1, 1)))).toBe("██\n███")
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/skips-empty-and-transparent-fills-after-trimming-whitespace") {
        // Uses the raw constructor, not the paintRect() builder -- that
        // builder defaults a blank fill to black, which would defeat the
        // point of this test.
        val s = scene(
            3, 2, "transparent",
            listOf(
                PaintInstruction.PaintRect(0, 0, 2, 1, ""),
                PaintInstruction.PaintRect(0, 0, 2, 1, " transparent "),
                PaintInstruction.PaintRect(0, 0, 2, 1, "none"),
            ),
        )
        expect(okText(render(s, AsciiOptions(1, 1)))).toBe("")
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/maps-coordinates-through-the-default-scale") {
        val s = scene(16, 32, "transparent", listOf(paintRect(8, 16, 0, 0, "black")))
        expect(okText(renderDefault(s))).toBe("\n █")
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/renders-a-zero-sized-scene-as-empty-text") {
        expect(okText(renderDefault(scene(0, 0, "transparent", emptyList())))).toBe("")
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/rejects-paths-instead-of-returning-an-incomplete-rendering") {
        val s = scene(10, 10, "transparent", listOf(paintPath(emptyList(), "black")))
        val error = errorOf(renderDefault(s))
        val unsupported = (error as? PaintVmAsciiError.UnsupportedInstruction ?: throw BootstrapAssertionError("expected value to be instance of PaintVmAsciiError.UnsupportedInstruction"))
        expect(unsupported.reason).toBe("path")
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/rejects-non-positive-horizontal-scale") {
        val s = scene(1, 1, "transparent", emptyList())
        expect(errorOf(render(s, AsciiOptions(0, 1)))).toBe(PaintVmAsciiError.InvalidScaleX(0))
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/rejects-non-positive-vertical-scale") {
        val s = scene(1, 1, "transparent", emptyList())
        expect(errorOf(render(s, AsciiOptions(1, -1)))).toBe(PaintVmAsciiError.InvalidScaleY(-1))
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/rejects-negative-scene-dimensions") {
        val s = scene(-1, 1, "transparent", emptyList())
        expect(errorOf(renderDefault(s))).toBe(PaintVmAsciiError.InvalidSceneDimensions(-1, 1))
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/rejects-invalid-rectangle-geometry") {
        val s = scene(2, 2, "transparent", listOf(paintRect(0, 0, -1, 1, "black")))
        expect(errorOf(renderDefault(s))).toBe(PaintVmAsciiError.InvalidRectangleGeometry(0, 0, -1, 1))
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/rejects-an-enormous-scene-instead-of-hanging") {
        val s = scene(1_000_000_000, 1_000_000_000, "transparent", emptyList())
        expect(errorOf(render(s, AsciiOptions.DEFAULT))).toBeInstanceOf<PaintVmAsciiError.SceneTooLarge>()
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/rejects-a-zero-width-huge-height-scene-instead-of-hanging-product-only-check-bypass") {
        val s = scene(0, 1_000_000_000, "transparent", emptyList())
        expect(errorOf(render(s, AsciiOptions.DEFAULT))).toBeInstanceOf<PaintVmAsciiError.SceneTooLarge>()
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/rejects-a-huge-width-zero-height-scene-instead-of-hanging-product-only-check-bypass") {
        val s = scene(1_000_000_000, 0, "transparent", emptyList())
        expect(errorOf(render(s, AsciiOptions.DEFAULT))).toBeInstanceOf<PaintVmAsciiError.SceneTooLarge>()
        Verdict.Pass
    }

    // -------------------------------------------------------------------
    // stroked rect
    // -------------------------------------------------------------------
    suite.add("paint-vm-ascii/draws-box-drawing-corners-and-edges") {
        // Raw constructor, not the paintRect() builder -- that builder
        // defaults a blank fill to black, which would defeat the point of
        // this stroke-only test.
        val rect = PaintInstruction.PaintRect(0, 0, 16, 16, "", stroke = "#000000", strokeWidth = 1.0)
        val s = scene(24, 32, "transparent", listOf(rect))
        expect(okText(render(s, AsciiOptions(8, 16)))).toBe("┌─┐\n└─┘")
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/clamps-an-enormous-rectangle-to-the-clip-bounds-instead-of-hanging") {
        val s = scene(8, 8, "transparent", listOf(paintRect(0, 0, Int.MAX_VALUE, Int.MAX_VALUE, "#000000")))
        expect(okText(render(s, AsciiOptions(8, 8)))).toBe("█")
        Verdict.Pass
    }

    // -------------------------------------------------------------------
    // glyph_run
    // -------------------------------------------------------------------
    suite.add("paint-vm-ascii/places-literal-characters-at-their-scene-positions") {
        val run = paintGlyphRun(
            listOf(PaintGlyphPlacement('h'.code, 0.0, 0.0), PaintGlyphPlacement('i'.code, 8.0, 0.0)),
            "terminal-mono", 16.0, "#000000",
        )
        val s = scene(16, 16, "transparent", listOf(run))
        expect(okText(render(s, AsciiOptions(8, 16)))).toBe("hi")
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/maps-unsafe-control-code-points-to-a-placeholder") {
        val run = paintGlyphRun(listOf(PaintGlyphPlacement(0x07, 0.0, 0.0)), "terminal-mono", 16.0, "#000000")
        val s = scene(16, 16, "transparent", listOf(run))
        expect(okText(render(s, AsciiOptions(8, 16)))).toBe("?")
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/maps-a-UTF-16-surrogate-code-point-to-a-placeholder") {
        val run = paintGlyphRun(listOf(PaintGlyphPlacement(0xDC80, 0.0, 0.0)), "terminal-mono", 16.0, "#000000")
        val s = scene(16, 16, "transparent", listOf(run))
        expect(okText(render(s, AsciiOptions(8, 16)))).toBe("?")
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/maps-a-supplementary-plane-code-point-to-a-placeholder") {
        val run = paintGlyphRun(listOf(PaintGlyphPlacement(0x1F600, 0.0, 0.0)), "terminal-mono", 16.0, "#000000")
        val s = scene(16, 16, "transparent", listOf(run))
        expect(okText(render(s, AsciiOptions(8, 16)))).toBe("?")
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/skips-a-glyph-with-a-non-finite-position-instead-of-failing-the-render") {
        val run = paintGlyphRun(
            listOf(PaintGlyphPlacement('h'.code, Double.POSITIVE_INFINITY, 0.0), PaintGlyphPlacement('i'.code, 8.0, 0.0)),
            "terminal-mono", 16.0, "#000000",
        )
        val s = scene(16, 16, "transparent", listOf(run))
        expect(okText(render(s, AsciiOptions(8, 16)))).toBe(" i")
        Verdict.Pass
    }

    // -------------------------------------------------------------------
    // line
    // -------------------------------------------------------------------
    suite.add("paint-vm-ascii/draws-a-horizontal-box-drawing-run") {
        val s = scene(32, 16, "transparent", listOf(paintLine(0.0, 0.0, 24.0, 0.0, "#000000", 1.0)))
        expect(okText(render(s, AsciiOptions(8, 16)))).toBe("────")
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/draws-a-vertical-box-drawing-run") {
        val s = scene(8, 48, "transparent", listOf(paintLine(0.0, 0.0, 0.0, 32.0, "#000000", 1.0)))
        expect(okText(render(s, AsciiOptions(8, 16)))).toBe("│\n│\n│")
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/rejects-a-line-with-a-non-finite-coordinate") {
        val s = scene(8, 8, "transparent", listOf(paintLine(Double.POSITIVE_INFINITY, 0.0, 8.0, 8.0, "#000000", 1.0)))
        expect(errorOf(render(s, AsciiOptions(8, 8)))).toBe(PaintVmAsciiError.InvalidLineGeometry(Double.POSITIVE_INFINITY, 0.0, 8.0, 8.0))
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/clamps-an-enormous-diagonal-line-to-the-clip-bounds-instead-of-hanging") {
        val s = scene(8, 8, "transparent", listOf(paintLine(0.0, 0.0, 1.0e12, 1.0e12, "#000000", 1.0)))
        val text = okText(render(s, AsciiOptions(8, 8)))
        expect(text.length <= 3).toBeTrue()
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/a-shallow-line-dRow-1-dCol-3-terminates-with-the-exact-Bresenham-cells") {
        expect(renderLineCells(0, 0, 1, 3)).toBe("──\n  ──")
        assertBresenhamPath(0, 0, 1, 3)
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/the-same-shallow-line-drawn-in-reverse-terminates") {
        expect(renderLineCells(1, 3, 0, 0)).toBe("──\n  ──")
        assertBresenhamPath(1, 3, 0, 0)
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/a-steep-line-dx-1-dy-3-terminates-with-the-exact-Bresenham-cells") {
        expect(renderLineCells(0, 0, 3, 1)).toBe("│\n│\n │\n │")
        assertBresenhamPath(0, 0, 3, 1)
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/the-same-steep-line-drawn-in-reverse-terminates") {
        expect(renderLineCells(3, 1, 0, 0)).toBe("│\n│\n │\n │")
        assertBresenhamPath(3, 1, 0, 0)
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/covers-all-eight-octants-from-a-central-point") {
        val deltas = listOf(2 to 5, 5 to 2, 5 to -2, 2 to -5, -2 to -5, -5 to -2, -5 to 2, -2 to 5)
        for ((dRow, dCol) in deltas) {
            assertBresenhamPath(7, 7, 7 + dRow, 7 + dCol)
        }
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/covers-the-four-45-degree-diagonals") {
        assertBresenhamPath(7, 7, 11, 11)
        assertBresenhamPath(7, 7, 11, 3)
        assertBresenhamPath(7, 7, 3, 3)
        assertBresenhamPath(7, 7, 3, 11)
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/horizontal-vertical-and-single-point-lines-keep-the-path-property") {
        assertBresenhamPath(4, 2, 4, 12)
        assertBresenhamPath(4, 12, 4, 2)
        assertBresenhamPath(2, 4, 12, 4)
        assertBresenhamPath(12, 4, 2, 4)
        assertBresenhamPath(5, 5, 5, 5)
        expect(renderLineCells(0, 5, 0, 5)).toBe("     ─")
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/every-endpoint-within-6-cells-of-the-centre-yields-a-valid-path") {
        for (dRow in -6..6) {
            for (dCol in -6..6) {
                assertBresenhamPath(7, 7, 7 + dRow, 7 + dCol)
            }
        }
        Verdict.Pass
    }

    // -------------------------------------------------------------------
    // group
    // -------------------------------------------------------------------
    suite.add("paint-vm-ascii/recurses-into-group-children") {
        val s = scene(16, 16, "transparent", listOf(paintGroup(listOf(paintRect(0, 0, 8, 16, "#000000")))))
        expect(okText(render(s, AsciiOptions(8, 16)))).toBe("██")
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/rejects-a-group-with-a-non-identity-transform") {
        val group = PaintInstruction.PaintGroup(emptyList(), transform = Transform2D(2.0, 0.0, 0.0, 1.0, 0.0, 0.0))
        val s = scene(16, 16, "transparent", listOf(group))
        expect(errorOf(render(s, AsciiOptions(8, 16)))).toBe(PaintVmAsciiError.UnsupportedInstruction("group with a non-identity transform"))
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/rejects-a-group-with-non-default-opacity") {
        val group = PaintInstruction.PaintGroup(emptyList(), opacity = 0.5)
        val s = scene(16, 16, "transparent", listOf(group))
        expect(errorOf(render(s, AsciiOptions(8, 16)))).toBe(PaintVmAsciiError.UnsupportedInstruction("group with non-default opacity"))
        Verdict.Pass
    }

    // -------------------------------------------------------------------
    // clip
    // -------------------------------------------------------------------
    suite.add("paint-vm-ascii/drops-children-outside-the-clip-rectangle") {
        val run = paintGlyphRun(
            listOf(PaintGlyphPlacement('a'.code, 0.0, 0.0), PaintGlyphPlacement('b'.code, 8.0, 0.0)),
            "terminal-mono", 16.0, "#000000",
        )
        val s = scene(16, 16, "transparent", listOf(paintClip(0.0, 0.0, 8.0, 16.0, listOf(run))))
        expect(okText(render(s, AsciiOptions(8, 16)))).toBe("a")
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/rejects-a-clip-with-a-non-finite-coordinate") {
        val s = scene(16, 16, "transparent", listOf(paintClip(Double.POSITIVE_INFINITY, 0.0, 8.0, 16.0, emptyList())))
        expect(errorOf(render(s, AsciiOptions(8, 16)))).toBe(PaintVmAsciiError.InvalidClipGeometry(Double.POSITIVE_INFINITY, 0.0, 8.0, 16.0))
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/rejects-a-clip-whose-individually-finite-x-width-overflows-to-infinity") {
        val hugeX = 1.7e308
        val hugeW = 1.0e308
        val s = scene(16, 16, "transparent", listOf(paintClip(hugeX, 0.0, hugeW, 16.0, emptyList())))
        expect(errorOf(render(s, AsciiOptions(8, 16)))).toBe(PaintVmAsciiError.InvalidClipGeometry(hugeX, 0.0, hugeW, 16.0))
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/does-not-let-a-large-clip-extent-unclamp-a-nested-rect-s-fill-range") {
        val rect = paintRect(0, 0, Int.MAX_VALUE, 16, "#000000")
        val clip = paintClip(0.0, 0.0, 6.6461399789245786e35, 16.0, listOf(rect))
        val s = scene(800, 16, "transparent", listOf(clip))
        val text = okText(render(s, AsciiOptions(8, 16)))
        expect(text.length <= 100).toBeTrue()
        Verdict.Pass
    }

    // -------------------------------------------------------------------
    // layer
    // -------------------------------------------------------------------
    suite.add("paint-vm-ascii/recurses-into-layer-children-when-plain") {
        val s = scene(16, 16, "transparent", listOf(paintLayer(listOf(paintRect(0, 0, 8, 16, "#000000")))))
        expect(okText(render(s, AsciiOptions(8, 16)))).toBe("██")
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/rejects-a-layer-with-filters") {
        val layer = PaintInstruction.PaintLayer(emptyList(), hasFilters = true)
        val s = scene(16, 16, "transparent", listOf(layer))
        expect(errorOf(render(s, AsciiOptions(8, 16)))).toBe(PaintVmAsciiError.UnsupportedInstruction("layer with filters"))
        Verdict.Pass
    }

    suite.add("paint-vm-ascii/rejects-a-layer-with-a-non-normal-blend-mode") {
        val layer = PaintInstruction.PaintLayer(emptyList(), blendMode = "multiply")
        val s = scene(16, 16, "transparent", listOf(layer))
        expect(errorOf(render(s, AsciiOptions(8, 16)))).toBe(PaintVmAsciiError.UnsupportedInstruction("layer with a non-normal blend mode"))
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
