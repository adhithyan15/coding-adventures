// ============================================================================
// BloomFilterTest.kt — Unit Tests for BloomFilter (Kotlin)
// ============================================================================

package com.codingadventures.bloomfilter

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

fun buildSuite(): Suite {
    val suite = Suite()

    // =========================================================================
    // 1. Construction
    // =========================================================================

    suite.add("construction/sizes-filter") {
        val bf = BloomFilter<String>(1000, 0.01)
        expect(bf.bitCount).toBeGreaterThan(0)
        expect(bf.hashCount).toBeGreaterThanOrEqual(1)
        expect(bf.bitsSet).toBe(0)
        expect(bf.size).toBe(0)
        Verdict.Pass
    }
    suite.add("construction/explicit-sets-params") {
        val bf = BloomFilter.explicit<String>(1000, 5)
        expect(bf.bitCount).toBe(1000)
        expect(bf.hashCount).toBe(5)
        Verdict.Pass
    }
    suite.add("construction/optimal-params-1pct") {
        val bf = BloomFilter<String>(1000, 0.01)
        expect(bf.bitCount).toBeGreaterThan(8000)
        expect(bf.hashCount).toBeGreaterThanOrEqual(5)
        Verdict.Pass
    }

    // =========================================================================
    // 2. Zero false negatives
    // =========================================================================

    suite.add("membership/added-element-found") {
        val bf = BloomFilter<String>(1000, 0.01)
        bf.add("hello")
        expect(bf.contains("hello")).toBeTrue()
        Verdict.Pass
    }
    suite.add("membership/added-elements-found") {
        val bf = BloomFilter<String>(1000, 0.01)
        val words = listOf("apple", "banana", "cherry", "date", "elderberry")
        words.forEach { bf.add(it) }
        words.forEach { expect(bf.contains(it)).toBeTrue() }
        Verdict.Pass
    }
    suite.add("membership/zero-false-negatives-many") {
        val bf = BloomFilter<String>(1000, 0.01)
        repeat(500) { bf.add("element-$it") }
        repeat(500) {
            expect(bf.contains("element-$it")).toBeTrue()
        }
        Verdict.Pass
    }
    suite.add("membership/empty-contains-nothing") {
        val bf = BloomFilter<String>(1000, 0.01)
        expect(bf.contains("absolutely-not-added")).toBeFalse()
        Verdict.Pass
    }

    // =========================================================================
    // 3. False positive rate within bounds
    // =========================================================================

    suite.add("fpr/within-bounds") {
        val n = 1000
        val bf = BloomFilter<String>(n, 0.01)
        val added = mutableSetOf<String>()
        repeat(n) { i ->
            val s = "member:$i"
            bf.add(s)
            added.add(s)
        }

        val probes = 10_000
        var falsePositives = 0
        repeat(probes) { i ->
            val s = "nonmember:$i"
            if (s !in added && bf.contains(s)) falsePositives++
        }

        val actualFPR = falsePositives.toDouble() / probes
        expect(actualFPR).toBeLessThanOrEqual(0.05)
        Verdict.Pass
    }

    // =========================================================================
    // 4. Statistics
    // =========================================================================

    suite.add("stats/bits-set-increases") {
        val bf = BloomFilter<String>(10_000, 0.01)
        expect(bf.bitsSet).toBe(0)
        bf.add("first")
        expect(bf.bitsSet).toBeGreaterThan(0)
        Verdict.Pass
    }
    suite.add("stats/fill-ratio-zero-empty") {
        val bf = BloomFilter<String>(1000, 0.01)
        expect(bf.fillRatio).toBe(0.0)
        Verdict.Pass
    }
    suite.add("stats/fill-ratio-increases") {
        val bf = BloomFilter<String>(1000, 0.01)
        bf.add("a")
        expect(bf.fillRatio).toBeGreaterThan(0.0)
        expect(bf.fillRatio).toBeLessThan(1.0)
        Verdict.Pass
    }
    suite.add("stats/estimated-fpr-zero-empty") {
        val bf = BloomFilter<String>(1000, 0.01)
        expect(bf.estimatedFalsePositiveRate).toBe(0.0)
        Verdict.Pass
    }
    suite.add("stats/estimated-fpr-rises") {
        val bf = BloomFilter<String>(100, 0.01)
        repeat(500) { bf.add("x$it") }
        expect(bf.estimatedFalsePositiveRate).toBeGreaterThan(0.0)
        Verdict.Pass
    }
    suite.add("stats/size-bytes-covers-bits") {
        val bf = BloomFilter<String>(1000, 0.01)
        expect(bf.sizeBytes * 8).toBeGreaterThanOrEqual(bf.bitCount)
        Verdict.Pass
    }

    // =========================================================================
    // 5. isOverCapacity
    // =========================================================================

    suite.add("capacity/not-over-when-empty") {
        expect(BloomFilter<String>(100, 0.01).isOverCapacity).toBeFalse()
        Verdict.Pass
    }
    suite.add("capacity/not-over-at-expected-load") {
        val bf = BloomFilter<String>(100, 0.01)
        repeat(100) { bf.add("e$it") }
        expect(bf.isOverCapacity).toBeFalse()
        Verdict.Pass
    }
    suite.add("capacity/over-when-exceeded") {
        val bf = BloomFilter<String>(10, 0.01)
        repeat(11) { bf.add("e$it") }
        expect(bf.isOverCapacity).toBeTrue()
        Verdict.Pass
    }
    suite.add("capacity/explicit-never-over") {
        val bf = BloomFilter.explicit<String>(100, 5)
        repeat(1000) { bf.add("e$it") }
        expect(bf.isOverCapacity).toBeFalse()
        Verdict.Pass
    }

    // =========================================================================
    // 6. Static utilities
    // =========================================================================

    suite.add("utils/optimal-m-grows-with-n") {
        val m100 = BloomFilter.optimalM(100, 0.01)
        val m1000 = BloomFilter.optimalM(1000, 0.01)
        expect(m1000).toBeGreaterThan(m100)
        Verdict.Pass
    }
    suite.add("utils/optimal-m-grows-with-decreasing-fpr") {
        val m1pct = BloomFilter.optimalM(1000, 0.01)
        val m01pct = BloomFilter.optimalM(1000, 0.001)
        expect(m01pct).toBeGreaterThan(m1pct)
        Verdict.Pass
    }
    suite.add("utils/optimal-k-at-least-one") {
        expect(BloomFilter.optimalK(100, 1000)).toBeGreaterThanOrEqual(1)
        Verdict.Pass
    }
    suite.add("utils/capacity-for-memory-positive") {
        expect(BloomFilter.capacityForMemory(1_000_000, 0.01)).toBeGreaterThan(0)
        Verdict.Pass
    }
    suite.add("utils/capacity-for-memory-grows") {
        val c1 = BloomFilter.capacityForMemory(100_000, 0.01)
        val c2 = BloomFilter.capacityForMemory(200_000, 0.01)
        expect(c2).toBeGreaterThan(c1)
        Verdict.Pass
    }

    // =========================================================================
    // 7. toString
    // =========================================================================

    suite.add("to-string/contains-key-fields") {
        val bf = BloomFilter<String>(100, 0.01)
        bf.add("a")
        val s = bf.toString()
        expect(s).toContain("BloomFilter")
        expect(s).toContain("m=")
        expect(s).toContain("k=")
        Verdict.Pass
    }

    // =========================================================================
    // 8. Different element types
    // =========================================================================

    suite.add("types/integers") {
        val bf = BloomFilter<Int>(1000, 0.01)
        bf.add(42)
        bf.add(100)
        expect(bf.contains(42)).toBeTrue()
        expect(bf.contains(100)).toBeTrue()
        Verdict.Pass
    }
    suite.add("types/long") {
        val bf = BloomFilter<Long>(1000, 0.01)
        bf.add(1_000_000_000_000L)
        expect(bf.contains(1_000_000_000_000L)).toBeTrue()
        Verdict.Pass
    }

    // =========================================================================
    // 9. Input validation
    // =========================================================================

    suite.add("validation/rejects-zero-expected-items") {
        expectThrown { BloomFilter<String>(0, 0.01) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }
    suite.add("validation/rejects-negative-expected-items") {
        expectThrown { BloomFilter<String>(-1, 0.01) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }
    suite.add("validation/rejects-zero-fpr") {
        expectThrown { BloomFilter<String>(1000, 0.0) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }
    suite.add("validation/rejects-one-fpr") {
        expectThrown { BloomFilter<String>(1000, 1.0) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }
    suite.add("validation/rejects-negative-fpr") {
        expectThrown { BloomFilter<String>(1000, -0.01) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }
    suite.add("validation/explicit-rejects-zero-bits") {
        expectThrown { BloomFilter.explicit<String>(0, 5) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }
    suite.add("validation/explicit-rejects-zero-hash-functions") {
        expectThrown { BloomFilter.explicit<String>(100, 0) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }
    suite.add("validation/optimal-m-rejects-zero-n") {
        expectThrown { BloomFilter.optimalM(0, 0.01) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }
    suite.add("validation/optimal-m-rejects-invalid-p") {
        expectThrown { BloomFilter.optimalM(1000, 0.0) }.toThrow<IllegalArgumentException>()
        expectThrown { BloomFilter.optimalM(1000, 1.1) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    // =========================================================================
    // 10. Internal hash functions (determinism)
    // =========================================================================

    suite.add("hash/fnv1a32-is-stable") {
        val empty = BloomFilter.fnv1a32("".toByteArray())
        expect(empty).toBe(0x811C9DC5.toInt())
        Verdict.Pass
    }
    suite.add("hash/djb2-is-stable") {
        val empty = BloomFilter.djb2_32("".toByteArray())
        expect(empty).toBe(5381)
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
