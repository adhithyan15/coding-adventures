package com.codingadventures.rng

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import java.io.File

/**
 * The shared rng corpus (spec rng.md, "Conformance corpus"), read from its
 * flat form `code/specs/fixtures/rng-v1/cases.txt`.
 *
 * The corpus pins exact outputs every language's rng package must reproduce;
 * its results come from the independent reference
 * `code/scripts/rng_conformance.py`. Each line is whitespace-separated:
 *
 * ```
 *  case <id> <generator> <seed>
 *  next_u32 <result>
 *  next_u64 <result>
 *  next_float <16 hex digits of the IEEE-754 bits>
 *  next_int_in_range <min> <max> <result | error>
 *  end
 * ```
 *
 * Gradle runs tests from the project directory, so the path is relative to
 * `code/packages/kotlin/rng`.
 */
private class AnyRng(name: String, seed: Long) {
    private val lcg = if (name == "lcg") Lcg(seed) else null
    private val xs = if (name == "xorshift64") Xorshift64(seed) else null
    private val pcg = if (name == "pcg32") Pcg32(seed) else null

    init {
        require(lcg != null || xs != null || pcg != null) { "unknown generator $name" }
    }

    fun u32(): Long = lcg?.nextU32() ?: xs?.nextU32() ?: pcg!!.nextU32()
    fun u64(): Long = lcg?.nextU64() ?: xs?.nextU64() ?: pcg!!.nextU64()
    fun f64(): Double = lcg?.nextFloat() ?: xs?.nextFloat() ?: pcg!!.nextFloat()
    fun inRange(min: Long, max: Long): Long =
        lcg?.nextIntInRange(min, max) ?: xs?.nextIntInRange(min, max) ?: pcg!!.nextIntInRange(min, max)
}

private fun check(condition: Boolean, message: String) {
    if (!condition) {
        throw BootstrapAssertionError(message)
    }
}

internal fun registerConformanceTests(suite: Suite) {
    suite.add("conformance/every_corpus_case_matches") {
        var cases = 0
        var calls = 0
        var id = ""
        var g: AnyRng? = null
        for (line in File("../../../specs/fixtures/rng-v1/cases.txt").readLines()) {
            if (line.isEmpty() || line.startsWith("#")) continue
            val t = line.split(" ")
            when (t[0]) {
                "case" -> {
                    id = t[1]
                    g = AnyRng(t[2], t[3].toULong().toLong())
                    cases++
                }
                "end" -> g = null
                "next_u32" -> {
                    calls++
                    val expected = t[1].toULong().toLong()
                    val actual = g!!.u32()
                    check(actual == expected, "$id: expected $expected, got $actual")
                }
                "next_u64" -> {
                    calls++
                    val expected = t[1].toULong().toLong()
                    val actual = g!!.u64()
                    check(actual == expected, "$id: expected $expected, got $actual")
                }
                "next_float" -> {
                    calls++
                    val expected = t[1].toULong(16).toLong()
                    val actual = g!!.f64().toRawBits()
                    check(actual == expected, "$id: expected $expected, got $actual")
                }
                "next_int_in_range" -> {
                    calls++
                    val min = t[1].toLong()
                    val max = t[2].toLong()
                    val gen = g!!
                    if (t[3] == "error") {
                        // Thrown before any draw, so the sequence carries on.
                        expectThrown { gen.inRange(min, max) }.toThrow<IllegalArgumentException>()
                    } else {
                        val expected = t[3].toLong()
                        val actual = gen.inRange(min, max)
                        check(actual == expected, "$id: expected $expected, got $actual")
                    }
                }
                else -> throw BootstrapAssertionError("malformed corpus line: $line")
            }
        }
        // Guard against a truncated or empty file passing vacuously.
        check(cases >= 27, "cases: $cases")
        check(calls >= 150, "calls: $calls")
        Verdict.PASS
    }

    // ── Regressions for the v1 range bug ─────────────────────────────────────

    suite.add("conformance/whole_long_domain_no_longer_divides_by_zero") {
        val g = Lcg(3)
        val values = List(64) { g.nextIntInRange(Long.MIN_VALUE, Long.MAX_VALUE) }
        expect(values.any { it < 0 } && values.any { it > 0 }).toBeTrue()
        Verdict.PASS
    }

    suite.add("conformance/wide_ranges_reach_beyond_two_to_the_32") {
        val g = Pcg32(3)
        expect(List(64) { g.nextIntInRange(0, 1L shl 40) }.any { it >= 1L shl 32 }).toBeTrue()
        Verdict.PASS
    }

    suite.add("conformance/half_domain_plus_one_terminates") {
        val g = Xorshift64(3)
        repeat(100) {
            expect(g.nextIntInRange(Long.MIN_VALUE, 0)).toBeLessThanOrEqual(0L)
        }
        Verdict.PASS
    }
}
