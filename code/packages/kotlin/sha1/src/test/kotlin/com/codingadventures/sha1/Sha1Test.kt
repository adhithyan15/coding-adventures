// ============================================================================
// Sha1Test.kt — Unit tests for Sha1 (FIPS 180-4 / RFC 3174 vectors)
// ============================================================================

package com.codingadventures.sha1

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    registerSha1Tests(suite)
    exitProcess(L0Runner.runMain(suite, args))
}

private fun a(s: String): ByteArray = s.toByteArray(Charsets.UTF_8)

private fun check(condition: Boolean, message: String) {
    if (!condition) {
        throw BootstrapAssertionError(message)
    }
}

internal fun registerSha1Tests(suite: Suite) {

    suite.add("sha1/vectors") {
        expect(Sha1.hexString(a(""))).toBe("da39a3ee5e6b4b0d3255bfef95601890afd80709")
        expect(Sha1.hexString(a("abc"))).toBe("a9993e364706816aba3e25717850c26c9cd0d89d")
        val msg = "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
        expect(msg.length).toBe(56)
        expect(Sha1.hexString(a(msg))).toBe("84983e441c3bd26ebaae4aa1f95129e5e54670f1")
        Verdict.PASS
    }

    suite.add("sha1/million_a") {
        val data = ByteArray(1_000_000) { 'a'.code.toByte() }
        expect(Sha1.hexString(data)).toBe("34aa973cd4c4daa4f61eeb2bdbad27316534016f")
        Verdict.PASS
    }

    suite.add("sha1/digest_is_20_bytes") {
        expect(Sha1.sum1(a("")).size).toBe(20)
        expect(Sha1.sum1(a("hello world")).size).toBe(20)
        expect(Sha1.sum1(ByteArray(1000)).size).toBe(20)
        Verdict.PASS
    }

    suite.add("sha1/hex_is_40_lowercase_chars") {
        val h = Sha1.hexString(a("abc"))
        expect(h.length).toBe(40)
        expect(Regex("[0-9a-f]{40}").matches(h)).toBeTrue()
        Verdict.PASS
    }

    suite.add("sha1/deterministic") {
        expect(Sha1.sum1(a("hello"))).toEqual(Sha1.sum1(a("hello")))
        Verdict.PASS
    }

    suite.add("sha1/avalanche") {
        val h1 = Sha1.sum1(a("hello"))
        val h2 = Sha1.sum1(a("helo"))
        expect(h1.contentEquals(h2)).toBeFalse()
        var bits = 0
        for (i in 0 until 20) bits += Integer.bitCount((h1[i].toInt() xor h2[i].toInt()) and 0xff)
        check(bits > 30, "only $bits bits differed")
        Verdict.PASS
    }

    suite.add("sha1/null_byte_differs_from_empty") {
        expect(Sha1.sum1(byteArrayOf(0)).contentEquals(Sha1.sum1(a("")))).toBeFalse()
        Verdict.PASS
    }

    suite.add("sha1/every_byte_value_hashes_distinctly") {
        val seen = HashSet<String>()
        for (i in 0..255) seen.add(Sha1.hexString(byteArrayOf(i.toByte())))
        expect(seen.size).toBe(256)
        Verdict.PASS
    }

    suite.add("sha1/block_boundaries_produce_20_byte_digests") {
        for (n in intArrayOf(0, 55, 56, 63, 64, 127, 128)) {
            expect(Sha1.sum1(ByteArray(n)).size).toBe(20)
        }
        Verdict.PASS
    }

    suite.add("sha1/boundary_55_and_56_differ") {
        expect(Sha1.sum1(ByteArray(55)).contentEquals(Sha1.sum1(ByteArray(56)))).toBeFalse()
        Verdict.PASS
    }

    suite.add("sha1/all_boundary_sizes_distinct") {
        val seen = HashSet<String>()
        for (n in intArrayOf(0, 55, 56, 63, 64, 127, 128)) seen.add(Sha1.hexString(ByteArray(n)))
        expect(seen.size).toBe(7)
        Verdict.PASS
    }

    suite.add("sha1/streaming_single_write_matches_one_shot") {
        val h = Sha1.Digest(); h.update(a("abc"))
        expect(h.digest()).toEqual(Sha1.sum1(a("abc")))
        Verdict.PASS
    }

    suite.add("sha1/streaming_split_matches_one_shot") {
        val h = Sha1.Digest(); h.update(a("ab")); h.update(a("c"))
        expect(h.digest()).toEqual(Sha1.sum1(a("abc")))
        Verdict.PASS
    }

    suite.add("sha1/streaming_block_split_matches_one_shot") {
        val data = ByteArray(128)
        val h = Sha1.Digest()
        h.update(data.copyOfRange(0, 64)); h.update(data.copyOfRange(64, 128))
        expect(h.digest()).toEqual(Sha1.sum1(data))
        Verdict.PASS
    }

    suite.add("sha1/streaming_byte_at_a_time_matches_one_shot") {
        val data = ByteArray(100) { it.toByte() }
        val h = Sha1.Digest()
        for (b in data) h.update(byteArrayOf(b))
        expect(h.digest()).toEqual(Sha1.sum1(data))
        Verdict.PASS
    }

    suite.add("sha1/streaming_empty_matches_empty_one_shot") {
        expect(Sha1.Digest().digest()).toEqual(Sha1.sum1(a("")))
        Verdict.PASS
    }

    suite.add("sha1/streaming_digest_is_non_destructive") {
        val h = Sha1.Digest(); h.update(a("hello"))
        expect(h.digest()).toEqual(h.digest())
        h.update(a(" world"))
        expect(h.digest()).toEqual(Sha1.sum1(a("hello world")))
        Verdict.PASS
    }

    suite.add("sha1/streaming_hex_digest_matches") {
        val h = Sha1.Digest(); h.update(a("abc"))
        expect(h.hexDigest()).toBe("a9993e364706816aba3e25717850c26c9cd0d89d")
        Verdict.PASS
    }

    suite.add("sha1/streaming_copy_is_independent") {
        val h = Sha1.Digest(); h.update(a("ab"))
        val h2 = h.copy()
        h2.update(a("c")); h.update(a("x"))
        expect(h2.digest()).toEqual(Sha1.sum1(a("abc")))
        expect(h.digest()).toEqual(Sha1.sum1(a("abx")))
        Verdict.PASS
    }

    suite.add("sha1/streaming_million_a_in_two_halves") {
        val data = ByteArray(1_000_000) { 'a'.code.toByte() }
        val h = Sha1.Digest()
        h.update(data.copyOfRange(0, 500_000)); h.update(data.copyOfRange(500_000, 1_000_000))
        expect(h.hexDigest()).toBe("34aa973cd4c4daa4f61eeb2bdbad27316534016f")
        Verdict.PASS
    }
}
