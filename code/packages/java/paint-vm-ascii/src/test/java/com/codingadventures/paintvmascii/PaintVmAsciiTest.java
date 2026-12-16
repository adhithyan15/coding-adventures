package com.codingadventures.paintvmascii;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

import com.codingadventures.paintinstructions.PaintGlyphPlacement;
import com.codingadventures.paintinstructions.PaintInstruction;
import com.codingadventures.paintinstructions.PaintInstructions;
import com.codingadventures.paintinstructions.PaintScene;
import com.codingadventures.paintinstructions.Transform2D;

import java.util.List;
import java.util.Map;
import java.util.Optional;

/**
 * Cases run on test-bootstrap's L0 runner (no JUnit).
 */
public final class PaintVmAsciiTest {

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    static void register(Suite suite) {
        add(suite, "MetadataTests.version", MetadataTests::version);
        add(suite, "MetadataTests.defaultOptions", MetadataTests::defaultOptions);
        add(suite, "RectRenderTests.filledRectangleInclusive", RectRenderTests::filledRectangleInclusive);
        add(suite, "RectRenderTests.painterOrderClipped", RectRenderTests::painterOrderClipped);
        add(suite, "RectRenderTests.skipsInvisibleFills", RectRenderTests::skipsInvisibleFills);
        add(suite, "RectRenderTests.mapsCoordinatesThroughScale", RectRenderTests::mapsCoordinatesThroughScale);
        add(suite, "RectRenderTests.zeroSizedScene", RectRenderTests::zeroSizedScene);
        add(suite, "RectRenderTests.rejectsPaths", RectRenderTests::rejectsPaths);
        add(suite, "RectRenderTests.rejectsNonPositiveScaleX", RectRenderTests::rejectsNonPositiveScaleX);
        add(suite, "RectRenderTests.rejectsNonPositiveScaleY", RectRenderTests::rejectsNonPositiveScaleY);
        add(suite, "RectRenderTests.rejectsNegativeSceneDimensions", RectRenderTests::rejectsNegativeSceneDimensions);
        add(suite, "RectRenderTests.rejectsInvalidRectangleGeometry", RectRenderTests::rejectsInvalidRectangleGeometry);
        add(suite, "RectRenderTests.rejectsEnormousScene", RectRenderTests::rejectsEnormousScene);
        add(suite, "RectRenderTests.rejectsZeroWidthHugeHeight", RectRenderTests::rejectsZeroWidthHugeHeight);
        add(suite, "RectRenderTests.rejectsHugeWidthZeroHeight", RectRenderTests::rejectsHugeWidthZeroHeight);
        add(suite, "StrokedRectTests.boxDrawing", StrokedRectTests::boxDrawing);
        add(suite, "StrokedRectTests.clampsEnormousRectangle", StrokedRectTests::clampsEnormousRectangle);
        add(suite, "GlyphRunTests.placesLiteralCharacters", GlyphRunTests::placesLiteralCharacters);
        add(suite, "GlyphRunTests.mapsControlCodePoints", GlyphRunTests::mapsControlCodePoints);
        add(suite, "GlyphRunTests.mapsSurrogateCodePoint", GlyphRunTests::mapsSurrogateCodePoint);
        add(suite, "GlyphRunTests.mapsSupplementaryPlaneCodePoint", GlyphRunTests::mapsSupplementaryPlaneCodePoint);
        add(suite, "GlyphRunTests.skipsNonFinitePosition", GlyphRunTests::skipsNonFinitePosition);
        add(suite, "LineTests.horizontal", LineTests::horizontal);
        add(suite, "LineTests.vertical", LineTests::vertical);
        add(suite, "LineTests.rejectsNonFiniteCoordinate", LineTests::rejectsNonFiniteCoordinate);
        add(suite, "LineTests.clampsEnormousDiagonalLine", LineTests::clampsEnormousDiagonalLine);
        add(suite, "BresenhamTests.shallowLineFromIssueTerminates", BresenhamTests::shallowLineFromIssueTerminates);
        add(suite, "BresenhamTests.shallowLineReversed", BresenhamTests::shallowLineReversed);
        add(suite, "BresenhamTests.steepLineTerminates", BresenhamTests::steepLineTerminates);
        add(suite, "BresenhamTests.steepLineReversed", BresenhamTests::steepLineReversed);
        add(suite, "BresenhamTests.allEightOctants", BresenhamTests::allEightOctants);
        add(suite, "BresenhamTests.diagonals", BresenhamTests::diagonals);
        add(suite, "BresenhamTests.degenerateLines", BresenhamTests::degenerateLines);
        add(suite, "BresenhamTests.exhaustiveSweep", BresenhamTests::exhaustiveSweep);
        add(suite, "GroupTests.recursesIntoChildren", GroupTests::recursesIntoChildren);
        add(suite, "GroupTests.rejectsNonIdentityTransform", GroupTests::rejectsNonIdentityTransform);
        add(suite, "GroupTests.rejectsNonDefaultOpacity", GroupTests::rejectsNonDefaultOpacity);
        add(suite, "ClipTests.dropsOutsideChildren", ClipTests::dropsOutsideChildren);
        add(suite, "ClipTests.rejectsNonFiniteCoordinate", ClipTests::rejectsNonFiniteCoordinate);
        add(suite, "ClipTests.rejectsSumOverflow", ClipTests::rejectsSumOverflow);
        add(suite, "ClipTests.largeClipExtentStaysClamped", ClipTests::largeClipExtentStaysClamped);
        add(suite, "LayerTests.recursesWhenPlain", LayerTests::recursesWhenPlain);
        add(suite, "LayerTests.rejectsFilters", LayerTests::rejectsFilters);
        add(suite, "LayerTests.rejectsNonNormalBlendMode", LayerTests::rejectsNonNormalBlendMode);
    }

    private static void add(Suite suite, String id, Expect.ThrowingRunnable body) {
        suite.add(id, ctx -> {
            try {
                body.run();
                return Verdict.PASS;
            } catch (BootstrapAssertionError e) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
            } catch (Throwable t) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "unexpected " + t);
            }
        });
    }

    /** Asserts the runtime type and returns the value narrowed to it. */
    private static <T> T instanceOf(Class<T> type, Object value) {
        expect(value).toBeInstanceOf(type);
        return type.cast(value);
    }

    private static PaintScene withInstructions(int width, int height, String background, List<PaintInstruction> instructions) {
        return new PaintScene(width, height, background, instructions);
    }

    private static String okText(PaintVmAsciiResult result) {
        instanceOf(PaintVmAsciiResult.Ok.class, result);
        return ((PaintVmAsciiResult.Ok) result).text();
    }

    private static PaintVmAsciiError errorOf(PaintVmAsciiResult result) {
        instanceOf(PaintVmAsciiResult.Err.class, result);
        return ((PaintVmAsciiResult.Err) result).error();
    }

    static final class MetadataTests {
        static void version() {
            expect(PaintVmAscii.VERSION).toBe("0.1.0");
        }

        static void defaultOptions() {
            expect(AsciiOptions.DEFAULT.scaleX).toBe(8);
            expect(AsciiOptions.DEFAULT.scaleY).toBe(16);
        }
    }

    static final class RectRenderTests {
        static void filledRectangleInclusive() {
            var scene = withInstructions(4, 3, "#ffffff",
                    List.of(PaintInstructions.paintRect(0, 0, 2, 1, "#000000")));
            var result = PaintVmAscii.render(scene, new AsciiOptions(1, 1));
            expect(okText(result)).toBe("███\n███");
        }

        static void painterOrderClipped() {
            var scene = withInstructions(3, 2, "transparent", List.of(
                    PaintInstructions.paintRect(-2, -2, 3, 3, "red"),
                    PaintInstructions.paintRect(2, 1, 4, 4, "blue")));
            var result = PaintVmAscii.render(scene, new AsciiOptions(1, 1));
            expect(okText(result)).toBe("██\n███");
        }

        static void skipsInvisibleFills() {
            // Uses the raw constructor, not the PaintInstructions.paintRect
            // builder — that builder defaults a blank fill to black, which
            // would defeat the point of this test.
            var scene = withInstructions(3, 2, "transparent", List.of(
                    new PaintInstruction.PaintRect(0, 0, 2, 1, ""),
                    new PaintInstruction.PaintRect(0, 0, 2, 1, " transparent "),
                    new PaintInstruction.PaintRect(0, 0, 2, 1, "none")));
            var result = PaintVmAscii.render(scene, new AsciiOptions(1, 1));
            expect(okText(result)).toBe("");
        }

        static void mapsCoordinatesThroughScale() {
            var scene = withInstructions(16, 32, "transparent",
                    List.of(PaintInstructions.paintRect(8, 16, 0, 0, "black")));
            var result = PaintVmAscii.renderDefault(scene);
            expect(okText(result)).toBe("\n █");
        }

        static void zeroSizedScene() {
            var scene = withInstructions(0, 0, "transparent", List.of());
            expect(okText(PaintVmAscii.renderDefault(scene))).toBe("");
        }

        static void rejectsPaths() {
            var scene = withInstructions(10, 10, "transparent",
                    List.of(PaintInstructions.paintPath(List.of(), "black")));
            var error = errorOf(PaintVmAscii.renderDefault(scene));
            instanceOf(PaintVmAsciiError.UnsupportedInstruction.class, error);
            expect(((PaintVmAsciiError.UnsupportedInstruction) error).reason()).toBe("path");
        }

        static void rejectsNonPositiveScaleX() {
            var scene = withInstructions(1, 1, "transparent", List.of());
            var error = errorOf(PaintVmAscii.render(scene, new AsciiOptions(0, 1)));
            expect(error).toBe(new PaintVmAsciiError.InvalidScaleX(0));
        }

        static void rejectsNonPositiveScaleY() {
            var scene = withInstructions(1, 1, "transparent", List.of());
            var error = errorOf(PaintVmAscii.render(scene, new AsciiOptions(1, -1)));
            expect(error).toBe(new PaintVmAsciiError.InvalidScaleY(-1));
        }

        static void rejectsNegativeSceneDimensions() {
            var scene = withInstructions(-1, 1, "transparent", List.of());
            var error = errorOf(PaintVmAscii.renderDefault(scene));
            expect(error).toBe(new PaintVmAsciiError.InvalidSceneDimensions(-1, 1));
        }

        static void rejectsInvalidRectangleGeometry() {
            var scene = withInstructions(2, 2, "transparent",
                    List.of(PaintInstructions.paintRect(0, 0, -1, 1, "black")));
            var error = errorOf(PaintVmAscii.renderDefault(scene));
            expect(error).toBe(new PaintVmAsciiError.InvalidRectangleGeometry(0, 0, -1, 1));
        }

        static void rejectsEnormousScene() {
            var scene = withInstructions(1_000_000_000, 1_000_000_000, "transparent", List.of());
            var error = errorOf(PaintVmAscii.render(scene, AsciiOptions.DEFAULT));
            instanceOf(PaintVmAsciiError.SceneTooLarge.class, error);
        }

        static void rejectsZeroWidthHugeHeight() {
            var scene = withInstructions(0, 1_000_000_000, "transparent", List.of());
            var error = errorOf(PaintVmAscii.render(scene, AsciiOptions.DEFAULT));
            instanceOf(PaintVmAsciiError.SceneTooLarge.class, error);
        }

        static void rejectsHugeWidthZeroHeight() {
            var scene = withInstructions(1_000_000_000, 0, "transparent", List.of());
            var error = errorOf(PaintVmAscii.render(scene, AsciiOptions.DEFAULT));
            instanceOf(PaintVmAsciiError.SceneTooLarge.class, error);
        }
    }

    static final class StrokedRectTests {
        static void boxDrawing() {
            var rect = PaintInstructions.paintRect(0, 0, 16, 16, "", "#000000", 1);
            var scene = withInstructions(24, 32, "transparent", List.of(rect));
            var result = PaintVmAscii.render(scene, new AsciiOptions(8, 16));
            expect(okText(result)).toBe("┌─┐\n└─┘");
        }

        static void clampsEnormousRectangle() {
            var scene = withInstructions(8, 8, "transparent",
                    List.of(PaintInstructions.paintRect(0, 0, Integer.MAX_VALUE, Integer.MAX_VALUE, "#000000")));
            expect(okText(PaintVmAscii.render(scene, new AsciiOptions(8, 8)))).toBe("█");
        }
    }

    static final class GlyphRunTests {
        static void placesLiteralCharacters() {
            var run = PaintInstructions.paintGlyphRun(
                    List.of(new PaintGlyphPlacement('h', 0, 0), new PaintGlyphPlacement('i', 8, 0)),
                    "terminal-mono", 16, "#000000");
            var scene = withInstructions(16, 16, "transparent", List.of(run));
            expect(okText(PaintVmAscii.render(scene, new AsciiOptions(8, 16)))).toBe("hi");
        }

        static void mapsControlCodePoints() {
            var run = PaintInstructions.paintGlyphRun(
                    List.of(new PaintGlyphPlacement(0x07, 0, 0)), "terminal-mono", 16, "#000000");
            var scene = withInstructions(16, 16, "transparent", List.of(run));
            expect(okText(PaintVmAscii.render(scene, new AsciiOptions(8, 16)))).toBe("?");
        }

        static void mapsSurrogateCodePoint() {
            var run = PaintInstructions.paintGlyphRun(
                    List.of(new PaintGlyphPlacement(0xDC80, 0, 0)), "terminal-mono", 16, "#000000");
            var scene = withInstructions(16, 16, "transparent", List.of(run));
            expect(okText(PaintVmAscii.render(scene, new AsciiOptions(8, 16)))).toBe("?");
        }

        static void mapsSupplementaryPlaneCodePoint() {
            var run = PaintInstructions.paintGlyphRun(
                    List.of(new PaintGlyphPlacement(0x1F600, 0, 0)), "terminal-mono", 16, "#000000");
            var scene = withInstructions(16, 16, "transparent", List.of(run));
            expect(okText(PaintVmAscii.render(scene, new AsciiOptions(8, 16)))).toBe("?");
        }

        static void skipsNonFinitePosition() {
            var run = PaintInstructions.paintGlyphRun(List.of(
                    new PaintGlyphPlacement('h', Double.POSITIVE_INFINITY, 0),
                    new PaintGlyphPlacement('i', 8, 0)), "terminal-mono", 16, "#000000");
            var scene = withInstructions(16, 16, "transparent", List.of(run));
            expect(okText(PaintVmAscii.render(scene, new AsciiOptions(8, 16)))).toBe(" i");
        }
    }

    static final class LineTests {
        static void horizontal() {
            var line = PaintInstructions.paintLine(0, 0, 24, 0, "#000000", 1);
            var scene = withInstructions(32, 16, "transparent", List.of(line));
            expect(okText(PaintVmAscii.render(scene, new AsciiOptions(8, 16)))).toBe("────");
        }

        static void vertical() {
            var line = PaintInstructions.paintLine(0, 0, 0, 32, "#000000", 1);
            var scene = withInstructions(8, 48, "transparent", List.of(line));
            expect(okText(PaintVmAscii.render(scene, new AsciiOptions(8, 16)))).toBe("│\n│\n│");
        }

        static void rejectsNonFiniteCoordinate() {
            var line = PaintInstructions.paintLine(Double.POSITIVE_INFINITY, 0, 8, 8, "#000000", 1);
            var scene = withInstructions(8, 8, "transparent", List.of(line));
            var error = errorOf(PaintVmAscii.render(scene, new AsciiOptions(8, 8)));
            expect(error).toBe(new PaintVmAsciiError.InvalidLineGeometry(Double.POSITIVE_INFINITY, 0, 8, 8));
        }

        static void clampsEnormousDiagonalLine() {
            var line = PaintInstructions.paintLine(0, 0, 1.0e12, 1.0e12, "#000000", 1);
            var scene = withInstructions(8, 8, "transparent", List.of(line));
            var text = okText(PaintVmAscii.render(scene, new AsciiOptions(8, 8)));
            expect(text.length() <= 3).toBeTrue();
        }
    }

    // -------------------------------------------------------------------
    // Bresenham regression suite (issue #12093)
    // -------------------------------------------------------------------
    //
    // The diagonal-line loop used to seed its error term with 0 instead of
    // deltaCol - deltaRow, which made steep/shallow slopes such as
    // (dx=1, dy=3) or (dx=3, dy=1) overshoot the endpoint and spin forever.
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

    private record GridCell(int row, int col) {}

    /** Every non-space character in the rendered text, as (row, col). */
    private static List<GridCell> drawnCells(String text) {
        var cells = new java.util.ArrayList<GridCell>();
        String[] rows = text.split("\n", -1);
        for (int row = 0; row < rows.length; row++) {
            for (int col = 0; col < rows[row].length(); col++) {
                if (rows[row].charAt(col) != ' ') {
                    cells.add(new GridCell(row, col));
                }
            }
        }
        return cells;
    }

    /** A 16x16-cell scene holding one line, rendered at one unit per cell. */
    private static String renderLineCells(int row0, int col0, int row1, int col1) {
        var line = PaintInstructions.paintLine(col0, row0, col1, row1, "#000000", 1);
        var scene = withInstructions(16, 16, "transparent", List.of(line));
        return okText(PaintVmAscii.render(scene, new AsciiOptions(1, 1)));
    }

    /** Render p0 -> p1 and assert the full Bresenham path property. */
    private static void assertBresenhamPath(int row0, int col0, int row1, int col1) {
        String label = "(" + row0 + "," + col0 + ") -> (" + row1 + "," + col1 + ")";
        int dRow = row1 - row0;
        int dCol = col1 - col0;
        boolean colMajor = Math.abs(dCol) >= Math.abs(dRow);
        int majorSign = colMajor ? Integer.signum(dCol) : Integer.signum(dRow);

        var path = drawnCells(renderLineCells(row0, col0, row1, col1));
        path.sort(java.util.Comparator.comparingInt(
                c -> majorSign * (colMajor ? c.col() : c.row())));

        expect(path.size()).toBe(Math.max(Math.abs(dRow), Math.abs(dCol)) + 1);
        expect(path.get(0)).toBe(new GridCell(row0, col0));
        expect(path.get(path.size() - 1)).toBe(new GridCell(row1, col1));
        for (int i = 1; i < path.size(); i++) {
            GridCell a = path.get(i - 1);
            GridCell b = path.get(i);
            int stepMajor = colMajor ? b.col() - a.col() : b.row() - a.row();
            int stepMinor = colMajor ? b.row() - a.row() : b.col() - a.col();
            expect(Math.abs(stepMajor)).toBe(majorSign == 0 ? 0 : 1);
            expect(Math.abs(stepMinor) <= 1).toBeTrue();
        }
    }

    static final class BresenhamTests {
        static void shallowLineFromIssueTerminates() {
            expect(renderLineCells(0, 0, 1, 3)).toBe("──\n  ──");
            assertBresenhamPath(0, 0, 1, 3);
        }

        static void shallowLineReversed() {
            expect(renderLineCells(1, 3, 0, 0)).toBe("──\n  ──");
            assertBresenhamPath(1, 3, 0, 0);
        }

        static void steepLineTerminates() {
            expect(renderLineCells(0, 0, 3, 1)).toBe("│\n│\n │\n │");
            assertBresenhamPath(0, 0, 3, 1);
        }

        static void steepLineReversed() {
            expect(renderLineCells(3, 1, 0, 0)).toBe("│\n│\n │\n │");
            assertBresenhamPath(3, 1, 0, 0);
        }

        static void allEightOctants() {
            int[][] deltas = {
                {2, 5}, {5, 2}, {5, -2}, {2, -5}, {-2, -5}, {-5, -2}, {-5, 2}, {-2, 5},
            };
            for (int[] d : deltas) {
                assertBresenhamPath(7, 7, 7 + d[0], 7 + d[1]);
            }
        }

        static void diagonals() {
            assertBresenhamPath(7, 7, 11, 11);
            assertBresenhamPath(7, 7, 11, 3);
            assertBresenhamPath(7, 7, 3, 3);
            assertBresenhamPath(7, 7, 3, 11);
        }

        static void degenerateLines() {
            assertBresenhamPath(4, 2, 4, 12);
            assertBresenhamPath(4, 12, 4, 2);
            assertBresenhamPath(2, 4, 12, 4);
            assertBresenhamPath(12, 4, 2, 4);
            assertBresenhamPath(5, 5, 5, 5);
            expect(renderLineCells(0, 5, 0, 5)).toBe("     ─");
        }

        static void exhaustiveSweep() {
            for (int dRow = -6; dRow <= 6; dRow++) {
                for (int dCol = -6; dCol <= 6; dCol++) {
                    assertBresenhamPath(7, 7, 7 + dRow, 7 + dCol);
                }
            }
        }
    }

    static final class GroupTests {
        static void recursesIntoChildren() {
            var group = PaintInstructions.paintGroup(
                    List.of(PaintInstructions.paintRect(0, 0, 8, 16, "#000000")));
            var scene = withInstructions(16, 16, "transparent", List.of(group));
            expect(okText(PaintVmAscii.render(scene, new AsciiOptions(8, 16)))).toBe("██");
        }

        static void rejectsNonIdentityTransform() {
            var group = new PaintInstruction.PaintGroup(
                    List.of(), Optional.of(new Transform2D(2, 0, 0, 1, 0, 0)), Optional.empty(), Map.of());
            var scene = withInstructions(16, 16, "transparent", List.of(group));
            var error = errorOf(PaintVmAscii.render(scene, new AsciiOptions(8, 16)));
            expect(error).toBe(new PaintVmAsciiError.UnsupportedInstruction("group with a non-identity transform"));
        }

        static void rejectsNonDefaultOpacity() {
            var group = new PaintInstruction.PaintGroup(
                    List.of(), Optional.empty(), Optional.of(0.5), Map.of());
            var scene = withInstructions(16, 16, "transparent", List.of(group));
            var error = errorOf(PaintVmAscii.render(scene, new AsciiOptions(8, 16)));
            expect(error).toBe(new PaintVmAsciiError.UnsupportedInstruction("group with non-default opacity"));
        }
    }

    static final class ClipTests {
        static void dropsOutsideChildren() {
            var run = PaintInstructions.paintGlyphRun(List.of(
                    new PaintGlyphPlacement('a', 0, 0),
                    new PaintGlyphPlacement('b', 8, 0)), "terminal-mono", 16, "#000000");
            var clip = PaintInstructions.paintClip(0, 0, 8, 16, List.of(run));
            var scene = withInstructions(16, 16, "transparent", List.of(clip));
            expect(okText(PaintVmAscii.render(scene, new AsciiOptions(8, 16)))).toBe("a");
        }

        static void rejectsNonFiniteCoordinate() {
            var clip = PaintInstructions.paintClip(Double.POSITIVE_INFINITY, 0, 8, 16, List.of());
            var scene = withInstructions(16, 16, "transparent", List.of(clip));
            var error = errorOf(PaintVmAscii.render(scene, new AsciiOptions(8, 16)));
            expect(error).toBe(new PaintVmAsciiError.InvalidClipGeometry(Double.POSITIVE_INFINITY, 0, 8, 16));
        }

        static void rejectsSumOverflow() {
            double hugeX = 1.7e308;
            double hugeW = 1.0e308;
            var clip = PaintInstructions.paintClip(hugeX, 0, hugeW, 16, List.of());
            var scene = withInstructions(16, 16, "transparent", List.of(clip));
            var error = errorOf(PaintVmAscii.render(scene, new AsciiOptions(8, 16)));
            expect(error).toBe(new PaintVmAsciiError.InvalidClipGeometry(hugeX, 0, hugeW, 16));
        }

        static void largeClipExtentStaysClamped() {
            var rect = PaintInstructions.paintRect(0, 0, Integer.MAX_VALUE, 16, "#000000");
            var clip = PaintInstructions.paintClip(0, 0, 6.6461399789245786e35, 16, List.of(rect));
            var scene = withInstructions(800, 16, "transparent", List.of(clip));
            var text = okText(PaintVmAscii.render(scene, new AsciiOptions(8, 16)));
            expect(text.length() <= 100).toBeTrue();
        }
    }

    static final class LayerTests {
        static void recursesWhenPlain() {
            var layer = PaintInstructions.paintLayer(
                    List.of(PaintInstructions.paintRect(0, 0, 8, 16, "#000000")));
            var scene = withInstructions(16, 16, "transparent", List.of(layer));
            expect(okText(PaintVmAscii.render(scene, new AsciiOptions(8, 16)))).toBe("██");
        }

        static void rejectsFilters() {
            var layer = new PaintInstruction.PaintLayer(
                    List.of(), true, Optional.empty(), Optional.empty(), Optional.empty(), Map.of());
            var scene = withInstructions(16, 16, "transparent", List.of(layer));
            var error = errorOf(PaintVmAscii.render(scene, new AsciiOptions(8, 16)));
            expect(error).toBe(new PaintVmAsciiError.UnsupportedInstruction("layer with filters"));
        }

        static void rejectsNonNormalBlendMode() {
            var layer = new PaintInstruction.PaintLayer(
                    List.of(), false, Optional.of("multiply"), Optional.empty(), Optional.empty(), Map.of());
            var scene = withInstructions(16, 16, "transparent", List.of(layer));
            var error = errorOf(PaintVmAscii.render(scene, new AsciiOptions(8, 16)));
            expect(error).toBe(new PaintVmAsciiError.UnsupportedInstruction("layer with a non-normal blend mode"));
        }
    }
}
