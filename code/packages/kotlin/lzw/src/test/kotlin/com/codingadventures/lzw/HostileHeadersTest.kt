// ============================================================================
// HostileHeadersTest.kt — security regression tests
//
// Each case is a few bytes whose header claims an enormous count or length.  An
// implementation that sized an allocation or loop from the claim (or copied the
// whole output per byte) would exhaust memory or run for minutes; these tests
// run under a preemptive timeout.  They also round-trip every input of length
// <= 2 and a seeded random sample.
// ============================================================================

package com.codingadventures.lzw

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.expect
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
        suite.registerTest("HostileHeadersTest/maxDeclaredLengthOnSmallStream", ::maxDeclaredLengthOnSmallStream)
        suite.registerTest("HostileHeadersTest/declaredLengthTruncatesOutput", ::declaredLengthTruncatesOutput)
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

    private fun maxHeaderOnly() {
        for (n in intArrayOf(4, 8, 64)) {
            try {
                quick { LZW.decompress(ByteArray(n) { 0xFF.toByte() }) }
            } catch (_: IllegalArgumentException) {
            }
        }
    }

    private fun maxDeclaredLengthOnSmallStream() {
        val c = LZW.compress(str("hello hello hello"))
        u32(0x7FFFFFFFL).copyInto(c, 0)
        expect(quick { LZW.decompress(c) }).toEqual(str("hello hello hello"))
    }

    private fun declaredLengthTruncatesOutput() {
        val c = LZW.compress(str("hello hello hello"))
        u32(5).copyInto(c, 0)
        expect(quick { LZW.decompress(c) }).toEqual(str("hello"))
    }

    private fun roundTripEveryInputUpToLength2() {
        val inputs = ArrayList<ByteArray>()
        inputs.add(ByteArray(0))
        for (a in 0..255) {
            inputs.add(b(a))
            for (c in 0..255) inputs.add(b(a, c))
        }
        for (d in inputs) {
            val out = LZW.decompress(LZW.compress(d))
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
            val out = LZW.decompress(LZW.compress(d))
            if (!d.contentEquals(out)) {
                throw BootstrapAssertionError("random round-trip mismatch at i=$i")
            }
        }
    }
}
