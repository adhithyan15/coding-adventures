package com.codingadventures.sha256native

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

    suite.add("sha256-native/fipsVectors") {
        expect(Sha256Native.sha256Hex(a(""))).toBe("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")
        expect(Sha256Native.sha256Hex(a("abc"))).toBe("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        expect(Sha256Native.sha256Hex(a("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")))
            .toBe("248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1")
        Verdict.Pass
    }

    suite.add("sha256-native/millionA") {
        val data = ByteArray(1_000_000) { 'a'.code.toByte() }
        expect(Sha256Native.sha256Hex(data)).toBe("cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0")
        Verdict.Pass
    }

    suite.add("sha256-native/digestIs32Bytes") {
        expect(Sha256Native.sha256(a("")).size).toBe(32)
        expect(Sha256Native.sha256(a("hello world")).size).toBe(32)
        Verdict.Pass
    }

    suite.add("sha256-native/streamingMatchesOneShot") {
        Sha256Native.Hasher().use { h ->
            h.update(a("ab")); h.update(a("c"))
            expect(h.digest()).toEqual(Sha256Native.sha256(a("abc")))
        }
        Verdict.Pass
    }

    suite.add("sha256-native/streamingByteAtATime") {
        val data = ByteArray(100) { it.toByte() }
        Sha256Native.Hasher().use { h ->
            for (x in data) h.update(byteArrayOf(x))
            expect(h.digest()).toEqual(Sha256Native.sha256(data))
        }
        Verdict.Pass
    }

    suite.add("sha256-native/streamingEmptyAndNonDestructive") {
        Sha256Native.Hasher().use { e -> expect(e.digest()).toEqual(Sha256Native.sha256(a(""))) }
        Sha256Native.Hasher().use { h ->
            h.update(a("abc"))
            expect(h.digest()).toEqual(h.digest())
            h.update(a("d"))
            expect(h.digest()).toEqual(Sha256Native.sha256(a("abcd")))
        }
        Verdict.Pass
    }

    suite.add("sha256-native/copyIsIndependent") {
        Sha256Native.Hasher().use { h ->
            h.update(a("ab"))
            h.copy().use { h2 ->
                h2.update(a("c")); h.update(a("x"))
                expect(h2.digest()).toEqual(Sha256Native.sha256(a("abc")))
                expect(h.digest()).toEqual(Sha256Native.sha256(a("abx")))
            }
        }
        Verdict.Pass
    }

    suite.add("sha256-native/usingClosedThrows") {
        val h = Sha256Native.Hasher()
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
