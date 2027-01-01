package com.codingadventures.dartmouthbasiclexer

import com.codingadventures.lexer.Token
import com.codingadventures.lexer.TokenType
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
    suite.add("hooks/relabel-and-suppress-rem") { testHooks() }
    suite.add("corpus/dartmouth-basic-v1") { testCorpus() }
    suite.add("security/5-class-showcase") { testSecurityShowcase() }
    suite.add("pbt/splitmix64-200") { testPbt() }
    suite.add("fuzz/mutation-10000") { testFuzz() }
    exitProcess(L0Runner.runMain(suite, args))
}

private fun testSealedExceptions(): Verdict {
    val variants = listOf(
        DartmouthBasicLexerException.NullInputException(),
        DartmouthBasicLexerException.SourceTooLargeException(),
        DartmouthBasicLexerException.InvalidSurrogatesException(),
        DartmouthBasicLexerException.LexicalErrorException(),
        DartmouthBasicLexerException.GrammarLoadFailedException(),
    )
    for (err in variants) {
        val mapped = when (err) {
            is DartmouthBasicLexerException.NullInputException -> "NULL_INPUT"
            is DartmouthBasicLexerException.SourceTooLargeException -> "SOURCE_TOO_LARGE"
            is DartmouthBasicLexerException.InvalidSurrogatesException -> "INVALID_SURROGATES"
            is DartmouthBasicLexerException.LexicalErrorException -> "LEXICAL_ERROR"
            is DartmouthBasicLexerException.GrammarLoadFailedException -> "GRAMMAR_LOAD_FAILED"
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
    if (DartmouthBasicLexer.loadTokenGrammar().definitions.isEmpty()) {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "empty grammar")
    }
    return Verdict.Pass
}

private fun testHooks(): Verdict {
    var v = expectThrows({ DartmouthBasicLexer.relabelLineNumbers(null) }, ErrorKind.NULL_INPUT, "relabel null")
    if (v != Verdict.Pass) return v
    v = expectThrows({ DartmouthBasicLexer.suppressRemContent(null) }, ErrorKind.NULL_INPUT, "suppress null")
    if (v != Verdict.Pass) return v
    v = expectThrows({ DartmouthBasicLexer.relabelLineNumbers(listOf(null)) }, ErrorKind.NULL_INPUT, "relabel null el")
    if (v != Verdict.Pass) return v
    v = expectThrows({ DartmouthBasicLexer.suppressRemContent(listOf(null)) }, ErrorKind.NULL_INPUT, "suppress null el")
    if (v != Verdict.Pass) return v

    val sample = listOf(
        Token(TokenType.GRAMMAR, "\n", 1, 1, "NEWLINE"),
        Token(TokenType.GRAMMAR, "10", 2, 1, "NUMBER"),
        Token(TokenType.GRAMMAR, "20", 2, 4, "NUMBER"),
        Token(TokenType.GRAMMAR, "\n", 2, 7, "NEWLINE"),
        Token(TokenType.EOF, "", 3, 1, "EOF"),
    )
    val relabeled = DartmouthBasicLexer.relabelLineNumbers(sample)
    if (relabeled[1].effectiveTypeName() != "LINE_NUM" || relabeled[2].effectiveTypeName() != "NUMBER") {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "relabelLineNumbers wrong promotion")
    }

    val remNoNl = DartmouthBasicLexer.tokenizeDartmouthBasic("10 rem @#$ COMMENT")
    if (remNoNl.size != 2 ||
        remNoNl[0].effectiveTypeName() != "LINE_NUM" ||
        remNoNl[1].effectiveTypeName() != "KEYWORD" ||
        remNoNl[1].value != "REM"
    ) {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "unterminated REM mismatch: $remNoNl")
    }
    val mixed = DartmouthBasicLexer.tokenizeDartmouthBasic("10 print \"Hello World\"\n")
    if (mixed[1].value != "PRINT" || mixed[2].value != "\"Hello World\"") {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "case handling mismatch: $mixed")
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
        val skipLexer = c["skip_lexer_check"] as? Boolean ?: false
        val outcome = c["outcome"] as String
        if (skipLexer) {
            if (outcome == "error" && c["error_kind"] == "lexicalError") {
                val v = expectThrows({ DartmouthBasicLexer.tokenizeDartmouthBasic(source) }, ErrorKind.LEXICAL_ERROR, id)
                if (v != Verdict.Pass) return v
            }
            continue
        }
        val actual = DartmouthBasicLexer.tokenizeDartmouthBasic(source)
        val expectedTokens = c["expected_tokens"] as? List<Map<String, Any?>>
        if (expectedTokens != null) {
            if (actual.size != expectedTokens.size) {
                return Verdict.Fail(FailureIds.CORPUS_MISMATCH, "$id token count mismatch")
            }
            for (i in actual.indices) {
                val exp = expectedTokens[i]
                val expType = exp["type"] as String
                val expVal = exp["value"] as String
                val normExpVal = if (expVal == "\\n") "\n" else expVal
                val tok = actual[i]
                if (tok.effectiveTypeName() != expType || tok.value != normExpVal) {
                    return Verdict.Fail(FailureIds.CORPUS_MISMATCH, "$id token[$i] mismatch: $tok")
                }
            }
        } else if (actual.isEmpty()) {
            return Verdict.Fail(FailureIds.CORPUS_MISMATCH, "$id produced empty tokens")
        }
    }
    return Verdict.Pass
}

private fun testSecurityShowcase(): Verdict {
    var v = expectThrows({ DartmouthBasicLexer.tokenizeDartmouthBasic(null) }, ErrorKind.NULL_INPUT, "null source")
    if (v != Verdict.Pass) return v
    v = expectThrows(
        { DartmouthBasicLexer.tokenizeDartmouthBasic(" ".repeat(Constants.MAX_SOURCE_LENGTH + 1)) },
        ErrorKind.SOURCE_TOO_LARGE,
        "oversized source",
    )
    if (v != Verdict.Pass) return v

    val astral = DartmouthBasicLexer.tokenizeDartmouthBasic("10 PRINT \"\uD83C\uDF89\"\n")
    if (astral.size != 5) {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "valid surrogate pair failed")
    }
    for (bad in listOf("10 PRINT \"\uD800\"\n", "10 PRINT \"\uD800", "10 PRINT \"\uDC00\"\n")) {
        v = expectThrows({ DartmouthBasicLexer.tokenizeDartmouthBasic(bad) }, ErrorKind.INVALID_SURROGATES, "surrogate")
        if (v != Verdict.Pass) return v
    }

    val canary = "CANARY_LEXER_SECRET_9911"
    try {
        DartmouthBasicLexer.tokenizeDartmouthBasic("10 LET X = \"$canary\" @\n")
        return Verdict.Fail(FailureIds.NO_ERROR, "expected lexical error")
    } catch (err: DartmouthBasicLexerException) {
        if (err.kind != ErrorKind.LEXICAL_ERROR) {
            return Verdict.Fail(FailureIds.WRONG_ERROR, "expected LEXICAL_ERROR")
        }
        if (err.message?.contains(canary) == true || err.diagnostic.contains(canary)) {
            return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "payload reflected")
        }
    }

    val remWithAt = DartmouthBasicLexer.tokenizeDartmouthBasic("10 REM @ ~ `\n")
    if (remWithAt.size != 4) {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "REM should suppress unknown chars")
    }
    return try {
        (remWithAt as MutableList<Token>).clear()
        Verdict.Fail(FailureIds.NO_ERROR, "expected unmodifiable token list")
    } catch (_: UnsupportedOperationException) {
        Verdict.Pass
    }
}

private fun testPbt(): Verdict {
    val rng = SplitMix64(20270101L)
    val vars = arrayOf("A", "B", "X", "Y", "I")
    val keywords = arrayOf("LET", "PRINT", "GOTO", "END", "STOP")
    for (i in 0 until 200) {
        val ln = (i + 1) * 10
        val kw = keywords[rng.bounded(keywords.size.toLong()).toInt()]
        val v = vars[rng.bounded(vars.size.toLong()).toInt()]
        val src = when (kw) {
            "LET" -> "$ln $kw $v = ${rng.bounded(100)}\n"
            "PRINT" -> "$ln $kw $v\n"
            "GOTO" -> "$ln $kw $ln\n"
            else -> "$ln $kw\n"
        }
        val tokens = DartmouthBasicLexer.tokenizeDartmouthBasic(src)
        if (tokens.first().effectiveTypeName() != "LINE_NUM" ||
            tokens[1].effectiveTypeName() != "KEYWORD" ||
            tokens[1].value != kw ||
            tokens.last().effectiveTypeName() != "EOF"
        ) {
            return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "PBT invariant failed at $i")
        }
    }
    return Verdict.Pass
}

private fun testFuzz(): Verdict {
    val rng = SplitMix64(909090L)
    val chunks = arrayOf("10 ", "let ", "X", "=", "2", "^", "-", "(", ")", "REM ", "@", "\n", "\uD800", "\uDC00", "\"A\"")
    for (i in 0 until 10_000) {
        val count = rng.bounded(10).toInt()
        val sb = StringBuilder()
        for (j in 0 until count) {
            sb.append(chunks[rng.bounded(chunks.size.toLong()).toInt()])
        }
        try {
            DartmouthBasicLexer.tokenizeDartmouthBasic(sb.toString())
        } catch (err: DartmouthBasicLexerException) {
            if (err.code.isEmpty()) {
                return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "empty error code")
            }
        }
    }
    return Verdict.Pass
}

private fun expectThrows(action: () -> Unit, expected: ErrorKind, label: String): Verdict = try {
    action()
    Verdict.Fail(FailureIds.NO_ERROR, "$label: expected $expected")
} catch (err: DartmouthBasicLexerException) {
    if (err.kind != expected) {
        Verdict.Fail(FailureIds.WRONG_ERROR, "$label: got ${err.kind}")
    } else {
        Verdict.Pass
    }
}
