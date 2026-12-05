// ============================================================================
// ConformanceTest.kt — bit-exact conformance against the TRIG-REF-1 vectors
// ============================================================================
//
// code/specs/fixtures/trig-reference-v1 holds every vector as one row
//
//     op <TAB> x <TAB> y <TAB> cr <TAB> flags
//
// where x and y are IEEE binary64 *bit patterns* (16 lowercase hex digits),
// never decimals.  This test decodes x with Double.fromBits, calls the public
// function, encodes the result with Double.toRawBits and compares the two
// 64-bit integers (PHY00a 6.5).  Printed doubles are never compared: they hide
// the last digits.  The only relaxation is NaN, which matches any NaN (VER04p
// "same": the payload and sign of a NaN are not portable).
//
// Three kinds of check live here:
//
//   1. fixture integrity  — the files on disk are the ones the manifest hashes;
//   2. bit-for-bit match  — every row, per group, failing rows counted per op;
//   3. accuracy vs `cr`   — every row that carries a correctly rounded value is
//                           within the stated number of representable steps.
//
// plus the named contract points of PHY00a 3.3.  The constants' bits are
// asserted in ConstantsTest.

package com.codingadventures.trig

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import java.nio.file.Files
import java.nio.file.Paths
import java.security.MessageDigest
import java.util.TreeMap
import kotlin.math.abs

private val fixture = Paths.get("../../../specs/fixtures/trig-reference-v1")
private val groups = listOf("edge", "sweep-binade", "sweep-cw", "sweep-prng")
private const val QNAN_BITS = 0x7FF8000000000000L

private data class Row(val op: String, val x: String, val y: String, val cr: String, val flags: String)

private fun check(condition: Boolean, message: String) {
    if (!condition) throw BootstrapAssertionError(message)
}

private fun assertCloseExact(expected: Double, actual: Double, tol: Double) {
    if (expected.isNaN() || actual.isNaN() || abs(expected - actual) > tol) {
        throw BootstrapAssertionError("expected $actual to be within $tol of $expected")
    }
}

private fun fromHex(hex: String): Double = Double.fromBits(java.lang.Long.parseUnsignedLong(hex, 16))

private fun load(group: String): List<Row> {
    val text = String(Files.readAllBytes(fixture.resolve("$group.tsv")), Charsets.UTF_8)
    check(text.endsWith("\n"), "$group: final newline")
    val rows = ArrayList<Row>()
    for (line in text.split("\n")) {
        if (line.isEmpty()) continue
        val f = line.split("\t")
        check(f.size == 5, "expected 5 tab-separated fields: $line")
        rows.add(Row(f[0], f[1], f[2], f[3], f[4]))
    }
    return rows
}

private fun call(op: String, x: String): Double {
    if (op == "atan2") {
        val comma = x.indexOf(',')
        return Trig.atan2(fromHex(x.substring(0, comma)), fromHex(x.substring(comma + 1)))
    }
    val v = fromHex(x)
    return when (op) {
        "sin" -> Trig.sin(v)
        "cos" -> Trig.cos(v)
        "tan" -> Trig.tan(v)
        "radians" -> Trig.radians(v)
        "degrees" -> Trig.degrees(v)
        "sqrt" -> Trig.sqrt(v)
        "atan" -> Trig.atan(v)
        else -> throw BootstrapAssertionError("unknown op in fixture: $op")
    }
}

private fun matches(r: Row): Boolean {
    if (r.y == "error") {
        // sqrt of a negative: this port's idiomatic error is ArithmeticException.
        return try {
            call(r.op, r.x)
            false
        } catch (expected: ArithmeticException) {
            true
        }
    }
    val got = call(r.op, r.x)
    val want = java.lang.Long.parseUnsignedLong(r.y, 16)
    if (want == QNAN_BITS) return got.isNaN()
    return got.toRawBits() == want
}

private fun manifest(): String =
    String(Files.readAllBytes(fixture.resolve("manifest.json")), Charsets.UTF_8)

private fun checkGroup(group: String) {
    val failing = TreeMap<String, Int>()
    val first = ArrayList<String>()
    var checked = 0
    for (r in load(group)) {
        checked++
        if (!matches(r)) {
            failing.merge(r.op, 1) { a, b -> a + b }
            if (first.size < 8) first.add("${r.op} ${r.x} want ${r.y}")
        }
    }
    check(checked > 0, "$group has rows")
    check(failing.isEmpty(), "$group: failing rows per op $failing; first $first")
}

private fun ordered(bits: Long): Long {
    val mag = bits and Long.MAX_VALUE
    return if (bits < 0) -mag else mag
}

internal fun registerConformanceTests(suite: Suite) {
    // -------------------------------------------------------------------------
    // 1. Fixture integrity
    // -------------------------------------------------------------------------

    suite.add("trig/conformance/manifest_hashes_and_counts_match_the_files") {
        val m = manifest()
        expect(m.contains("\"algorithm\": \"TRIG-REF-1\"")).toBeTrue()
        for (group in groups) {
            val data = Files.readAllBytes(fixture.resolve("$group.tsv"))
            val sha = MessageDigest.getInstance("SHA-256").digest(data).joinToString("") { "%02x".format(it) }
            val g = Regex(
                "\"file\": \"$group\\.tsv\",\\s*\"name\": \"$group\",\\s*\"rows\": (\\d+),\\s*\"sha256\": \"([0-9a-f]{64})\"",
            ).find(m)
            check(g != null, "manifest group $group")
            check(g!!.groupValues[2] == sha, "$group sha256: expected ${g.groupValues[2]}, got $sha")
            val rowCount = data.count { it == '\n'.code.toByte() }.toLong()
            check(g.groupValues[1].toLong() == rowCount, "$group row count: expected ${g.groupValues[1]}, got $rowCount")
        }
        Verdict.PASS
    }

    suite.add("trig/conformance/row_syntax_is_closed") {
        val hex = Regex("[0-9a-f]{16}")
        val ops = listOf("sin", "cos", "tan", "radians", "degrees", "sqrt", "atan", "atan2")
        for (group in groups) {
            for (r in load(group)) {
                check(r.op in ops, "op ${r.op}")
                val inputs = if (r.op == "atan2") r.x.split(",") else listOf(r.x)
                expect(inputs.size).toBe(if (r.op == "atan2") 2 else 1)
                for (input in inputs) check(hex.matches(input), "x field $input")
                check(r.y == "error" || hex.matches(r.y), "y ${r.y}")
                check(r.cr == "-" || hex.matches(r.cr), "cr ${r.cr}")
            }
        }
        Verdict.PASS
    }

    // -------------------------------------------------------------------------
    // 2. Bit-for-bit match, per group, failing rows counted per op
    // -------------------------------------------------------------------------

    suite.add("trig/conformance/edge_vectors_match_bit_for_bit") {
        checkGroup("edge")
        Verdict.PASS
    }

    suite.add("trig/conformance/sweep_binade_vectors_match_bit_for_bit") {
        checkGroup("sweep-binade")
        Verdict.PASS
    }

    suite.add("trig/conformance/sweep_cw_vectors_match_bit_for_bit") {
        checkGroup("sweep-cw")
        Verdict.PASS
    }

    suite.add("trig/conformance/sweep_prng_vectors_match_bit_for_bit") {
        checkGroup("sweep-prng")
        Verdict.PASS
    }

    // -------------------------------------------------------------------------
    // 3. Accuracy against the correctly rounded column
    // -------------------------------------------------------------------------

    suite.add("trig/conformance/accuracy_against_the_correctly_rounded_column") {
        val limit = mapOf("sin" to 3L, "cos" to 3L, "radians" to 1L, "degrees" to 1L)
        // PHY00a 3.8: NO accuracy claim for tan (sin / cos plus a division and a pinned
        // pole sentinel), although tan rows carry a cr.  A tan gate is a separate follow-up.
        val noClaim = "tan"
        val worst = TreeMap<String, Long>()
        for (group in groups) {
            for (r in load(group)) {
                if (r.cr == "-" || r.op == noClaim) continue
                // Fail closed: any other op with a cr value must have a stated limit.
                check(r.op in limit, "op ${r.op} has a cr value but no accuracy limit")
                val got = call(r.op, r.x).toRawBits()
                val steps = Math.abs(ordered(got) - ordered(java.lang.Long.parseUnsignedLong(r.cr, 16)))
                worst.merge(r.op, steps) { a, b -> maxOf(a, b) }
            }
        }
        for ((op, lim) in limit) {
            val w = worst[op] ?: 0L
            check(w <= lim, "$op: worst $w steps > $lim")
        }
        Verdict.PASS
    }

    suite.add("trig/conformance/an_unknown_op_fails") {
        expectThrown { call("sinh", "0000000000000000") }.toThrow<AssertionError>()
        Verdict.PASS
    }

    // -------------------------------------------------------------------------
    // Contract points of PHY00a 3.3 asserted directly
    // -------------------------------------------------------------------------

    suite.add("trig/conformance/sin_of_negative_zero_is_negative_zero") {
        expect(Trig.sin(-0.0).toRawBits()).toBe(Long.MIN_VALUE)
        expect(Trig.sin(0.0).toRawBits()).toBe(0L)
        Verdict.PASS
    }

    suite.add("trig/conformance/cos_of_zero_is_one") {
        expect(Trig.cos(0.0)).toBe(1.0)
        expect(Trig.cos(-0.0)).toBe(1.0)
        Verdict.PASS
    }

    suite.add("trig/conformance/tiny_arguments_are_returned_unchanged") {
        val tiny = fromHex("3e3fffffffffffff")
        expect(Trig.sin(tiny).toRawBits()).toBe(tiny.toRawBits())
        expect(Trig.sin(Double.MIN_VALUE).toRawBits()).toBe(Double.MIN_VALUE.toRawBits())
        expect(Trig.cos(tiny)).toBe(1.0)
        Verdict.PASS
    }

    suite.add("trig/conformance/outside_the_domain_is_nan") {
        val xs = doubleArrayOf(
            Double.NaN,
            Double.POSITIVE_INFINITY,
            Double.NEGATIVE_INFINITY,
            1e20,
            536870912.0 * (1.0 + Math.ulp(1.0)),
            Double.MAX_VALUE,
        )
        for (x in xs) {
            check(Trig.sin(x).isNaN(), "sin $x")
            check(Trig.cos(x).isNaN(), "cos $x")
            check(Trig.tan(x).isNaN(), "tan $x")
        }
        Verdict.PASS
    }

    suite.add("trig/conformance/the_last_in_domain_value_is_finite") {
        expect(Trig.sin(536870912.0).toRawBits()).toBe(0x3FD4E67C0E2622DFL)
        expect(Trig.cos(536870912.0).toRawBits()).toBe(0xBFEE3EDD2DFEEF90uL.toLong())
        Verdict.PASS
    }

    suite.add("trig/conformance/radians_and_degrees_are_single_multiplies") {
        expect(Trig.radians(180.0)).toBe(Trig.PI)
        expect(Trig.degrees(Trig.PI)).toBe(180.0)
        expect(Trig.degrees(1.7e308)).toBe(Double.POSITIVE_INFINITY)
        expect(Trig.radians(Double.NaN).isNaN()).toBeTrue()
        expect(Trig.radians(-0.0).toRawBits()).toBe(Long.MIN_VALUE)
        expect(Trig.degrees(-0.0).toRawBits()).toBe(Long.MIN_VALUE)
        Verdict.PASS
    }

    suite.add("trig/conformance/tan_pole_sentinel") {
        expect(Trig.tan(Trig.PI / 2.0)).toBe(1e308)
        expect(Trig.tan(-Trig.PI / 2.0)).toBe(-1e308)
        Verdict.PASS
    }

    suite.add("trig/conformance/atan2_of_nan_is_nan") {
        val nan = Double.NaN
        expect(Trig.atan2(nan, 1.0).isNaN()).toBeTrue()
        expect(Trig.atan2(1.0, nan).isNaN()).toBeTrue()
        expect(Trig.atan2(-1.0, nan).isNaN()).toBeTrue()
        expect(Trig.atan2(nan, nan).isNaN()).toBeTrue()
        expect(Trig.atan2(nan, -1.0).isNaN()).toBeTrue()
        expect(Trig.atan2(nan, 0.0).isNaN()).toBeTrue()
        Verdict.PASS
    }

    suite.add("trig/conformance/atan2_pinned_conventions") {
        expect(Trig.atan2(-0.0, -1.0)).toBe(Trig.PI)
        expect(Trig.atan2(0.0, 0.0)).toBe(0.0)
        expect(Trig.atan2(Double.POSITIVE_INFINITY, Double.POSITIVE_INFINITY).isNaN()).toBeTrue()
        expect(Trig.atan2(1e300, 1e-300)).toBe(Trig.PI / 2.0)
        Verdict.PASS
    }

    suite.add("trig/conformance/atan_keeps_the_sign_of_zero") {
        expect(Trig.atan(-0.0).toRawBits()).toBe(Long.MIN_VALUE)
        Verdict.PASS
    }

    suite.add("trig/conformance/negative_quadrant_arithmetic") {
        // k = -1 and k = -5 map to quadrant 3: "and 3" is the floor modulus.
        val halfPi = Trig.PI / 2.0
        expect(Trig.sin(-halfPi)).toBe(-Trig.sin(halfPi))
        assertCloseExact(0.0, Trig.cos(-5 * halfPi), 1e-15)
        expect(Trig.sin(-5 * halfPi).isNaN()).toBeFalse()
        Verdict.PASS
    }
}
