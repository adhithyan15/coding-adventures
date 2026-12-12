package com.codingadventures.testbootstrapkt.l0

import com.codingadventures.testbootstrapkt.tfv.Tfv
import com.codingadventures.testbootstrapkt.tfv.TfvRecord
import com.codingadventures.testbootstrapkt.tfv.TfvValue

/**
 * Pure in-memory evaluator for the TF01 section 4 self-corpus
 * (`code/specs/fixtures/test-bootstrap-v1/cases.tfv`, 85 cases).
 *
 * ```text
 *   deep_equal / error_is   runs the verdict core through Ctx (so --sabotage applies)
 *   failure_id_valid        checks FailureIds.isRegisteredFailureId
 *   splitmix64 / fnv1a64    checks PRNG / FNV-1a vectors
 *   shuffle / sub_seed      checks deterministic order and test isolation
 *   tfv_reject              asserts Tfv.parseFile rejects invalid TFV documents
 * ```
 *
 * Evaluates exclusively through the Kotlin L0/TFV surface (never calling
 * Java's `SelfCorpus`). Performs no filesystem or environment I/O.
 */
object SelfCorpus {
    private class MalformedCorpusException(message: String) : RuntimeException(message)

    /** Builds a Kotlin [Suite] (`LANE = "kotlin"`) with one test per record in [records]. */
    fun buildSuite(records: List<TfvRecord>): Suite {
        val suite = Suite()
        for (record in records) {
            suite.add(record.id) { ctx -> evaluateSafely(ctx, record) }
        }
        return suite
    }

    private fun evaluateSafely(ctx: Ctx, record: TfvRecord): Verdict =
        try {
            evaluate(ctx, record)
        } catch (e: MalformedCorpusException) {
            Verdict.Fail(FailureIds.CORPUS_MALFORMED, e.message)
        }

    internal fun evaluate(ctx: Ctx, record: TfvRecord): Verdict =
        when (val op = textField(record, "op")) {
            "deep_equal" -> {
                val got = ctx.deepEqual(field(record, "actual"), field(record, "expected"))
                expectVerdict(record, got)
            }
            "error_is" -> {
                val raisedVal = field(record, "raised")
                val raised =
                    if (raisedVal.isNull) {
                        null
                    } else {
                        raisedVal.asText() ?: throw MalformedCorpusException("raised must be null or text")
                    }
                val got = ctx.errorIs(raised, textField(record, "expected"))
                expectVerdict(record, got)
            }
            "failure_id_valid" -> {
                val got = FailureIds.isRegisteredFailureId(textField(record, "input"))
                val want = boolField(record, "valid")
                agree(got == want, "failure-ID membership disagrees")
            }
            "splitmix64" -> {
                val rng = SplitMix64(u64Field(record, "seed"))
                val want = u64ListField(record, "outputs")
                val gotStrs = ArrayList<String>(want.size)
                var allEqual = true
                for (w in want) {
                    val g = rng.nextU64()
                    gotStrs += g.toString()
                    if (g != w) {
                        allEqual = false
                    }
                }
                agree(allEqual, "outputs $gotStrs")
            }
            "fnv1a64" -> {
                val got = SplitMix64.fnv1a64(bytesField(record, "input"))
                val want = u64Field(record, "hash")
                agree(got == want, "hash $got")
            }
            "shuffle" -> {
                val ids = textListField(record, "ids")
                val want = textListField(record, "order")
                val got = SplitMix64.shuffleOrder(u64Field(record, "seed"), ids)
                agree(got == want, "order $got")
            }
            "sub_seed" -> {
                val got = SplitMix64.subSeed(u64Field(record, "seed"), textField(record, "test_id"))
                val want = u64Field(record, "sub_seed")
                agree(got == want, "sub-seed $got")
            }
            "tfv_reject" -> {
                val text = textField(record, "text")
                try {
                    Tfv.parseFile(text)
                    Verdict.Fail(FailureIds.CORPUS_MISMATCH, "the parser accepted a text it must reject")
                } catch (_: Tfv.InvalidTfvException) {
                    Verdict.Pass
                }
            }
            else -> throw MalformedCorpusException("unknown op \"$op\"")
        }

    private fun expectVerdict(record: TfvRecord, got: Verdict): Verdict =
        when (val want = textField(record, "verdict")) {
            "pass" ->
                when (got) {
                    is Verdict.Pass -> Verdict.Pass
                    is Verdict.Fail -> Verdict.Fail(
                        FailureIds.CORPUS_MISMATCH,
                        "disagrees with the corpus: corpus expects pass, the core said fail (${got.failureId})",
                    )
                }
            "fail" -> {
                val wantId = textField(record, "failure_id")
                if (got is Verdict.Fail && got.failureId == wantId) {
                    Verdict.Pass
                } else {
                    val said =
                        when (got) {
                            is Verdict.Pass -> "pass"
                            is Verdict.Fail -> "fail (${got.failureId})"
                        }
                    Verdict.Fail(
                        FailureIds.CORPUS_MISMATCH,
                        "disagrees with the corpus: corpus expects fail ($wantId), the core said $said",
                    )
                }
            }
            else -> throw MalformedCorpusException("verdict must be pass or fail, got \"$want\"")
        }

    private fun agree(ok: Boolean, detail: String): Verdict =
        if (ok) Verdict.Pass else Verdict.Fail(FailureIds.CORPUS_MISMATCH, "disagrees with the corpus: $detail")

    private fun field(record: TfvRecord, name: String): TfvValue =
        record.field(name) ?: throw MalformedCorpusException("missing field \"$name\"")

    private fun textField(record: TfvRecord, name: String): String =
        field(record, name).asText() ?: throw MalformedCorpusException("$name must be text")

    private fun boolField(record: TfvRecord, name: String): Boolean =
        field(record, name).asBool() ?: throw MalformedCorpusException("$name must be bool")

    private fun u64Field(record: TfvRecord, name: String): ULong =
        field(record, name).asU64() ?: throw MalformedCorpusException("$name must be a u64")

    private fun bytesField(record: TfvRecord, name: String): ByteArray =
        field(record, name).asBytes() ?: throw MalformedCorpusException("$name must be bytes")

    private fun listField(record: TfvRecord, name: String): List<TfvValue> =
        field(record, name).asList() ?: throw MalformedCorpusException("$name must be a list")

    private fun u64ListField(record: TfvRecord, name: String): List<ULong> =
        listField(record, name).map {
            it.asU64() ?: throw MalformedCorpusException("expected u64 items in $name")
        }

    private fun textListField(record: TfvRecord, name: String): List<String> =
        listField(record, name).map {
            it.asText() ?: throw MalformedCorpusException("expected text items in $name")
        }
}
