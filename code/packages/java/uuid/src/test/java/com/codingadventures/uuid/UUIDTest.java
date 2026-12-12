// ============================================================================
// UUIDTest.java — Unit Tests for UUID
// ============================================================================

package com.codingadventures.uuid;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.HashSet;
import java.util.Set;

class UUIDTest {

    private static void assertTrue(boolean condition, String message) {
        if (!condition) {
            throw new BootstrapAssertionError(message);
        }
    }

    static void register(Suite suite) {
        // =====================================================================
        // 1. Construction and parsing
        // =====================================================================

        suite.add("fromStringStandard", ctx -> {
            UUID u = UUID.fromString("550e8400-e29b-41d4-a716-446655440000");
            expect(u.toString()).toBe("550e8400-e29b-41d4-a716-446655440000");
            return Verdict.PASS;
        });

        suite.add("fromStringUppercase", ctx -> {
            UUID u = UUID.fromString("550E8400-E29B-41D4-A716-446655440000");
            expect(u.toString()).toBe("550e8400-e29b-41d4-a716-446655440000");
            return Verdict.PASS;
        });

        suite.add("fromStringCompact", ctx -> {
            UUID u = UUID.fromString("550e8400e29b41d4a716446655440000");
            expect(u.toString()).toBe("550e8400-e29b-41d4-a716-446655440000");
            return Verdict.PASS;
        });

        suite.add("fromStringBraced", ctx -> {
            UUID u = UUID.fromString("{550e8400-e29b-41d4-a716-446655440000}");
            expect(u.toString()).toBe("550e8400-e29b-41d4-a716-446655440000");
            return Verdict.PASS;
        });

        suite.add("fromStringUrn", ctx -> {
            UUID u = UUID.fromString("urn:uuid:550e8400-e29b-41d4-a716-446655440000");
            expect(u.toString()).toBe("550e8400-e29b-41d4-a716-446655440000");
            return Verdict.PASS;
        });

        suite.add("fromStringRejectsInvalid", ctx -> {
            expectThrown(() -> UUID.fromString("not-a-uuid")).toThrow(UUIDException.class);
            expectThrown(() -> UUID.fromString("550e8400-e29b-41d4-a716-44665544000z")).toThrow(UUIDException.class);
            expectThrown(() -> UUID.fromString("")).toThrow(UUIDException.class);
            expectThrown(() -> UUID.fromString(null)).toThrow(UUIDException.class);
            return Verdict.PASS;
        });

        suite.add("fromBytesRoundtrip", ctx -> {
            UUID u = UUID.fromString("550e8400-e29b-41d4-a716-446655440000");
            byte[] b = u.toBytes();
            expect(b.length).toBe(16);
            expect(UUID.fromBytes(b)).toBe(u);
            return Verdict.PASS;
        });

        suite.add("fromBytesRejectsWrongLength", ctx -> {
            expectThrown(() -> UUID.fromBytes(new byte[15])).toThrow(UUIDException.class);
            expectThrown(() -> UUID.fromBytes(new byte[17])).toThrow(UUIDException.class);
            expectThrown(() -> UUID.fromBytes(null)).toThrow(UUIDException.class);
            return Verdict.PASS;
        });

        // =====================================================================
        // 2. Properties
        // =====================================================================

        suite.add("versionV4", ctx -> {
            UUID u = UUID.fromString("550e8400-e29b-41d4-a716-446655440000");
            expect(u.version()).toBe(4);
            return Verdict.PASS;
        });

        suite.add("versionV1", ctx -> {
            UUID u = UUID.fromString("6ba7b810-9dad-11d1-80b4-00c04fd430c8");
            expect(u.version()).toBe(1);
            return Verdict.PASS;
        });

        suite.add("versionV5", ctx -> {
            UUID u = UUID.fromString("886313e1-3b8a-5372-9b90-0c9aee199e5d");
            expect(u.version()).toBe(5);
            return Verdict.PASS;
        });

        suite.add("variantRfc4122", ctx -> {
            for (String nibble : new String[]{"8", "9", "a", "b"}) {
                UUID u = UUID.fromString("550e8400-e29b-41d4-" + nibble + "716-446655440000");
                expect(u.variant()).toBe("rfc4122");
            }
            return Verdict.PASS;
        });

        suite.add("isNil", ctx -> {
            expect(UUID.NIL.isNil()).toBeTrue();
            expect(UUID.v4().isNil()).toBeFalse();
            return Verdict.PASS;
        });

        suite.add("isMax", ctx -> {
            expect(UUID.MAX.isMax()).toBeTrue();
            expect(UUID.v4().isMax()).toBeFalse();
            return Verdict.PASS;
        });

        suite.add("nilString", ctx -> {
            expect(UUID.NIL.toString()).toBe("00000000-0000-0000-0000-000000000000");
            return Verdict.PASS;
        });

        suite.add("maxString", ctx -> {
            expect(UUID.MAX.toString()).toBe("ffffffff-ffff-ffff-ffff-ffffffffffff");
            return Verdict.PASS;
        });

        // =====================================================================
        // 3. Equality and hashing
        // =====================================================================

        suite.add("equalityAndHash", ctx -> {
            UUID a = UUID.fromString("550e8400-e29b-41d4-a716-446655440000");
            UUID b = UUID.fromString("550e8400-e29b-41d4-a716-446655440000");
            expect(b).toBe(a);
            expect(b.hashCode()).toBe(a.hashCode());
            return Verdict.PASS;
        });

        suite.add("notEqual", ctx -> {
            UUID a = UUID.fromString("550e8400-e29b-41d4-a716-446655440000");
            UUID b = UUID.fromString("6ba7b810-9dad-11d1-80b4-00c04fd430c8");
            expect(b).not().toBe(a);
            return Verdict.PASS;
        });

        suite.add("hashSetDeduplicates", ctx -> {
            UUID a = UUID.fromString("550e8400-e29b-41d4-a716-446655440000");
            UUID b = UUID.fromString("550e8400-e29b-41d4-a716-446655440000");
            Set<UUID> set = new HashSet<>();
            set.add(a);
            set.add(b);
            expect(set.size()).toBe(1);
            return Verdict.PASS;
        });

        // =====================================================================
        // 4. compareTo
        // =====================================================================

        suite.add("compareToOrdering", ctx -> {
            UUID smaller = UUID.fromString("00000000-0000-0000-0000-000000000001");
            UUID larger  = UUID.fromString("00000000-0000-0000-0000-000000000002");
            expect(smaller.compareTo(larger)).toBeLessThan(0);
            expect(larger.compareTo(smaller)).toBeGreaterThan(0);
            expect(smaller.compareTo(smaller)).toBe(0);
            return Verdict.PASS;
        });

        // =====================================================================
        // 5. isValid
        // =====================================================================

        suite.add("isValidTrue", ctx -> {
            expect(UUID.isValid("550e8400-e29b-41d4-a716-446655440000")).toBeTrue();
            expect(UUID.isValid("550e8400e29b41d4a716446655440000")).toBeTrue();
            expect(UUID.isValid("{550e8400-e29b-41d4-a716-446655440000}")).toBeTrue();
            expect(UUID.isValid("urn:uuid:550e8400-e29b-41d4-a716-446655440000")).toBeTrue();
            return Verdict.PASS;
        });

        suite.add("isValidFalse", ctx -> {
            expect(UUID.isValid("not-a-uuid")).toBeFalse();
            expect(UUID.isValid("")).toBeFalse();
            expect(UUID.isValid(null)).toBeFalse();
            expect(UUID.isValid("550e8400-e29b-41d4-a716-44665544000z")).toBeFalse();
            return Verdict.PASS;
        });

        // =====================================================================
        // 6. UUID v4 — Random
        // =====================================================================

        suite.add("v4Version", ctx -> {
            expect(UUID.v4().version()).toBe(4);
            return Verdict.PASS;
        });

        suite.add("v4Variant", ctx -> {
            expect(UUID.v4().variant()).toBe("rfc4122");
            return Verdict.PASS;
        });

        suite.add("v4Uniqueness", ctx -> {
            Set<UUID> seen = new HashSet<>();
            for (int i = 0; i < 1000; i++) seen.add(UUID.v4());
            expect(seen.size()).toBe(1000);
            return Verdict.PASS;
        });

        suite.add("v4Format", ctx -> {
            String s = UUID.v4().toString();
            expect(s.charAt(14)).toBe('4');
            char variant = s.charAt(19);
            assertTrue(variant == '8' || variant == '9' || variant == 'a' || variant == 'b',
                "Expected variant nibble 8/9/a/b, got: " + variant);
            return Verdict.PASS;
        });

        // =====================================================================
        // 7. UUID v7 — Time-Ordered Random
        // =====================================================================

        suite.add("v7Version", ctx -> {
            expect(UUID.v7().version()).toBe(7);
            return Verdict.PASS;
        });

        suite.add("v7Variant", ctx -> {
            expect(UUID.v7().variant()).toBe("rfc4122");
            return Verdict.PASS;
        });

        suite.add("v7Ordering", ctx -> {
            UUID u1 = UUID.v7();
            UUID u2 = UUID.v7();
            long ts1 = u1.msb >>> 16;
            long ts2 = u2.msb >>> 16;
            assertTrue(Long.compareUnsigned(ts1, ts2) <= 0,
                "v7 timestamps should be non-decreasing; ts1=" + ts1 + " ts2=" + ts2);
            return Verdict.PASS;
        });

        suite.add("v7Uniqueness", ctx -> {
            Set<UUID> seen = new HashSet<>();
            for (int i = 0; i < 100; i++) seen.add(UUID.v7());
            expect(seen.size()).toBe(100);
            return Verdict.PASS;
        });

        // =====================================================================
        // 8. UUID v1 — Time-Based
        // =====================================================================

        suite.add("v1Version", ctx -> {
            expect(UUID.v1().version()).toBe(1);
            return Verdict.PASS;
        });

        suite.add("v1Variant", ctx -> {
            expect(UUID.v1().variant()).toBe("rfc4122");
            return Verdict.PASS;
        });

        suite.add("v1Uniqueness", ctx -> {
            Set<UUID> seen = new HashSet<>();
            for (int i = 0; i < 100; i++) seen.add(UUID.v1());
            expect(seen.size()).toBe(100);
            return Verdict.PASS;
        });

        // =====================================================================
        // 9. UUID v5 — Name-Based (SHA-1)
        // =====================================================================

        suite.add("v5RfcTestVector", ctx -> {
            expect(UUID.v5(UUID.NAMESPACE_DNS, "python.org").toString())
                .toBe("886313e1-3b8a-5372-9b90-0c9aee199e5d");
            return Verdict.PASS;
        });

        suite.add("v5Deterministic", ctx -> {
            UUID a = UUID.v5(UUID.NAMESPACE_DNS, "example.com");
            UUID b = UUID.v5(UUID.NAMESPACE_DNS, "example.com");
            expect(b).toBe(a);
            return Verdict.PASS;
        });

        suite.add("v5DifferentNames", ctx -> {
            UUID a = UUID.v5(UUID.NAMESPACE_DNS, "example.com");
            UUID b = UUID.v5(UUID.NAMESPACE_DNS, "example.org");
            expect(b).not().toBe(a);
            return Verdict.PASS;
        });

        suite.add("v5DifferentNamespaces", ctx -> {
            UUID a = UUID.v5(UUID.NAMESPACE_DNS, "example.com");
            UUID b = UUID.v5(UUID.NAMESPACE_URL, "example.com");
            expect(b).not().toBe(a);
            return Verdict.PASS;
        });

        suite.add("v5Version", ctx -> {
            expect(UUID.v5(UUID.NAMESPACE_DNS, "test").version()).toBe(5);
            return Verdict.PASS;
        });

        suite.add("v5Variant", ctx -> {
            expect(UUID.v5(UUID.NAMESPACE_DNS, "test").variant()).toBe("rfc4122");
            return Verdict.PASS;
        });

        // =====================================================================
        // 10. UUID v3 — Name-Based (MD5)
        // =====================================================================

        suite.add("v3RfcTestVector", ctx -> {
            expect(UUID.v3(UUID.NAMESPACE_DNS, "python.org").toString())
                .toBe("6fa459ea-ee8a-3ca4-894e-db77e160355e");
            return Verdict.PASS;
        });

        suite.add("v3Deterministic", ctx -> {
            UUID a = UUID.v3(UUID.NAMESPACE_DNS, "example.com");
            UUID b = UUID.v3(UUID.NAMESPACE_DNS, "example.com");
            expect(b).toBe(a);
            return Verdict.PASS;
        });

        suite.add("v3DifferentFromV5", ctx -> {
            UUID a = UUID.v3(UUID.NAMESPACE_DNS, "python.org");
            UUID b = UUID.v5(UUID.NAMESPACE_DNS, "python.org");
            expect(b).not().toBe(a);
            return Verdict.PASS;
        });

        suite.add("v3Version", ctx -> {
            expect(UUID.v3(UUID.NAMESPACE_DNS, "test").version()).toBe(3);
            return Verdict.PASS;
        });

        // =====================================================================
        // 11. Namespace constants
        // =====================================================================

        suite.add("namespaceDns", ctx -> {
            expect(UUID.NAMESPACE_DNS.toString()).toBe("6ba7b810-9dad-11d1-80b4-00c04fd430c8");
            return Verdict.PASS;
        });

        suite.add("namespaceUrl", ctx -> {
            expect(UUID.NAMESPACE_URL.toString()).toBe("6ba7b811-9dad-11d1-80b4-00c04fd430c8");
            return Verdict.PASS;
        });

        suite.add("namespaceOid", ctx -> {
            expect(UUID.NAMESPACE_OID.toString()).toBe("6ba7b812-9dad-11d1-80b4-00c04fd430c8");
            return Verdict.PASS;
        });

        suite.add("namespaceX500", ctx -> {
            expect(UUID.NAMESPACE_X500.toString()).toBe("6ba7b814-9dad-11d1-80b4-00c04fd430c8");
            return Verdict.PASS;
        });
    }

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }
}
