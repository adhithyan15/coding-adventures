// ============================================================================
// ConstantsTest.kt — the constants' bits equal the fixture manifest (PHY00a 6.5 e)
// ============================================================================
//
// Kotlin has no hexadecimal floating-point literal, so the reference constants
// are built with Double.fromBits (or written as decimals).  Either way the test
// decodes the constant's own bits with Double.toRawBits and compares them to
// the manifest's table, so a typo in a hex digit cannot survive.

package com.codingadventures.trig

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import java.nio.file.Files
import java.nio.file.Paths

private fun loadManifest(): String = String(
    Files.readAllBytes(Paths.get("../../../specs/fixtures/trig-reference-v1/manifest.json")),
    Charsets.UTF_8,
)

private fun manifestConstant(manifest: String, name: String): Long {
    val c = Regex("\"$name\": \"([0-9a-f]{16})\"").find(manifest)
        ?: throw BootstrapAssertionError("manifest constant $name missing")
    return java.lang.Long.parseUnsignedLong(c.groupValues[1], 16)
}

internal fun registerConstantsTests(suite: Suite) {
    suite.add("trig/constants/constants_match_the_manifest") {
        val manifest = loadManifest()
        expect(Trig.PI.toRawBits()).toBe(manifestConstant(manifest, "PI"))
        expect(Trig.TWO_PI.toRawBits()).toBe(manifestConstant(manifest, "TWO_PI"))
        expect(Trig.HALF_PI.toRawBits()).toBe(manifestConstant(manifest, "HALF_PI"))
        expect(Trig.INV_PIO2.toRawBits()).toBe(manifestConstant(manifest, "INV_PIO2"))
        for (i in 0 until 5) {
            val expected = manifestConstant(manifest, "PIO2_${i + 1}")
            val actual = Trig.PIO2[i].toRawBits()
            if (actual != expected) {
                throw BootstrapAssertionError("PIO2_${i + 1}: expected $expected, got $actual")
            }
        }
        expect(Trig.MAGIC.toRawBits()).toBe(manifestConstant(manifest, "MAGIC"))
        expect(Trig.LIMIT.toRawBits()).toBe(manifestConstant(manifest, "LIMIT"))
        expect(Trig.TINY.toRawBits()).toBe(manifestConstant(manifest, "TINY"))
        for (n in 1..9) {
            val expected = manifestConstant(manifest, "S$n")
            val actual = Trig.S[n].toRawBits()
            if (actual != expected) {
                throw BootstrapAssertionError("S$n: expected $expected, got $actual")
            }
        }
        for (n in 2..9) {
            val expected = manifestConstant(manifest, "C$n")
            val actual = Trig.C[n].toRawBits()
            if (actual != expected) {
                throw BootstrapAssertionError("C$n: expected $expected, got $actual")
            }
        }
        expect(Trig.RAD_PER_DEG.toRawBits()).toBe(manifestConstant(manifest, "RAD_PER_DEG"))
        expect(Trig.DEG_PER_RAD.toRawBits()).toBe(manifestConstant(manifest, "DEG_PER_RAD"))
        Verdict.PASS
    }

    /** Decimal literals the source still writes parse to the pinned bit patterns. */
    suite.add("trig/constants/decimal_literals_have_the_pinned_bits") {
        expect(1e-15.toRawBits()).toBe(0x3CD203AF9EE75616L) // tan pole threshold, sqrt tolerance
        expect(1.0e308.toRawBits()).toBe(0x7FE1CCF385EBC8A0L) // tan pole sentinel
        expect(1e-17.toRawBits()).toBe(0x3C670EF54646D497L) // atan series cut-off
        expect(1e-300.toRawBits()).toBe(0x01A56E1FC2F8F359L) // sqrt subnormal floor
        expect(7.450580596923828e-9.toRawBits()).toBe(0x3E40000000000000L) // 2^-27
        Verdict.PASS
    }

    suite.add("trig/constants/degree_constants_equal_the_divisions") {
        expect(Trig.RAD_PER_DEG).toBe(Trig.PI / 180.0)
        expect(Trig.DEG_PER_RAD).toBe(180.0 / Trig.PI)
        Verdict.PASS
    }
}
