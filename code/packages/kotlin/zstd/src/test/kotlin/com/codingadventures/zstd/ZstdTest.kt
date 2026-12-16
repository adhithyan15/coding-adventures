/**
 * Tests for the Kotlin ZStd (CMP07) implementation.
 *
 * Each test case corresponds to a specific scenario exercising a different
 * part of the compress/decompress pipeline:
 *
 *   TC01 — empty input
 *   TC02 — single byte
 *   TC03 — all 256 byte values
 *   TC04 — RLE block detection
 *   TC05 — English prose (repetitive → compressed block)
 *   TC06 — pseudo-random data (incompressible → raw block)
 *   TC07 — multi-block input (> 128 KB)
 *   TC08 — repeat-offset pattern
 *   TC09 — deterministic output
 *   TC10 — manually constructed wire-format frame
 *   TC11 — binary data (zeros and 0xFF bytes)
 *   TC12 — all zeros
 *   TC13 — all 0xFF bytes
 *   TC14 — hello world
 *   TC15 — repeated 6-byte pattern
 *   TC16 — LL-to-code mapping for small values
 *   TC17 — ML-to-code mapping for small values
 *   TC18 — literals section round-trip (short)
 *   TC19 — literals section round-trip (medium)
 *   TC20 — literals section round-trip (large)
 *   TC21 — RevBitWriter/RevBitReader round-trip
 *   TC22 — FSE decode table coverage check
 *   TC23 — sequence count encode/decode round-trip
 *   TC24 — two-sequence FSE round-trip
 *   TC25 — security: oversized Block_Size is rejected (block bomb)
 *   TC26 — security: decompressed-size cap is enforced mid-block, not just
 *          at end-of-frame (sequence-level decompression bomb)
 *   TC27 — security: bad magic number is rejected
 *   TC28 — security: unsupported (non-Predefined) FSE mode is rejected
 *   TC29 — real `zstd` CLI interop (both directions), prose corpus
 *   TC30 — real `zstd` CLI interop: Repeated-Offset (R1/R2/R3) sequence
 *          decode, per RFC 8878 §3.1.1.3.2.1.1 / lessons.md Lesson 98
 */
package com.codingadventures.zstd

import java.io.IOException
import java.nio.file.Files
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import kotlin.system.exitProcess

// This suite runs on test-bootstrap's L0 runner (suite.add cases, expect matchers).

// Helper: round-trip via our own compress/decompress.
private fun rt(data: ByteArray): ByteArray {
    val compressed = Zstd.compress(data)
    return Zstd.decompress(compressed)
}

// ── Real `zstd` CLI interop helpers ─────────────────────────────────────────
//
// Every test above only proves this codec is SELF-consistent: compress()
// and decompress() were written by the same author from the same mental
// model of the format, so they can agree with each other while both
// disagreeing with real RFC 8878. The only test that actually proves the
// wire format is genuine ZStd — not just an internally-consistent private
// format — is round-tripping against the real `zstd` CLI in both
// directions. This is exactly the gap lessons.md Lesson 98 documents: the
// c/zstd port's own encoder/decoder round trip (and every other port's)
// never exercises Repeated-Offset (R1/R2/R3) decoding, because this
// repo's own encoders never emit offset codes < 2 by design. Only real
// `zstd`-compressed input can surface it.
//
// Skips gracefully (does not fail) when `zstd` isn't on PATH, mirroring
// the pattern noted for `dart/zstd`'s TC-9 in lessons.md.
private fun zstdCliAvailable(): Boolean {
    return try {
        val p = ProcessBuilder("zstd", "--version").redirectErrorStream(true).start()
        p.inputStream.readBytes()
        p.waitFor() == 0
    } catch (e: Exception) {
        false
    }
}

/**
 * Round-trip [original] against the real `zstd` CLI in both directions:
 *   1. compress with ours, decompress with `zstd -d` — proves our
 *      *encoder* emits a conforming frame.
 *   2. compress with `zstd`, decompress with ours — proves our
 *      *decoder* understands whatever the real encoder actually emits
 *      (including features, like repeat-offsets, our own encoder never
 *      produces).
 */
private fun assertCliInterop(original: ByteArray) {
    val dir = Files.createTempDirectory("zstd-kotlin-interop")
    try {
        // Direction 1: our compress() -> real `zstd -d`.
        val oursPath = dir.resolve("ours.zst")
        Files.write(oursPath, Zstd.compress(original))
        val decodedPath = dir.resolve("decoded.bin")
        val p1 = ProcessBuilder(
            "zstd", "-d", "-q", "-f", "-o", decodedPath.toString(), oursPath.toString(),
        ).redirectErrorStream(true).start()
        val p1Out = p1.inputStream.readBytes()
        val rc1 = p1.waitFor()
        expect(rc1).toBe(0)
        val decoded = Files.readAllBytes(decodedPath)
        expect(decoded.toList()).toBe(original.toList())

        // Direction 2: real `zstd` -> our decompress().
        val inputPath = dir.resolve("input.bin")
        Files.write(inputPath, original)
        val theirsPath = dir.resolve("theirs.zst")
        val p2 = ProcessBuilder(
            "zstd", "-q", "-f", "-o", theirsPath.toString(), inputPath.toString(),
        ).redirectErrorStream(true).start()
        val p2Out = p2.inputStream.readBytes()
        val rc2 = p2.waitFor()
        expect(rc2).toBe(0)
        val theirComp = Files.readAllBytes(theirsPath)
        val oursDecoded = Zstd.decompress(theirComp)
        expect(oursDecoded.toList()).toBe(original.toList())
    } finally {
        dir.toFile().deleteRecursively()
    }
}

fun buildSuite(): Suite {
    val suite = Suite()

    // ── TC01: empty input ──────────────────────────────────────────────────────
    suite.add("zstd/tc01_empty") {
        // An empty input must produce a valid ZStd frame and decompress back
        // to empty bytes without exception.
        expect((rt(byteArrayOf())).toList()).toBe(byteArrayOf().toList())
        Verdict.Pass
    }

    // ── TC02: single byte ──────────────────────────────────────────────────────
    suite.add("zstd/tc02_singleByte") {
        // The smallest non-empty input: one byte.
        expect((rt(byteArrayOf(0x42))).toList()).toBe((byteArrayOf(0x42)).toList())
        Verdict.Pass
    }

    // ── TC03: all 256 byte values ──────────────────────────────────────────────
    suite.add("zstd/tc03_allBytes") {
        // Every possible byte value 0x00..0xFF in order. This exercises
        // literal encoding of non-ASCII and zero bytes.
        val input = ByteArray(256) { it.toByte() }
        expect((rt(input)).toList()).toBe(input.toList())
        Verdict.Pass
    }

    // ── TC04: RLE block ────────────────────────────────────────────────────────
    suite.add("zstd/tc04_rle") {
        // 1024 identical bytes should be detected as an RLE block.
        // Expected compressed size: 4 (magic) + 1 (FHD) + 8 (FCS) + 3 (block header)
        //                         + 1 (RLE byte) = 17 bytes < 30.
        val input = ByteArray(1024) { 'A'.code.toByte() }
        val compressed = Zstd.compress(input)
        expect((Zstd.decompress(compressed)).toList()).toBe(input.toList())
        expect(compressed.size < 30).toBeTrue()
        Verdict.Pass
    }

    // ── TC05: English prose ────────────────────────────────────────────────────
    suite.add("zstd/tc05_prose") {
        // Repeated English text has strong LZ77 matches. Must achieve ≥ 20%
        // compression (output ≤ 80% of input size).
        val text = "the quick brown fox jumps over the lazy dog ".repeat(25)
        val input = text.encodeToByteArray()
        val compressed = Zstd.compress(input)
        expect((Zstd.decompress(compressed)).toList()).toBe(input.toList())
        val threshold = input.size * 80 / 100
        expect(compressed.size < threshold).toBeTrue()
        Verdict.Pass
    }

    // ── TC06: pseudo-random data ───────────────────────────────────────────────
    suite.add("zstd/tc06_random") {
        // LCG pseudo-random bytes. No significant compression expected, but
        // round-trip must be exact regardless of block type chosen.
        var seed = 42
        val input = ByteArray(512) {
            seed = seed * 1664525 + 1013904223
            (seed and 0xFF).toByte()
        }
        expect((rt(input)).toList()).toBe(input.toList())
        Verdict.Pass
    }

    // ── TC07: multi-block (> 128 KB) ──────────────────────────────────────────
    suite.add("zstd/tc07_multiblock") {
        // 200 KB > MAX_BLOCK_SIZE (128 KB), so this requires at least 2 blocks.
        // Both should be RLE blocks since all bytes are identical.
        val input = ByteArray(200 * 1024) { 'x'.code.toByte() }
        expect((rt(input)).toList()).toBe(input.toList())
        Verdict.Pass
    }

    // ── TC08: repeat-offset pattern ───────────────────────────────────────────
    suite.add("zstd/tc08_repeatOffset") {
        // Alternating pattern with long runs of 'X' and repeated "ABCDEFGH".
        // The 'X' runs and repeated patterns both give strong LZ77 matches.
        val pattern = "ABCDEFGH".encodeToByteArray()
        val input = ArrayList<Byte>()
        for (b in pattern) input.add(b)
        repeat(10) {
            repeat(128) { input.add('X'.code.toByte()) }
            for (b in pattern) input.add(b)
        }
        val inputArr = input.toByteArray()
        val compressed = Zstd.compress(inputArr)
        expect((Zstd.decompress(compressed)).toList()).toBe(inputArr.toList())
        val threshold = inputArr.size * 70 / 100
        expect(compressed.size < threshold).toBeTrue()
        Verdict.Pass
    }

    // ── TC09: deterministic output ─────────────────────────────────────────────
    suite.add("zstd/tc09_deterministic") {
        // Compressing the same data twice must produce identical bytes.
        // Required for reproducible builds and cache invalidation.
        val data = "hello, ZStd world! ".repeat(50).encodeToByteArray()
        expect((Zstd.compress(data)).toList()).toBe((Zstd.compress(data)).toList())
        Verdict.Pass
    }

    // ── TC10: manual wire-format frame ────────────────────────────────────────
    suite.add("zstd/tc10_wireFormat") {
        // Manually constructed ZStd frame to verify our decoder reads the
        // wire format correctly without depending on our encoder.
        //
        // Frame layout:
        //   [0..3]  Magic = 0xFD2FB528 LE = [0x28, 0xB5, 0x2F, 0xFD]
        //   [4]     FHD = 0x20:
        //             bits [7:6] = 00 → FCS flag 0
        //             bit  [5]   = 1  → Single_Segment = 1
        //             bits [4:0] = 0  → no checksum, no dict
        //           With Single_Segment=1 and FCS_flag=00, FCS is 1 byte.
        //   [5]     FCS = 0x05 (content_size = 5)
        //   [6..8]  Block header: Last=1, Type=Raw, Size=5
        //             = (5 shl 3) or (0 shl 1) or 1 = 41 = 0x29
        //             = [0x29, 0x00, 0x00]
        //   [9..13] b"hello"
        val frame = byteArrayOf(
            0x28, 0xB5.toByte(), 0x2F, 0xFD.toByte(),  // magic
            0x20,                                         // FHD: Single_Segment=1, FCS=1byte
            0x05,                                         // FCS = 5
            0x29, 0x00, 0x00,                             // block header: last=1, raw, size=5
            'h'.code.toByte(), 'e'.code.toByte(), 'l'.code.toByte(), 'l'.code.toByte(), 'o'.code.toByte(),
        )
        expect((Zstd.decompress(frame)).toList()).toBe(("hello".encodeToByteArray()).toList())
        Verdict.Pass
    }

    // ── TC11: binary data ──────────────────────────────────────────────────────
    suite.add("zstd/tc11_binaryData") {
        // Binary data with repeating pattern — lots of zeros and 0xFF bytes.
        val input = ByteArray(300) { (it % 256).toByte() }
        expect((rt(input)).toList()).toBe(input.toList())
        Verdict.Pass
    }

    // ── TC12: all zeros ────────────────────────────────────────────────────────
    suite.add("zstd/tc12_allZeros") {
        val input = ByteArray(1000) { 0 }
        expect((rt(input)).toList()).toBe(input.toList())
        Verdict.Pass
    }

    // ── TC13: all 0xFF ─────────────────────────────────────────────────────────
    suite.add("zstd/tc13_allFF") {
        val input = ByteArray(1000) { 0xFF.toByte() }
        expect((rt(input)).toList()).toBe(input.toList())
        Verdict.Pass
    }

    // ── TC14: hello world ─────────────────────────────────────────────────────
    suite.add("zstd/tc14_helloWorld") {
        val input = "hello world".encodeToByteArray()
        expect((rt(input)).toList()).toBe(input.toList())
        Verdict.Pass
    }

    // ── TC15: repeated 6-byte pattern ─────────────────────────────────────────
    suite.add("zstd/tc15_repeatedPattern") {
        val data = ByteArray(3000)
        val pat = "ABCDEF".encodeToByteArray()
        for (i in data.indices) data[i] = pat[i % pat.size]
        expect((rt(data)).toList()).toBe(data.toList())
        Verdict.Pass
    }

    // ── TC16: LL-to-code mapping for small values ──────────────────────────────
    suite.add("zstd/tc16_llToCodeSmall") {
        for (i in 0 until 16) {
            expect(llToCode(i.toLong())).toBe(i)
        }
        Verdict.Pass
    }

    // ── TC17: ML-to-code mapping for small values ──────────────────────────────
    suite.add("zstd/tc17_mlToCodeSmall") {
        for (i in 3 until 35) {
            expect(mlToCode(i.toLong())).toBe(i - 3)
        }
        Verdict.Pass
    }

    // ── TC18: literals section round-trip (short) ──────────────────────────────
    suite.add("zstd/tc18_literalsSectionShort") {
        val lits = ByteArray(20) { it.toByte() }
        val encoded = encodeLiteralsSection(lits)
        val (decoded, _) = decodeLiteralsSection(encoded)
        expect(decoded.toList()).toBe(lits.toList())
        Verdict.Pass
    }

    // ── TC19: literals section round-trip (medium) ─────────────────────────────
    suite.add("zstd/tc19_literalsSectionMedium") {
        val lits = ByteArray(200) { (it % 256).toByte() }
        val encoded = encodeLiteralsSection(lits)
        val (decoded, _) = decodeLiteralsSection(encoded)
        expect(decoded.toList()).toBe(lits.toList())
        Verdict.Pass
    }

    // ── TC20: literals section round-trip (large) ──────────────────────────────
    suite.add("zstd/tc20_literalsSectionLarge") {
        val lits = ByteArray(5000) { (it % 256).toByte() }
        val encoded = encodeLiteralsSection(lits)
        val (decoded, _) = decodeLiteralsSection(encoded)
        expect(decoded.toList()).toBe(lits.toList())
        Verdict.Pass
    }

    // ── TC21: RevBitWriter/RevBitReader round-trip ─────────────────────────────
    suite.add("zstd/tc21_revBitStreamRoundTrip") {
        // The backward bit stream stores bits so the LAST-written bits are
        // read FIRST by the decoder. This mirrors how ZStd's sequence codec
        // writes the initial FSE states last (so the decoder reads them first).
        //
        // Write order:  A=0b101 (3 bits), B=0b11001100 (8 bits), C=0b1 (1 bit)
        // Read order:   C first, then B, then A  (reversed)
        val bw = RevBitWriter()
        bw.addBits(0b101L, 3)       // A — written first → read last
        bw.addBits(0b11001100L, 8)  // B
        bw.addBits(0b1L, 1)         // C — written last → read first
        bw.flush()
        val buf = bw.finish()

        val br = RevBitReader(buf)
        expect(br.readBits(1)).toBe(0b1L)
        expect(br.readBits(8)).toBe(0b11001100L)
        expect(br.readBits(3)).toBe(0b101L)
        Verdict.Pass
    }

    // ── TC22: FSE decode table coverage ───────────────────────────────────────
    suite.add("zstd/tc22_fseDecodeTableCoverage") {
        // Every slot in the decode table should be reachable (sym is valid).
        val dt = buildDecodeTable(LL_NORM, LL_ACC_LOG)
        expect(dt.size).toBe(1 shl LL_ACC_LOG)
        for (cell in dt) {
            expect(cell.sym < LL_NORM.size).toBeTrue()
        }
        Verdict.Pass
    }

    // ── TC23: sequence count encode/decode round-trip ──────────────────────────
    suite.add("zstd/tc23_seqCountRoundTrip") {
        for (n in listOf(0, 1, 50, 127, 128, 1000, 0x7FFE)) {
            val enc = encodeSeqCount(n)
            val (dec, _) = decodeSeqCount(enc)
            expect(dec).toBe(n)
        }
        Verdict.Pass
    }

    // ── TC24: two-sequence FSE round-trip ──────────────────────────────────────
    suite.add("zstd/tc24_twoSequenceFseRoundTrip") {
        // Test encoding and decoding two sequences to verify FSE state
        // transitions, mirroring RFC 8878 §3.1.1.3.2.1.2's exact field
        // order: init LL, OF, ML; per sequence peek all three symbols, read
        // extra bits OF, ML, LL, then (if not the last sequence) update
        // states LL, ML, OF.
        val seqs = listOf(
            Seq(2L, 4L, 1L),
            Seq(0L, 3L, 2L),
        )
        val bitstream = encodeSequencesSection(seqs)

        val dtLl = buildDecodeTable(LL_NORM, LL_ACC_LOG)
        val dtMl = buildDecodeTable(ML_NORM, ML_ACC_LOG)
        val dtOf = buildDecodeTable(OF_NORM, OF_ACC_LOG)

        val br = RevBitReader(bitstream)
        var stateLl = br.readBits(LL_ACC_LOG).toInt()
        var stateOf = br.readBits(OF_ACC_LOG).toInt()
        var stateMl = br.readBits(ML_ACC_LOG).toInt()

        for ((i, expected) in seqs.withIndex()) {
            // Peek all three symbols from the current states (bit-free).
            val llCode = dtLl[stateLl].sym
            val ofCode = dtOf[stateOf].sym
            val mlCode = dtMl[stateMl].sym

            // Read extra bits: OF, then ML, then LL.
            val ofRaw = (1L shl ofCode) or br.readBits(ofCode)
            val offDec = ofRaw - 3L
            val mlInfo = ML_CODES[mlCode]
            val mlDec = mlInfo[0] + br.readBits(mlInfo[1].toInt())
            val llInfo = LL_CODES[llCode]
            val llDec = llInfo[0] + br.readBits(llInfo[1].toInt())

            // Update states (skipped after the last sequence): LL, ML, OF.
            if (i != seqs.size - 1) {
                val eLl = dtLl[stateLl]
                stateLl = (eLl.base + br.readBits(eLl.nb)).toInt()
                val eMl = dtMl[stateMl]
                stateMl = (eMl.base + br.readBits(eMl.nb)).toInt()
                val eOf = dtOf[stateOf]
                stateOf = (eOf.base + br.readBits(eOf.nb)).toInt()
            }

            expect(llDec).toBe(expected.ll)
            expect(mlDec).toBe(expected.ml)
            expect(offDec).toBe(expected.off)
        }
        Verdict.Pass
    }

    // ── TC25: security — oversized Block_Size is rejected ──────────────────────
    suite.add("zstd/tc25_blockSizeCapEnforced") {
        // RFC 8878's Block_Size field is 21 bits (up to ~2 MB), but this
        // implementation never *emits* a block larger than 128 KB
        // (MAX_BLOCK_SIZE). A frame that claims a bigger block is either
        // corrupt or a deliberate "block bomb" designed to force one huge
        // allocation/copy — decompress() must reject it up front, before
        // touching the (possibly absent) block payload at all.
        //
        // Frame: magic + FHD(Single_Segment=1, FCS=1 byte) + FCS=0 +
        // block header claiming Block_Size = 200,000 (> 128 KB), Type=Raw,
        // Last=1. No payload bytes follow — the size check must fire before
        // any attempt to read them.
        val claimedSize = 200_000L
        val hdr = (claimedSize shl 3) or (0b00L shl 1) or 1L // Type=Raw, Last=1
        val frame = byteArrayOf(
            0x28, 0xB5.toByte(), 0x2F, 0xFD.toByte(), // magic
            0x20,                                        // FHD: Single_Segment=1, FCS=1 byte
            0x00,                                        // FCS = 0
            (hdr and 0xFF).toByte(),
            ((hdr shr 8) and 0xFF).toByte(),
            ((hdr shr 16) and 0xFF).toByte(),
        )
        val ex = try {
            Zstd.decompress(frame)
            throw BootstrapAssertionError("expected IOException to be thrown")
        } catch (caught: IOException) {
            caught
        }
        expect(ex.message?.contains("block size") == true).toBeTrue()
        Verdict.Pass
    }

    // ── TC26: security — decompressed-size cap enforced mid-block ──────────────
    suite.add("zstd/tc26_decompressionBombGuardFiresMidBlock") {
        // A Compressed block's on-wire size says nothing about how much
        // output it can produce: each FSE-coded sequence can request a
        // match copy of up to ~128 KB, and a single (well within the 128 KB
        // block cap) compressed block can carry thousands of sequences. So
        // the total-output guard has to be checked incrementally, inside
        // decompressBlock's sequence loop — not just once per block.
        //
        // To prove that cheaply (without actually materialising the real
        // 256 MB production cap), temporarily dial MAX_DECOMPRESSED_SIZE
        // down to a few hundred bytes, then feed a tiny hand-built
        // compressed block whose sequences would total well past that cap.
        val savedCap = MAX_DECOMPRESSED_SIZE
        try {
            MAX_DECOMPRESSED_SIZE = 500

            // lits = 1 byte, so the first sequence's ll=1 literal establishes
            // output.size=1, making offset=1 (self-repeat of the last byte)
            // valid for every subsequent sequence.
            val lits = byteArrayOf('A'.code.toByte())
            val seqs = listOf(
                Seq(ll = 1L, ml = 3L, off = 1L),   // output: 1 (lit) + 3 (match) = 4
                Seq(ll = 0L, ml = 300L, off = 1L), // output: 4 + 300 = 304 (<= 500, ok)
                Seq(ll = 0L, ml = 300L, off = 1L), // would push output to 604 (> 500)
            )

            val payload = ArrayList<Byte>()
            for (b in encodeLiteralsSection(lits)) payload.add(b)
            for (b in encodeSeqCount(seqs.size)) payload.add(b)
            payload.add(0x00) // Symbol_Compression_Modes = all Predefined
            for (b in encodeSequencesSection(seqs)) payload.add(b)
            val payloadBytes = payload.toByteArray()

            val blkHdr = (payloadBytes.size.toLong() shl 3) or (0b10L shl 1) or 1L // Compressed, Last=1
            val frame = ArrayList<Byte>()
            frame.add(0x28); frame.add(0xB5.toByte()); frame.add(0x2F); frame.add(0xFD.toByte())
            frame.add(0x20) // FHD: Single_Segment=1, FCS=1 byte
            frame.add(0x00) // FCS = 0 (untrusted hint; not relied upon)
            frame.add((blkHdr and 0xFF).toByte())
            frame.add(((blkHdr shr 8) and 0xFF).toByte())
            frame.add(((blkHdr shr 16) and 0xFF).toByte())
            for (b in payloadBytes) frame.add(b)

            val ex = try {
                Zstd.decompress(frame.toByteArray())
                throw BootstrapAssertionError("expected IOException to be thrown")
            } catch (caught: IOException) {
                caught
            }
            expect(ex.message?.contains("decompressed size exceeds limit") == true).toBeTrue()
        } finally {
            // Never leak the lowered cap into other tests.
            MAX_DECOMPRESSED_SIZE = savedCap
        }
        Verdict.Pass
    }

    // ── TC27: security — bad magic number is rejected ──────────────────────────
    suite.add("zstd/tc27_badMagicRejected") {
        val frame = byteArrayOf(0x00, 0x00, 0x00, 0x00, 0x20, 0x00)
        expectThrown { Zstd.decompress(frame) }.toThrow<IOException>()
        Verdict.Pass
    }

    // ── TC28: security — non-Predefined FSE mode is rejected ───────────────────
    suite.add("zstd/tc28_unsupportedFseModeRejected") {
        // Symbol_Compression_Modes byte with LL mode = 1 (RLE) instead of the
        // only mode this educational decoder supports: 0 (Predefined). Per
        // CMP07's simplification, custom/RLE/repeat FSE modes are out of
        // scope — decompress() must fail loudly rather than silently
        // misinterpret the bitstream.
        val lits = byteArrayOf('A'.code.toByte())
        val payload = ArrayList<Byte>()
        for (b in encodeLiteralsSection(lits)) payload.add(b)
        for (b in encodeSeqCount(1)) payload.add(b)
        payload.add(0b01_00_00_00) // LL mode = 1 (RLE) — unsupported
        payload.add(0x00) // placeholder bitstream byte (never reached)
        val payloadBytes = payload.toByteArray()

        val blkHdr = (payloadBytes.size.toLong() shl 3) or (0b10L shl 1) or 1L
        val frame = ArrayList<Byte>()
        frame.add(0x28); frame.add(0xB5.toByte()); frame.add(0x2F); frame.add(0xFD.toByte())
        frame.add(0x20)
        frame.add(0x00)
        frame.add((blkHdr and 0xFF).toByte())
        frame.add(((blkHdr shr 8) and 0xFF).toByte())
        frame.add(((blkHdr shr 16) and 0xFF).toByte())
        for (b in payloadBytes) frame.add(b)

        val ex = try {
            Zstd.decompress(frame.toByteArray())
            throw BootstrapAssertionError("expected IOException to be thrown")
        } catch (caught: IOException) {
            caught
        }
        expect(ex.message?.contains("unsupported FSE modes") == true).toBeTrue()
        Verdict.Pass
    }

    // ── TC29: real `zstd` CLI interop — prose corpus ───────────────────────────
    suite.add("zstd/tc29_cliInteropProse") {
        // Missing-tool skip. test-bootstrap has no skip verdict yet (#21696), so the
        // case reports as a pass; the "# skip" note on stderr keeps it visible.
        if (!zstdCliAvailable()) {
            System.err.println("# skip TC29: zstd CLI not found on PATH")
            return@add Verdict.Pass
        }
        val phrase = "the quick brown fox jumps over the lazy dog "
        val original = phrase.repeat(25).encodeToByteArray()
        assertCliInterop(original)
        Verdict.Pass
    }

    // ── TC30: real `zstd` CLI interop — Repeated-Offset (R1/R2/R3) decode ──────
    suite.add("zstd/tc30_cliInteropRepeatedOffset") {
        // Proves the gap from lessons.md Lesson 98 (originally found in
        // c/zstd, PR #9941): 4713 bytes of a single repeated byte, compressed
        // by the REAL `zstd` CLI, chooses a Compressed block (not RLE) whose
        // one sequence has Offset_Value = 1 -- "reuse Repeated_Offset1",
        // which starts at its default value of 1 (RFC 8878 §3.1.1.3.2.1.1).
        // Verified empirically in this environment: `zstd -q -f` on 4713
        // 'Z' bytes produces a 23-byte frame with a Compressed block
        // (Block_Type=10), not an RLE block.
        //
        // A decoder that treats every Offset_Value as an explicit
        // `Offset_Value - 3` computation underflows on Offset_Value=1 (or
        // silently reads a bogus offset for Offset_Value in {2,3}), so this
        // input fails direction 2 (real zstd -> ours) until Repeated-Offset
        // decoding is implemented.
        // Missing-tool skip. test-bootstrap has no skip verdict yet (#21696), so the
        // case reports as a pass; the "# skip" note on stderr keeps it visible.
        if (!zstdCliAvailable()) {
            System.err.println("# skip TC30: zstd CLI not found on PATH")
            return@add Verdict.Pass
        }
        val original = ByteArray(4713) { 'Z'.code.toByte() }
        assertCliInterop(original)
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
