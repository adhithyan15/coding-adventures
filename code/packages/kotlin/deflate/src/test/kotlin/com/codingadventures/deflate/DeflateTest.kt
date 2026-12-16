// Test suite for deflate.
//
// This suite runs on test-bootstrap's L0 runner (TAP v14), not on JUnit or
// kotlin.test: `gradle test` delegates to the `runTests` JavaExec task,
// which calls main() below.
package com.codingadventures.deflate

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import java.io.ByteArrayOutputStream
import java.util.HexFormat
import java.util.zip.DataFormatException
import java.util.zip.Inflater
import kotlin.system.exitProcess

private fun firstBlockType(compressed: ByteArray): Int =
    (compressed[0].toInt() ushr 1) and 0x03

private fun inflateWithJdk(compressed: ByteArray): ByteArray {
    val inflater = Inflater(true)
    inflater.setInput(compressed)
    val output = ByteArrayOutputStream()
    val buffer = ByteArray(256)
    try {
        while (!inflater.finished()) {
            val count = inflater.inflate(buffer)
            if (count == 0 && !inflater.finished() && (inflater.needsInput() || inflater.needsDictionary())) {
                throw IllegalArgumentException("independent inflater stalled")
            }
            output.write(buffer, 0, count)
        }
        return output.toByteArray()
    } catch (exception: DataFormatException) {
        throw IllegalArgumentException("independent inflater rejected stream", exception)
    } finally {
        inflater.end()
    }
}

private fun bytes(value: String): ByteArray = value.encodeToByteArray()
private fun hex(value: String): ByteArray = HexFormat.of().parseHex(value)

private const val DYNAMIC_INPUT =
    "4141424142414142414141414143414142454241474144414141414341424241424141414241414241414342414242444241474141434142414243424441424242414345414241424248434141424141414141434141414441414244434441414144464141414141424141414142464242424241444344434141414241414141414141414141414442414141414143484141414141414341414542414241424744424141414342434141434743434343414241414141414246414548464141414141424443414243"
private const val DYNAMIC_STREAM =
    "4d8dd111c0200c4267031275ff890a36bd2bfa21bc0301fae45af2a3898d7a1d2f1b2e1b566808289603421dc7a3df4a0658ca4cad1b5ec4c5340cf445a39aeac137d1f99bfb02d181b6ac6971a1cf2c7b8c7a00"

fun buildSuite(): Suite {
    val suite = Suite()

    suite.add("deflate/emits-the-exact-empty-and-fixed-vectors") {
        expect((hex("0300")).contentEquals(Deflate.compress(ByteArray(0)))).toBeTrue()
        expect((hex("7374747472720600")).contentEquals(Deflate.compress(bytes("AAABBC")))).toBeTrue()
        Verdict.Pass
    }

    suite.add("deflate/round-trips-representative-inputs") {
        val allBytes = ByteArray(256) { it.toByte() }
        val repetition = bytes("the quick brown fox jumps over the lazy dog ".repeat(80))
        val examples = listOf(
            ByteArray(0),
            bytes("A"),
            bytes("AAAAAAA"),
            bytes("AABCBBABC"),
            allBytes,
            repetition,
        )
        for (input in examples) {
            val compressed = Deflate.compress(input)
            expect((input).contentEquals(Deflate.decompress(compressed))).toBeTrue()
            expect((input).contentEquals(inflateWithJdk(compressed))).toBeTrue()
            expect(compressed[0].toInt() and 1).toBe(1)
            expect(firstBlockType(compressed) in 1..2).toBeTrue()
        }
        expect(Deflate.compress(repetition).size < repetition.size / 4).toBeTrue()
        Verdict.Pass
    }

    suite.add("deflate/reads-stored-fixed-and-independent-dynamic-streams") {
        expect((bytes("foo")).contentEquals(Deflate.inflate(hex("010300fcff666f6f")))).toBeTrue()
        expect((bytes("AAABBC")).contentEquals(Deflate.inflate(hex("7374747472720600")))).toBeTrue()
        expect((hex(DYNAMIC_INPUT)).contentEquals(Deflate.inflate(hex(DYNAMIC_STREAM)))).toBeTrue()
        Verdict.Pass
    }

    suite.add("deflate/selects-dynamic-coding-when-it-wins") {
        val input = hex(DYNAMIC_INPUT)
        val compressed = Deflate.compress(input)
        expect(firstBlockType(compressed)).toBe(2)
        expect(compressed.size < input.size).toBeTrue()
        expect((input).contentEquals(inflateWithJdk(compressed))).toBeTrue()
        Verdict.Pass
    }

    suite.add("deflate/uses-the-exact-candidate-bit-costs-for-the-block-decision") {
        val input = hex(DYNAMIC_INPUT)
        val costs = Deflate.candidateBitCosts(input)
        expect(costs[1] < costs[0]).toBeTrue()
        val compressed = Deflate.compress(input)
        expect(firstBlockType(compressed)).toBe(2)
        expect(compressed.size.toLong()).toBe((costs[1] + 7) / 8)
        Verdict.Pass
    }

    suite.add("deflate/rejects-truncation-trailing-bytes-invalid-blocks-and-bombs") {
        val compressed = Deflate.compress(bytes("hello hello hello hello"))
        expectThrown { Deflate.inflate(compressed.copyOf(compressed.size - 1)) }.toThrow<IllegalArgumentException>()
        expectThrown { Deflate.inflate(compressed + byteArrayOf(0)) }.toThrow<IllegalArgumentException>()
        expectThrown { Deflate.inflate(hex("07")) }.toThrow<IllegalArgumentException>()
        val bomb = Deflate.compress(bytes("A".repeat(1_000)))
        expectThrown { Deflate.inflate(bomb, 999) }.toThrow<IllegalArgumentException>()
        expectThrown { Deflate.inflate(bomb, -1) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
