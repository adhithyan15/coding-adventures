package com.codingadventures.lz78

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

internal fun Suite.registerTest(id: String, body: () -> Unit) {
    add(id) { _ ->
        try {
            body()
            Verdict.PASS
        } catch (e: BootstrapAssertionError) {
            Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.message)
        }
    }
}

object Lz78Test {
    @JvmStatic
    fun main(args: Array<String>) {
        val suite = Suite()
        register(suite)
        HostileHeadersTest.register(suite)
        exitProcess(L0Runner.runMain(suite, args))
    }

    fun register(suite: Suite) {
        suite.registerTest("Lz78Test/matches_the_published_token_vectors", ::matchesThePublishedTokenVectors)
        suite.registerTest("Lz78Test/round_trips_text_binary_and_dictionary_boundaries", ::roundTripsTextBinaryAndDictionaryBoundaries)
        suite.registerTest("Lz78Test/serialises_the_exact_big_endian_teaching_format", ::serialisesTheExactBigEndianTeachingFormat)
        suite.registerTest("Lz78Test/rejects_malformed_or_noncanonical_streams", ::rejectsMalformedOrNoncanonicalStreams)
    }

    private fun matchesThePublishedTokenVectors() {
        expect(Lz78.encode(bytes(""))).toBe(emptyList<Token>())
        expect(Lz78.encode(bytes("A"))).toBe(listOf(Token(0, 65)))
        expect(Lz78.encode(bytes("ABCDE"))).toBe(
            listOf(Token(0, 65), Token(0, 66), Token(0, 67), Token(0, 68), Token(0, 69)),
        )
        expect(Lz78.encode(bytes("AAAAAAA"))).toBe(
            listOf(Token(0, 65), Token(1, 65), Token(2, 65), Token(1, 0)),
        )
        expect(Lz78.encode(bytes("AABCBBABC"))).toBe(
            listOf(
                Token(0, 65),
                Token(1, 66),
                Token(0, 67),
                Token(0, 66),
                Token(4, 65),
                Token(4, 67),
            ),
        )
        expect(Lz78.encode(bytes("ABABAB"))).toBe(
            listOf(Token(0, 65), Token(0, 66), Token(1, 66), Token(3, 0)),
        )
    }

    private fun roundTripsTextBinaryAndDictionaryBoundaries() {
        val examples = listOf(
            bytes(""),
            bytes("ABCDE"),
            bytes("AAAAAAA"),
            bytes("ABABABAB"),
            bytes("hello world hello world"),
            byteArrayOf(0, 0, 0, -1, -1, 0, 1, 2, 0, 1, 2),
        )
        for (input in examples) {
            expect(Lz78.decompress(Lz78.compress(input))).toEqual(input)
        }

        val literals = Lz78.encode(bytes("AAAA"), maxDictionarySize = 1)
        expect(literals.all { it.dictionaryIndex == 0 }).toBeTrue()
        expect(Lz78.decode(literals, 4)).toEqual(bytes("AAAA"))
        expect(Lz78.decompress(Lz78.compress(bytes("AAAA"), 1))).toEqual(bytes("AAAA"))
    }

    private fun serialisesTheExactBigEndianTeachingFormat() {
        val wire = Lz78.serialize(listOf(Token(0, 65), Token(1, 66)), 3)
        expect(wire).toEqual(byteArrayOf(0, 0, 0, 3, 0, 0, 0, 2, 0, 0, 65, 0, 0, 1, 66, 0))
        val decoded = Lz78.deserialize(wire)
        expect(decoded.originalLength).toBe(3)
        expect(decoded.tokens).toBe(listOf(Token(0, 65), Token(1, 66)))
        val originalHash = decoded.hashCode()
        expectThrown {
            @Suppress("UNCHECKED_CAST")
            (decoded.tokens as MutableList<Token>).add(Token(0, 0))
        }.toThrow<UnsupportedOperationException>()
        expect(decoded.hashCode()).toBe(originalHash)
        expect(Lz78.compress(ByteArray(0))).toEqual(ByteArray(8))
    }

    private fun rejectsMalformedOrNoncanonicalStreams() {
        expectThrown { Lz78.encode(bytes("x"), 0) }.toThrow<IllegalArgumentException>()
        expectThrown { Lz78.encode(bytes("x"), 65_537) }.toThrow<IllegalArgumentException>()
        expectThrown { Lz78.decode(listOf(Token(1, 65)), 1) }.toThrow<IllegalArgumentException>()
        expectThrown { Lz78.decode(emptyList(), 1, 0) }.toThrow<IllegalArgumentException>()
        expectThrown { Lz78.decode(emptyList(), 0, -1) }.toThrow<IllegalArgumentException>()
        expectThrown { Lz78.serialize(listOf(Token(65_536, 0)), 0) }.toThrow<IllegalArgumentException>()
        expectThrown { Lz78.deserialize(ByteArray(7)) }.toThrow<IllegalArgumentException>()
        expectThrown {
            Lz78.deserialize(byteArrayOf(0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 65))
        }.toThrow<IllegalArgumentException>()
        expectThrown {
            Lz78.deserialize(byteArrayOf(0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 65, 1))
        }.toThrow<IllegalArgumentException>()
        expectThrown {
            Lz78.deserialize(byteArrayOf(0, 0, 0, 0, 0, 0, 0, 0, 99))
        }.toThrow<IllegalArgumentException>()
        expectThrown {
            Lz78.decompress(byteArrayOf(0, 0, 0, 2, 0, 0, 0, 1, 0, 0, 65, 0))
        }.toThrow<IllegalArgumentException>()
        expectThrown {
            Lz78.decompress(byteArrayOf(0x7f, -1, -1, -1, 0, 0, 0, 0))
        }.toThrow<IllegalArgumentException>()
    }

    private fun bytes(value: String): ByteArray = value.encodeToByteArray()
}
