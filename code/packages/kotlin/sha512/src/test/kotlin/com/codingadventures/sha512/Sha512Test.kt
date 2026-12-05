package com.codingadventures.sha512

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import java.io.File
import java.nio.ByteBuffer
import java.nio.charset.CodingErrorAction
import java.nio.charset.StandardCharsets
import java.nio.file.Files
import java.security.MessageDigest
import java.util.HexFormat
import java.util.Random
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    registerSha512Tests(suite)
    exitProcess(L0Runner.runMain(suite, args))
}

private val idPattern = Regex("^[a-z0-9]+(?:-[a-z0-9]+)*$")
private val hexLowerPattern = Regex("^[0-9a-f]*$")
private val digestHexPattern = Regex("^[0-9a-f]{128}$")
private val word64HexPattern = Regex("^[0-9a-f]{16}$")
private val chunksCsvPattern = Regex("^[1-9][0-9]*(?:,[1-9][0-9]*)*$")

private fun check(condition: Boolean, message: String) {
    if (!condition) {
        throw BootstrapAssertionError(message)
    }
}

private inline fun <reified E : Throwable> expectThrows(block: () -> Unit): E {
    val caught = try {
        block()
        null
    } catch (t: Throwable) {
        t
    } ?: throw BootstrapAssertionError("expected ${E::class.java.name} to be thrown, but nothing was thrown")
    if (caught !is E) {
        throw BootstrapAssertionError(
            "expected ${E::class.java.name}, got ${caught::class.java.name}: ${caught.message}",
        )
    }
    return caught
}

private fun findFixturesFile(): File {
    var current: File? = File(System.getProperty("user.dir"))
    for (i in 0 until 10) {
        if (current == null) break
        val candidate = File(current, "code/specs/fixtures/sha512-v1/cases.txt")
        if (candidate.exists() && candidate.isFile) {
            return candidate
        }
        val candidate2 = File(current, "fixtures/sha512-v1/cases.txt")
        if (candidate2.exists() && candidate2.isFile) {
            return candidate2
        }
        current = current.parentFile
    }
    throw IllegalStateException("Could not find sha512-v1/cases.txt")
}

private fun readBoundedCorpus(file: File, maxBytes: Int): String {
    val buf = ByteArray(maxBytes + 1)
    var total = 0
    file.inputStream().use { input ->
        while (total < buf.size) {
            val read = input.read(buf, total, buf.size - total)
            if (read <= 0) break
            total += read
            if (total > maxBytes) {
                throw IllegalArgumentException(Sha512Messages.ERR_CORPUS_OVERSIZED)
            }
        }
    }
    if (total < 1 || total > maxBytes) {
        throw IllegalArgumentException(Sha512Messages.ERR_CORPUS_OVERSIZED)
    }
    val decoder = StandardCharsets.UTF_8.newDecoder()
        .onMalformedInput(CodingErrorAction.REPORT)
        .onUnmappableCharacter(CodingErrorAction.REPORT)
    return decoder.decode(ByteBuffer.wrap(buf, 0, total)).toString()
}

private fun parseCorpus(content: String) {
    val lines = content.split("\r?\n".toRegex())
    var rowCount = 0
    var vCount = 0
    var lCount = 0

    for (line in lines) {
        val trimmed = line.trim()
        if (trimmed.isEmpty() || trimmed.startsWith("#")) {
            continue
        }
        rowCount++
        val parts = trimmed.split("|")
        if (parts.size != 5) {
            throw IllegalArgumentException(Sha512Messages.ERR_CORPUS_MALFORMED)
        }
        val tag = parts[0]
        val id = parts[1]
        if (!idPattern.matches(id)) {
            throw IllegalArgumentException(Sha512Messages.ERR_CORPUS_MALFORMED)
        }

        if (tag == "V") {
            vCount++
            val inputHex = parts[2]
            val chunkCsv = parts[3]
            val expectedDigestHex = parts[4]

            if (!hexLowerPattern.matches(inputHex) || (inputHex.length % 2 != 0) || inputHex.length > 8192) {
                throw IllegalArgumentException(Sha512Messages.ERR_CORPUS_MALFORMED)
            }
            if (!digestHexPattern.matches(expectedDigestHex)) {
                throw IllegalArgumentException(Sha512Messages.ERR_CORPUS_MALFORMED)
            }
            val input = if (inputHex.isEmpty()) ByteArray(0) else HexFormat.of().parseHex(inputHex)
            if (input.isEmpty()) {
                if (chunkCsv.isNotEmpty()) {
                    throw IllegalArgumentException(Sha512Messages.ERR_CORPUS_MALFORMED)
                }
            } else {
                if (chunkCsv.isEmpty() || !chunksCsvPattern.matches(chunkCsv)) {
                    throw IllegalArgumentException(Sha512Messages.ERR_CORPUS_MALFORMED)
                }
                val chunks = chunkCsv.split(",")
                if (chunks.size > 64) {
                    throw IllegalArgumentException(Sha512Messages.ERR_CORPUS_MALFORMED)
                }
                var sum = 0
                for (c in chunks) {
                    sum += c.toInt()
                }
                if (sum != input.size) {
                    throw IllegalArgumentException(Sha512Messages.ERR_CORPUS_MALFORMED)
                }
            }

            // Verify one-shot and streaming
            val digest = sha512(input)
            expect(digest.size).toBe(64)
            expect(HexFormat.of().formatHex(digest)).toBe(expectedDigestHex)
            expect(sha512Hex(input)).toBe(expectedDigestHex)

            val hasher = Sha512.create()
            if (chunkCsv.isNotEmpty()) {
                var offset = 0
                for (chunkStr in chunkCsv.split(",")) {
                    val size = chunkStr.toInt()
                    hasher.update(input.copyOfRange(offset, offset + size))
                    offset += size
                }
            } else {
                hasher.update(input)
            }
            expect(hasher.hexDigest()).toBe(expectedDigestHex)
        } else if (tag == "L") {
            lCount++
            val highStr = parts[2]
            val lowStr = parts[3]
            val expected = parts[4]

            if (!word64HexPattern.matches(highStr) || !word64HexPattern.matches(lowStr)) {
                throw IllegalArgumentException(Sha512Messages.ERR_CORPUS_MALFORMED)
            }
            val high = highStr.toULong(16)
            val low = lowStr.toULong(16)

            if (expected == "ERROR") {
                val ex = expectThrows<Sha512Exception> {
                    encodeBitLength(high, low)
                }
                expect(ex.message).toBe(Sha512Messages.ERR_MESSAGE_TOO_LONG)
                expect(ex.code).toBe(Sha512ErrorCode.MESSAGE_TOO_LONG)
            } else {
                if (!hexLowerPattern.matches(expected) || expected.length != 32) {
                    throw IllegalArgumentException(Sha512Messages.ERR_CORPUS_MALFORMED)
                }
                val encoded = encodeBitLength(high, low)
                expect(encoded.size).toBe(16)
                expect(HexFormat.of().formatHex(encoded)).toBe(expected)
            }
        } else {
            throw IllegalArgumentException(Sha512Messages.ERR_CORPUS_MALFORMED)
        }
    }

    if (rowCount !in 1..64) {
        throw IllegalArgumentException(Sha512Messages.ERR_CORPUS_MALFORMED)
    }
    check(vCount == 9, "Corpus must have exactly 9 V rows, got $vCount")
    check(lCount == 6, "Corpus must have exactly 6 L rows, got $lCount")
}

internal fun registerSha512Tests(suite: Suite) {

    suite.add("sha512/neutral_conformance_corpus") {
        val fixtureFile = findFixturesFile()
        val content = readBoundedCorpus(fixtureFile, 4096)
        parseCorpus(content)
        Verdict.PASS
    }

    suite.add("sha512/corpus_reader_fails_closed_on_oversized") {
        val dummy = File.createTempFile("oversized", ".txt")
        dummy.deleteOnExit()
        Files.write(dummy.toPath(), ByteArray(4097))
        expectThrown { readBoundedCorpus(dummy, 4096) }
            .toThrow<IllegalArgumentException>()

        val empty = File.createTempFile("empty", ".txt")
        empty.deleteOnExit()
        expectThrown { readBoundedCorpus(empty, 4096) }
            .toThrow<IllegalArgumentException>()
        Verdict.PASS
    }

    suite.add("sha512/corpus_reader_fails_closed_on_malformed_rows") {
        // Unknown tag
        expectThrown { parseCorpus("X|unknown|1234|1|digest\n") }
            .toThrow<IllegalArgumentException>()
        // Wrong column count
        expectThrown { parseCorpus("V|id|1234\n") }
            .toThrow<IllegalArgumentException>()
        // Uppercase hex in V input
        expectThrown { parseCorpus("V|id|AB|1|" + "0".repeat(128) + "\n") }
            .toThrow<IllegalArgumentException>()
        // Uppercase hex in V digest
        expectThrown { parseCorpus("V|id|aa|1|" + "A".repeat(128) + "\n") }
            .toThrow<IllegalArgumentException>()
        // Chunk sizes not summing to input size
        expectThrown { parseCorpus("V|id|aabb|1|" + "0".repeat(128) + "\n") }
            .toThrow<IllegalArgumentException>()
        // Invalid ID characters
        expectThrown { parseCorpus("V|ID_UPPER|aa|1|" + "0".repeat(128) + "\n") }
            .toThrow<IllegalArgumentException>()
        // Uppercase in L row word
        expectThrown { parseCorpus("L|id|000000000000000A|0000000000000000|00000000000000000000000000000000\n") }
            .toThrow<IllegalArgumentException>()
        // Short L row word
        expectThrown { parseCorpus("L|id|0|0|ERROR\n") }
            .toThrow<IllegalArgumentException>()
        Verdict.PASS
    }

    // ─── 6-Class SHA-512 Resilience Showcase ──────────────────────────────────

    suite.add("sha512/cve_class_1_counter_wraparound_past_61_bits") {
        val lowOverflow = 0x2000000000000001uL // > 2^61 bytes
        val encoded = encodeBitLength(0uL, lowOverflow)
        expect(HexFormat.of().formatHex(encoded)).toBe("00000000000000010000000000000008")

        val encodedHigh = encodeBitLength(1uL, 0uL)
        expect(HexFormat.of().formatHex(encodedHigh)).toBe("00000000000000080000000000000000")
        Verdict.PASS
    }

    suite.add("sha512/cve_class_2_fips_overflow_failure_atomicity") {
        val hasher = Sha512.create()
        hasher.update(byteArrayOf(1, 2, 3))
        val hexBefore = hasher.hexDigest()

        val ex = expectThrows<Sha512Exception> {
            encodeBitLength(0x2000000000000000uL, 0uL)
        }
        expect(ex.code).toBe(Sha512ErrorCode.MESSAGE_TOO_LONG)

        // Hasher state must remain intact
        expect(hasher.hexDigest()).toBe(hexBefore)
        hasher.update(byteArrayOf(4, 5, 6))
        expect(hasher.hexDigest()).not().toBe(hexBefore)

        // Exercise Hasher.update counter carry
        val carryHasher = Sha512.create()
        carryHasher.setByteCountersForTesting(0uL, 0xFFFF_FFFF_FFFF_FFFEuL)
        carryHasher.update(byteArrayOf(1, 2, 3))
        expect(carryHasher.hexDigest()).toBeNotNull()

        // Exercise Hasher.update 128-bit domain overflow failure atomicity
        val overflowHasher = Sha512.create()
        overflowHasher.update(byteArrayOf(9, 8, 7))
        overflowHasher.setByteCountersForTesting(0x1FFF_FFFF_FFFF_FFFFuL, 0xFFFF_FFFF_FFFF_FFFFuL)
        val snap = overflowHasher.hexDigest()

        val ofEx = expectThrows<Sha512Exception> {
            overflowHasher.update(byteArrayOf(1))
        }
        expect(ofEx.code).toBe(Sha512ErrorCode.MESSAGE_TOO_LONG)
        expect(overflowHasher.hexDigest()).toBe(snap)
        Verdict.PASS
    }

    suite.add("sha512/cve_class_3_padding_boundary_splits") {
        val std = MessageDigest.getInstance("SHA-512")

        for (boundary in intArrayOf(111, 112, 127, 128, 129, 239, 240, 255, 256, 257)) {
            val data = ByteArray(boundary) { i -> (i * 31 + 7).toByte() }
            val expected = std.digest(data)
            val actual = sha512(data)
            check(expected.contentEquals(actual), "Failed on boundary $boundary")
        }
        Verdict.PASS
    }

    suite.add("sha512/cve_class_4_buffer_aliasing_and_continuation") {
        val input = byteArrayOf(10, 20, 30, 40)
        val hasher = Sha512.create()
        hasher.update(input)

        input[0] = 99
        val snapshot1 = hasher.hexDigest()

        hasher.update(byteArrayOf(50, 60))
        val snapshot2 = hasher.hexDigest()
        expect(snapshot1 == snapshot2).toBeFalse()

        val copy = hasher.copy()
        expect(copy.hexDigest()).toBe(snapshot2)
        copy.update(byteArrayOf(70))
        expect(hasher.hexDigest() == copy.hexDigest()).toBeFalse()
        Verdict.PASS
    }

    suite.add("sha512/cve_class_5_fail_closed_on_invalid_indices_and_integer_overflow") {
        val hasher = Sha512.create()
        hasher.update(byteArrayOf(1, 2, 3))
        val before = hasher.hexDigest()

        // Integer overflow attack (offset = 1, length = Int.MAX_VALUE)
        val testData = byteArrayOf(1, 2, 3, 4)
        val ex = expectThrows<IndexOutOfBoundsException> {
            hasher.update(testData, 1, Int.MAX_VALUE)
        }
        expect(ex.message).toBe(Sha512Messages.ERR_INDEX_OUT_OF_BOUNDS)
        expect(hasher.hexDigest()).toBe(before) // Hasher state must be completely unmodified!

        expectThrown { hasher.update(testData, -1, 1) }.toThrow<IndexOutOfBoundsException>()
        expectThrown { hasher.update(testData, 5, 1) }.toThrow<IndexOutOfBoundsException>()
        expectThrown { hasher.update(testData, 0, 10) }.toThrow<IndexOutOfBoundsException>()
        Verdict.PASS
    }

    suite.add("sha512/cve_class_6_payload_blind_error_diagnostics") {
        val ex = expectThrows<Sha512Exception> {
            encodeBitLength(0xE000000000000000uL, 0uL)
        }
        expect(ex.message).toBe(Sha512Messages.ERR_MESSAGE_TOO_LONG)
        expect(ex.code).toBe(Sha512ErrorCode.MESSAGE_TOO_LONG)
        expect(ex.message!!.contains("0xE000")).toBeFalse()
        Verdict.PASS
    }

    // ─── Multi-chunk Streaming Cross-check & 10,000-Iteration Fuzz ─────────────

    suite.add("sha512/multi_chunk_against_java_security_message_digest") {
        val std = MessageDigest.getInstance("SHA-512")
        val prng = Random(0x5EED512L)

        for (len in intArrayOf(0, 1, 16, 64, 127, 128, 129, 256, 1000, 4096)) {
            val data = ByteArray(len)
            prng.nextBytes(data)

            std.reset()
            std.update(data)
            val expected = std.digest()

            val hasher = Sha512.create()
            var offset = 0
            while (offset < len) {
                val chunkSize = minOf(len - offset, prng.nextInt(64) + 1)
                hasher.update(data, offset, chunkSize)
                offset += chunkSize
            }
            val actual = hasher.digest()
            check(expected.contentEquals(actual), "Mismatch on length $len")
        }
        Verdict.PASS
    }

    suite.add("sha512/deterministic_fuzz_loop_10k_iterations") {
        val std = MessageDigest.getInstance("SHA-512")
        val prng = Random(0xDEADBEEF512L)

        for (iter in 0 until 10_000) {
            val len = prng.nextInt(300)
            val data = ByteArray(len)
            prng.nextBytes(data)

            std.reset()
            std.update(data)
            val expected = std.digest()

            val hasher = Sha512.create()
            var offset = 0
            while (offset < len) {
                val chunkSize = minOf(len - offset, prng.nextInt(50) + 1)
                hasher.update(data, offset, chunkSize)
                offset += chunkSize
            }
            val actual = hasher.digest()
            check(expected.contentEquals(actual), "Fuzz iteration failed at $iter")
        }
        Verdict.PASS
    }

    suite.add("sha512/object_delegates_and_messages_coverage") {
        val data = byteArrayOf(1, 2, 3)
        expect(Sha512.sha512(data)).toEqual(sha512(data))
        expect(Sha512.sha512Hex(data)).toBe(sha512Hex(data))

        val hasher = Sha512.create()
        hasher.update(byteArrayOf(1, 2, 3))
        hasher.update(byteArrayOf(4, 5, 6), 0, 0)
        expect(hasher.hexDigest()).toBe(sha512Hex(byteArrayOf(1, 2, 3)))

        for (code in Sha512ErrorCode.entries) {
            expect(Sha512Messages.messageFor(code)).toBeNotNull()
        }
        expect(Sha512Messages.messageFor(null)).toBe(Sha512Messages.ERR_UNKNOWN)
        Verdict.PASS
    }
}
