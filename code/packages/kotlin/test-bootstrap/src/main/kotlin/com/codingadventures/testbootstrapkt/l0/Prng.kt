package com.codingadventures.testbootstrapkt.l0

import com.codingadventures.testbootstrap.prng.SplitMix64 as JSplitMix64

/*
 * Deterministic L0 PRNG primitives over ULong (TF01g section 3).
 *
 * Delegates every bit-level step (SplitMix64, FNV-1a 64, unsigned UTF-8 byte
 * sort + Fisher-Yates shuffle, and isolated per-test subSeed) to Java's
 * SplitMix64 so the JVM lanes share one exact RNG implementation.
 */

/**
 * Kotlin wrapper around the deterministic 64-bit SplitMix64 PRNG.
 *
 * ```text
 *   seed = 0uL -> first nextU64() = 0xe220a8397b1dcdafuL
 * ```
 */
class SplitMix64(seed: ULong) {
    private val engine = JSplitMix64(seed.toLong())

    /** Current 64-bit state word. */
    var state: ULong
        get() = engine.state().toULong()
        set(value) {
            engine.setState(value.toLong())
        }

    /** Advances the stream and returns the next 64 random bits. */
    fun nextU64(): ULong = engine.nextU64().toULong()

    /** Unbiased uniform draw in `[0, n)` for `n >= 1`. */
    fun bounded(n: ULong): ULong = engine.bounded(n.toLong()).toULong()

    companion object {
        /** FNV-1a 64-bit hash over raw bytes. */
        fun fnv1a64(data: ByteArray): ULong = JSplitMix64.fnv1a64(data).toULong()

        /** FNV-1a 64-bit hash over UTF-8 string bytes. */
        fun fnv1a64(text: String): ULong = JSplitMix64.fnv1a64(text).toULong()

        /** Per-test isolated sub-seed: `SplitMix64(runSeed xor fnv1a64(utf8(id))).nextU64()`. */
        fun subSeed(runSeed: ULong, id: String): ULong =
            JSplitMix64.subSeed(runSeed.toLong(), id).toULong()

        /**
         * Sorts a copy of [ids] by unsigned UTF-8 byte order (never UTF-16
         * code-unit order) and shuffles via Fisher-Yates driven by
         * `SplitMix64(runSeed)`.
         */
        fun shuffleOrder(runSeed: ULong, ids: List<String>): List<String> =
            JSplitMix64.shuffleOrder(runSeed.toLong(), ids)
    }
}
