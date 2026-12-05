package com.codingadventures.paintinstructions

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

internal fun Suite.registerTest(id: String, body: () -> Unit) {
    add(id) { _ ->
        try {
            body()
            Verdict.PASS
        } catch (e: BootstrapAssertionError) {
            Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.message)
        }
    }
}

/**
 * Tests for the paint-instructions package.
 *
 * Every public API function and every sealed class branch is exercised.
 */
object PaintInstructionsTest {

    @JvmStatic
    fun main(args: Array<String>) {
        val suite = Suite()
        register(suite)
        exitProcess(L0Runner.runMain(suite, args))
    }

    fun register(suite: Suite) {
        // VERSION
        suite.registerTest("PaintInstructionsTest/VERSION_is_0_1_0", ::versionIs010)

        // PathCommand
        suite.registerTest("PaintInstructionsTest/PathCommand_MoveTo_stores_x_and_y", ::pathCommandMoveToStoresXAndY)
        suite.registerTest("PaintInstructionsTest/PathCommand_LineTo_stores_x_and_y", ::pathCommandLineToStoresXAndY)
        suite.registerTest("PaintInstructionsTest/PathCommand_ClosePath_is_a_singleton_data_object", ::pathCommandClosePathIsSingleton)
        suite.registerTest("PaintInstructionsTest/PathCommand_MoveTo_equality_uses_structural_equality", ::pathCommandMoveToEquality)
        suite.registerTest("PaintInstructionsTest/PathCommand_MoveTo_inequality_on_different_coordinates", ::pathCommandMoveToInequality)
        suite.registerTest("PaintInstructionsTest/PathCommand_when_expression_is_exhaustive_at_compile_time", ::pathCommandWhenExhaustive)

        // PaintColorRGBA8
        suite.registerTest("PaintInstructionsTest/PaintColorRGBA8_stores_all_four_channels", ::paintColorRGBA8StoresAllFourChannels)
        suite.registerTest("PaintInstructionsTest/PaintColorRGBA8_equality_uses_structural_equality", ::paintColorRGBA8Equality)
        suite.registerTest("PaintInstructionsTest/PaintColorRGBA8_inequality_on_different_alpha", ::paintColorRGBA8Inequality)

        // parseColorRGBA8
        suite.registerTest("PaintInstructionsTest/parseColorRGBA8_parses_3_digit_rgb_shorthand", ::parseColor3Digit)
        suite.registerTest("PaintInstructionsTest/parseColorRGBA8_parses_4_digit_rgba_shorthand", ::parseColor4Digit)
        suite.registerTest("PaintInstructionsTest/parseColorRGBA8_parses_6_digit_rrggbb_with_full_alpha", ::parseColor6Digit)
        suite.registerTest("PaintInstructionsTest/parseColorRGBA8_parses_8_digit_rrggbbaa", ::parseColor8Digit)
        suite.registerTest("PaintInstructionsTest/parseColorRGBA8_is_case_insensitive", ::parseColorCaseInsensitive)
        suite.registerTest("PaintInstructionsTest/parseColorRGBA8_trims_whitespace", ::parseColorTrimsWhitespace)
        suite.registerTest("PaintInstructionsTest/parseColorRGBA8_throws_without_leading_hash", ::parseColorThrowsWithoutHash)
        suite.registerTest("PaintInstructionsTest/parseColorRGBA8_throws_for_5_digit_string", ::parseColorThrows5Digit)
        suite.registerTest("PaintInstructionsTest/parseColorRGBA8_parses_black_correctly", ::parseColorBlack)
        suite.registerTest("PaintInstructionsTest/parseColorRGBA8_parses_fully_transparent_colour", ::parseColorTransparent)

        // PaintInstruction
        suite.registerTest("PaintInstructionsTest/PaintInstruction_PaintRect_stores_geometry_and_fill", ::paintInstructionRectStoresFields)
        suite.registerTest("PaintInstructionsTest/PaintInstruction_PaintRect_default_metadata_is_emptyMap", ::paintInstructionRectDefaultMetadata)
        suite.registerTest("PaintInstructionsTest/PaintInstruction_PaintRect_stores_custom_metadata", ::paintInstructionRectCustomMetadata)
        suite.registerTest("PaintInstructionsTest/PaintInstruction_PaintPath_stores_commands_and_fill", ::paintInstructionPathStoresFields)
        suite.registerTest("PaintInstructionsTest/PaintInstruction_PaintPath_default_metadata_is_emptyMap", ::paintInstructionPathDefaultMetadata)
        suite.registerTest("PaintInstructionsTest/PaintInstruction_when_expression_exhaustive", ::paintInstructionWhenExhaustive)

        // paintRect helper
        suite.registerTest("PaintInstructionsTest/paintRect_returns_PaintRect_with_correct_fields", ::paintRectHelperFields)
        suite.registerTest("PaintInstructionsTest/paintRect_defaults_fill_to_black_when_blank", ::paintRectHelperBlankFill)
        suite.registerTest("PaintInstructionsTest/paintRect_defaults_fill_to_black_when_only_whitespace", ::paintRectHelperWhitespaceFill)
        suite.registerTest("PaintInstructionsTest/paintRect_with_all_defaults", ::paintRectHelperDefaults)
        suite.registerTest("PaintInstructionsTest/paintRect_stores_metadata", ::paintRectHelperMetadata)

        // paintPath helper
        suite.registerTest("PaintInstructionsTest/paintPath_returns_PaintPath_with_correct_fields", ::paintPathHelperFields)
        suite.registerTest("PaintInstructionsTest/paintPath_defaults_fill_to_black_when_blank", ::paintPathHelperBlankFill)
        suite.registerTest("PaintInstructionsTest/paintPath_stores_metadata", ::paintPathHelperMetadata)

        // createScene helper
        suite.registerTest("PaintInstructionsTest/createScene_stores_all_fields", ::createSceneStoresAllFields)
        suite.registerTest("PaintInstructionsTest/createScene_defaults_background_to_white_when_blank", ::createSceneBlankBackground)
        suite.registerTest("PaintInstructionsTest/createScene_defaults_background_to_white_when_whitespace", ::createSceneWhitespaceBackground)
        suite.registerTest("PaintInstructionsTest/createScene_defaults_instructions_to_empty_list", ::createSceneDefaultInstructions)
        suite.registerTest("PaintInstructionsTest/createScene_defaults_metadata_to_empty_map", ::createSceneDefaultMetadata)

        // PaintScene
        suite.registerTest("PaintInstructionsTest/PaintScene_equality_based_on_content", ::paintSceneEquality)
        suite.registerTest("PaintInstructionsTest/PaintScene_inequality_when_width_differs", ::paintSceneInequality)
        suite.registerTest("PaintInstructionsTest/PaintScene_copy_preserves_unchanged_fields", ::paintSceneCopy)

        // Integration
        suite.registerTest("PaintInstructionsTest/full_scene_with_rect_and_path_instructions", ::fullSceneWithRectAndPath)
        suite.registerTest("PaintInstructionsTest/scene_instruction_list_is_immutable_under_copy", ::sceneInstructionListCopy)

        // Edge cases
        suite.registerTest("PaintInstructionsTest/paintRect_with_zero_dimensions_is_valid", ::paintRectZeroDimensions)
        suite.registerTest("PaintInstructionsTest/paintPath_with_empty_command_list_is_valid", ::paintPathEmptyCommands)
        suite.registerTest("PaintInstructionsTest/createScene_with_zero_dimensions_is_valid", ::createSceneZeroDimensions)
        suite.registerTest("PaintInstructionsTest/parseColorRGBA8_mixed_case_channel_digits", ::parseColorMixedCase)

        // PaintRect stroke
        suite.registerTest("PaintInstructionsTest/PaintRect_stroke_and_strokeWidth_default_to_empty_and_zero", ::paintRectStrokeDefaults)
        suite.registerTest("PaintInstructionsTest/PaintRect_stroke_and_strokeWidth_are_stored_when_provided", ::paintRectStrokeStored)

        // Transform2D
        suite.registerTest("PaintInstructionsTest/Transform2D_IDENTITY_reports_isIdentity_true", ::transform2dIdentityTrue)
        suite.registerTest("PaintInstructionsTest/Transform2D_non_identity_reports_isIdentity_false", ::transform2dIdentityFalse)

        // PaintGlyphPlacement
        suite.registerTest("PaintInstructionsTest/PaintGlyphPlacement_stores_glyphId_x_y", ::paintGlyphPlacementStoresFields)

        // PaintLine
        suite.registerTest("PaintInstructionsTest/paintLine_stores_endpoints_stroke_and_strokeWidth", ::paintLineStoresFields)

        // PaintGlyphRun
        suite.registerTest("PaintInstructionsTest/paintGlyphRun_stores_glyphs_fontRef_fontSize_fill", ::paintGlyphRunStoresFields)

        // PaintGroup
        suite.registerTest("PaintInstructionsTest/paintGroup_has_no_transform_and_no_opacity_by_default", ::paintGroupDefaults)
        suite.registerTest("PaintInstructionsTest/paintGroup_preserves_children_in_order", ::paintGroupPreservesChildren)
        suite.registerTest("PaintInstructionsTest/PaintGroup_explicit_transform_and_opacity_are_stored", ::paintGroupExplicitTransformAndOpacity)

        // PaintClip
        suite.registerTest("PaintInstructionsTest/paintClip_stores_clip_bounds_and_children", ::paintClipStoresBoundsAndChildren)

        // PaintLayer
        suite.registerTest("PaintInstructionsTest/paintLayer_has_no_filters_and_no_transform_opacity_blendMode_by_default", ::paintLayerDefaults)
        suite.registerTest("PaintInstructionsTest/PaintLayer_hasFilters_can_be_set_explicitly", ::paintLayerHasFiltersExplicit)
    }

    // =========================================================================
    // VERSION
    // =========================================================================

    private fun versionIs010() {
        expect(VERSION).toBe("0.1.0")
    }

    // =========================================================================
    // PathCommand sealed hierarchy
    // =========================================================================

    private fun pathCommandMoveToStoresXAndY() {
        val cmd = PathCommand.MoveTo(3.5, 7.25)
        expect(cmd.x).toBe(3.5)
        expect(cmd.y).toBe(7.25)
    }

    private fun pathCommandLineToStoresXAndY() {
        val cmd = PathCommand.LineTo(100.0, 200.0)
        expect(cmd.x).toBe(100.0)
        expect(cmd.y).toBe(200.0)
    }

    private fun pathCommandClosePathIsSingleton() {
        val a = PathCommand.ClosePath
        val b = PathCommand.ClosePath
        expect(a).toBe(b)
    }

    private fun pathCommandMoveToEquality() {
        expect(PathCommand.MoveTo(1.0, 2.0)).toBe(PathCommand.MoveTo(1.0, 2.0))
    }

    private fun pathCommandMoveToInequality() {
        expect(PathCommand.MoveTo(1.0, 2.0)).not().toBe(PathCommand.MoveTo(1.0, 3.0))
    }

    private fun pathCommandWhenExhaustive() {
        val cmds: List<PathCommand> = listOf(
            PathCommand.MoveTo(0.0, 0.0),
            PathCommand.LineTo(10.0, 0.0),
            PathCommand.ClosePath,
        )
        val kinds = cmds.map { cmd ->
            when (cmd) {
                is PathCommand.MoveTo -> "move"
                is PathCommand.LineTo -> "line"
                is PathCommand.ClosePath -> "close"
            }
        }
        expect(kinds).toBe(listOf("move", "line", "close"))
    }

    // =========================================================================
    // PaintColorRGBA8
    // =========================================================================

    private fun paintColorRGBA8StoresAllFourChannels() {
        val c = PaintColorRGBA8(r = 10, g = 20, b = 30, a = 200)
        expect(c.r).toBe(10)
        expect(c.g).toBe(20)
        expect(c.b).toBe(30)
        expect(c.a).toBe(200)
    }

    private fun paintColorRGBA8Equality() {
        val c1 = PaintColorRGBA8(255, 0, 0, 255)
        val c2 = PaintColorRGBA8(255, 0, 0, 255)
        expect(c1).toBe(c2)
    }

    private fun paintColorRGBA8Inequality() {
        expect(PaintColorRGBA8(255, 0, 0, 255))
            .not()
            .toBe(PaintColorRGBA8(255, 0, 0, 128))
    }

    // =========================================================================
    // parseColorRGBA8
    // =========================================================================

    private fun parseColor3Digit() {
        val c = parseColorRGBA8("#f00")
        expect(c).toBe(PaintColorRGBA8(0xff, 0x00, 0x00, 0xff))
    }

    private fun parseColor4Digit() {
        val c = parseColorRGBA8("#f008")
        expect(c).toBe(PaintColorRGBA8(0xff, 0x00, 0x00, 0x88))
    }

    private fun parseColor6Digit() {
        val c = parseColorRGBA8("#ffffff")
        expect(c).toBe(PaintColorRGBA8(255, 255, 255, 255))
    }

    private fun parseColor8Digit() {
        val c = parseColorRGBA8("#ff000080")
        expect(c).toBe(PaintColorRGBA8(255, 0, 0, 128))
    }

    private fun parseColorCaseInsensitive() {
        expect(parseColorRGBA8("#FFFFFF")).toBe(parseColorRGBA8("#ffffff"))
    }

    private fun parseColorTrimsWhitespace() {
        expect(parseColorRGBA8("#000000")).toBe(parseColorRGBA8("  #000000  "))
    }

    private fun parseColorThrowsWithoutHash() {
        expectThrown { parseColorRGBA8("000000") }.toThrow<IllegalArgumentException>()
    }

    private fun parseColorThrows5Digit() {
        expectThrown { parseColorRGBA8("#12345") }.toThrow<IllegalArgumentException>()
    }

    private fun parseColorBlack() {
        val c = parseColorRGBA8("#000")
        expect(c).toBe(PaintColorRGBA8(0, 0, 0, 255))
    }

    private fun parseColorTransparent() {
        val c = parseColorRGBA8("#00000000")
        expect(c).toBe(PaintColorRGBA8(0, 0, 0, 0))
    }

    // =========================================================================
    // PaintInstruction sealed hierarchy
    // =========================================================================

    private fun paintInstructionRectStoresFields() {
        val r = PaintInstruction.PaintRect(x = 5, y = 10, width = 20, height = 30, fill = "#ff0000")
        expect(r.x).toBe(5)
        expect(r.y).toBe(10)
        expect(r.width).toBe(20)
        expect(r.height).toBe(30)
        expect(r.fill).toBe("#ff0000")
    }

    private fun paintInstructionRectDefaultMetadata() {
        val r = PaintInstruction.PaintRect(0, 0, 10, 10, "#000")
        expect(r.metadata).toBe(emptyMap<String, String>())
    }

    private fun paintInstructionRectCustomMetadata() {
        val r = PaintInstruction.PaintRect(
            0,
            0,
            10,
            10,
            "#000",
            metadata = mapOf("role" to "finder"),
        )
        expect(r.metadata["role"]).toBe("finder")
    }

    private fun paintInstructionPathStoresFields() {
        val cmds = listOf(
            PathCommand.MoveTo(0.0, 0.0),
            PathCommand.LineTo(10.0, 0.0),
            PathCommand.ClosePath,
        )
        val p = PaintInstruction.PaintPath(commands = cmds, fill = "#0000ff")
        expect(p.commands).toBe(cmds)
        expect(p.fill).toBe("#0000ff")
    }

    private fun paintInstructionPathDefaultMetadata() {
        val p = PaintInstruction.PaintPath(emptyList(), "#000")
        expect(p.metadata).toBe(emptyMap<String, String>())
    }

    private fun paintInstructionWhenExhaustive() {
        val instructions: List<PaintInstruction> = listOf(
            PaintInstruction.PaintRect(0, 0, 10, 10, "#000"),
            PaintInstruction.PaintPath(emptyList(), "#fff"),
            PaintInstruction.PaintLine(0.0, 0.0, 1.0, 1.0, "#000", 1.0),
            PaintInstruction.PaintGlyphRun(emptyList(), "font", 1.0, "#000"),
            PaintInstruction.PaintGroup(emptyList()),
            PaintInstruction.PaintClip(0.0, 0.0, 1.0, 1.0, emptyList()),
            PaintInstruction.PaintLayer(emptyList()),
        )
        val kinds = instructions.map { instr ->
            when (instr) {
                is PaintInstruction.PaintRect -> "rect"
                is PaintInstruction.PaintPath -> "path"
                is PaintInstruction.PaintLine -> "line"
                is PaintInstruction.PaintGlyphRun -> "glyph_run"
                is PaintInstruction.PaintGroup -> "group"
                is PaintInstruction.PaintClip -> "clip"
                is PaintInstruction.PaintLayer -> "layer"
            }
        }
        expect(kinds).toBe(listOf("rect", "path", "line", "glyph_run", "group", "clip", "layer"))
    }

    // =========================================================================
    // paintRect helper
    // =========================================================================

    private fun paintRectHelperFields() {
        val r = paintRect(x = 1, y = 2, width = 3, height = 4, fill = "#aabbcc")
        expect(r).toBeInstanceOf<PaintInstruction.PaintRect>()
        expect(r.x).toBe(1)
        expect(r.y).toBe(2)
        expect(r.width).toBe(3)
        expect(r.height).toBe(4)
        expect(r.fill).toBe("#aabbcc")
    }

    private fun paintRectHelperBlankFill() {
        val r = paintRect(0, 0, 10, 10, fill = "")
        expect(r.fill).toBe("#000000")
    }

    private fun paintRectHelperWhitespaceFill() {
        val r = paintRect(0, 0, 10, 10, fill = "   ")
        expect(r.fill).toBe("#000000")
    }

    private fun paintRectHelperDefaults() {
        val r = paintRect(0, 0, 5, 5)
        expect(r.fill).toBe("#000000")
        expect(r.metadata).toBe(emptyMap<String, String>())
    }

    private fun paintRectHelperMetadata() {
        val r = paintRect(0, 0, 10, 10, metadata = mapOf("src" to "qr"))
        expect(r.metadata["src"]).toBe("qr")
    }

    // =========================================================================
    // paintPath helper
    // =========================================================================

    private fun paintPathHelperFields() {
        val cmds = listOf(PathCommand.MoveTo(0.0, 0.0), PathCommand.ClosePath)
        val p = paintPath(commands = cmds, fill = "#123456")
        expect(p).toBeInstanceOf<PaintInstruction.PaintPath>()
        expect(p.commands).toBe(cmds)
        expect(p.fill).toBe("#123456")
    }

    private fun paintPathHelperBlankFill() {
        val p = paintPath(emptyList(), fill = "")
        expect(p.fill).toBe("#000000")
    }

    private fun paintPathHelperMetadata() {
        val p = paintPath(emptyList(), metadata = mapOf("shape" to "hex"))
        expect(p.metadata["shape"]).toBe("hex")
    }

    // =========================================================================
    // createScene helper
    // =========================================================================

    private fun createSceneStoresAllFields() {
        val instructions = listOf(paintRect(0, 0, 10, 10))
        val scene = createScene(
            width = 100,
            height = 200,
            background = "#aabbcc",
            instructions = instructions,
            metadata = mapOf("version" to "1"),
        )
        expect(scene.width).toBe(100)
        expect(scene.height).toBe(200)
        expect(scene.background).toBe("#aabbcc")
        expect(scene.instructions).toBe(instructions)
        expect(scene.metadata["version"]).toBe("1")
    }

    private fun createSceneBlankBackground() {
        val scene = createScene(100, 100, background = "")
        expect(scene.background).toBe("#ffffff")
    }

    private fun createSceneWhitespaceBackground() {
        val scene = createScene(100, 100, background = "   ")
        expect(scene.background).toBe("#ffffff")
    }

    private fun createSceneDefaultInstructions() {
        val scene = createScene(50, 50)
        expect(scene.instructions).toBe(emptyList<PaintInstruction>())
    }

    private fun createSceneDefaultMetadata() {
        val scene = createScene(50, 50)
        expect(scene.metadata).toBe(emptyMap<String, String>())
    }

    // =========================================================================
    // PaintScene data class
    // =========================================================================

    private fun paintSceneEquality() {
        val s1 = PaintScene(100, 100, "#fff", emptyList())
        val s2 = PaintScene(100, 100, "#fff", emptyList())
        expect(s1).toBe(s2)
    }

    private fun paintSceneInequality() {
        val s1 = PaintScene(100, 100, "#fff", emptyList())
        val s2 = PaintScene(200, 100, "#fff", emptyList())
        expect(s1).not().toBe(s2)
    }

    private fun paintSceneCopy() {
        val s1 = PaintScene(100, 200, "#fff", emptyList())
        val s2 = s1.copy(width = 300)
        expect(s2.width).toBe(300)
        expect(s2.height).toBe(200)
        expect(s2.background).toBe("#fff")
    }

    // =========================================================================
    // Integration: full scene with mixed instructions
    // =========================================================================

    private fun fullSceneWithRectAndPath() {
        val hexCommands = (0 until 6).map { i ->
            val angle = Math.toRadians(i * 60.0)
            val r = 6.0
            if (i == 0) {
                PathCommand.MoveTo(50.0 + r * kotlin.math.cos(angle), 50.0 + r * kotlin.math.sin(angle))
            } else {
                PathCommand.LineTo(50.0 + r * kotlin.math.cos(angle), 50.0 + r * kotlin.math.sin(angle))
            }
        } + listOf(PathCommand.ClosePath)

        val instructions = listOf(
            paintRect(0, 0, 210, 210, fill = "#ffffff"),
            paintRect(10, 10, 10, 10, fill = "#000000"),
            paintPath(hexCommands, fill = "#1a1a1a"),
        )

        val scene = createScene(width = 210, height = 210, instructions = instructions)

        expect(scene.width).toBe(210)
        expect(scene.height).toBe(210)
        expect(scene.instructions.size).toBe(3)
        expect(scene.instructions[0]).toBeInstanceOf<PaintInstruction.PaintRect>()
        expect(scene.instructions[1]).toBeInstanceOf<PaintInstruction.PaintRect>()
        expect(scene.instructions[2]).toBeInstanceOf<PaintInstruction.PaintPath>()

        val path = scene.instructions[2] as PaintInstruction.PaintPath
        expect(path.commands.size).toBe(7)
        expect(path.commands.first()).toBeInstanceOf<PathCommand.MoveTo>()
        expect(path.commands.last()).toBeInstanceOf<PathCommand.ClosePath>()
    }

    private fun sceneInstructionListCopy() {
        val original = createScene(
            100,
            100,
            instructions = listOf(paintRect(0, 0, 10, 10)),
        )
        val modified = original.copy(width = 200)
        expect(modified.instructions.size).toBe(1)
        expect(original.instructions.size).toBe(1)
    }

    // =========================================================================
    // Edge cases
    // =========================================================================

    private fun paintRectZeroDimensions() {
        val r = paintRect(0, 0, 0, 0)
        expect(r.width).toBe(0)
        expect(r.height).toBe(0)
    }

    private fun paintPathEmptyCommands() {
        val p = paintPath(emptyList())
        expect(p.commands.isEmpty()).toBeTrue()
    }

    private fun createSceneZeroDimensions() {
        val scene = createScene(0, 0)
        expect(scene.width).toBe(0)
        expect(scene.height).toBe(0)
    }

    private fun parseColorMixedCase() {
        val c = parseColorRGBA8("#AaBb11FF")
        expect(c.r).toBe(0xAA)
        expect(c.g).toBe(0xBB)
        expect(c.b).toBe(0x11)
        expect(c.a).toBe(0xFF)
    }

    // =========================================================================
    // PaintRect stroke (P2D02 extension)
    // =========================================================================

    private fun paintRectStrokeDefaults() {
        val r = PaintInstruction.PaintRect(0, 0, 10, 10, "#000")
        expect(r.stroke).toBe("")
        expect(r.strokeWidth).toBe(0.0)
    }

    private fun paintRectStrokeStored() {
        val r = PaintInstruction.PaintRect(0, 0, 10, 10, "", stroke = "#000000", strokeWidth = 1.5)
        expect(r.stroke).toBe("#000000")
        expect(r.strokeWidth).toBe(1.5)
    }

    // =========================================================================
    // Transform2D
    // =========================================================================

    private fun transform2dIdentityTrue() {
        expect(Transform2D.IDENTITY.isIdentity()).toBeTrue()
    }

    private fun transform2dIdentityFalse() {
        expect(Transform2D(2.0, 0.0, 0.0, 1.0, 0.0, 0.0).isIdentity()).toBeFalse()
    }

    // =========================================================================
    // PaintGlyphPlacement
    // =========================================================================

    private fun paintGlyphPlacementStoresFields() {
        val p = PaintGlyphPlacement('h'.code, 8.0, 16.0)
        expect(p.glyphId).toBe('h'.code)
        expect(p.x).toBe(8.0)
        expect(p.y).toBe(16.0)
    }

    // =========================================================================
    // PaintInstruction.PaintLine
    // =========================================================================

    private fun paintLineStoresFields() {
        val line = paintLine(0.0, 0.0, 10.0, 20.0, "#000000", 1.0)
        expect(line.x1).toBe(0.0)
        expect(line.y1).toBe(0.0)
        expect(line.x2).toBe(10.0)
        expect(line.y2).toBe(20.0)
        expect(line.stroke).toBe("#000000")
        expect(line.strokeWidth).toBe(1.0)
    }

    // =========================================================================
    // PaintInstruction.PaintGlyphRun
    // =========================================================================

    private fun paintGlyphRunStoresFields() {
        val glyphs = listOf(PaintGlyphPlacement('h'.code, 0.0, 0.0), PaintGlyphPlacement('i'.code, 8.0, 0.0))
        val run = paintGlyphRun(glyphs, "terminal-mono", 16.0, "#000000")
        expect(run.glyphs.size).toBe(2)
        expect(run.fontRef).toBe("terminal-mono")
        expect(run.fontSize).toBe(16.0)
        expect(run.fill).toBe("#000000")
    }

    // =========================================================================
    // PaintInstruction.PaintGroup
    // =========================================================================

    private fun paintGroupDefaults() {
        val group = paintGroup(emptyList())
        expect(group.transform).toBeNull()
        expect(group.opacity).toBeNull()
    }

    private fun paintGroupPreservesChildren() {
        val rect = PaintInstruction.PaintRect(0, 0, 1, 1, "#000")
        val group = paintGroup(listOf(rect))
        expect(group.children.size).toBe(1)
        expect(group.children[0]).toBe(rect)
    }

    private fun paintGroupExplicitTransformAndOpacity() {
        val group = PaintInstruction.PaintGroup(
            emptyList(),
            transform = Transform2D(2.0, 0.0, 0.0, 2.0, 0.0, 0.0),
            opacity = 0.5,
        )
        expect(group.transform?.a).toBe(2.0)
        expect(group.opacity).toBe(0.5)
    }

    // =========================================================================
    // PaintInstruction.PaintClip
    // =========================================================================

    private fun paintClipStoresBoundsAndChildren() {
        val glyph = paintGlyphRun(listOf(PaintGlyphPlacement('a'.code, 0.0, 0.0)), "font", 1.0, "#000")
        val clip = paintClip(0.0, 0.0, 8.0, 16.0, listOf(glyph))
        expect(clip.x).toBe(0.0)
        expect(clip.y).toBe(0.0)
        expect(clip.width).toBe(8.0)
        expect(clip.height).toBe(16.0)
        expect(clip.children.size).toBe(1)
    }

    // =========================================================================
    // PaintInstruction.PaintLayer
    // =========================================================================

    private fun paintLayerDefaults() {
        val layer = paintLayer(emptyList())
        expect(layer.hasFilters).toBeFalse()
        expect(layer.blendMode).toBeNull()
        expect(layer.opacity).toBeNull()
        expect(layer.transform).toBeNull()
    }

    private fun paintLayerHasFiltersExplicit() {
        val layer = PaintInstruction.PaintLayer(emptyList(), hasFilters = true)
        expect(layer.hasFilters).toBeTrue()
    }
}
