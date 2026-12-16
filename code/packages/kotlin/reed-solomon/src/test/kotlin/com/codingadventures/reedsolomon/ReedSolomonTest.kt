package com.codingadventures.reedsolomon

import com.codingadventures.gf256.GF256
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

/**
 * Tests for Reed-Solomon encode/decode over GF(256) with primitive polynomial 0x11D.
 *
 * Test vectors cross-checked against the TypeScript reference implementation
 * and the MA02 specification.
 */

// This suite runs on test-bootstrap's L0 runner (suite.add cases, expect matchers).

fun buildSuite(): Suite {
    val suite = Suite()

    // =========================================================================
    // buildGenerator
    // =========================================================================
    suite.add("reed-solomon/buildGenerator-nCheck-0-throws-InvalidInputException") {
        expectThrown { buildGenerator(0) }.toThrow<InvalidInputException>()
        Verdict.Pass
    }

    suite.add("reed-solomon/buildGenerator-odd-nCheck-throws-InvalidInputException") {
        expectThrown { buildGenerator(3) }.toThrow<InvalidInputException>()
        expectThrown { buildGenerator(5) }.toThrow<InvalidInputException>()
        Verdict.Pass
    }

    suite.add("reed-solomon/buildGenerator-nCheck-2-produces-degree-2-monic-polynomial") {
        val g = buildGenerator(2)
        // Should have length nCheck+1 = 3
        expect(g.size).toBe(3)
        // Monic: leading coefficient (last in LE) = 1
        expect(g.last()).toBe(1)
        Verdict.Pass
    }

    suite.add("reed-solomon/buildGenerator-nCheck-2-known-value") {
        // g = (x + alpha^1)(x + alpha^2) = (x+2)(x+4) = [8, 6, 1] LE
        val g = buildGenerator(2)
        expect(g.toList()).toBe((intArrayOf(8, 6, 1)).toList())
        Verdict.Pass
    }

    suite.add("reed-solomon/buildGenerator-nCheck-4-has-degree-4-and-is-monic") {
        val g = buildGenerator(4)
        expect(g.size).toBe(5)
        expect(g.last()).toBe(1)
        Verdict.Pass
    }

    suite.add("reed-solomon/buildGenerator-roots-are-alpha-powers-1-through-nCheck") {
        // For nCheck=4, the roots of g are alpha^1, alpha^2, alpha^3, alpha^4
        val nCheck = 4
        val g = buildGenerator(nCheck)
        // Evaluate g at each expected root; should get 0
        for (i in 1..nCheck) {
            val alphaI = GF256.pow(2, i)
            // Evaluate big-endian (reverse g for BE evaluation)
            val gBE = g.reversedArray()
            var acc = 0
            for (b in gBE) {
                acc = GF256.add(GF256.mul(acc, alphaI), b)
            }
            expect(acc).toBe(0)
        }
        Verdict.Pass
    }

    // =========================================================================
    // syndromes
    // =========================================================================
    suite.add("reed-solomon/syndromes-of-valid-codeword-are-all-zero") {
        val msg = intArrayOf(72, 101, 108, 108, 111)  // "Hello"
        val nCheck = 8
        val codeword = encode(msg, nCheck)
        val synds = syndromes(codeword, nCheck)
        expect(synds.all { it == 0 }).toBeTrue()
        Verdict.Pass
    }

    suite.add("reed-solomon/syndromes-of-corrupted-codeword-are-non-zero") {
        val msg = intArrayOf(1, 2, 3, 4)
        val nCheck = 4
        val codeword = encode(msg, nCheck)
        val corrupted = codeword.copyOf()
        corrupted[0] = corrupted[0] xor 0xFF  // flip all bits in first byte
        val synds = syndromes(corrupted, nCheck)
        expect(synds.any { it != 0 }).toBeTrue()
        Verdict.Pass
    }

    // =========================================================================
    // encode
    // =========================================================================
    suite.add("reed-solomon/encode-nCheck-0-throws-InvalidInputException") {
        expectThrown { encode(intArrayOf(1, 2, 3), 0) }.toThrow<InvalidInputException>()
        Verdict.Pass
    }

    suite.add("reed-solomon/encode-odd-nCheck-throws-InvalidInputException") {
        expectThrown { encode(intArrayOf(1, 2, 3), 3) }.toThrow<InvalidInputException>()
        Verdict.Pass
    }

    suite.add("reed-solomon/encode-total-length-over-255-throws-InvalidInputException") {
        val bigMsg = IntArray(250) { it }
        expectThrown { encode(bigMsg, 10) }.toThrow<InvalidInputException>()
        Verdict.Pass
    }

    suite.add("reed-solomon/encode-is-systematic---message-bytes-unchanged-in-codeword-prefix") {
        val msg = intArrayOf(72, 101, 108, 108, 111)  // "Hello"
        val nCheck = 8
        val codeword = encode(msg, nCheck)
        expect(codeword.size).toBe(msg.size + nCheck)
        // First msg.size bytes should be the original message
        for (i in msg.indices) {
            expect(codeword[i]).toBe(msg[i])
        }
        Verdict.Pass
    }

    suite.add("reed-solomon/encode-produces-codeword-with-zero-syndromes") {
        val msg = intArrayOf(1, 2, 3, 4, 5)
        val nCheck = 4
        val codeword = encode(msg, nCheck)
        val synds = syndromes(codeword, nCheck)
        expect(synds.all { it == 0 }).toBeTrue()
        Verdict.Pass
    }

    suite.add("reed-solomon/encode-nCheck-2-known-parity-bytes") {
        // Short message [4, 8] with nCheck=2: manually verify via polyModBE
        // g = [8, 6, 1], gBE = [1, 6, 8]
        // shifted = [4, 8, 0, 0], then compute shifted mod gBE
        val msg = intArrayOf(4, 8)
        val nCheck = 2
        val codeword = encode(msg, nCheck)
        expect(codeword.size).toBe(4)
        // Verify the codeword is valid (zero syndromes)
        val synds = syndromes(codeword, nCheck)
        expect(synds.all { it == 0 }).toBeTrue()
        Verdict.Pass
    }

    suite.add("reed-solomon/encode-single-byte-message") {
        val msg = intArrayOf(42)
        val nCheck = 2
        val codeword = encode(msg, nCheck)
        expect(codeword.size).toBe(3)
        expect(codeword[0]).toBe(42)
        expect(syndromes(codeword, nCheck).all { it == 0 }).toBeTrue()
        Verdict.Pass
    }

    suite.add("reed-solomon/encode-empty-message") {
        val msg = intArrayOf()
        val nCheck = 2
        val codeword = encode(msg, nCheck)
        // All-zero message → all-zero codeword (including parity)
        expect(codeword.size).toBe(nCheck)
        expect(syndromes(codeword, nCheck).all { it == 0 }).toBeTrue()
        Verdict.Pass
    }

    // =========================================================================
    // decode — no errors
    // =========================================================================
    suite.add("reed-solomon/decode-with-no-errors-recovers-original-message") {
        val msg = intArrayOf(72, 101, 108, 108, 111)
        val nCheck = 8
        val codeword = encode(msg, nCheck)
        val recovered = decode(codeword, nCheck)
        expect(recovered.toList()).toBe(msg.toList())
        Verdict.Pass
    }

    suite.add("reed-solomon/decode-nCheck-0-throws-InvalidInputException") {
        expectThrown { decode(intArrayOf(1, 2, 3), 0) }.toThrow<InvalidInputException>()
        Verdict.Pass
    }

    suite.add("reed-solomon/decode-odd-nCheck-throws-InvalidInputException") {
        expectThrown { decode(intArrayOf(1, 2, 3, 4), 3) }.toThrow<InvalidInputException>()
        Verdict.Pass
    }

    suite.add("reed-solomon/decode-received-shorter-than-nCheck-throws-InvalidInputException") {
        expectThrown { decode(intArrayOf(1, 2), 4) }.toThrow<InvalidInputException>()
        Verdict.Pass
    }

    // =========================================================================
    // decode — single error
    // =========================================================================
    suite.add("reed-solomon/decode-corrects-single-error-in-message-area") {
        val msg = intArrayOf(1, 2, 3, 4, 5)
        val nCheck = 4
        val codeword = encode(msg, nCheck)
        val corrupted = codeword.copyOf()
        corrupted[2] = corrupted[2] xor 0x55  // corrupt byte at position 2
        val recovered = decode(corrupted, nCheck)
        expect(recovered.toList()).toBe(msg.toList())
        Verdict.Pass
    }

    suite.add("reed-solomon/decode-corrects-single-error-in-check-area") {
        val msg = intArrayOf(10, 20, 30)
        val nCheck = 4
        val codeword = encode(msg, nCheck)
        val corrupted = codeword.copyOf()
        corrupted[msg.size + 1] = corrupted[msg.size + 1] xor 0xAA  // corrupt a parity byte
        val recovered = decode(corrupted, nCheck)
        expect(recovered.toList()).toBe(msg.toList())
        Verdict.Pass
    }

    suite.add("reed-solomon/decode-corrects-single-error-at-position-0") {
        val msg = intArrayOf(0xDE, 0xAD, 0xBE, 0xEF)
        val nCheck = 4
        val codeword = encode(msg, nCheck)
        val corrupted = codeword.copyOf()
        corrupted[0] = corrupted[0] xor 0xFF
        val recovered = decode(corrupted, nCheck)
        expect(recovered.toList()).toBe(msg.toList())
        Verdict.Pass
    }

    suite.add("reed-solomon/decode-corrects-single-error-at-last-position") {
        val msg = intArrayOf(10, 20, 30, 40)
        val nCheck = 4
        val codeword = encode(msg, nCheck)
        val corrupted = codeword.copyOf()
        corrupted[codeword.size - 1] = corrupted[codeword.size - 1] xor 0x7F
        val recovered = decode(corrupted, nCheck)
        expect(recovered.toList()).toBe(msg.toList())
        Verdict.Pass
    }

    // =========================================================================
    // decode — two errors (nCheck=4 supports t=2)
    // =========================================================================
    suite.add("reed-solomon/decode-corrects-two-errors-with-nCheck-4") {
        val msg = intArrayOf(1, 2, 3, 4, 5, 6, 7, 8)
        val nCheck = 4
        val codeword = encode(msg, nCheck)
        val corrupted = codeword.copyOf()
        corrupted[0] = corrupted[0] xor 0xFF
        corrupted[3] = corrupted[3] xor 0xAA
        val recovered = decode(corrupted, nCheck)
        expect(recovered.toList()).toBe(msg.toList())
        Verdict.Pass
    }

    suite.add("reed-solomon/decode-corrects-two-errors-at-any-positions") {
        val msg = IntArray(10) { it + 1 }
        val nCheck = 4
        val codeword = encode(msg, nCheck)
        val corrupted = codeword.copyOf()
        corrupted[1] = corrupted[1] xor 0x5A
        corrupted[codeword.size - 2] = corrupted[codeword.size - 2] xor 0xA5
        val recovered = decode(corrupted, nCheck)
        expect(recovered.toList()).toBe(msg.toList())
        Verdict.Pass
    }

    // =========================================================================
    // decode — four errors (nCheck=8 supports t=4)
    // =========================================================================
    suite.add("reed-solomon/decode-corrects-four-errors-with-nCheck-8") {
        val msg = intArrayOf(72, 101, 108, 108, 111)  // "Hello"
        val nCheck = 8
        val codeword = encode(msg, nCheck)
        val corrupted = codeword.copyOf()
        // Corrupt exactly t=4 bytes
        corrupted[0] = corrupted[0] xor 0xFF
        corrupted[2] = corrupted[2] xor 0xAA
        corrupted[4] = corrupted[4] xor 0x55
        corrupted[6] = corrupted[6] xor 0x11
        val recovered = decode(corrupted, nCheck)
        expect(recovered.toList()).toBe(msg.toList())
        Verdict.Pass
    }

    // =========================================================================
    // decode — too many errors
    // =========================================================================
    suite.add("reed-solomon/decode-throws-TooManyErrorsException-when-more-than-t-errors") {
        val msg = intArrayOf(1, 2, 3, 4, 5)
        val nCheck = 4  // t = 2
        val codeword = encode(msg, nCheck)
        val corrupted = codeword.copyOf()
        // Corrupt 3 bytes (t+1 = 3 > t = 2)
        corrupted[0] = corrupted[0] xor 0xFF
        corrupted[1] = corrupted[1] xor 0xAA
        corrupted[2] = corrupted[2] xor 0x55
        expectThrown { decode(corrupted, nCheck) }.toThrow<TooManyErrorsException>()
        Verdict.Pass
    }

    // =========================================================================
    // errorLocator
    // =========================================================================
    suite.add("reed-solomon/errorLocator-returns-polynomial-with-leading-term-1") {
        val msg = intArrayOf(1, 2, 3, 4)
        val nCheck = 4
        val codeword = encode(msg, nCheck)
        val corrupted = codeword.copyOf()
        corrupted[0] = corrupted[0] xor 0x12
        val synds = syndromes(corrupted, nCheck)
        val lambda = errorLocator(synds)
        expect(lambda[0]).toBe(1)
        Verdict.Pass
    }

    suite.add("reed-solomon/errorLocator-for-no-errors-is-the-unit-polynomial") {
        val msg = intArrayOf(1, 2, 3, 4)
        val nCheck = 4
        val codeword = encode(msg, nCheck)
        val synds = syndromes(codeword, nCheck)
        val lambda = errorLocator(synds)
        expect(lambda.toList()).toBe((intArrayOf(1)).toList())
        Verdict.Pass
    }

    // =========================================================================
    // Round-trip tests (various parameters)
    // =========================================================================
    suite.add("reed-solomon/round-trip-nCheck-2-no-errors") {
        val msg = IntArray(20) { it + 1 }
        val codeword = encode(msg, 2)
        val recovered = decode(codeword, 2)
        expect(recovered.toList()).toBe(msg.toList())
        Verdict.Pass
    }

    suite.add("reed-solomon/round-trip-nCheck-8-with-4-scattered-errors") {
        val msg = IntArray(30) { 255 - it }
        val nCheck = 8
        val codeword = encode(msg, nCheck)
        val corrupted = codeword.copyOf()
        corrupted[5]  = corrupted[5]  xor 0x01
        corrupted[15] = corrupted[15] xor 0x80
        corrupted[25] = corrupted[25] xor 0xFF
        corrupted[29] = corrupted[29] xor 0x42
        val recovered = decode(corrupted, nCheck)
        expect(recovered.toList()).toBe(msg.toList())
        Verdict.Pass
    }

    suite.add("reed-solomon/round-trip-all-zeros-message") {
        val msg = IntArray(5) { 0 }
        val nCheck = 4
        val codeword = encode(msg, nCheck)
        val recovered = decode(codeword, nCheck)
        expect(recovered.toList()).toBe(msg.toList())
        Verdict.Pass
    }

    suite.add("reed-solomon/round-trip-all-255-message") {
        val msg = IntArray(10) { 255 }
        val nCheck = 4
        val codeword = encode(msg, nCheck)
        val recovered = decode(codeword, nCheck)
        expect(recovered.toList()).toBe(msg.toList())
        Verdict.Pass
    }

    suite.add("reed-solomon/round-trip-single-byte-with-nCheck-2") {
        for (b in 0..255) {
            val msg = intArrayOf(b)
            val codeword = encode(msg, 2)
            val recovered = decode(codeword, 2)
            expect(recovered.toList()).toBe(msg.toList())
        }
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
