// ============================================================================
// UUIDTest.kt — Unit Tests for UUID
// ============================================================================

package com.codingadventures.uuid

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    registerUuidTests(suite)
    exitProcess(L0Runner.runMain(suite, args))
}

private fun check(condition: Boolean, message: String) {
    if (!condition) throw BootstrapAssertionError(message)
}

internal fun registerUuidTests(suite: Suite) {
    // =========================================================================
    // 1. Construction and parsing
    // =========================================================================

    suite.add("uuid/from_string_standard") {
        val u = UUID.fromString("550e8400-e29b-41d4-a716-446655440000")
        expect(u.toString()).toBe("550e8400-e29b-41d4-a716-446655440000")
        Verdict.PASS
    }

    suite.add("uuid/from_string_uppercase") {
        val u = UUID.fromString("550E8400-E29B-41D4-A716-446655440000")
        expect(u.toString()).toBe("550e8400-e29b-41d4-a716-446655440000")
        Verdict.PASS
    }

    suite.add("uuid/from_string_compact") {
        val u = UUID.fromString("550e8400e29b41d4a716446655440000")
        expect(u.toString()).toBe("550e8400-e29b-41d4-a716-446655440000")
        Verdict.PASS
    }

    suite.add("uuid/from_string_braced") {
        val u = UUID.fromString("{550e8400-e29b-41d4-a716-446655440000}")
        expect(u.toString()).toBe("550e8400-e29b-41d4-a716-446655440000")
        Verdict.PASS
    }

    suite.add("uuid/from_string_urn") {
        val u = UUID.fromString("urn:uuid:550e8400-e29b-41d4-a716-446655440000")
        expect(u.toString()).toBe("550e8400-e29b-41d4-a716-446655440000")
        Verdict.PASS
    }

    suite.add("uuid/from_string_rejects_invalid") {
        expectThrown { UUID.fromString("not-a-uuid") }.toThrow<UUIDException>()
        expectThrown { UUID.fromString("550e8400-e29b-41d4-a716-44665544000z") }.toThrow<UUIDException>()
        expectThrown { UUID.fromString("") }.toThrow<UUIDException>()
        expectThrown { UUID.fromString(null) }.toThrow<UUIDException>()
        Verdict.PASS
    }

    suite.add("uuid/from_bytes_roundtrip") {
        val u = UUID.fromString("550e8400-e29b-41d4-a716-446655440000")
        val b = u.toBytes()
        expect(b.size).toBe(16)
        expect(UUID.fromBytes(b)).toBe(u)
        Verdict.PASS
    }

    suite.add("uuid/from_bytes_rejects_wrong_length") {
        expectThrown { UUID.fromBytes(ByteArray(15)) }.toThrow<UUIDException>()
        expectThrown { UUID.fromBytes(ByteArray(17)) }.toThrow<UUIDException>()
        expectThrown { UUID.fromBytes(null) }.toThrow<UUIDException>()
        Verdict.PASS
    }

    // =========================================================================
    // 2. Properties
    // =========================================================================

    suite.add("uuid/version_v4") {
        expect(UUID.fromString("550e8400-e29b-41d4-a716-446655440000").version).toBe(4)
        Verdict.PASS
    }

    suite.add("uuid/version_v1") {
        expect(UUID.fromString("6ba7b810-9dad-11d1-80b4-00c04fd430c8").version).toBe(1)
        Verdict.PASS
    }

    suite.add("uuid/version_v5") {
        expect(UUID.fromString("886313e1-3b8a-5372-9b90-0c9aee199e5d").version).toBe(5)
        Verdict.PASS
    }

    suite.add("uuid/variant_rfc4122") {
        for (nibble in listOf("8", "9", "a", "b")) {
            val u = UUID.fromString("550e8400-e29b-41d4-${nibble}716-446655440000")
            check(u.variant == "rfc4122", "Expected rfc4122 for nibble $nibble, got ${u.variant}")
        }
        Verdict.PASS
    }

    suite.add("uuid/is_nil") {
        expect(UUID.NIL.isNil).toBeTrue()
        expect(UUID.v4().isNil).toBeFalse()
        Verdict.PASS
    }

    suite.add("uuid/is_max") {
        expect(UUID.MAX.isMax).toBeTrue()
        expect(UUID.v4().isMax).toBeFalse()
        Verdict.PASS
    }

    suite.add("uuid/nil_string") {
        expect(UUID.NIL.toString()).toBe("00000000-0000-0000-0000-000000000000")
        Verdict.PASS
    }

    suite.add("uuid/max_string") {
        expect(UUID.MAX.toString()).toBe("ffffffff-ffff-ffff-ffff-ffffffffffff")
        Verdict.PASS
    }

    // =========================================================================
    // 3. Equality and hashing (data class)
    // =========================================================================

    suite.add("uuid/equality_and_hash") {
        val a = UUID.fromString("550e8400-e29b-41d4-a716-446655440000")
        val b = UUID.fromString("550e8400-e29b-41d4-a716-446655440000")
        expect(a).toBe(b)
        expect(a.hashCode()).toBe(b.hashCode())
        Verdict.PASS
    }

    suite.add("uuid/not_equal") {
        val a = UUID.fromString("550e8400-e29b-41d4-a716-446655440000")
        val b = UUID.fromString("6ba7b810-9dad-11d1-80b4-00c04fd430c8")
        expect(a).not().toBe(b)
        Verdict.PASS
    }

    suite.add("uuid/hash_set_deduplicates") {
        val a = UUID.fromString("550e8400-e29b-41d4-a716-446655440000")
        val b = UUID.fromString("550e8400-e29b-41d4-a716-446655440000")
        val set = setOf(a, b)
        expect(set.size).toBe(1)
        Verdict.PASS
    }

    // =========================================================================
    // 4. compareTo
    // =========================================================================

    suite.add("uuid/compare_to_ordering") {
        val smaller = UUID.fromString("00000000-0000-0000-0000-000000000001")
        val larger = UUID.fromString("00000000-0000-0000-0000-000000000002")
        expect(smaller < larger).toBeTrue()
        expect(larger > smaller).toBeTrue()
        expect(smaller.compareTo(smaller)).toBe(0)
        Verdict.PASS
    }

    // =========================================================================
    // 5. isValid
    // =========================================================================

    suite.add("uuid/is_valid_true") {
        expect(UUID.isValid("550e8400-e29b-41d4-a716-446655440000")).toBeTrue()
        expect(UUID.isValid("550e8400e29b41d4a716446655440000")).toBeTrue()
        expect(UUID.isValid("{550e8400-e29b-41d4-a716-446655440000}")).toBeTrue()
        expect(UUID.isValid("urn:uuid:550e8400-e29b-41d4-a716-446655440000")).toBeTrue()
        Verdict.PASS
    }

    suite.add("uuid/is_valid_false") {
        expect(UUID.isValid("not-a-uuid")).toBeFalse()
        expect(UUID.isValid("")).toBeFalse()
        expect(UUID.isValid(null)).toBeFalse()
        expect(UUID.isValid("550e8400-e29b-41d4-a716-44665544000z")).toBeFalse()
        Verdict.PASS
    }

    // =========================================================================
    // 6. UUID v4 — Random
    // =========================================================================

    suite.add("uuid/v4_version") {
        expect(UUID.v4().version).toBe(4)
        Verdict.PASS
    }

    suite.add("uuid/v4_variant") {
        expect(UUID.v4().variant).toBe("rfc4122")
        Verdict.PASS
    }

    suite.add("uuid/v4_uniqueness") {
        val seen = (1..1000).map { UUID.v4() }.toSet()
        expect(seen.size).toBe(1000)
        Verdict.PASS
    }

    suite.add("uuid/v4_format") {
        val s = UUID.v4().toString()
        expect(s[14]).toBe('4')
        val variantChar = s[19]
        check(variantChar in setOf('8', '9', 'a', 'b'), "Expected variant nibble 8/9/a/b, got: $variantChar")
        Verdict.PASS
    }

    // =========================================================================
    // 7. UUID v7 — Time-Ordered Random
    // =========================================================================

    suite.add("uuid/v7_version") {
        expect(UUID.v7().version).toBe(7)
        Verdict.PASS
    }

    suite.add("uuid/v7_variant") {
        expect(UUID.v7().variant).toBe("rfc4122")
        Verdict.PASS
    }

    suite.add("uuid/v7_ordering") {
        // The 48-bit timestamp (high 48 bits of msb = msb ushr 16) must be
        // non-decreasing. Within the same millisecond, random suffix can differ.
        val u1 = UUID.v7()
        val u2 = UUID.v7()
        val ts1 = u1.msb ushr 16
        val ts2 = u2.msb ushr 16
        check(
            java.lang.Long.compareUnsigned(ts1, ts2) <= 0,
            "v7 timestamps should be non-decreasing; ts1=$ts1 ts2=$ts2",
        )
        Verdict.PASS
    }

    suite.add("uuid/v7_uniqueness") {
        val seen = (1..100).map { UUID.v7() }.toSet()
        expect(seen.size).toBe(100)
        Verdict.PASS
    }

    // =========================================================================
    // 8. UUID v1 — Time-Based
    // =========================================================================

    suite.add("uuid/v1_version") {
        expect(UUID.v1().version).toBe(1)
        Verdict.PASS
    }

    suite.add("uuid/v1_variant") {
        expect(UUID.v1().variant).toBe("rfc4122")
        Verdict.PASS
    }

    suite.add("uuid/v1_uniqueness") {
        val seen = (1..100).map { UUID.v1() }.toSet()
        expect(seen.size).toBe(100)
        Verdict.PASS
    }

    // =========================================================================
    // 9. UUID v5 — Name-Based (SHA-1)
    // =========================================================================

    suite.add("uuid/v5_rfc_test_vector") {
        expect(UUID.v5(UUID.NAMESPACE_DNS, "python.org").toString()).toBe("886313e1-3b8a-5372-9b90-0c9aee199e5d")
        Verdict.PASS
    }

    suite.add("uuid/v5_deterministic") {
        val a = UUID.v5(UUID.NAMESPACE_DNS, "example.com")
        val b = UUID.v5(UUID.NAMESPACE_DNS, "example.com")
        expect(a).toBe(b)
        Verdict.PASS
    }

    suite.add("uuid/v5_different_names") {
        expect(UUID.v5(UUID.NAMESPACE_DNS, "example.com")).not().toBe(UUID.v5(UUID.NAMESPACE_DNS, "example.org"))
        Verdict.PASS
    }

    suite.add("uuid/v5_different_namespaces") {
        expect(UUID.v5(UUID.NAMESPACE_DNS, "example.com")).not().toBe(UUID.v5(UUID.NAMESPACE_URL, "example.com"))
        Verdict.PASS
    }

    suite.add("uuid/v5_version") {
        expect(UUID.v5(UUID.NAMESPACE_DNS, "test").version).toBe(5)
        Verdict.PASS
    }

    suite.add("uuid/v5_variant") {
        expect(UUID.v5(UUID.NAMESPACE_DNS, "test").variant).toBe("rfc4122")
        Verdict.PASS
    }

    // =========================================================================
    // 10. UUID v3 — Name-Based (MD5)
    // =========================================================================

    suite.add("uuid/v3_rfc_test_vector") {
        expect(UUID.v3(UUID.NAMESPACE_DNS, "python.org").toString()).toBe("6fa459ea-ee8a-3ca4-894e-db77e160355e")
        Verdict.PASS
    }

    suite.add("uuid/v3_deterministic") {
        val a = UUID.v3(UUID.NAMESPACE_DNS, "example.com")
        val b = UUID.v3(UUID.NAMESPACE_DNS, "example.com")
        expect(a).toBe(b)
        Verdict.PASS
    }

    suite.add("uuid/v3_different_from_v5") {
        expect(UUID.v3(UUID.NAMESPACE_DNS, "python.org")).not().toBe(UUID.v5(UUID.NAMESPACE_DNS, "python.org"))
        Verdict.PASS
    }

    suite.add("uuid/v3_version") {
        expect(UUID.v3(UUID.NAMESPACE_DNS, "test").version).toBe(3)
        Verdict.PASS
    }

    // =========================================================================
    // 11. Namespace constants
    // =========================================================================

    suite.add("uuid/namespace_dns") {
        expect(UUID.NAMESPACE_DNS.toString()).toBe("6ba7b810-9dad-11d1-80b4-00c04fd430c8")
        Verdict.PASS
    }

    suite.add("uuid/namespace_url") {
        expect(UUID.NAMESPACE_URL.toString()).toBe("6ba7b811-9dad-11d1-80b4-00c04fd430c8")
        Verdict.PASS
    }

    suite.add("uuid/namespace_oid") {
        expect(UUID.NAMESPACE_OID.toString()).toBe("6ba7b812-9dad-11d1-80b4-00c04fd430c8")
        Verdict.PASS
    }

    suite.add("uuid/namespace_x500") {
        expect(UUID.NAMESPACE_X500.toString()).toBe("6ba7b814-9dad-11d1-80b4-00c04fd430c8")
        Verdict.PASS
    }

    // =========================================================================
    // 12. data class behaviour
    // =========================================================================

    suite.add("uuid/data_class_copy") {
        val u = UUID.fromString("550e8400-e29b-41d4-a716-446655440000")
        val copy = u.copy()
        expect(copy).toBe(u)
        Verdict.PASS
    }

    suite.add("uuid/data_class_destructure") {
        val u = UUID.fromString("550e8400-e29b-41d4-a716-446655440000")
        val (m, l) = u
        expect(m).toBe(u.msb)
        expect(l).toBe(u.lsb)
        Verdict.PASS
    }
}
