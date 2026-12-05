// ============================================================================
// HostileHeadersTest.kt — security regression tests
//
// Each case is a few bytes whose header claims an enormous count or length.  An
// implementation that sized an allocation or loop from the claim (or copied the
// whole output per byte) would exhaust memory or run for minutes; these tests
// run under a preemptive timeout.  They also round-trip every input of length
// <= 2 and a seeded random sample.
// ============================================================================

package com.codingadventures.lz77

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

class HostileHeadersTest {

    private val limit: Duration = Duration.ofSeconds(20)

    fun register(suite: Suite) {
        addTest(suite, "hostile/maxCountHeaderOnly", ::maxCountHeaderOnly)
        addTest(suite, "hostile/countLargerThanRemainingBytesYieldsPresentTokens", ::countLargerThanRemainingBytesYieldsPresentTokens)
        addTest(suite, "hostile/countSmallerThanRemainingBytesStopsAtCount", ::countSmallerThanRemainingBytesStopsAtCount)
        addTest(suite, "hostile/invalidOffsetsAreRejected", ::invalidOffsetsAreRejected)
        addTest(suite, "hostile/longOverlappingMatchesDecodeInLinearTime", ::longOverlappingMatchesDecodeInLinearTime)
        addTest(suite, "hostile/roundTripEveryInputUpToLength2", ::roundTripEveryInputUpToLength2)
        addTest(suite, "hostile/roundTripSeededRandomInputs", ::roundTripSeededRandomInputs)
    }

    private fun b(vararg v: Int): ByteArray = ByteArray(v.size) { v[it].toByte() }

    private fun str(s: String): ByteArray = s.toByteArray(Charsets.ISO_8859_1)

    private fun <T> quick(body: () -> T): T {
        val executor = Executors.newSingleThreadExecutor { r ->
            Thread(r, "lz77-timeout-guard").apply { isDaemon = true }
        }
        val future = executor.submit(Callable { body() })
        return try {
            future.get(limit.toMillis(), TimeUnit.MILLISECONDS)
        } catch (_: TimeoutException) {
            future.cancel(true)
            throw BootstrapAssertionError("execution timed out after ${limit.seconds}s")
        } catch (e: ExecutionException) {
            throw e.cause ?: e
        } finally {
            executor.shutdownNow()
        }
    }

    fun maxCountHeaderOnly() {
        expect(quick { LZ77.decompress(b(255, 255, 255, 255)) }.size).toBe(0)
    }

    fun countLargerThanRemainingBytesYieldsPresentTokens() {
        val d = b(255, 255, 255, 255, 0, 0, 0, 104, 0, 0, 0, 105)
        expect(quick { LZ77.decompress(d) }).toEqual(str("hi"))
        expect(LZ77.decompress(d + b(0, 0, 0))).toEqual(str("hi"))
    }

    fun countSmallerThanRemainingBytesStopsAtCount() {
        expect(LZ77.decompress(b(0, 0, 0, 1, 0, 0, 0, 104, 0, 0, 0, 105))).toEqual(str("h"))
    }

    fun invalidOffsetsAreRejected() {
        expectThrown { quick { LZ77.decompress(b(0, 0, 0, 1, 0, 5, 3, 120)) } }.toThrow<IllegalArgumentException>()
        expectThrown { quick { LZ77.decompress(b(0, 0, 0, 1, 0, 0, 3, 120)) } }.toThrow<IllegalArgumentException>()
    }

    fun longOverlappingMatchesDecodeInLinearTime() {
        val d = ByteArray(2_000_000) { 'A'.code.toByte() }
        val c = LZ77.compress(d)
        expect(quick { LZ77.decompress(c) }).toEqual(d)
    }

    fun roundTripEveryInputUpToLength2() {
        val inputs = ArrayList<ByteArray>()
        inputs.add(ByteArray(0))
        for (a in 0..255) {
            inputs.add(b(a))
            for (c in 0..255) inputs.add(b(a, c))
        }
        for (d in inputs) {
            expect(LZ77.decompress(LZ77.compress(d))).toEqual(d)
        }
    }

    fun roundTripSeededRandomInputs() {
        val rng = Random(0x5EED)
        val alphabets = intArrayOf(2, 4, 16, 256)
        for (i in 0 until 300) {
            val d = ByteArray(3 + rng.nextInt(597)) { rng.nextInt(alphabets[i % 4]).toByte() }
            expect(LZ77.decompress(LZ77.compress(d))).toEqual(d)
        }
    }
}
