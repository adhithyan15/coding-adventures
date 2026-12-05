// ============================================================================
// Sha256Test.kt — Unit tests for Sha256 (FIPS 180-4 vectors + properties)
// ============================================================================

package com.codingadventures.sha256

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    registerSha256Tests(suite)
    exitProcess(L0Runner.runMain(suite, args))
}

private fun a(s: String): ByteArray = s.toByteArray(Charsets.UTF_8)

private fun check(condition: Boolean, message: String) {
    if (!condition) {
        throw BootstrapAssertionError(message)
    }
}

internal fun registerSha256Tests(suite: Suite) {

    // ── FIPS 180-4 known-answer vectors ──────────────────────────────────────

    suite.add("sha256/fips_vectors") {
        expect(Sha256.sha256Hex(a("")))
            .toBe("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
        expect(Sha256.sha256Hex(a("abc")))
            .toBe("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        val msg = "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
        expect(msg.length).toBe(56)
        expect(Sha256.sha256Hex(a(msg)))
            .toBe("248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1")
        Verdict.PASS
    }

    suite.add("sha256/fips_million_a") {
        val data = ByteArray(1_000_000) { 'a'.code.toByte() }
        expect(Sha256.sha256Hex(data))
            .toBe("cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0")
        Verdict.PASS
    }

    // ── Output format ────────────────────────────────────────────────────────

    suite.add("sha256/digest_is_32_bytes") {
        expect(Sha256.sha256(a("")).size).toBe(32)
        expect(Sha256.sha256(a("hello world")).size).toBe(32)
        expect(Sha256.sha256(ByteArray(1000)).size).toBe(32)
        Verdict.PASS
    }

    suite.add("sha256/hex_is_64_lowercase_chars") {
        val h = Sha256.sha256Hex(a("abc"))
        expect(h.length).toBe(64)
        expect(Regex("[0-9a-f]{64}").matches(h)).toBeTrue()
        Verdict.PASS
    }

    // ── Properties ───────────────────────────────────────────────────────────

    suite.add("sha256/deterministic") {
        expect(Sha256.sha256(a("hello"))).toEqual(Sha256.sha256(a("hello")))
        Verdict.PASS
    }

    suite.add("sha256/avalanche") {
        val h1 = Sha256.sha256(a("hello"))
        val h2 = Sha256.sha256(a("helo"))
        expect(h1.contentEquals(h2)).toBeFalse()
        var bits = 0
        for (i in 0 until 32) bits += Integer.bitCount((h1[i].toInt() xor h2[i].toInt()) and 0xff)
        check(bits > 40, "only $bits bits differed")
        Verdict.PASS
    }

    suite.add("sha256/null_byte_differs_from_empty") {
        expect(Sha256.sha256(byteArrayOf(0)).contentEquals(Sha256.sha256(a("")))).toBeFalse()
        Verdict.PASS
    }

    suite.add("sha256/every_byte_value_hashes_distinctly") {
        val seen = HashSet<String>()
        for (i in 0..255) seen.add(Sha256.sha256Hex(byteArrayOf(i.toByte())))
        expect(seen.size).toBe(256)
        Verdict.PASS
    }

    // ── Padding / block boundaries ───────────────────────────────────────────

    suite.add("sha256/block_boundaries_produce_32_byte_digests") {
        for (n in intArrayOf(55, 56, 63, 64, 127, 128)) {
            expect(Sha256.sha256(ByteArray(n)).size).toBe(32)
        }
        Verdict.PASS
    }

    suite.add("sha256/boundary_55_and_56_differ") {
        expect(Sha256.sha256(ByteArray(55)).contentEquals(Sha256.sha256(ByteArray(56)))).toBeFalse()
        Verdict.PASS
    }

    suite.add("sha256/all_boundary_sizes_distinct") {
        val seen = HashSet<String>()
        for (n in intArrayOf(55, 56, 63, 64, 127, 128)) seen.add(Sha256.sha256Hex(ByteArray(n)))
        expect(seen.size).toBe(6)
        Verdict.PASS
    }

    // ── Streaming hasher ─────────────────────────────────────────────────────

    suite.add("sha256/streaming_single_write_matches_one_shot") {
        val h = Sha256.Hasher(); h.update(a("abc"))
        expect(h.digest()).toEqual(Sha256.sha256(a("abc")))
        Verdict.PASS
    }

    suite.add("sha256/streaming_split_matches_one_shot") {
        val h = Sha256.Hasher(); h.update(a("ab")); h.update(a("c"))
        expect(h.digest()).toEqual(Sha256.sha256(a("abc")))
        Verdict.PASS
    }

    suite.add("sha256/streaming_block_split_matches_one_shot") {
        val data = ByteArray(128)
        val h = Sha256.Hasher()
        h.update(data.copyOfRange(0, 64)); h.update(data.copyOfRange(64, 128))
        expect(h.digest()).toEqual(Sha256.sha256(data))
        Verdict.PASS
    }

    suite.add("sha256/streaming_byte_at_a_time_matches_one_shot") {
        val data = ByteArray(100) { it.toByte() }
        val h = Sha256.Hasher()
        for (b in data) h.update(byteArrayOf(b))
        expect(h.digest()).toEqual(Sha256.sha256(data))
        Verdict.PASS
    }

    suite.add("sha256/streaming_empty_matches_empty_one_shot") {
        expect(Sha256.Hasher().digest()).toEqual(Sha256.sha256(a("")))
        Verdict.PASS
    }

    suite.add("sha256/streaming_digest_is_non_destructive") {
        val h = Sha256.Hasher(); h.update(a("abc"))
        expect(h.digest()).toEqual(h.digest())
        h.update(a("d"))
        expect(h.digest()).toEqual(Sha256.sha256(a("abcd")))
        Verdict.PASS
    }

    suite.add("sha256/streaming_hex_digest_matches") {
        val h = Sha256.Hasher(); h.update(a("abc"))
        expect(h.hexDigest()).toBe(Sha256.sha256Hex(a("abc")))
        Verdict.PASS
    }

    suite.add("sha256/streaming_copy_is_independent") {
        val h = Sha256.Hasher(); h.update(a("ab"))
        val h2 = h.copy()
        h2.update(a("c")); h.update(a("x"))
        expect(h2.digest()).toEqual(Sha256.sha256(a("abc")))
        expect(h.digest()).toEqual(Sha256.sha256(a("abx")))
        Verdict.PASS
    }

    suite.add("sha256/streaming_million_a_in_two_halves") {
        val data = ByteArray(1_000_000) { 'a'.code.toByte() }
        val h = Sha256.Hasher()
        h.update(data.copyOfRange(0, 500_000)); h.update(data.copyOfRange(500_000, 1_000_000))
        expect(h.hexDigest()).toBe("cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0")
        Verdict.PASS
    }
}
