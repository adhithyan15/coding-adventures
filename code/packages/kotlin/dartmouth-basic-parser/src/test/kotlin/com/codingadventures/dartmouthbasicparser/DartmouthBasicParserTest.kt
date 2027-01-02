package com.codingadventures.dartmouthbasicparser

import com.codingadventures.dartmouthbasiclexer.DartmouthBasicLexer
import com.codingadventures.lexer.Token
import com.codingadventures.lexer.TokenType
import com.codingadventures.parser.ASTNode
import com.codingadventures.testbootstrap.corpusjson.StrictJson
import com.codingadventures.testbootstrap.prng.SplitMix64
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import java.nio.file.Files
import java.nio.file.Path
import kotlin.system.exitProcess

private val CORPUS_PATH: Path = Path.of("../../../specs/fixtures/dartmouth-basic-v1/cases.json")

fun main(args: Array<String>) {
    val suite = Suite()
    suite.add("sealed-exceptions/payload-blind") { testSealedExceptions() }
    suite.add("corpus/dartmouth-basic-v1") { testCorpus() }
    suite.add("security/5-class-showcase") { testSecurityShowcase() }
    suite.add("pbt/splitmix64-200") { testPbt() }
    suite.add("fuzz/mutation-10000") { testFuzz() }
    exitProcess(L0Runner.runMain(suite, args))
}

private fun testSealedExceptions(): Verdict {
    val variants = listOf(
        DartmouthBasicParseException.NullInputException(),
        DartmouthBasicParseException.SourceTooLargeException(),
        DartmouthBasicParseException.InvalidSurrogatesException(),
        DartmouthBasicParseException.LexicalErrorException(),
        DartmouthBasicParseException.TokenCountExceededException(),
        DartmouthBasicParseException.NestingTooDeepException(),
        DartmouthBasicParseException.SyntaxErrorException(),
        DartmouthBasicParseException.GrammarLoadFailedException(),
    )
    for (err in variants) {
        val mapped = when (err) {
            is DartmouthBasicParseException.NullInputException -> "NULL_INPUT"
            is DartmouthBasicParseException.SourceTooLargeException -> "SOURCE_TOO_LARGE"
            is DartmouthBasicParseException.InvalidSurrogatesException -> "INVALID_SURROGATES"
            is DartmouthBasicParseException.LexicalErrorException -> "LEXICAL_ERROR"
            is DartmouthBasicParseException.TokenCountExceededException -> "TOKEN_COUNT_EXCEEDED"
            is DartmouthBasicParseException.NestingTooDeepException -> "NESTING_TOO_DEEP"
            is DartmouthBasicParseException.SyntaxErrorException -> "SYNTAX_ERROR"
            is DartmouthBasicParseException.GrammarLoadFailedException -> "GRAMMAR_LOAD_FAILED"
        }
        if (mapped != err.kind.name) {
            return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "mismatch for ${err.code}")
        }
        if (err.message?.startsWith("${Messages.EXCEPTION_PREFIX}[${err.code}]: ") != true) {
            return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "bad message format")
        }
        if (err.diagnostic.isEmpty()) {
            return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "empty diagnostic")
        }
    }
    if (DartmouthBasicParser.loadParserGrammar().rules.isEmpty()) {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "empty parser grammar")
    }
    return Verdict.Pass
}

@Suppress("UNCHECKED_CAST")
private fun testCorpus(): Verdict {
    val doc = try {
        StrictJson.parse(Files.readAllBytes(CORPUS_PATH)) as Map<String, Any?>
    } catch (_: Throwable) {
        return Verdict.Fail(FailureIds.CORPUS_MALFORMED, "unable to read corpus")
    }
    val cases = doc["cases"] as List<Map<String, Any?>>
    if (cases.size != 36) {
        return Verdict.Fail(FailureIds.CORPUS_MISMATCH, "expected 36 vectors, got ${cases.size}")
    }
    for (c in cases) {
        val id = c["id"] as String
        val source = c["source"] as String
        val outcome = c["outcome"] as String
        if (outcome == "error") {
            val mapped = when (c["error_kind"] as String) {
                "syntaxError" -> ErrorKind.SYNTAX_ERROR
                "lexicalError" -> ErrorKind.LEXICAL_ERROR
                "nestingTooDeep" -> ErrorKind.NESTING_TOO_DEEP
                else -> ErrorKind.SYNTAX_ERROR
            }
            val v = expectThrows({ DartmouthBasicParser.parseDartmouthBasic(source) }, mapped, id)
            if (v != Verdict.Pass) return v
            continue
        }
        val root = DartmouthBasicParser.parseDartmouthBasic(source)
        val expectedRoot = c["expected_root"] as String
        if (root.ruleName != expectedRoot) {
            return Verdict.Fail(FailureIds.CORPUS_MISMATCH, "$id root mismatch")
        }
        val expectedLines = (c["expected_line_count"] as StrictJson.JsonNumber).text().toInt()
        val lines = childNodes(root, "line")
        if (lines.size != expectedLines) {
            return Verdict.Fail(FailureIds.CORPUS_MISMATCH, "$id line count mismatch: ${lines.size}")
        }
        val expectedStmtRule = c["expected_stmt_rule"] as? String
        if (expectedStmtRule != null) {
            val stmtNode = findFirstRule(lines[0], "statement")
            if (stmtNode == null || findFirstRule(stmtNode, expectedStmtRule) == null) {
                return Verdict.Fail(FailureIds.CORPUS_MISMATCH, "$id missing stmt rule $expectedStmtRule")
            }
        }
        if (c["check_right_assoc_power"] as? Boolean == true) {
            val outerPower = findFirstRule(lines[0], "power")
                ?: return Verdict.Fail(FailureIds.CORPUS_MISMATCH, "$id missing outer power")
            val hasInner = outerPower.children.any { it is ASTNode && it.ruleName == "power" }
            if (!hasInner) {
                return Verdict.Fail(FailureIds.CORPUS_MISMATCH, "$id power is not right-associative")
            }
        }
    }
    return Verdict.Pass
}

private fun testSecurityShowcase(): Verdict {
    var v = expectThrows({ DartmouthBasicParser.parseDartmouthBasic(null) }, ErrorKind.NULL_INPUT, "null source")
    if (v != Verdict.Pass) return v
    v = expectThrows({ DartmouthBasicParser.parseDartmouthBasicTokens(null) }, ErrorKind.NULL_INPUT, "null tokens")
    if (v != Verdict.Pass) return v
    v = expectThrows({ DartmouthBasicParser.parseDartmouthBasicTokens(listOf(null)) }, ErrorKind.NULL_INPUT, "null token")
    if (v != Verdict.Pass) return v
    v = expectThrows({ DartmouthBasicParser.parseDartmouthBasicTokens(emptyList()) }, ErrorKind.SYNTAX_ERROR, "empty tokens")
    if (v != Verdict.Pass) return v
    v = expectThrows(
        { DartmouthBasicParser.parseDartmouthBasic(" ".repeat(Constants.MAX_SOURCE_LENGTH + 1)) },
        ErrorKind.SOURCE_TOO_LARGE,
        "oversized",
    )
    if (v != Verdict.Pass) return v

    if (DartmouthBasicParser.parseDartmouthBasic("10 PRINT \"\uD83C\uDF89\"\n").ruleName != "program") {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "valid astral pair failed")
    }
    for (bad in listOf("10 PRINT \"\uD800\"\n", "10 PRINT \"\uD800", "10 PRINT \"\uDC00\"\n")) {
        v = expectThrows({ DartmouthBasicParser.parseDartmouthBasic(bad) }, ErrorKind.INVALID_SURROGATES, "surrogate")
        if (v != Verdict.Pass) return v
    }

    val tooMany = List(Constants.MAX_TOKEN_COUNT + 1) { i ->
        Token(TokenType.GRAMMAR, "1", 1, i + 1, Constants.TOKEN_TYPE_NUMBER)
    }
    v = expectThrows({ DartmouthBasicParser.parseDartmouthBasicTokens(tooMany) }, ErrorKind.TOKEN_COUNT_EXCEEDED, "token cap")
    if (v != Verdict.Pass) return v

    val deepParens = "10 LET X = ${"(".repeat(Constants.MAX_NESTING_DEPTH + 2)}1${")".repeat(Constants.MAX_NESTING_DEPTH + 2)}\n"
    v = expectThrows({ DartmouthBasicParser.parseDartmouthBasic(deepParens) }, ErrorKind.NESTING_TOO_DEEP, "deep parens")
    if (v != Verdict.Pass) return v

    val deepCarets = "10 LET X = ${List(Constants.MAX_NESTING_DEPTH + 2) { "2" }.joinToString("^")}\n"
    v = expectThrows({ DartmouthBasicParser.parseDartmouthBasic(deepCarets) }, ErrorKind.NESTING_TOO_DEEP, "deep carets")
    if (v != Verdict.Pass) return v

    val deepMinus = "10 LET X = ${"-".repeat(Constants.MAX_NESTING_DEPTH + 2)}1\n"
    v = expectThrows({ DartmouthBasicParser.parseDartmouthBasic(deepMinus) }, ErrorKind.NESTING_TOO_DEEP, "deep minus")
    if (v != Verdict.Pass) return v

    val widePowers = "10 LET X = ${List(150) { "2^3" }.joinToString(" + ")}\n"
    if (DartmouthBasicParser.parseDartmouthBasic(widePowers).ruleName != "program") {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "wide powers failed")
    }
    val wideSub = "10 LET X = ${List(150) { "1" }.joinToString("-")}\n"
    if (DartmouthBasicParser.parseDartmouthBasic(wideSub).ruleName != "program") {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "wide subtractions failed")
    }
    if (DartmouthBasicParser.parseDartmouthBasic("10 LET X = (2^3)^4\n").ruleName != "program") {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "nested paren power failed")
    }

    val strayRparen = listOf(
        Token(TokenType.GRAMMAR, "10", 1, 1, "LINE_NUM"),
        Token(TokenType.KEYWORD, "LET", 1, 4, "KEYWORD"),
        Token(TokenType.GRAMMAR, "X", 1, 8, "NAME"),
        Token(TokenType.GRAMMAR, "=", 1, 10, "EQ"),
        Token(TokenType.GRAMMAR, ")", 1, 12, "RPAREN"),
        Token(TokenType.GRAMMAR, "\n", 1, 13, "NEWLINE"),
        Token(TokenType.EOF, "", 2, 1, "EOF"),
    )
    v = expectThrows({ DartmouthBasicParser.parseDartmouthBasicTokens(strayRparen) }, ErrorKind.SYNTAX_ERROR, "stray rparen")
    if (v != Verdict.Pass) return v

    v = expectThrows({ DartmouthBasicParser.parseDartmouthBasic("10 END\n\n") }, ErrorKind.SYNTAX_ERROR, "trailing nl")
    if (v != Verdict.Pass) return v

    val canary = "CANARY_BASIC_SECRET_8822"
    for (bad in listOf("10 $canary = 1\n", "10 LET X = \"$canary\" @\n")) {
        try {
            DartmouthBasicParser.parseDartmouthBasic(bad)
            return Verdict.Fail(FailureIds.NO_ERROR, "expected parse error")
        } catch (err: DartmouthBasicParseException) {
            if (err.message?.contains(canary) == true || err.diagnostic.contains(canary)) {
                return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "payload reflected")
            }
        }
    }

    val mutable = DartmouthBasicLexer.tokenizeDartmouthBasic("10 END\n").toMutableList()
    val parser = DartmouthBasicParser.fromTokens(mutable)
    mutable.clear()
    if (parser.tokens.isEmpty() ||
        parser.parse().ruleName != "program" ||
        parser.parse().ruleName != "program"
    ) {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "cross-call isolation failed")
    }
    return try {
        (parser.tokens as MutableList<Token>).clear()
        Verdict.Fail(FailureIds.NO_ERROR, "expected unmodifiable tokens")
    } catch (_: UnsupportedOperationException) {
        Verdict.Pass
    }
}

private fun testPbt(): Verdict {
    val rng = SplitMix64(20270102L)
    val vars = arrayOf("A", "B", "X", "Y", "I")
    val nums = arrayOf("0", "1", "2", "3.14", "10")
    val relops = arrayOf("=", "<", ">", "<=", ">=", "<>")
    for (i in 0 until 200) {
        val lineCount = 1 + rng.bounded(5).toInt()
        val sb = StringBuilder()
        for (l in 0 until lineCount) {
            val ln = (l + 1) * 10
            val v = vars[rng.bounded(vars.size.toLong()).toInt()]
            when (rng.bounded(7).toInt()) {
                0 -> sb.append("$ln LET $v = ${genExpr(rng, vars, nums, 2)}\n")
                1 -> sb.append("$ln PRINT \"V\", ${genExpr(rng, vars, nums, 1)}\n")
                2 -> sb.append("$ln IF $v ${relops[rng.bounded(relops.size.toLong()).toInt()]} ${nums[rng.bounded(nums.size.toLong()).toInt()]} THEN $ln\n")
                3 -> sb.append("$ln REM RANDOM COMMENT $i\n")
                4 -> sb.append("$ln GOTO $ln\n")
                5 -> sb.append("$ln DATA 1, \"OK\", 2.5\n")
                else -> sb.append("$ln END\n")
            }
        }
        val ast = DartmouthBasicParser.parseDartmouthBasic(sb.toString())
        if (ast.ruleName != "program" || childNodes(ast, "line").size != lineCount) {
            return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "PBT invariant failed at $i")
        }
    }
    return Verdict.Pass
}

private fun genExpr(rng: SplitMix64, vars: Array<String>, nums: Array<String>, depth: Int): String {
    if (depth <= 0) {
        return if (rng.bounded(2) == 0L) {
            vars[rng.bounded(vars.size.toLong()).toInt()]
        } else {
            nums[rng.bounded(nums.size.toLong()).toInt()]
        }
    }
    return when (rng.bounded(5).toInt()) {
        0 -> "${genExpr(rng, vars, nums, depth - 1)} + ${genExpr(rng, vars, nums, depth - 1)}"
        1 -> "${genExpr(rng, vars, nums, depth - 1)} * ${genExpr(rng, vars, nums, depth - 1)}"
        2 -> "${genExpr(rng, vars, nums, depth - 1)} ^ ${genExpr(rng, vars, nums, depth - 1)}"
        3 -> "(${genExpr(rng, vars, nums, depth - 1)})"
        else -> "SIN(${genExpr(rng, vars, nums, depth - 1)})"
    }
}

private fun testFuzz(): Verdict {
    val rng = SplitMix64(777777L)
    val chunks = arrayOf("10 ", "LET ", "X", "=", "2", "^", "-", "(", ")", "PRINT ", "REM ", "END", "\n", "\"A\"", "@", "\uD800", "\uDC00")
    for (i in 0 until 10_000) {
        val count = rng.bounded(12).toInt()
        val sb = StringBuilder()
        for (j in 0 until count) {
            sb.append(chunks[rng.bounded(chunks.size.toLong()).toInt()])
        }
        try {
            DartmouthBasicParser.parseDartmouthBasic(sb.toString())
        } catch (err: DartmouthBasicParseException) {
            if (err.code.isEmpty()) {
                return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "empty error code")
            }
        }
    }
    return Verdict.Pass
}

private fun childNodes(parent: ASTNode, ruleName: String): List<ASTNode> =
    parent.children.filterIsInstance<ASTNode>().filter { it.ruleName == ruleName }

private fun findFirstRule(node: ASTNode, ruleName: String): ASTNode? {
    if (node.ruleName == ruleName) return node
    for (ch in node.children) {
        if (ch is ASTNode) {
            val found = findFirstRule(ch, ruleName)
            if (found != null) return found
        }
    }
    return null
}

private fun expectThrows(action: () -> Unit, expected: ErrorKind, label: String): Verdict = try {
    action()
    Verdict.Fail(FailureIds.NO_ERROR, "$label: expected $expected")
} catch (err: DartmouthBasicParseException) {
    if (err.kind != expected) {
        Verdict.Fail(FailureIds.WRONG_ERROR, "$label: got ${err.kind}")
    } else {
        Verdict.Pass
    }
}
