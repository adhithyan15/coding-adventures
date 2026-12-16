package com.codingadventures.cowsay

import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict

import com.codingadventures.clibuilder.ParseOutcome
import com.codingadventures.clibuilder.ParseResult
import com.codingadventures.clibuilder.Parser
import com.codingadventures.paintinstructions.PaintInstruction
import com.codingadventures.paintvmascii.PaintVmAsciiResult
import java.nio.file.Files
import java.nio.file.Path

class CowsayTest {

    private fun writeCow(dir: Path, name: String, contents: String) {
        Files.writeString(dir.resolve("$name.cow"), contents)
    }

    private fun resolveRepoRoot(): Path = findRepoRoot(Path.of("").toAbsolutePath())

    // -------------------------------------------------------------------
    // wrapText
    // -------------------------------------------------------------------

    fun `does not wrap short text`() {
        assertEquals(listOf("hello"), wrapText("hello", 40))
    }

    fun `wraps long text at word boundaries`() {
        assertEquals(listOf("the quick", "brown fox", "jumps over"), wrapText("the quick brown fox jumps over", 10))
    }

    fun `returns an empty line for empty text`() {
        assertEquals(listOf(""), wrapText("", 40))
    }

    fun `keeps a single word longer than the width whole`() {
        assertEquals(listOf("supercalifragilisticexpialidocious"), wrapText("supercalifragilisticexpialidocious", 5))
    }

    // -------------------------------------------------------------------
    // formatBubble
    // -------------------------------------------------------------------

    fun `returns empty string for no lines`() {
        assertEquals("", formatBubble(emptyList(), false))
    }

    fun `draws a single-line speech bubble`() {
        assertEquals(" ____\n< hi >\n ----", formatBubble(listOf("hi"), false))
    }

    fun `draws a single-line thought bubble`() {
        assertEquals(" ____\n( hi )\n ----", formatBubble(listOf("hi"), true))
    }

    fun `draws a multi-line speech bubble with slash pipe backslash borders`() {
        assertEquals(
            " _______\n/ one   \\\n| two   |\n\\ three /\n -------",
            formatBubble(listOf("one", "two", "three"), false),
        )
    }

    fun `draws a multi-line thought bubble with parens on every line`() {
        assertEquals(" _____\n( one )\n( two )\n -----", formatBubble(listOf("one", "two"), true))
    }

    // -------------------------------------------------------------------
    // normalizeTwoChars
    // -------------------------------------------------------------------

    fun `pads a one-character value`() {
        assertEquals("o ", normalizeTwoChars("o"))
    }

    fun `pads an empty value`() {
        assertEquals("  ", normalizeTwoChars(""))
    }

    fun `leaves a two-character value unchanged`() {
        assertEquals("oo", normalizeTwoChars("oo"))
    }

    fun `truncates a longer value`() {
        assertEquals("oo", normalizeTwoChars("ooo"))
    }

    // -------------------------------------------------------------------
    // resolveEyesAndTongue
    // -------------------------------------------------------------------

    fun `keeps base values when no modes are active`() {
        val result = resolveEyesAndTongue("oo", "  ", emptyList())
        assertEquals("oo", result.eyes)
        assertEquals("  ", result.tongue)
    }

    fun `borg overrides eyes only`() {
        val result = resolveEyesAndTongue("oo", "  ", listOf("borg"))
        assertEquals("==", result.eyes)
        assertEquals("  ", result.tongue)
    }

    fun `dead overrides both eyes and tongue`() {
        val result = resolveEyesAndTongue("oo", "  ", listOf("dead"))
        assertEquals("XX", result.eyes)
        assertEquals("U ", result.tongue)
    }

    fun `stoned overrides both eyes and tongue`() {
        val result = resolveEyesAndTongue("oo", "  ", listOf("stoned"))
        assertEquals("xx", result.eyes)
        assertEquals("U ", result.tongue)
    }

    fun `ignores an unknown mode`() {
        val result = resolveEyesAndTongue("oo", "  ", listOf("not-a-real-mode"))
        assertEquals("oo", result.eyes)
        assertEquals("  ", result.tongue)
    }

    // -------------------------------------------------------------------
    // loadCow
    // -------------------------------------------------------------------

    fun `loads the body between heredoc markers`(dir: Path) {
        writeCow(dir, "default", "\$the_cow = <<EOC;\n  \$thoughts   ^__^\n   (\$eyes)\nEOC\n")
        assertEquals("  \$thoughts   ^__^\n   (\$eyes)\n", loadCow("default", dir))
    }

    fun `falls back to default cow when the named cow is missing`(dir: Path) {
        writeCow(dir, "default", "\$the_cow = <<EOC;\nfallback\nEOC\n")
        assertEquals("fallback\n", loadCow("does-not-exist", dir))
    }

    fun `falls back to default cow instead of escaping via traversal`(dir: Path, outsideDir: Path) {
        writeCow(dir, "default", "\$the_cow = <<EOC;\nfallback\nEOC\n")
        writeCow(outsideDir, "secret", "\$the_cow = <<EOC;\nSECRET\nEOC\n")
        writeCow(outsideDir, "outside", "\$the_cow = <<EOC;\nSECRET\nEOC\n")
        for (malicious in listOf("../../../../../../etc/passwd", "..\\..\\..\\secret", "../outside")) {
            assertEquals("fallback\n", loadCow(malicious, dir), "for input: $malicious")
        }
    }

    fun `falls back to default cow instead of following a rooted path override`(dir: Path, outsideDir: Path) {
        writeCow(dir, "default", "\$the_cow = <<EOC;\nfallback\nEOC\n")
        val rootedTarget = outsideDir.resolve("win.cow")
        Files.writeString(rootedTarget, "\$the_cow = <<EOC;\nSECRET\nEOC\n")
        val rootedName = outsideDir.resolve("win").toString()
        assertEquals("fallback\n", loadCow(rootedName, dir))
    }

    // -------------------------------------------------------------------
    // composeContent
    // -------------------------------------------------------------------

    private fun baseInvocation() = CowsayInvocation("hi", "oo", "  ", emptyList(), false, 40, false, "default")

    fun `composes bubble and cow with substitutions`(dir: Path) {
        writeCow(dir, "default", "\$the_cow = <<EOC;\n\$thoughts \$eyes \$tongue\nEOC\n")
        assertEquals(" ____\n< hi >\n ----\n\\ oo   \n", composeContent(baseInvocation(), dir))
    }

    fun `think mode uses o for thoughts and a paren bubble`(dir: Path) {
        writeCow(dir, "default", "\$the_cow = <<EOC;\n\$thoughts \$eyes \$tongue\nEOC\n")
        val invocation = baseInvocation().copy(think = true)
        assertEquals(" ____\n( hi )\n ----\no oo   \n", composeContent(invocation, dir))
    }

    fun `a mode flag overrides eyes and tongue in the cow template`(dir: Path) {
        writeCow(dir, "default", "\$the_cow = <<EOC;\n\$thoughts \$eyes \$tongue\nEOC\n")
        val invocation = baseInvocation().copy(activeModes = listOf("dead"))
        assertEquals(" ____\n< hi >\n ----\n\\ XX U \n", composeContent(invocation, dir))
    }

    // -------------------------------------------------------------------
    // buildScene
    // -------------------------------------------------------------------

    fun `creates one glyph_run per non-blank line with correct placements`() {
        val scene = buildScene("hi\n\nyo")
        val runs = scene.instructions.filterIsInstance<PaintInstruction.PaintGlyphRun>()
        assertEquals(2, runs.size)
        assertEquals(listOf('h'.code, 'i'.code), runs[0].glyphs.map { it.glyphId })
        assertEquals(listOf(0.0, SCALE_X), runs[0].glyphs.map { it.x })
        assertEquals(listOf('y'.code, 'o'.code), runs[1].glyphs.map { it.glyphId })
        assertEquals(listOf(2 * SCALE_Y, 2 * SCALE_Y), runs[1].glyphs.map { it.y })
    }

    fun `skips spaces rather than placing them`() {
        val scene = buildScene("a b")
        val runs = scene.instructions.filterIsInstance<PaintInstruction.PaintGlyphRun>()
        assertEquals(1, runs.size)
        assertEquals(2, runs[0].glyphs.size)
    }

    fun `covers all lines in the scene dimensions`() {
        val scene = buildScene("abc\nde")
        assertEquals((3 * SCALE_X).toInt(), scene.width)
        assertEquals((2 * SCALE_Y).toInt(), scene.height)
    }

    // -------------------------------------------------------------------
    // render round trip
    // -------------------------------------------------------------------

    fun `round-trips simple single-line text`() {
        val scene = buildScene("hi")
        val result = com.codingadventures.paintvmascii.render(scene, com.codingadventures.paintvmascii.AsciiOptions(SCALE_X.toInt(), SCALE_Y.toInt()))
        val ok = assertIs<PaintVmAsciiResult.Ok>(result)
        assertEquals("hi", ok.text)
    }

    fun `round-trips a bubble and cow block trimming the trailing blank line`() {
        val content = " ____\n< hi >\n ----\n\\   ^__^\n"
        val scene = buildScene(content)
        val result = com.codingadventures.paintvmascii.render(scene, com.codingadventures.paintvmascii.AsciiOptions(SCALE_X.toInt(), SCALE_Y.toInt()))
        val ok = assertIs<PaintVmAsciiResult.Ok>(result)
        assertEquals(" ____\n< hi >\n ----\n\\   ^__^", ok.text)
    }

    // -------------------------------------------------------------------
    // CLI glue
    // -------------------------------------------------------------------

    fun `isListRequested is true when the flag is present`() {
        assertTrue(isListRequested(mapOf("list" to true)))
    }

    fun `isListRequested is false when the flag is absent`() {
        assertEquals(false, isListRequested(emptyMap()))
    }

    fun `resolveMessageFromArguments joins positional words`() {
        assertEquals("hello there", resolveMessageFromArguments(mapOf("message" to listOf("hello", "there"))))
    }

    fun `resolveMessageFromArguments returns null when arguments is empty`() {
        assertEquals(null, resolveMessageFromArguments(emptyMap()))
    }

    fun `resolveMessageFromArguments returns null when the message list is empty`() {
        assertEquals(null, resolveMessageFromArguments(mapOf("message" to emptyList<Any?>())))
    }

    fun `buildInvocation uses defaults when no flags are set`() {
        val invocation = buildInvocation("hi", emptyMap())
        assertEquals("hi", invocation.message)
        assertEquals("oo", invocation.eyes)
        assertEquals("  ", invocation.tongue)
        assertEquals("default", invocation.cowFile)
        assertEquals(false, invocation.noWrap)
        assertEquals(false, invocation.think)
        assertEquals(40, invocation.width)
        assertTrue(invocation.activeModes.isEmpty())
    }

    fun `buildInvocation honors explicit flags`() {
        val flags = mapOf(
            "eyes" to "^^",
            "tongue" to "vv",
            "cowfile" to "dragon",
            "nowrap" to true,
            "think" to true,
            "width" to 20L,
            "borg" to true,
        )
        val invocation = buildInvocation("hi", flags)
        assertEquals("^^", invocation.eyes)
        assertEquals("vv", invocation.tongue)
        assertEquals("dragon", invocation.cowFile)
        assertTrue(invocation.noWrap)
        assertTrue(invocation.think)
        assertEquals(20, invocation.width)
        assertEquals(listOf("borg"), invocation.activeModes)
    }

    fun `buildInvocation clamps a very large width and rejects a negative width`() {
        assertEquals(Int.MAX_VALUE, buildInvocation("hi", mapOf("width" to 99_999_999_999L)).width)
        assertEquals(1, buildInvocation("hi", mapOf("width" to -5L)).width)
    }

    fun `listCowFiles returns sorted basenames`(dir: Path) {
        writeCow(dir, "tux", "")
        writeCow(dir, "default", "")
        writeCow(dir, "dragon", "")
        assertEquals(listOf("default", "dragon", "tux"), listCowFiles(dir))
    }

    // -------------------------------------------------------------------
    // CliBuilder argv convention
    // -------------------------------------------------------------------

    // Regression test: this Kotlin CliBuilder's Parser.parse() DOES expect
    // a leading program-name placeholder (it reads argv.first() as the
    // program name and errors if argv is empty), matching the C/Go
    // convention. Verified against the real Parser, not just hand-built
    // flags/arguments maps.
    fun `does not drop the first token when a program-name placeholder is prepended`() {
        val repoRoot = resolveRepoRoot()
        val specPath = repoRoot.resolve("code").resolve("specs").resolve("cowsay.json")

        val outcome1: ParseOutcome = Parser(specPath.toString(), listOf("cowsay", "hello")).parse()
        val result1 = assertIs<ParseResult>(outcome1)
        assertEquals("hello", resolveMessageFromArguments(result1.arguments))

        val outcome2: ParseOutcome = Parser(specPath.toString(), listOf("cowsay", "hello", "world")).parse()
        val result2 = assertIs<ParseResult>(outcome2)
        assertEquals("hello world", resolveMessageFromArguments(result2.arguments))
    }

    // -------------------------------------------------------------------
    // end-to-end golden output
    // -------------------------------------------------------------------

    fun `resolves the real cows directory`() {
        val repoRoot = resolveRepoRoot()
        val cowsDir = repoRoot.resolve("code").resolve("specs").resolve("cows")
        assertTrue(listCowFiles(cowsDir).contains("default"))
    }

    fun `default cow speaking Hello World`() {
        val repoRoot = resolveRepoRoot()
        val cowsDir = repoRoot.resolve("code").resolve("specs").resolve("cows")
        val invocation = CowsayInvocation("Hello, World!", "oo", "  ", emptyList(), false, 40, false, "default")
        val result = render(invocation, cowsDir)
        val ok = assertIs<PaintVmAsciiResult.Ok>(result)
        assertEquals(
            listOf(
                " _______________",
                "< Hello, World! >",
                " ---------------",
                "        \\   ^__^",
                "         \\  (oo)\\_______",
                "            (__)\\       )\\/\\",
                "                ||----w |",
                "                ||     ||",
            ).joinToString("\n"),
            ok.text,
        )
    }

    fun `borg mode thinking with the default cow`() {
        val repoRoot = resolveRepoRoot()
        val cowsDir = repoRoot.resolve("code").resolve("specs").resolve("cows")
        val invocation = CowsayInvocation("beep", "oo", "  ", listOf("borg"), false, 40, true, "default")
        val result = render(invocation, cowsDir)
        val ok = assertIs<PaintVmAsciiResult.Ok>(result)
        assertEquals(
            listOf(
                " ______",
                "( beep )",
                " ------",
                "        o   ^__^",
                "         o  (==)\\_______",
                "            (__)\\       )\\/\\",
                "                ||----w |",
                "                ||     ||",
            ).joinToString("\n"),
            ok.text,
        )
    }
}

/** Registers every case of [CowsayTest] on test-bootstrap's L0 suite (one fresh instance per case). */
fun registerCowsayTest(suite: Suite) {
    suite.add("cowsay/does_not_wrap_short_text") {
        CowsayTest().`does not wrap short text`()
        Verdict.Pass
    }
    suite.add("cowsay/wraps_long_text_at_word_boundaries") {
        CowsayTest().`wraps long text at word boundaries`()
        Verdict.Pass
    }
    suite.add("cowsay/returns_an_empty_line_for_empty_text") {
        CowsayTest().`returns an empty line for empty text`()
        Verdict.Pass
    }
    suite.add("cowsay/keeps_a_single_word_longer_than_the_width_whole") {
        CowsayTest().`keeps a single word longer than the width whole`()
        Verdict.Pass
    }
    suite.add("cowsay/returns_empty_string_for_no_lines") {
        CowsayTest().`returns empty string for no lines`()
        Verdict.Pass
    }
    suite.add("cowsay/draws_a_single-line_speech_bubble") {
        CowsayTest().`draws a single-line speech bubble`()
        Verdict.Pass
    }
    suite.add("cowsay/draws_a_single-line_thought_bubble") {
        CowsayTest().`draws a single-line thought bubble`()
        Verdict.Pass
    }
    suite.add("cowsay/draws_a_multi-line_speech_bubble_with_slash_pipe_backslash_borders") {
        CowsayTest().`draws a multi-line speech bubble with slash pipe backslash borders`()
        Verdict.Pass
    }
    suite.add("cowsay/draws_a_multi-line_thought_bubble_with_parens_on_every_line") {
        CowsayTest().`draws a multi-line thought bubble with parens on every line`()
        Verdict.Pass
    }
    suite.add("cowsay/pads_a_one-character_value") {
        CowsayTest().`pads a one-character value`()
        Verdict.Pass
    }
    suite.add("cowsay/pads_an_empty_value") {
        CowsayTest().`pads an empty value`()
        Verdict.Pass
    }
    suite.add("cowsay/leaves_a_two-character_value_unchanged") {
        CowsayTest().`leaves a two-character value unchanged`()
        Verdict.Pass
    }
    suite.add("cowsay/truncates_a_longer_value") {
        CowsayTest().`truncates a longer value`()
        Verdict.Pass
    }
    suite.add("cowsay/keeps_base_values_when_no_modes_are_active") {
        CowsayTest().`keeps base values when no modes are active`()
        Verdict.Pass
    }
    suite.add("cowsay/borg_overrides_eyes_only") {
        CowsayTest().`borg overrides eyes only`()
        Verdict.Pass
    }
    suite.add("cowsay/dead_overrides_both_eyes_and_tongue") {
        CowsayTest().`dead overrides both eyes and tongue`()
        Verdict.Pass
    }
    suite.add("cowsay/stoned_overrides_both_eyes_and_tongue") {
        CowsayTest().`stoned overrides both eyes and tongue`()
        Verdict.Pass
    }
    suite.add("cowsay/ignores_an_unknown_mode") {
        CowsayTest().`ignores an unknown mode`()
        Verdict.Pass
    }
    suite.add("cowsay/loads_the_body_between_heredoc_markers") {
        withTempDirs(1) { ds -> CowsayTest().`loads the body between heredoc markers`(ds[0]) }
        Verdict.Pass
    }
    suite.add("cowsay/falls_back_to_default_cow_when_the_named_cow_is_missing") {
        withTempDirs(1) { ds -> CowsayTest().`falls back to default cow when the named cow is missing`(ds[0]) }
        Verdict.Pass
    }
    suite.add("cowsay/falls_back_to_default_cow_instead_of_escaping_via_traversal") {
        withTempDirs(2) { ds -> CowsayTest().`falls back to default cow instead of escaping via traversal`(ds[0], ds[1]) }
        Verdict.Pass
    }
    suite.add("cowsay/falls_back_to_default_cow_instead_of_following_a_rooted_path_override") {
        withTempDirs(2) { ds -> CowsayTest().`falls back to default cow instead of following a rooted path override`(ds[0], ds[1]) }
        Verdict.Pass
    }
    suite.add("cowsay/composes_bubble_and_cow_with_substitutions") {
        withTempDirs(1) { ds -> CowsayTest().`composes bubble and cow with substitutions`(ds[0]) }
        Verdict.Pass
    }
    suite.add("cowsay/think_mode_uses_o_for_thoughts_and_a_paren_bubble") {
        withTempDirs(1) { ds -> CowsayTest().`think mode uses o for thoughts and a paren bubble`(ds[0]) }
        Verdict.Pass
    }
    suite.add("cowsay/a_mode_flag_overrides_eyes_and_tongue_in_the_cow_template") {
        withTempDirs(1) { ds -> CowsayTest().`a mode flag overrides eyes and tongue in the cow template`(ds[0]) }
        Verdict.Pass
    }
    suite.add("cowsay/creates_one_glyph_run_per_non-blank_line_with_correct_placements") {
        CowsayTest().`creates one glyph_run per non-blank line with correct placements`()
        Verdict.Pass
    }
    suite.add("cowsay/skips_spaces_rather_than_placing_them") {
        CowsayTest().`skips spaces rather than placing them`()
        Verdict.Pass
    }
    suite.add("cowsay/covers_all_lines_in_the_scene_dimensions") {
        CowsayTest().`covers all lines in the scene dimensions`()
        Verdict.Pass
    }
    suite.add("cowsay/round-trips_simple_single-line_text") {
        CowsayTest().`round-trips simple single-line text`()
        Verdict.Pass
    }
    suite.add("cowsay/round-trips_a_bubble_and_cow_block_trimming_the_trailing_blank_line") {
        CowsayTest().`round-trips a bubble and cow block trimming the trailing blank line`()
        Verdict.Pass
    }
    suite.add("cowsay/isListRequested_is_true_when_the_flag_is_present") {
        CowsayTest().`isListRequested is true when the flag is present`()
        Verdict.Pass
    }
    suite.add("cowsay/isListRequested_is_false_when_the_flag_is_absent") {
        CowsayTest().`isListRequested is false when the flag is absent`()
        Verdict.Pass
    }
    suite.add("cowsay/resolveMessageFromArguments_joins_positional_words") {
        CowsayTest().`resolveMessageFromArguments joins positional words`()
        Verdict.Pass
    }
    suite.add("cowsay/resolveMessageFromArguments_returns_null_when_arguments_is_empty") {
        CowsayTest().`resolveMessageFromArguments returns null when arguments is empty`()
        Verdict.Pass
    }
    suite.add("cowsay/resolveMessageFromArguments_returns_null_when_the_message_list_is_empty") {
        CowsayTest().`resolveMessageFromArguments returns null when the message list is empty`()
        Verdict.Pass
    }
    suite.add("cowsay/buildInvocation_uses_defaults_when_no_flags_are_set") {
        CowsayTest().`buildInvocation uses defaults when no flags are set`()
        Verdict.Pass
    }
    suite.add("cowsay/buildInvocation_honors_explicit_flags") {
        CowsayTest().`buildInvocation honors explicit flags`()
        Verdict.Pass
    }
    suite.add("cowsay/buildInvocation_clamps_a_very_large_width_and_rejects_a_negative_width") {
        CowsayTest().`buildInvocation clamps a very large width and rejects a negative width`()
        Verdict.Pass
    }
    suite.add("cowsay/listCowFiles_returns_sorted_basenames") {
        withTempDirs(1) { ds -> CowsayTest().`listCowFiles returns sorted basenames`(ds[0]) }
        Verdict.Pass
    }
    suite.add("cowsay/does_not_drop_the_first_token_when_a_program-name_placeholder_is_prepended") {
        CowsayTest().`does not drop the first token when a program-name placeholder is prepended`()
        Verdict.Pass
    }
    suite.add("cowsay/resolves_the_real_cows_directory") {
        CowsayTest().`resolves the real cows directory`()
        Verdict.Pass
    }
    suite.add("cowsay/default_cow_speaking_Hello_World") {
        CowsayTest().`default cow speaking Hello World`()
        Verdict.Pass
    }
    suite.add("cowsay/borg_mode_thinking_with_the_default_cow") {
        CowsayTest().`borg mode thinking with the default cow`()
        Verdict.Pass
    }
}
