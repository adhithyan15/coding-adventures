package com.codingadventures.paintinstructions;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;

/**
 * Unit tests for the paint-instructions package.
 *
 * <p>Tests cover:
 * <ul>
 *   <li>{@link PathCommand} — all three variants (MoveTo, LineTo, ClosePath).</li>
 *   <li>{@link PaintInstruction.PaintRect} — construction, equality, defaults.</li>
 *   <li>{@link PaintInstruction.PaintPath} — construction, equality, command list.</li>
 *   <li>{@link PaintScene} — construction, equality, immutability.</li>
 *   <li>{@link PaintInstructions} builder helpers — paintRect, paintPath, createScene.</li>
 * </ul>
 *
 * <p>Cross-validated against the TypeScript and Kotlin reference implementations.
 */
final class PaintInstructionsTest {

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    static void register(Suite suite) {
        addCheck(suite, "paintInstructions/testVersion", PaintInstructionsTest::testVersion);

        // PathCommand.MoveTo
        addCheck(suite, "moveTo/storesCoordinates", MoveToTests::storesCoordinates);
        addCheck(suite, "moveTo/toStringFormat", MoveToTests::toStringFormat);
        addCheck(suite, "moveTo/equalitySameValues", MoveToTests::equalitySameValues);
        addCheck(suite, "moveTo/equalityDifferentValues", MoveToTests::equalityDifferentValues);
        addCheck(suite, "moveTo/zeroCoordinates", MoveToTests::zeroCoordinates);
        addCheck(suite, "moveTo/negativeCoordinates", MoveToTests::negativeCoordinates);
        addCheck(suite, "moveTo/isPathCommand", MoveToTests::isPathCommand);

        // PathCommand.LineTo
        addCheck(suite, "lineTo/storesCoordinates", LineToTests::storesCoordinates);
        addCheck(suite, "lineTo/toStringFormat", LineToTests::toStringFormat);
        addCheck(suite, "lineTo/equalitySameValues", LineToTests::equalitySameValues);
        addCheck(suite, "lineTo/notEqualToMoveTo", LineToTests::notEqualToMoveTo);
        addCheck(suite, "lineTo/isPathCommand", LineToTests::isPathCommand);

        // PathCommand.ClosePath
        addCheck(suite, "closePath/singletonIsNotNull", ClosePathTests::singletonIsNotNull);
        addCheck(suite, "closePath/equalsItself", ClosePathTests::equalsItself);
        addCheck(suite, "closePath/toStringValue", ClosePathTests::toStringValue);
        addCheck(suite, "closePath/isPathCommand", ClosePathTests::isPathCommand);

        // PaintInstruction.PaintRect
        addCheck(suite, "paintRect/storesFields", PaintRectTests::storesFields);
        addCheck(suite, "paintRect/storesMetadata", PaintRectTests::storesMetadata);
        addCheck(suite, "paintRect/metadataImmutable", PaintRectTests::metadataImmutable);
        addCheck(suite, "paintRect/nullFillThrows", PaintRectTests::nullFillThrows);
        addCheck(suite, "paintRect/equalitySameFields", PaintRectTests::equalitySameFields);
        addCheck(suite, "paintRect/equalityDifferentFill", PaintRectTests::equalityDifferentFill);
        addCheck(suite, "paintRect/zeroDimensions", PaintRectTests::zeroDimensions);
        addCheck(suite, "paintRect/toStringFormat", PaintRectTests::toStringFormat);
        addCheck(suite, "paintRect/isPaintInstruction", PaintRectTests::isPaintInstruction);

        // PaintInstruction.PaintPath
        addCheck(suite, "paintPath/storesFields", PaintPathTests::storesFields);
        addCheck(suite, "paintPath/commandsImmutable", PaintPathTests::commandsImmutable);
        addCheck(suite, "paintPath/firstCommandIsMoveTo", PaintPathTests::firstCommandIsMoveTo);
        addCheck(suite, "paintPath/lastCommandIsClosePath", PaintPathTests::lastCommandIsClosePath);
        addCheck(suite, "paintPath/equalitySameFields", PaintPathTests::equalitySameFields);
        addCheck(suite, "paintPath/equalityDifferentFill", PaintPathTests::equalityDifferentFill);
        addCheck(suite, "paintPath/nullCommandsThrows", PaintPathTests::nullCommandsThrows);
        addCheck(suite, "paintPath/isPaintInstruction", PaintPathTests::isPaintInstruction);
        addCheck(suite, "paintPath/toStringFormat", PaintPathTests::toStringFormat);

        // PaintScene
        addCheck(suite, "paintScene/storesFields", PaintSceneTests::storesFields);
        addCheck(suite, "paintScene/instructionsImmutable", PaintSceneTests::instructionsImmutable);
        addCheck(suite, "paintScene/emptyInstructions", PaintSceneTests::emptyInstructions);
        addCheck(suite, "paintScene/equalitySameFields", PaintSceneTests::equalitySameFields);
        addCheck(suite, "paintScene/equalityDifferentBackground", PaintSceneTests::equalityDifferentBackground);
        addCheck(suite, "paintScene/nullBackgroundThrows", PaintSceneTests::nullBackgroundThrows);
        addCheck(suite, "paintScene/metadataImmutable", PaintSceneTests::metadataImmutable);
        addCheck(suite, "paintScene/toStringFormat", PaintSceneTests::toStringFormat);

        // Builder helpers
        addCheck(suite, "builderHelpers/paintRectNullFillDefaultsToBlack", BuilderHelpersTests::paintRectNullFillDefaultsToBlack);
        addCheck(suite, "builderHelpers/paintRectBlankFillDefaultsToBlack", BuilderHelpersTests::paintRectBlankFillDefaultsToBlack);
        addCheck(suite, "builderHelpers/paintRectPreservesFill", BuilderHelpersTests::paintRectPreservesFill);
        addCheck(suite, "builderHelpers/paintPathNullFillDefaultsToBlack", BuilderHelpersTests::paintPathNullFillDefaultsToBlack);
        addCheck(suite, "builderHelpers/paintPathPreservesFill", BuilderHelpersTests::paintPathPreservesFill);
        addCheck(suite, "builderHelpers/createSceneNullBackgroundDefaultsToWhite", BuilderHelpersTests::createSceneNullBackgroundDefaultsToWhite);
        addCheck(suite, "builderHelpers/createSceneBlankBackgroundDefaultsToWhite", BuilderHelpersTests::createSceneBlankBackgroundDefaultsToWhite);
        addCheck(suite, "builderHelpers/createScenePreservesBackground", BuilderHelpersTests::createScenePreservesBackground);
        addCheck(suite, "builderHelpers/createSceneWithMetadata", BuilderHelpersTests::createSceneWithMetadata);
        addCheck(suite, "builderHelpers/createSceneNullInstructionsUsesEmpty", BuilderHelpersTests::createSceneNullInstructionsUsesEmpty);
        addCheck(suite, "builderHelpers/roundTripPaintRect", BuilderHelpersTests::roundTripPaintRect);
        addCheck(suite, "builderHelpers/roundTripPaintPath", BuilderHelpersTests::roundTripPaintPath);

        // Sealed class dispatch
        addCheck(suite, "sealedClassDispatch/dispatchRect", SealedClassDispatchTests::dispatchRect);
        addCheck(suite, "sealedClassDispatch/dispatchPath", SealedClassDispatchTests::dispatchPath);
        addCheck(suite, "sealedClassDispatch/pathCommandDispatch", SealedClassDispatchTests::pathCommandDispatch);

        // PaintRect stroke
        addCheck(suite, "paintRectStroke/strokeDefaults", PaintRectStrokeTests::strokeDefaults);
        addCheck(suite, "paintRectStroke/storesStroke", PaintRectStrokeTests::storesStroke);
        addCheck(suite, "paintRectStroke/equalityAccountsForStroke", PaintRectStrokeTests::equalityAccountsForStroke);

        // Transform2D
        addCheck(suite, "transform2D/identityIsIdentity", Transform2DTests::identityIsIdentity);
        addCheck(suite, "transform2D/nonIdentityIsNotIdentity", Transform2DTests::nonIdentityIsNotIdentity);
        addCheck(suite, "transform2D/equalitySameValues", Transform2DTests::equalitySameValues);

        // PaintGlyphPlacement
        addCheck(suite, "paintGlyphPlacement/storesFields", PaintGlyphPlacementTests::storesFields);
        addCheck(suite, "paintGlyphPlacement/equalitySameValues", PaintGlyphPlacementTests::equalitySameValues);

        // PaintLine
        addCheck(suite, "paintLine/storesFields", PaintLineTests::storesFields);
        addCheck(suite, "paintLine/nullStrokeThrows", PaintLineTests::nullStrokeThrows);
        addCheck(suite, "paintLine/isPaintInstruction", PaintLineTests::isPaintInstruction);

        // PaintGlyphRun
        addCheck(suite, "paintGlyphRun/storesFields", PaintGlyphRunTests::storesFields);
        addCheck(suite, "paintGlyphRun/glyphsImmutable", PaintGlyphRunTests::glyphsImmutable);

        // PaintGroup
        addCheck(suite, "paintGroup/plainGroupDefaults", PaintGroupTests::plainGroupDefaults);
        addCheck(suite, "paintGroup/preservesChildren", PaintGroupTests::preservesChildren);
        addCheck(suite, "paintGroup/explicitTransformAndOpacity", PaintGroupTests::explicitTransformAndOpacity);

        // PaintClip
        addCheck(suite, "paintClip/storesFields", PaintClipTests::storesFields);

        // PaintLayer
        addCheck(suite, "paintLayer/plainLayerDefaults", PaintLayerTests::plainLayerDefaults);
        addCheck(suite, "paintLayer/explicitFilters", PaintLayerTests::explicitFilters);

        // Multi-instruction scene
        addCheck(suite, "paintInstructions/scenePreservesInstructionOrder", PaintInstructionsTest::scenePreservesInstructionOrder);
        addCheck(suite, "paintInstructions/sceneMixedInstructions", PaintInstructionsTest::sceneMixedInstructions);
    }

    private static void addCheck(Suite suite, String id, Runnable body) {
        suite.add(
                id,
                ctx -> {
                    try {
                        body.run();
                        return Verdict.PASS;
                    } catch (BootstrapAssertionError e) {
                        return Verdict.fail(
                                FailureIds.NOT_DEEP_EQUAL,
                                e.getMessage() == null ? "assertion failed" : e.getMessage());
                    }
                });
    }

    private static void expectClose(double actual, double expected) {
        expect(Math.abs(actual - expected) <= 1e-9).toBeTrue();
    }

    // =========================================================================
    // Version
    // =========================================================================

    static void testVersion() {
        expect(PaintInstructions.VERSION).toBeNotNull();
        expect(PaintInstructions.VERSION.isBlank()).toBeFalse();
        expect(PaintInstructions.VERSION).toBe("0.1.0");
    }

    // =========================================================================
    // PathCommand.MoveTo
    // =========================================================================

    static final class MoveToTests {

        static void storesCoordinates() {
            var cmd = new PathCommand.MoveTo(10.5, 20.7);
            expectClose(cmd.x, 10.5);
            expectClose(cmd.y, 20.7);
        }

        static void toStringFormat() {
            var cmd = new PathCommand.MoveTo(1.0, 2.0);
            expect(cmd.toString()).toContain("MoveTo");
            expect(cmd.toString()).toContain("1.0");
        }

        static void equalitySameValues() {
            var a = new PathCommand.MoveTo(5.0, 10.0);
            var b = new PathCommand.MoveTo(5.0, 10.0);
            expect(a).toBe(b);
            expect(a.hashCode()).toBe(b.hashCode());
        }

        static void equalityDifferentValues() {
            var a = new PathCommand.MoveTo(5.0, 10.0);
            var b = new PathCommand.MoveTo(5.0, 11.0);
            expect(a).not().toBe(b);
        }

        static void zeroCoordinates() {
            var cmd = new PathCommand.MoveTo(0.0, 0.0);
            expectClose(cmd.x, 0.0);
            expectClose(cmd.y, 0.0);
        }

        static void negativeCoordinates() {
            var cmd = new PathCommand.MoveTo(-5.5, -3.2);
            expectClose(cmd.x, -5.5);
            expectClose(cmd.y, -3.2);
        }

        static void isPathCommand() {
            PathCommand cmd = new PathCommand.MoveTo(1.0, 2.0);
            expect(cmd).toBeInstanceOf(PathCommand.MoveTo.class);
        }
    }

    // =========================================================================
    // PathCommand.LineTo
    // =========================================================================

    static final class LineToTests {

        static void storesCoordinates() {
            var cmd = new PathCommand.LineTo(30.0, 40.5);
            expectClose(cmd.x, 30.0);
            expectClose(cmd.y, 40.5);
        }

        static void toStringFormat() {
            var cmd = new PathCommand.LineTo(3.0, 4.0);
            expect(cmd.toString()).toContain("LineTo");
        }

        static void equalitySameValues() {
            var a = new PathCommand.LineTo(3.0, 7.0);
            var b = new PathCommand.LineTo(3.0, 7.0);
            expect(a).toBe(b);
            expect(a.hashCode()).toBe(b.hashCode());
        }

        static void notEqualToMoveTo() {
            PathCommand line = new PathCommand.LineTo(5.0, 5.0);
            PathCommand move = new PathCommand.MoveTo(5.0, 5.0);
            expect(line).not().toBe(move);
        }

        static void isPathCommand() {
            PathCommand cmd = new PathCommand.LineTo(1.0, 2.0);
            expect(cmd).toBeInstanceOf(PathCommand.LineTo.class);
        }
    }

    // =========================================================================
    // PathCommand.ClosePath
    // =========================================================================

    static final class ClosePathTests {

        static void singletonIsNotNull() {
            expect(PathCommand.ClosePath.INSTANCE).toBeNotNull();
        }

        static void equalsItself() {
            expect(PathCommand.ClosePath.INSTANCE).toBe(PathCommand.ClosePath.INSTANCE);
        }

        static void toStringValue() {
            expect(PathCommand.ClosePath.INSTANCE.toString()).toBe("ClosePath");
        }

        static void isPathCommand() {
            PathCommand cmd = PathCommand.ClosePath.INSTANCE;
            expect(cmd).toBeInstanceOf(PathCommand.ClosePath.class);
        }
    }

    // =========================================================================
    // PaintInstruction.PaintRect
    // =========================================================================

    static final class PaintRectTests {

        static void storesFields() {
            var r = new PaintInstruction.PaintRect(10, 20, 100, 50, "#ff0000");
            expect(r.x).toBe(10);
            expect(r.y).toBe(20);
            expect(r.width).toBe(100);
            expect(r.height).toBe(50);
            expect(r.fill).toBe("#ff0000");
        }

        static void storesMetadata() {
            var meta = Map.of("key", "value");
            var r = new PaintInstruction.PaintRect(0, 0, 10, 10, "#000", meta);
            expect(r.metadata.get("key")).toBe("value");
        }

        static void metadataImmutable() {
            var meta = new HashMap<String, String>();
            meta.put("k", "v");
            var r = new PaintInstruction.PaintRect(0, 0, 10, 10, "#000", meta);
            expectThrown(() -> r.metadata.put("x", "y")).toThrow(UnsupportedOperationException.class);
        }

        static void nullFillThrows() {
            expectThrown(() -> new PaintInstruction.PaintRect(0, 0, 10, 10, null))
                    .toThrow(NullPointerException.class);
        }

        static void equalitySameFields() {
            var a = new PaintInstruction.PaintRect(5, 5, 20, 20, "#abc");
            var b = new PaintInstruction.PaintRect(5, 5, 20, 20, "#abc");
            expect(a).toBe(b);
            expect(a.hashCode()).toBe(b.hashCode());
        }

        static void equalityDifferentFill() {
            var a = new PaintInstruction.PaintRect(5, 5, 20, 20, "#000");
            var b = new PaintInstruction.PaintRect(5, 5, 20, 20, "#fff");
            expect(a).not().toBe(b);
        }

        static void zeroDimensions() {
            var r = new PaintInstruction.PaintRect(0, 0, 0, 0, "#000");
            expect(r.width).toBe(0);
            expect(r.height).toBe(0);
        }

        static void toStringFormat() {
            var r = new PaintInstruction.PaintRect(1, 2, 3, 4, "#red");
            String s = r.toString();
            expect(s).toContain("PaintRect");
            expect(s).toContain("1");
        }

        static void isPaintInstruction() {
            PaintInstruction instr = new PaintInstruction.PaintRect(0, 0, 10, 10, "#000");
            expect(instr).toBeInstanceOf(PaintInstruction.PaintRect.class);
        }
    }

    // =========================================================================
    // PaintInstruction.PaintPath
    // =========================================================================

    static final class PaintPathTests {

        private static List<PathCommand> triangle() {
            return List.of(
                    new PathCommand.MoveTo(0, 0),
                    new PathCommand.LineTo(10, 0),
                    new PathCommand.LineTo(5, 8.66),
                    PathCommand.ClosePath.INSTANCE
            );
        }

        static void storesFields() {
            var p = new PaintInstruction.PaintPath(triangle(), "#ff0000");
            expect(p.commands.size()).toBe(4);
            expect(p.fill).toBe("#ff0000");
        }

        static void commandsImmutable() {
            var p = new PaintInstruction.PaintPath(triangle(), "#000");
            expectThrown(() -> p.commands.add(PathCommand.ClosePath.INSTANCE))
                    .toThrow(UnsupportedOperationException.class);
        }

        static void firstCommandIsMoveTo() {
            var p = new PaintInstruction.PaintPath(triangle(), "#000");
            expect(p.commands.get(0)).toBeInstanceOf(PathCommand.MoveTo.class);
        }

        static void lastCommandIsClosePath() {
            var cmds = triangle();
            var p = new PaintInstruction.PaintPath(cmds, "#000");
            expect(p.commands.get(p.commands.size() - 1)).toBeInstanceOf(PathCommand.ClosePath.class);
        }

        static void equalitySameFields() {
            var a = new PaintInstruction.PaintPath(triangle(), "#aaa");
            var b = new PaintInstruction.PaintPath(triangle(), "#aaa");
            expect(a).toBe(b);
            expect(a.hashCode()).toBe(b.hashCode());
        }

        static void equalityDifferentFill() {
            var a = new PaintInstruction.PaintPath(triangle(), "#000");
            var b = new PaintInstruction.PaintPath(triangle(), "#fff");
            expect(a).not().toBe(b);
        }

        static void nullCommandsThrows() {
            expectThrown(() -> new PaintInstruction.PaintPath(null, "#000"))
                    .toThrow(NullPointerException.class);
        }

        static void isPaintInstruction() {
            PaintInstruction instr = new PaintInstruction.PaintPath(triangle(), "#000");
            expect(instr).toBeInstanceOf(PaintInstruction.PaintPath.class);
        }

        static void toStringFormat() {
            var p = new PaintInstruction.PaintPath(triangle(), "#000");
            String s = p.toString();
            expect(s).toContain("PaintPath");
        }
    }

    // =========================================================================
    // PaintScene
    // =========================================================================

    static final class PaintSceneTests {

        static void storesFields() {
            var instructions = List.of(
                    (PaintInstruction) new PaintInstruction.PaintRect(0, 0, 210, 210, "#fff")
            );
            var scene = new PaintScene(210, 210, "#ffffff", instructions);
            expect(scene.width).toBe(210);
            expect(scene.height).toBe(210);
            expect(scene.background).toBe("#ffffff");
            expect(scene.instructions.size()).toBe(1);
        }

        static void instructionsImmutable() {
            var scene = new PaintScene(100, 100, "#fff", List.of());
            expectThrown(() -> scene.instructions.add(new PaintInstruction.PaintRect(0, 0, 10, 10, "#000")))
                    .toThrow(UnsupportedOperationException.class);
        }

        static void emptyInstructions() {
            var scene = new PaintScene(50, 50, "#000", List.of());
            expect(scene.instructions.isEmpty()).toBeTrue();
        }

        static void equalitySameFields() {
            var instructions = List.<PaintInstruction>of(
                    new PaintInstruction.PaintRect(0, 0, 10, 10, "#000")
            );
            var a = new PaintScene(10, 10, "#fff", instructions);
            var b = new PaintScene(10, 10, "#fff", instructions);
            expect(a).toBe(b);
            expect(a.hashCode()).toBe(b.hashCode());
        }

        static void equalityDifferentBackground() {
            var a = new PaintScene(10, 10, "#fff", List.of());
            var b = new PaintScene(10, 10, "#000", List.of());
            expect(a).not().toBe(b);
        }

        static void nullBackgroundThrows() {
            expectThrown(() -> new PaintScene(10, 10, null, List.of()))
                    .toThrow(NullPointerException.class);
        }

        static void metadataImmutable() {
            var meta = new HashMap<String, String>();
            meta.put("k", "v");
            var scene = new PaintScene(10, 10, "#fff", List.of(), meta);
            expect(scene.metadata.get("k")).toBe("v");
            expectThrown(() -> scene.metadata.put("x", "y"))
                    .toThrow(UnsupportedOperationException.class);
        }

        static void toStringFormat() {
            var scene = new PaintScene(300, 200, "#aabbcc", List.of());
            String s = scene.toString();
            expect(s).toContain("PaintScene");
            expect(s).toContain("300");
            expect(s).toContain("200");
        }
    }

    // =========================================================================
    // PaintInstructions builder helpers
    // =========================================================================

    static final class BuilderHelpersTests {

        static void paintRectNullFillDefaultsToBlack() {
            var r = PaintInstructions.paintRect(0, 0, 10, 10, null);
            expect(r.fill).toBe("#000000");
        }

        static void paintRectBlankFillDefaultsToBlack() {
            var r = PaintInstructions.paintRect(0, 0, 10, 10, "  ");
            expect(r.fill).toBe("#000000");
        }

        static void paintRectPreservesFill() {
            var r = PaintInstructions.paintRect(5, 5, 20, 20, "#ff0000");
            expect(r.fill).toBe("#ff0000");
            expect(r.x).toBe(5);
            expect(r.y).toBe(5);
            expect(r.width).toBe(20);
            expect(r.height).toBe(20);
        }

        static void paintPathNullFillDefaultsToBlack() {
            var commands = List.of(
                    new PathCommand.MoveTo(0, 0),
                    PathCommand.ClosePath.INSTANCE
            );
            var p = PaintInstructions.paintPath(commands, null);
            expect(p.fill).toBe("#000000");
        }

        static void paintPathPreservesFill() {
            var commands = List.of(
                    new PathCommand.MoveTo(0, 0),
                    PathCommand.ClosePath.INSTANCE
            );
            var p = PaintInstructions.paintPath(commands, "#abcdef");
            expect(p.fill).toBe("#abcdef");
        }

        static void createSceneNullBackgroundDefaultsToWhite() {
            var scene = PaintInstructions.createScene(100, 100, null, List.of());
            expect(scene.background).toBe("#ffffff");
        }

        static void createSceneBlankBackgroundDefaultsToWhite() {
            var scene = PaintInstructions.createScene(100, 100, "  ", List.of());
            expect(scene.background).toBe("#ffffff");
        }

        static void createScenePreservesBackground() {
            var scene = PaintInstructions.createScene(200, 100, "#112233", List.of());
            expect(scene.background).toBe("#112233");
            expect(scene.width).toBe(200);
            expect(scene.height).toBe(100);
        }

        static void createSceneWithMetadata() {
            var meta = Map.of("source", "test");
            var scene = PaintInstructions.createScene(10, 10, "#fff", List.of(), meta);
            expect(scene.metadata.get("source")).toBe("test");
        }

        static void createSceneNullInstructionsUsesEmpty() {
            var scene = PaintInstructions.createScene(10, 10, "#fff", null);
            expect(scene.instructions).toBeNotNull();
            expect(scene.instructions.isEmpty()).toBeTrue();
        }

        static void roundTripPaintRect() {
            var rect = PaintInstructions.paintRect(10, 20, 30, 40, "#123456");
            var scene = PaintInstructions.createScene(100, 100, "#ffffff", List.of(rect));
            expect(scene.instructions.size()).toBe(1);
            var instr = scene.instructions.get(0);
            expect(instr).toBeInstanceOf(PaintInstruction.PaintRect.class);
            var r = (PaintInstruction.PaintRect) instr;
            expect(r.x).toBe(10);
            expect(r.y).toBe(20);
            expect(r.width).toBe(30);
            expect(r.height).toBe(40);
            expect(r.fill).toBe("#123456");
        }

        static void roundTripPaintPath() {
            var cmds = List.of(
                    new PathCommand.MoveTo(0, 0),
                    new PathCommand.LineTo(10, 0),
                    new PathCommand.LineTo(5, 8.66),
                    PathCommand.ClosePath.INSTANCE
            );
            var path = PaintInstructions.paintPath(cmds, "#ff0000");
            var scene = PaintInstructions.createScene(50, 50, "#ffffff", List.of(path));
            expect(scene.instructions.size()).toBe(1);
            var instr = scene.instructions.get(0);
            expect(instr).toBeInstanceOf(PaintInstruction.PaintPath.class);
            var p = (PaintInstruction.PaintPath) instr;
            expect(p.commands.size()).toBe(4);
            expect(p.commands.get(0)).toBeInstanceOf(PathCommand.MoveTo.class);
            expect(p.commands.get(3)).toBeInstanceOf(PathCommand.ClosePath.class);
        }
    }

    // =========================================================================
    // Sealed class pattern-matching
    // =========================================================================

    static final class SealedClassDispatchTests {

        private static String dispatch(PaintInstruction instr) {
            if (instr instanceof PaintInstruction.PaintRect r) {
                return "rect:" + r.x + "," + r.y;
            } else if (instr instanceof PaintInstruction.PaintPath p) {
                return "path:" + p.commands.size();
            } else {
                throw new AssertionError("Unknown instruction type");
            }
        }

        static void dispatchRect() {
            var r = new PaintInstruction.PaintRect(5, 10, 20, 20, "#000");
            expect(dispatch(r)).toBe("rect:5,10");
        }

        static void dispatchPath() {
            var cmds = List.of(
                    new PathCommand.MoveTo(0, 0),
                    PathCommand.ClosePath.INSTANCE
            );
            var p = new PaintInstruction.PaintPath(cmds, "#000");
            expect(dispatch(p)).toBe("path:2");
        }

        private static String dispatchCmd(PathCommand cmd) {
            if (cmd instanceof PathCommand.MoveTo m) {
                return "M " + m.x + " " + m.y;
            } else if (cmd instanceof PathCommand.LineTo l) {
                return "L " + l.x + " " + l.y;
            } else if (cmd instanceof PathCommand.ClosePath) {
                return "Z";
            } else {
                throw new AssertionError("Unknown command type");
            }
        }

        static void pathCommandDispatch() {
            expect(dispatchCmd(new PathCommand.MoveTo(0, 0))).toBe("M 0.0 0.0");
            expect(dispatchCmd(new PathCommand.LineTo(10, 5))).toBe("L 10.0 5.0");
            expect(dispatchCmd(PathCommand.ClosePath.INSTANCE)).toBe("Z");
        }
    }

    // =========================================================================
    // PaintInstruction.PaintRect — stroke (P2D02 extension)
    // =========================================================================

    static final class PaintRectStrokeTests {

        static void strokeDefaults() {
            var r = new PaintInstruction.PaintRect(0, 0, 10, 10, "#000");
            expect(r.stroke).toBe("");
            expectClose(r.strokeWidth, 0.0);
        }

        static void storesStroke() {
            var r = new PaintInstruction.PaintRect(0, 0, 10, 10, "", "#000000", 1.5, Map.of());
            expect(r.stroke).toBe("#000000");
            expectClose(r.strokeWidth, 1.5);
        }

        static void equalityAccountsForStroke() {
            var a = new PaintInstruction.PaintRect(0, 0, 10, 10, "", "#000", 1, Map.of());
            var b = new PaintInstruction.PaintRect(0, 0, 10, 10, "", "#fff", 1, Map.of());
            expect(a).not().toBe(b);
        }
    }

    // =========================================================================
    // Transform2D
    // =========================================================================

    static final class Transform2DTests {

        static void identityIsIdentity() {
            expect(Transform2D.IDENTITY.isIdentity()).toBeTrue();
        }

        static void nonIdentityIsNotIdentity() {
            var t = new Transform2D(2, 0, 0, 1, 0, 0);
            expect(t.isIdentity()).toBeFalse();
        }

        static void equalitySameValues() {
            var a = new Transform2D(1, 0, 0, 1, 5, 5);
            var b = new Transform2D(1, 0, 0, 1, 5, 5);
            expect(a).toBe(b);
            expect(a.hashCode()).toBe(b.hashCode());
        }
    }

    // =========================================================================
    // PaintGlyphPlacement
    // =========================================================================

    static final class PaintGlyphPlacementTests {

        static void storesFields() {
            var p = new PaintGlyphPlacement((int) 'h', 8.0, 16.0);
            expect(p.glyphId).toBe((int) 'h');
            expectClose(p.x, 8.0);
            expectClose(p.y, 16.0);
        }

        static void equalitySameValues() {
            var a = new PaintGlyphPlacement(1, 2, 3);
            var b = new PaintGlyphPlacement(1, 2, 3);
            expect(a).toBe(b);
            expect(a.hashCode()).toBe(b.hashCode());
        }
    }

    // =========================================================================
    // PaintInstruction.PaintLine
    // =========================================================================

    static final class PaintLineTests {

        static void storesFields() {
            var line = PaintInstructions.paintLine(0, 0, 10, 20, "#000000", 1.0);
            expectClose(line.x1, 0);
            expectClose(line.y1, 0);
            expectClose(line.x2, 10);
            expectClose(line.y2, 20);
            expect(line.stroke).toBe("#000000");
            expectClose(line.strokeWidth, 1.0);
        }

        static void nullStrokeThrows() {
            expectThrown(() -> new PaintInstruction.PaintLine(0, 0, 1, 1, null, 1, Map.of()))
                    .toThrow(NullPointerException.class);
        }

        static void isPaintInstruction() {
            PaintInstruction instr = PaintInstructions.paintLine(0, 0, 1, 1, "#000", 1);
            expect(instr).toBeInstanceOf(PaintInstruction.PaintLine.class);
        }
    }

    // =========================================================================
    // PaintInstruction.PaintGlyphRun
    // =========================================================================

    static final class PaintGlyphRunTests {

        static void storesFields() {
            var glyphs = List.of(new PaintGlyphPlacement((int) 'h', 0, 0), new PaintGlyphPlacement((int) 'i', 8, 0));
            var run = PaintInstructions.paintGlyphRun(glyphs, "terminal-mono", 16, "#000000");
            expect(run.glyphs.size()).toBe(2);
            expect(run.fontRef).toBe("terminal-mono");
            expectClose(run.fontSize, 16);
            expect(run.fill).toBe("#000000");
        }

        static void glyphsImmutable() {
            var run = PaintInstructions.paintGlyphRun(List.of(), "font", 1, "#000");
            expectThrown(() -> run.glyphs.add(new PaintGlyphPlacement(0, 0, 0)))
                    .toThrow(UnsupportedOperationException.class);
        }
    }

    // =========================================================================
    // PaintInstruction.PaintGroup
    // =========================================================================

    static final class PaintGroupTests {

        static void plainGroupDefaults() {
            var group = PaintInstructions.paintGroup(List.of());
            expect(group.transform.isEmpty()).toBeTrue();
            expect(group.opacity.isEmpty()).toBeTrue();
        }

        static void preservesChildren() {
            var rect = new PaintInstruction.PaintRect(0, 0, 1, 1, "#000");
            var group = PaintInstructions.paintGroup(List.of(rect));
            expect(group.children.size()).toBe(1);
            expect(group.children.get(0)).toBeSameAs(rect);
        }

        static void explicitTransformAndOpacity() {
            var group = new PaintInstruction.PaintGroup(
                    List.of(), Optional.of(new Transform2D(2, 0, 0, 2, 0, 0)), Optional.of(0.5), Map.of());
            expectClose(group.transform.get().a, 2.0);
            expectClose(group.opacity.get(), 0.5);
        }
    }

    // =========================================================================
    // PaintInstruction.PaintClip
    // =========================================================================

    static final class PaintClipTests {

        static void storesFields() {
            var glyph = PaintInstructions.paintGlyphRun(
                    List.of(new PaintGlyphPlacement((int) 'a', 0, 0)), "font", 1, "#000");
            var clip = PaintInstructions.paintClip(0, 0, 8, 16, List.of(glyph));
            expectClose(clip.x, 0);
            expectClose(clip.y, 0);
            expectClose(clip.width, 8);
            expectClose(clip.height, 16);
            expect(clip.children.size()).toBe(1);
        }
    }

    // =========================================================================
    // PaintInstruction.PaintLayer
    // =========================================================================

    static final class PaintLayerTests {

        static void plainLayerDefaults() {
            var layer = PaintInstructions.paintLayer(List.of());
            expect(layer.hasFilters).toBeFalse();
            expect(layer.blendMode.isEmpty()).toBeTrue();
            expect(layer.opacity.isEmpty()).toBeTrue();
            expect(layer.transform.isEmpty()).toBeTrue();
        }

        static void explicitFilters() {
            var layer = new PaintInstruction.PaintLayer(
                    List.of(), true, Optional.empty(), Optional.empty(), Optional.empty(), Map.of());
            expect(layer.hasFilters).toBeTrue();
        }
    }

    // =========================================================================
    // Multi-instruction scene
    // =========================================================================

    static void scenePreservesInstructionOrder() {
        var instructions = List.of(
                (PaintInstruction) new PaintInstruction.PaintRect(0, 0, 210, 210, "#ffffff"),
                new PaintInstruction.PaintRect(40, 40, 10, 10, "#000000"),
                new PaintInstruction.PaintRect(50, 40, 10, 10, "#000000")
        );
        var scene = new PaintScene(210, 210, "#ffffff", instructions);
        expect(scene.instructions.size()).toBe(3);
        var bg = (PaintInstruction.PaintRect) scene.instructions.get(0);
        expect(bg.fill).toBe("#ffffff");
        expect(bg.width).toBe(210);
    }

    static void sceneMixedInstructions() {
        var cmds = List.of(
                new PathCommand.MoveTo(0, 0),
                new PathCommand.LineTo(10, 0),
                PathCommand.ClosePath.INSTANCE
        );
        var instructions = List.of(
                (PaintInstruction) new PaintInstruction.PaintRect(0, 0, 100, 100, "#fff"),
                new PaintInstruction.PaintPath(cmds, "#000")
        );
        var scene = new PaintScene(100, 100, "#fff", instructions);
        expect(scene.instructions.size()).toBe(2);
        expect(scene.instructions.get(0)).toBeInstanceOf(PaintInstruction.PaintRect.class);
        expect(scene.instructions.get(1)).toBeInstanceOf(PaintInstruction.PaintPath.class);
    }
}
