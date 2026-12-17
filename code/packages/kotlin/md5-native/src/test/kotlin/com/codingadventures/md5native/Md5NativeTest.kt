package com.codingadventures.md5native

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

// The suite runs on test-bootstrap's L0 runner (no kotlin.test / JUnit). The
// native library is required: a missing cdylib makes every case fail rather
// than skip.

private fun a(s: String) = s.toByteArray(Charsets.UTF_8)

fun buildSuite(): Suite {
    val suite = Suite()

    suite.add("md5-native/rfcVectors") {
        expect(Md5Native.hexString(a(""))).toBe("d41d8cd98f00b204e9800998ecf8427e")
        expect(Md5Native.hexString(a("a"))).toBe("0cc175b9c0f1b6a831c399e269772661")
        expect(Md5Native.hexString(a("abc"))).toBe("900150983cd24fb0d6963f7d28e17f72")
        expect(Md5Native.hexString(a("message digest"))).toBe("f96b697d7cb7938d525a2f31aaf161d0")
        Verdict.Pass
    }

    suite.add("md5-native/bytes0To255") {
        val data = ByteArray(256) { it.toByte() }
        expect(Md5Native.hexString(data)).toBe("e2c865db4162bed963bfaa9ef6ac18f0")
        Verdict.Pass
    }

    suite.add("md5-native/digestIs16Bytes") {
        expect(Md5Native.sumMd5(a("")).size).toBe(16)
        expect(Md5Native.sumMd5(a("hello world")).size).toBe(16)
        Verdict.Pass
    }

    suite.add("md5-native/streamingMatchesOneShot") {
        Md5Native.Digest().use { h ->
            h.update(a("ab")); h.update(a("c"))
            expect(h.digest()).toEqual(Md5Native.sumMd5(a("abc")))
        }
        Verdict.Pass
    }

    suite.add("md5-native/streamingByteAtATime") {
        val data = ByteArray(100) { it.toByte() }
        Md5Native.Digest().use { h ->
            for (x in data) h.update(byteArrayOf(x))
            expect(h.digest()).toEqual(Md5Native.sumMd5(data))
        }
        Verdict.Pass
    }

    suite.add("md5-native/streamingEmptyAndNonDestructive") {
        Md5Native.Digest().use { e -> expect(e.digest()).toEqual(Md5Native.sumMd5(a(""))) }
        Md5Native.Digest().use { h ->
            h.update(a("abc"))
            expect(h.digest()).toEqual(h.digest())
            h.update(a("d"))
            expect(h.digest()).toEqual(Md5Native.sumMd5(a("abcd")))
        }
        Verdict.Pass
    }

    suite.add("md5-native/copyIsIndependent") {
        Md5Native.Digest().use { h ->
            h.update(a("ab"))
            h.copy().use { h2 ->
                h2.update(a("c")); h.update(a("x"))
                expect(h2.digest()).toEqual(Md5Native.sumMd5(a("abc")))
                expect(h.digest()).toEqual(Md5Native.sumMd5(a("abx")))
            }
        }
        Verdict.Pass
    }

    suite.add("md5-native/usingClosedThrows") {
        val h = Md5Native.Digest()
        h.update(a("abc"))
        h.close()
        expectThrown { h.update(a("x")) }.toThrow(IllegalStateException::class.java)
        expectThrown { h.digest() }.toThrow(IllegalStateException::class.java)
        h.close()
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
