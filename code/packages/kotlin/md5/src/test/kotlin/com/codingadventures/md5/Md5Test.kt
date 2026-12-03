// ============================================================================
// Md5Test.kt — Unit tests for Md5 (RFC 1321 vectors + properties)
// ============================================================================

package com.codingadventures.md5

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

internal fun Suite.registerTest(id: String, body: () -> Unit) {
    add(id) { _ ->
        try {
            body()
            Verdict.PASS
        } catch (e: BootstrapAssertionError) {
            Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.message)
        }
    }
}

object Md5Test {

    @JvmStatic
    fun main(args: Array<String>) {
        val suite = Suite()
        register(suite)
        exitProcess(L0Runner.runMain(suite, args))
    }

    fun register(suite: Suite) {
        suite.registerTest("Md5Test/rfc1321Vectors", ::rfc1321Vectors)
        suite.registerTest("Md5Test/littleEndianByteOrderOfA", ::littleEndianByteOrderOfA)
        suite.registerTest("Md5Test/bytes0To255KnownDigest", ::bytes0To255KnownDigest)
        suite.registerTest("Md5Test/digestIs16Bytes", ::digestIs16Bytes)
        suite.registerTest("Md5Test/hexIs32LowercaseChars", ::hexIs32LowercaseChars)
        suite.registerTest("Md5Test/deterministic", ::deterministic)
        suite.registerTest("Md5Test/avalanche", ::avalanche)
        suite.registerTest("Md5Test/nullByteDiffersFromEmpty", ::nullByteDiffersFromEmpty)
        suite.registerTest("Md5Test/everyByteValueHashesDistinctly", ::everyByteValueHashesDistinctly)
        suite.registerTest("Md5Test/blockBoundariesProduce16ByteDigests", ::blockBoundariesProduce16ByteDigests)
        suite.registerTest("Md5Test/boundary55And56Differ", ::boundary55And56Differ)
        suite.registerTest("Md5Test/allBoundarySizesDistinct", ::allBoundarySizesDistinct)
        suite.registerTest("Md5Test/streamingSingleWriteMatchesOneShot", ::streamingSingleWriteMatchesOneShot)
        suite.registerTest("Md5Test/streamingSplitMatchesOneShot", ::streamingSplitMatchesOneShot)
        suite.registerTest("Md5Test/streamingBlockSplitMatchesOneShot", ::streamingBlockSplitMatchesOneShot)
        suite.registerTest("Md5Test/streamingByteAtATimeMatchesOneShot", ::streamingByteAtATimeMatchesOneShot)
        suite.registerTest("Md5Test/streamingEmptyMatchesEmptyOneShot", ::streamingEmptyMatchesEmptyOneShot)
        suite.registerTest("Md5Test/streamingDigestIsNonDestructive", ::streamingDigestIsNonDestructive)
        suite.registerTest("Md5Test/streamingHexDigestMatches", ::streamingHexDigestMatches)
        suite.registerTest("Md5Test/streamingCopyIsIndependent", ::streamingCopyIsIndependent)
        suite.registerTest("Md5Test/streamingMillionAInTwoHalves", ::streamingMillionAInTwoHalves)
    }

    private fun a(s: String): ByteArray = s.toByteArray(Charsets.UTF_8)

    private fun rfc1321Vectors() {
        expect(Md5.hexString(a(""))).toBe("d41d8cd98f00b204e9800998ecf8427e")
        expect(Md5.hexString(a("a"))).toBe("0cc175b9c0f1b6a831c399e269772661")
        expect(Md5.hexString(a("abc"))).toBe("900150983cd24fb0d6963f7d28e17f72")
        expect(Md5.hexString(a("message digest"))).toBe("f96b697d7cb7938d525a2f31aaf161d0")
        expect(Md5.hexString(a("abcdefghijklmnopqrstuvwxyz"))).toBe("c3fcd3d76192e4007dfb496cca67e13b")
        expect(Md5.hexString(a("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789")))
            .toBe("d174ab98d277d9f5a5611c2c9f419d9f")
        expect(
            Md5.hexString(
                a("12345678901234567890123456789012345678901234567890123456789012345678901234567890"),
            ),
        ).toBe("57edf4a22be3c955ac49da2e2107b67a")
    }

    private fun littleEndianByteOrderOfA() {
        val d = Md5.sumMd5(a("a"))
        expect(d[0].toInt() and 0xff).toBe(0x0c)
        expect(d[1].toInt() and 0xff).toBe(0xc1)
        expect(d[2].toInt() and 0xff).toBe(0x75)
        expect(d[3].toInt() and 0xff).toBe(0xb9)
    }

    private fun bytes0To255KnownDigest() {
        val data = ByteArray(256) { it.toByte() }
        expect(Md5.hexString(data)).toBe("e2c865db4162bed963bfaa9ef6ac18f0")
    }

    private fun digestIs16Bytes() {
        expect(Md5.sumMd5(a("")).size).toBe(16)
        expect(Md5.sumMd5(a("hello world")).size).toBe(16)
        expect(Md5.sumMd5(ByteArray(1000)).size).toBe(16)
    }

    private fun hexIs32LowercaseChars() {
        val h = Md5.hexString(a("abc"))
        expect(h.length).toBe(32)
        expect(Regex("[0-9a-f]{32}").matches(h)).toBeTrue()
    }

    private fun deterministic() {
        expect(Md5.sumMd5(a("hello"))).toEqual(Md5.sumMd5(a("hello")))
    }

    private fun avalanche() {
        val h1 = Md5.sumMd5(a("hello"))
        val h2 = Md5.sumMd5(a("helo"))
        expect(h1).not().toEqual(h2)
        var bits = 0
        for (i in 0 until 16) bits += Integer.bitCount((h1[i].toInt() xor h2[i].toInt()) and 0xff)
        expect(bits).toBeGreaterThan(20)
    }

    private fun nullByteDiffersFromEmpty() {
        expect(Md5.sumMd5(byteArrayOf(0))).not().toEqual(Md5.sumMd5(a("")))
    }

    private fun everyByteValueHashesDistinctly() {
        val seen = HashSet<String>()
        for (i in 0..255) seen.add(Md5.hexString(byteArrayOf(i.toByte())))
        expect(seen.size).toBe(256)
    }

    private fun blockBoundariesProduce16ByteDigests() {
        for (n in intArrayOf(0, 55, 56, 63, 64, 127, 128)) {
            expect(Md5.sumMd5(ByteArray(n)).size).toBe(16)
        }
    }

    private fun boundary55And56Differ() {
        expect(Md5.sumMd5(ByteArray(55))).not().toEqual(Md5.sumMd5(ByteArray(56)))
    }

    private fun allBoundarySizesDistinct() {
        val seen = HashSet<String>()
        for (n in intArrayOf(0, 55, 56, 63, 64, 127, 128)) seen.add(Md5.hexString(ByteArray(n)))
        expect(seen.size).toBe(7)
    }

    private fun streamingSingleWriteMatchesOneShot() {
        val h = Md5.Digest()
        h.update(a("abc"))
        expect(h.digest()).toEqual(Md5.sumMd5(a("abc")))
    }

    private fun streamingSplitMatchesOneShot() {
        val h = Md5.Digest()
        h.update(a("ab"))
        h.update(a("c"))
        expect(h.digest()).toEqual(Md5.sumMd5(a("abc")))
    }

    private fun streamingBlockSplitMatchesOneShot() {
        val data = ByteArray(128)
        val h = Md5.Digest()
        h.update(data.copyOfRange(0, 64))
        h.update(data.copyOfRange(64, 128))
        expect(h.digest()).toEqual(Md5.sumMd5(data))
    }

    private fun streamingByteAtATimeMatchesOneShot() {
        val data = ByteArray(100) { it.toByte() }
        val h = Md5.Digest()
        for (b in data) h.update(byteArrayOf(b))
        expect(h.digest()).toEqual(Md5.sumMd5(data))
    }

    private fun streamingEmptyMatchesEmptyOneShot() {
        expect(Md5.Digest().digest()).toEqual(Md5.sumMd5(a("")))
    }

    private fun streamingDigestIsNonDestructive() {
        val h = Md5.Digest()
        h.update(a("hello"))
        expect(h.digest()).toEqual(h.digest())
        h.update(a(" world"))
        expect(h.digest()).toEqual(Md5.sumMd5(a("hello world")))
    }

    private fun streamingHexDigestMatches() {
        val h = Md5.Digest()
        h.update(a("abc"))
        expect(h.hexDigest()).toBe("900150983cd24fb0d6963f7d28e17f72")
    }

    private fun streamingCopyIsIndependent() {
        val h = Md5.Digest()
        h.update(a("ab"))
        val h2 = h.copy()
        h2.update(a("c"))
        h.update(a("x"))
        expect(h2.digest()).toEqual(Md5.sumMd5(a("abc")))
        expect(h.digest()).toEqual(Md5.sumMd5(a("abx")))
    }

    private fun streamingMillionAInTwoHalves() {
        val data = ByteArray(1_000_000) { 'a'.code.toByte() }
        val h = Md5.Digest()
        h.update(data.copyOfRange(0, 500_000))
        h.update(data.copyOfRange(500_000, 1_000_000))
        expect(h.digest()).toEqual(Md5.sumMd5(data))
    }
}
