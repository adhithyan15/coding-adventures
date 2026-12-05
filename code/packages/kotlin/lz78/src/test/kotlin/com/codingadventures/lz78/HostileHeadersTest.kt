// ============================================================================
// HostileHeadersTest.kt — security regression tests
//
// Each case is a few bytes whose header claims an enormous count or length.  An
// implementation that sized an allocation or loop from the claim (or copied the
// whole output per byte) would exhaust memory or run for minutes; these tests
// run under a preemptive timeout.  They also round-trip every input of length
// <= 2 and a seeded random sample.
// ============================================================================

package com.codingadventures.lz78

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.Suite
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
        suite.registerTest("HostileHeadersTest/maxHeaderIsRejected", ::maxHeaderIsRejected)
        suite.registerTest("HostileHeadersTest/maxLengthWithTooFewTokensIsRejected", ::maxLengthWithTooFewTokensIsRejected)
        suite.registerTest("HostileHeadersTest/countLargerThanDataIsRejected", ::countLargerThanDataIsRejected)
        suite.registerTest("HostileHeadersTest/danglingDictionaryIndexIsRejected", ::danglingDictionaryIndexIsRejected)
        suite.registerTest("HostileHeadersTest/roundTripEveryInputUpToLength2", ::roundTripEveryInputUpToLength2)
        suite.registerTest("HostileHeadersTest/roundTripSeededRandomInputs", ::roundTripSeededRandomInputs)
    }

    private fun b(vararg v: Int): ByteArray = ByteArray(v.size) { v[it].toByte() }

    private fun u32(v: Long): ByteArray =
        b(((v shr 24) and 255).toInt(), ((v shr 16) and 255).toInt(), ((v shr 8) and 255).toInt(), (v and 255).toInt())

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

    private fun hdr(len: Long, count: Long): ByteArray = u32(len) + u32(count)

    private fun maxHeaderIsRejected() {
        expectThrown { quick { Lz78.decompress(ByteArray(8) { 0xFF.toByte() }) } }
            .toThrow<IllegalArgumentException>()
    }

    private fun maxLengthWithTooFewTokensIsRejected() {
        expectThrown { quick { Lz78.decompress(hdr(0x7FFFFFFFL, 1) + b(0, 0, 104, 0)) } }
            .toThrow<IllegalArgumentException>()
    }

    private fun countLargerThanDataIsRejected() {
        expectThrown { quick { Lz78.decompress(hdr(2, 0x7FFFFFFFL) + b(0, 0, 104, 0, 0, 0, 105, 0)) } }
            .toThrow<IllegalArgumentException>()
    }

    private fun danglingDictionaryIndexIsRejected() {
        expectThrown { quick { Lz78.decompress(hdr(10, 2) + b(0, 0, 97, 0, 0x27, 0x0F, 98, 0)) } }
            .toThrow<IllegalArgumentException>()
    }

    private fun roundTripEveryInputUpToLength2() {
        val inputs = ArrayList<ByteArray>()
        inputs.add(ByteArray(0))
        for (a in 0..255) {
            inputs.add(b(a))
            for (c in 0..255) inputs.add(b(a, c))
        }
        for (d in inputs) {
            val out = Lz78.decompress(Lz78.compress(d))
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
            val out = Lz78.decompress(Lz78.compress(d))
            if (!d.contentEquals(out)) {
                throw BootstrapAssertionError("random round-trip mismatch at i=$i")
            }
        }
    }
}
