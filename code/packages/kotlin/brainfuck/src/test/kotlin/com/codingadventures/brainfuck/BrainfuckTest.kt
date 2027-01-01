package com.codingadventures.brainfuck

import com.codingadventures.testbootstrap.corpusjson.StrictJson
import com.codingadventures.testbootstrap.prng.SplitMix64
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import java.io.IOException
import java.nio.file.Files
import java.nio.file.Path
import java.util.HexFormat
import kotlin.system.exitProcess

private val CORPUS_PATH: Path = Path.of("../../../specs/fixtures/brainfuck-interpreter-v1/cases.json")
private val HEX: HexFormat = HexFormat.of()
private const val PBT_CASES: Int = 200
private const val FUZZ_ITERS: Int = 10_000

fun main(args: Array<String>) {
    val suite = Suite()
    suite.add("corpus/brainfuck-interpreter-v1") { runCorpus() }
    suite.add("security/null-and-unicode-validation") { runNullAndUnicodeTests() }
    suite.add("security/limits-and-nesting") { runLimitTests() }
    suite.add("security/defensive-copy-isolation") { runDefensiveCopyTests() }
    suite.add("security/error-messages-blind") { runErrorMessageTests() }
    suite.add("pbt/splitmix64-200") { runPropertyTests() }
    suite.add("fuzz/splitmix64-10000") { runFuzzLoop() }
    exitProcess(L0Runner.runMain(suite, args))
}

private fun nextBound(rng: SplitMix64, n: Int): Int = rng.bounded(n.toLong()).toInt()

@Suppress("UNCHECKED_CAST")
private fun asMap(obj: Any?): Map<String, Any?> = obj as Map<String, Any?>

@Suppress("UNCHECKED_CAST")
private fun asList(obj: Any?): List<Any?> = obj as List<Any?>

private fun asInt(obj: Any?): Int = (obj as StrictJson.JsonNumber).text().toInt()

private fun asString(obj: Any?): String = obj as String

private fun expandSource(raw: Any?): String {
    val sb = StringBuilder()
    for (part in asList(raw)) {
        if (part is String) {
            sb.append(part)
        } else {
            val pair = asList(part)
            sb.append(asString(pair[0]).repeat(asInt(pair[1])))
        }
    }
    return sb.toString()
}

private fun runCorpus(): Verdict {
    val bytes =
        try {
            Files.readAllBytes(CORPUS_PATH)
        } catch (_: IOException) {
            return Verdict.Fail(FailureIds.CORPUS_MALFORMED, "failed to read corpus")
        }
    val doc = asMap(StrictJson.parse(bytes))
    val cases = asList(doc["cases"])
    if (cases.size != 56) {
        return Verdict.Fail(FailureIds.CORPUS_MALFORMED, "expected 56 corpus vectors")
    }
    for (rawCase in cases) {
        val v = runOneCase(asMap(rawCase))
        if (v !is Verdict.Pass) return v
    }
    return Verdict.Pass
}

private fun runOneCase(c: Map<String, Any?>): Verdict {
    val id = asString(c["id"])
    val source = expandSource(c["source"])
    val stdin = HEX.parseHex(asString(c["stdin_hex"]))
    val maxSteps = c["max_steps"]?.let { asInt(it) } ?: Constants.DEFAULT_MAX_STEPS
    val maxOut = c["max_output_bytes"]?.let { asInt(it) } ?: Constants.DEFAULT_MAX_OUTPUT_BYTES
    val expect = asMap(c["expect"])
    val ending = asString(expect["ending"])

    return when (ending) {
        "returned" -> {
            val expectedOut = HEX.parseHex(asString(expect["stdout_hex"]))
            val res = BrainfuckInterpreter.run(source, stdin, maxSteps, maxOut)
            if (!expectedOut.contentEquals(res.stdoutBytes())) {
                Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "$id stdout mismatch")
            } else {
                Verdict.Pass
            }
        }
        "refused" -> {
            val reason = asString(expect["reason"])
            try {
                BrainfuckInterpreter.run(source, stdin, maxSteps, maxOut)
                Verdict.Fail(FailureIds.NO_ERROR, "$id expected refusal")
            } catch (ex: BrainfuckException) {
                if (reason != ex.kind.wireName) {
                    return Verdict.Fail(FailureIds.WRONG_ERROR, "$id wrong refusal kind")
                }
                if (ex is BrainfuckException.UnmatchedBracketException) {
                    if (ex.line != asInt(expect["line"]) || ex.column != asInt(expect["column"])) {
                        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "$id bracket position mismatch")
                    }
                }
                Verdict.Pass
            }
        }
        "trapped" -> {
            val trap = asString(expect["trap"])
            val expectedOut = HEX.parseHex(asString(expect["stdout_hex"]))
            try {
                BrainfuckInterpreter.run(source, stdin, maxSteps, maxOut)
                Verdict.Fail(FailureIds.NO_ERROR, "$id expected trap")
            } catch (ex: BrainfuckException) {
                if (trap != ex.kind.wireName) {
                    return Verdict.Fail(FailureIds.WRONG_ERROR, "$id wrong trap kind")
                }
                val partial = extractPartial(ex)
                if (!expectedOut.contentEquals(partial)) {
                    Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "$id partial stdout mismatch")
                } else {
                    Verdict.Pass
                }
            }
        }
        else -> Verdict.Fail(FailureIds.CORPUS_MALFORMED, "unknown ending: $ending")
    }
}

private fun extractPartial(ex: BrainfuckException): ByteArray =
    when (ex) {
        is BrainfuckException.TapeBoundsException -> ex.partialStdout()
        is BrainfuckException.StepLimitExceededException -> ex.partialStdout()
        is BrainfuckException.OutputLimitExceededException -> ex.partialStdout()
        else -> ByteArray(0)
    }

private fun runNullAndUnicodeTests(): Verdict {
    try {
        BrainfuckProgram.compile(null)
        return Verdict.Fail(FailureIds.NO_ERROR, "null source did not throw")
    } catch (_: BrainfuckException.InvalidInputException) {
        // ok
    }
    try {
        BrainfuckProgram.compile(".").execute(null, 10, 10)
        return Verdict.Fail(FailureIds.NO_ERROR, "null input did not throw")
    } catch (_: BrainfuckException.InvalidInputException) {
        // ok
    }
    try {
        BrainfuckProgram.compile("\uD83D\uDE00]")
        return Verdict.Fail(FailureIds.NO_ERROR, "unicode unmatched did not throw")
    } catch (ub: BrainfuckException.UnmatchedBracketException) {
        if (ub.line != 1 || ub.column != 2) {
            return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "unicode column mismatch")
        }
    }
    val r1 = BrainfuckInterpreter.run("++.")
    val r2 = BrainfuckInterpreter.run(",.", byteArrayOf(0x5A))
    if (r1.stdoutBytes()[0] != 2.toByte() || r2.stdoutBytes()[0] != 0x5A.toByte() || r1.pointer != 0 || r1.steps != 3) {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "convenience overload mismatch")
    }
    return Verdict.Pass
}

private fun runLimitTests(): Verdict {
    val ok83 = "[".repeat(Constants.MAX_LOOP_NESTING) + "]".repeat(Constants.MAX_LOOP_NESTING)
    val p83 = BrainfuckProgram.compile(ok83)
    if (p83.length != Constants.MAX_LOOP_NESTING * 2 || p83.commands().size != Constants.MAX_LOOP_NESTING * 2) {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "program length mismatch")
    }
    if (p83.execute().stdoutBytes().isNotEmpty()) {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "83 nesting stdout")
    }
    try {
        BrainfuckProgram.compile("a".repeat(Constants.MAX_SOURCE_RUNES + 1))
        return Verdict.Fail(FailureIds.NO_ERROR, "oversized source did not throw")
    } catch (_: BrainfuckException.SourceTooLargeException) {
        // ok
    }
    val badBudgets =
        listOf(
            0 to 1,
            (Constants.MAX_STEPS_LIMIT + 1) to 1,
            1 to -1,
            1 to (Constants.MAX_OUTPUT_BYTES_LIMIT + 1),
        )
    for ((ms, mo) in badBudgets) {
        try {
            BrainfuckProgram.compile("").execute(ByteArray(0), ms, mo)
            return Verdict.Fail(FailureIds.NO_ERROR, "bad budget did not throw")
        } catch (_: BrainfuckException.InvalidBudgetException) {
            // ok
        }
    }
    return Verdict.Pass
}

private fun runDefensiveCopyTests(): Verdict {
    val input = byteArrayOf(0x41)
    val res = BrainfuckProgram.compile(",.").execute(input, 100, 100)
    input[0] = 0x7F
    val out = res.stdoutBytes()
    out[0] = 0x00
    if (res.stdoutBytes()[0] != 0x41.toByte()) {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "result stdout mutated")
    }
    val raw = byteArrayOf(0x01)
    val tb = BrainfuckException.TapeBoundsException(raw)
    val sl = BrainfuckException.StepLimitExceededException(raw)
    val ol = BrainfuckException.OutputLimitExceededException(raw)
    raw[0] = 0x7E
    val t1 = tb.partialStdout()
    t1[0] = 0x00
    if (tb.partialStdout()[0] != 0x01.toByte() ||
        sl.partialStdout()[0] != 0x01.toByte() ||
        ol.partialStdout()[0] != 0x01.toByte()
    ) {
        return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "trap partialStdout mutated")
    }
    return Verdict.Pass
}

private fun runErrorMessageTests(): Verdict {
    val secret = "SECRET_BF_SOURCE_999"
    val all =
        listOf(
            BrainfuckException.UnmatchedBracketException(2, 5),
            BrainfuckException.NestingLimitException(),
            BrainfuckException.SourceTooLargeException(),
            BrainfuckException.InvalidBudgetException(),
            BrainfuckException.InvalidInputException(),
            BrainfuckException.TapeBoundsException(null),
            BrainfuckException.StepLimitExceededException(null),
            BrainfuckException.OutputLimitExceededException(null),
        )
    for (ex in all) {
        val msg = ex.message
        if (msg.isNullOrEmpty() || secret in msg) {
            return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "bad error message")
        }
    }
    return Verdict.Pass
}

private fun runPropertyTests(): Verdict {
    val rng = SplitMix64(0xBF08_0001_2027L)
    for (i in 0 until PBT_CASES) {
        val n = nextBound(rng, 24)
        val payload = ByteArray(n)
        val src = StringBuilder()
        for (j in 0 until n) {
            payload[j] = nextBound(rng, 256).toByte()
            src.append(",.")
        }
        val res = BrainfuckInterpreter.run(src.toString(), payload)
        if (!payload.contentEquals(res.stdoutBytes()) || res.steps != n * 2) {
            return Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, "pbt echo mismatch")
        }
    }
    return Verdict.Pass
}

private fun runFuzzLoop(): Verdict {
    val alphabet = charArrayOf('>', '<', '+', '-', '.', ',', '[', ']', 'a', '\n')
    val rng = SplitMix64(0xF022_BF08_0001L)
    for (i in 0 until FUZZ_ITERS) {
        val len = nextBound(rng, 32)
        val sb = StringBuilder(len)
        for (j in 0 until len) {
            sb.append(alphabet[nextBound(rng, alphabet.size)])
        }
        try {
            BrainfuckInterpreter.run(sb.toString(), byteArrayOf(1, 2, 3), 64, 16)
        } catch (_: BrainfuckException) {
            // Only typed BrainfuckException is allowed.
        }
    }
    return Verdict.Pass
}
