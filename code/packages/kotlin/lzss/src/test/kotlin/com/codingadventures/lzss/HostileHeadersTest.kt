// ============================================================================
// HostileHeadersTest.kt — security regression tests
//
// Each case is a few bytes whose header claims an enormous count or length.  An
// implementation that sized an allocation or loop from the claim (or copied the
// whole output per byte) would exhaust memory or run for minutes; these tests
// run under a preemptive timeout.  They also round-trip every input of length
// <= 2 and a seeded random sample.
// ============================================================================

package com.codingadventures.lzss

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import java.time.Duration
import java.util.Random
import java.util.concurrent.Callable
import java.util.concurrent.ExecutionException
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.TimeoutException

object HostileHeadersTest {

    private val limit: Duration = Duration.ofSeconds(20)

    fun register(suite: Suite) {
        suite.registerTest("HostileHeadersTest/maxHeaderOnly", ::maxHeaderOnly)
        suite.registerTest("HostileHeadersTest/maxLengthOneLiteral", ::maxLengthOneLiteral)
        suite.registerTest("HostileHeadersTest/blockCountLargerThanRemainingBytes", ::blockCountLargerThanRemainingBytes)
        suite.registerTest("HostileHeadersTest/lengthInconsistentWithTokens", ::lengthInconsistentWithTokens)
        suite.registerTest("HostileHeadersTest/invalidMatchOffsetsAreRejected", ::invalidMatchOffsetsAreRejected)
        suite.registerTest("HostileHeadersTest/longOverlappingMatchesDecodeInLinearTime", ::longOverlappingMatchesDecodeInLinearTime)
        suite.registerTest("HostileHeadersTest/roundTripEveryInputUpToLength2", ::roundTripEveryInputUpToLength2)
        suite.registerTest("HostileHeadersTest/roundTripSeededRandomInputs", ::roundTripSeededRandomInputs)
    }

    private fun b(vararg v: Int): ByteArray = ByteArray(v.size) { v[it].toByte() }

    private fun u32(v: Long): ByteArray =
        b(((v shr 24) and 255).toInt(), ((v shr 16) and 255).toInt(), ((v shr 8) and 255).toInt(), (v and 255).toInt())

    private fun str(s: String): ByteArray = s.toByteArray(Charsets.ISO_8859_1)

    private fun <T> quick(body: () -> T): T {
        val executor = Executors.newSingleThreadExecutor()
        val future = executor.submit(Callable { body() })
        return try {
            future.get(limit.toMillis(), TimeUnit.MILLISECONDS)
        } catch (_: TimeoutException) {
            future.cancel(true)
            throw BootstrapAssertionError("execution exceeded timeout of $limit")
        } catch (_: InterruptedException) {
            Thread.currentThread().interrupt()
            throw BootstrapAssertionError("interrupted while awaiting result")
        } catch (e: ExecutionException) {
            when (val cause = e.cause) {
                is RuntimeException -> throw cause
                is Error -> throw cause
                else -> throw AssertionError(cause)
            }
        } finally {
            executor.shutdownNow()
        }
    }

    private fun hdr(len: Long, blocks: Long): ByteArray = u32(len) + u32(blocks)

    private fun maxHeaderOnly() {
        expect(quick { LZSS.decompress(ByteArray(8) { 0xFF.toByte() }) }.size).toBe(0)
    }

    private fun maxLengthOneLiteral() {
        expect(quick { LZSS.decompress(hdr(0x7FFFFFFFL, 1) + b(0, 120)) }).toEqual(str("x"))
        expect(quick { LZSS.decompress(hdr(0xFFFFFFFFL, 1) + b(0, 120)) }).toEqual(str("x"))
    }

    private fun blockCountLargerThanRemainingBytes() {
        expect(quick { LZSS.decompress(hdr(2, 0xFFFFFFFFL) + b(0, 104, 105)) }).toEqual(str("hi"))
    }

    private fun lengthInconsistentWithTokens() {
        expect(LZSS.decompress(hdr(1, 1) + b(0, 104, 105))).toEqual(str("h"))
    }

    private fun invalidMatchOffsetsAreRejected() {
        expectThrown { quick { LZSS.decompress(hdr(100, 1) + b(1, 0, 0, 5)) } }
            .toThrow<IllegalArgumentException>()
        expectThrown { quick { LZSS.decompress(hdr(100, 1) + b(1, 255, 255, 255)) } }
            .toThrow<IllegalArgumentException>()
    }

    private fun longOverlappingMatchesDecodeInLinearTime() {
        val d = ByteArray(2_000_000) { 'A'.code.toByte() }
        val c = LZSS.compress(d)
        val out = quick { LZSS.decompress(c) }
        if (!d.contentEquals(out)) {
            throw BootstrapAssertionError("long overlapping match decode mismatch")
        }
    }

    private fun roundTripEveryInputUpToLength2() {
        val inputs = ArrayList<ByteArray>()
        inputs.add(ByteArray(0))
        for (a in 0..255) {
            inputs.add(b(a))
            for (c in 0..255) inputs.add(b(a, c))
        }
        for (d in inputs) {
            val out = LZSS.decompress(LZSS.compress(d))
            if (!d.contentEquals(out)) {
                throw BootstrapAssertionError("round-trip mismatch for ${d.contentToString()}")
            }
        }
    }

    private fun roundTripSeededRandomInputs() {
        val rng = Random(0x5EED)
        val alphabets = intArrayOf(2, 4, 16, 256)
        for (i in 0 until 300) {
            val d = ByteArray(3 + rng.nextInt(597)) { rng.nextInt(alphabets[i % 4]).toByte() }
            val out = LZSS.decompress(LZSS.compress(d))
            if (!d.contentEquals(out)) {
                throw BootstrapAssertionError("random round-trip mismatch at i=$i")
            }
        }
    }
}
