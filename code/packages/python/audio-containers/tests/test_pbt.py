"""Deterministic SplitMix64 property-based & Warrant oracle tests (AUD06)."""

from __future__ import annotations

import struct

from _harness import raises, register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main

from audio_containers import (
    AU_UNKNOWN_DATA_SIZE,
    MAX_CHANNELS,
    MAX_CHUNKS,
    MAX_CONTAINER_BYTES,
    MAX_FLAC_BLOCK_SIZE,
    MAX_FLAC_LPC_ORDER,
    MAX_FRAMES,
    MAX_LABELS,
    MAX_SAMPLE_RATE_HZ,
    MIN_SAMPLE_RATE_HZ,
    U64_MAX,
    AiffCompression,
    AiffFile,
    AiffMarker,
    AiffVariant,
    AudioLabel,
    AudioSamples,
    AuEncoding,
    AuFile,
    BextMetadata,
    BitWriter,
    ContainerError,
    CuePoint,
    InfoTag,
    RiffVariant,
    WavFile,
    WavSampleFormat,
    alaw_to_linear,
    checked_riff_chunk_end,
    decode_extended_80,
    encode_aiff,
    encode_au,
    encode_extended_80,
    encode_flac,
    encode_wav_rf64,
    flac_crc8,
    flac_crc16,
    format_audacity_labels,
    linear_to_alaw,
    linear_to_ulaw,
    parse_aiff,
    parse_au,
    parse_audacity_labels_bytes,
    parse_flac,
    parse_wav_rf64,
    ulaw_to_linear,
    validate_au_header_bounds,
    validate_audio_frame_bytes,
    validate_chunk_budget,
    validate_container_bytes,
    validate_flac_block_bounds,
    validate_flac_rice_partition,
    validate_label_count,
)


class SplitMix64:
    """Deterministic 64-bit SplitMix64 PRNG matching Rust PBT harness."""

    def __init__(self, seed: int) -> None:
        self.state = seed & 0xFFFF_FFFF_FFFF_FFFF

    def next_u64(self) -> int:
        self.state = (self.state + 0x9E37_79B9_7F4A_7C15) & 0xFFFF_FFFF_FFFF_FFFF
        z = self.state
        z = ((z ^ (z >> 30)) * 0xBF58_476D_1CE4_E5B9) & 0xFFFF_FFFF_FFFF_FFFF
        z = ((z ^ (z >> 27)) * 0x94D0_49BB_1331_11EB) & 0xFFFF_FFFF_FFFF_FFFF
        return (z ^ (z >> 31)) & 0xFFFF_FFFF_FFFF_FFFF

    def bounded(self, n: int) -> int:
        threshold = ((-n) & 0xFFFF_FFFF_FFFF_FFFF) % n
        while True:
            x = self.next_u64()
            if x >= threshold:
                return x % n


def _to_i16(u: int) -> int:
    v = u & 0xFFFF
    return v - 0x10000 if (v & 0x8000) else v


def _to_i24(u: int) -> int:
    v = u & 0xFF_FFFF
    return v - 0x100_0000 if (v & 0x80_0000) else v


def test_pbt_80bit_extended_float_exact_roundtrips() -> None:
    rng = SplitMix64(0x80B1_7F10_A700_0001)
    for sr in (
        8_000,
        11_025,
        22_050,
        32_000,
        44_100,
        48_000,
        88_200,
        96_000,
        176_400,
        192_000,
        384_000,
    ):
        assert decode_extended_80(encode_extended_80(sr)) == sr
    for _ in range(1_000):
        sr = MIN_SAMPLE_RATE_HZ + rng.bounded(
            MAX_SAMPLE_RATE_HZ - MIN_SAMPLE_RATE_HZ + 1
        )
        assert decode_extended_80(encode_extended_80(sr)) == sr


def test_pbt_wav_rf64_aiff_au_flac_labels_roundtrips() -> None:
    rng = SplitMix64(0xA0D0_0006_2026_1223)
    sample_rates = [8_000, 16_000, 24_000, 44_100, 48_000, 96_000, 192_000, 384_000]

    for trial in range(48):
        sr = sample_rates[trial % len(sample_rates)]
        channels = 1 + rng.bounded(4)
        frames = 1 + rng.bounded(128)

        s16 = AudioSamples.int_pcm(
            16,
            [[_to_i16(rng.next_u64()) for _ in range(frames)] for _ in range(channels)],
        )
        s24 = AudioSamples.int_pcm(
            24,
            [[_to_i24(rng.next_u64()) for _ in range(frames)] for _ in range(channels)],
        )
        sf32 = AudioSamples.float32(
            [
                [(rng.bounded(20_000) - 10_000) / 10_000.0 for _ in range(frames)]
                for _ in range(channels)
            ]
        )

        wav_variant = RiffVariant.RIFF if trial % 2 == 0 else RiffVariant.RF64
        wav_fmt = (
            WavSampleFormat.PCM24 if trial % 3 == 0 else WavSampleFormat.PCM16
        )
        wav = WavFile(
            variant=wav_variant,
            sample_format=wav_fmt,
            sample_rate_hz=sr,
            bext=BextMetadata(
                description=f"Take {trial}",
                originator="PBT",
                time_reference=rng.next_u64() & 0xFFFF_FFFF,
            ),
            cues=[
                CuePoint(
                    id=1,
                    position=0,
                    label=f"Cue{trial}",
                )
            ],
            info_tags=[InfoTag(id=b"ISFT", value="audio-containers")],
            samples=s24 if trial % 3 == 0 else s16,
        )
        wav_back = parse_wav_rf64(encode_wav_rf64(wav))
        assert wav_back.samples == wav.samples
        assert wav_back.sample_rate_hz == sr
        assert wav_back.cues[0].label == f"Cue{trial}"

        aiff = AiffFile(
            variant=AiffVariant.AIFF if trial % 2 == 0 else AiffVariant.AIFC,
            compression=(
                AiffCompression.NONE if trial % 2 == 0 else AiffCompression.FL32
            ),
            sample_rate_hz=sr,
            name=f"Aiff{trial}",
            author="Tester",
            markers=[AiffMarker(id=1, position=0, name="M")],
            samples=s16 if trial % 2 == 0 else sf32,
        )
        aiff_back = parse_aiff(encode_aiff(aiff))
        if trial % 2 == 0:
            assert aiff_back.samples == aiff.samples
        else:
            assert aiff_back.samples.dimensions() == aiff.samples.dimensions()
        assert aiff_back.sample_rate_hz == sr

        au = AuFile(
            sample_rate_hz=sr,
            encoding=AuEncoding.PCM_S24,
            annotation=f"ann-{trial}",
            samples=s24,
        )
        au_back = parse_au(encode_au(au))
        assert au_back.samples == s24

        flac_samples = s24 if trial % 3 == 0 else s16
        flac_back = parse_flac(encode_flac(sr, flac_samples))
        assert flac_back.samples == flac_samples
        assert flac_back.stream_info.sample_rate_hz == sr

    for code in range(256):
        u_lin = ulaw_to_linear(code)
        assert ulaw_to_linear(linear_to_ulaw(u_lin)) == u_lin
        a_lin = alaw_to_linear(code)
        assert alaw_to_linear(linear_to_alaw(a_lin)) == a_lin

    labels = [
        AudioLabel(i * 0.25, i * 0.25 + 0.125, f"L{i}") for i in range(25)
    ]
    txt = format_audacity_labels(labels)
    assert parse_audacity_labels_bytes(txt.encode("utf-8")) == labels


def test_pbt_flac_lpc_and_left_side_bitstream() -> None:
    block_size = 32
    lpc_order = 4
    coeffs = [2, -1, 1, 0]
    shift = 1
    left = [10, 12, 15, 19]
    for i in range(lpc_order, block_size):
        acc = sum(coeffs[j] * left[i - 1 - j] for j in range(lpc_order))
        left.append(acc >> shift)
    expected_right = [v - 5 for v in left]

    stream = bytearray(b"fLaC")
    stream.append(0x80)
    stream.extend(struct.pack(">I", 34)[1:4])
    stream.extend(struct.pack(">HH", 32, 32))
    stream.extend(b"\x00" * 6)
    packed = (48_000 << 44) | (1 << 41) | (15 << 36) | block_size
    stream.extend(struct.pack(">Q", packed))
    stream.extend(b"\x00" * 16)

    frame = bytearray((0xFF, 0xF8, (6 << 4) | 10, (8 << 4) | (4 << 1), 0x00, 31))
    frame.append(flac_crc8(frame))

    bw = BitWriter()
    bw.write_bits(0, 1)
    bw.write_bits(32 + lpc_order - 1, 6)
    bw.write_bits(0, 1)
    for w in left[:lpc_order]:
        bw.write_signed_bits(w, 16)
    bw.write_bits(3, 4)
    bw.write_signed_bits(shift, 5)
    for c in coeffs:
        bw.write_signed_bits(c, 4)
    # RICE2 (method=1), partition_order=1, 2 partitions, rice_param=0
    bw.write_bits(1, 2)
    bw.write_bits(1, 4)
    bw.write_bits(0, 5)
    for _ in range(12):
        bw.write_unary_zeros(0)
    bw.write_bits(0, 5)
    for _ in range(16):
        bw.write_unary_zeros(0)

    # Subframe 1: CONSTANT 5 on 17-bit side channel
    bw.write_bits(0, 1)
    bw.write_bits(0, 6)
    bw.write_bits(0, 1)
    bw.write_signed_bits(5, 17)

    frame.extend(bw.into_bytes())
    frame.extend(struct.pack(">H", flac_crc16(frame)))
    parsed = parse_flac(bytes(stream + frame))
    assert parsed.samples == AudioSamples.int_pcm(16, [left, expected_right])


def test_pbt_warrant_exact_domain_oracles() -> None:
    rng = SplitMix64(0x7A99_A470_0000_0006)
    for _ in range(300):
        # 1. validate_container_bytes
        b = rng.next_u64() % (MAX_CONTAINER_BYTES + 1024)
        if b == 0 or b > MAX_CONTAINER_BYTES:
            with raises(ContainerError):
                validate_container_bytes(b)
        else:
            assert validate_container_bytes(b).bytes == b

        # 2. validate_chunk_budget
        cur = rng.next_u64()
        delta = rng.next_u64()
        if cur + delta > U64_MAX or cur + delta > MAX_CHUNKS:
            with raises(ContainerError):
                validate_chunk_budget(cur, delta)
        else:
            assert validate_chunk_budget(cur, delta).chunks == cur + delta

        # 3. validate_audio_frame_bytes
        fc = rng.bounded(MAX_FRAMES + 64)
        ch = rng.bounded(MAX_CHANNELS + 4)
        bps = rng.bounded(10)
        tot = fc * ch * bps
        if (
            ch == 0
            or ch > MAX_CHANNELS
            or bps not in (1, 2, 3, 4, 8)
            or fc > MAX_FRAMES
            or tot > MAX_CONTAINER_BYTES
        ):
            with raises(ContainerError):
                validate_audio_frame_bytes(fc, ch, bps)
        else:
            assert validate_audio_frame_bytes(fc, ch, bps).bytes == tot

        # 4 & 5. FLAC block + Rice partition bounds
        bs = rng.bounded(MAX_FLAC_BLOCK_SIZE + 16)
        ord_v = rng.bounded(MAX_FLAC_LPC_ORDER + 8)
        po = rng.bounded(17)
        if (
            bs == 0
            or bs > MAX_FLAC_BLOCK_SIZE
            or ord_v > MAX_FLAC_LPC_ORDER
            or ord_v > bs
        ):
            with raises(ContainerError):
                validate_flac_block_bounds(bs, ord_v)
            with raises(ContainerError):
                validate_flac_rice_partition(bs, ord_v, po)
        else:
            assert validate_flac_block_bounds(bs, ord_v) == (bs, ord_v)
            parts = 1 << po
            if po > 15 or bs % parts != 0 or (bs // parts) < ord_v:
                with raises(ContainerError):
                    validate_flac_rice_partition(bs, ord_v, po)
            else:
                assert validate_flac_rice_partition(bs, ord_v, po).partitions == parts

        # 6. AU header bounds
        off = rng.bounded(64)
        sz = AU_UNKNOWN_DATA_SIZE if rng.bounded(5) == 0 else rng.bounded(4096)
        clen = rng.bounded(4096)
        if off < 24 or off > clen or (sz != AU_UNKNOWN_DATA_SIZE and off + sz > clen):
            with raises(ContainerError):
                validate_au_header_bounds(off, sz, clen)
        else:
            expected_sz = (clen - off) if sz == AU_UNKNOWN_DATA_SIZE else sz
            assert validate_au_header_bounds(off, sz, clen) == (off, expected_sz)

        # 7. Label count
        c_lbl = rng.bounded(MAX_LABELS + 8)
        d_lbl = rng.bounded(16)
        if c_lbl + d_lbl > MAX_LABELS:
            with raises(ContainerError):
                validate_label_count(c_lbl, d_lbl)
        else:
            assert validate_label_count(c_lbl, d_lbl).count == c_lbl + d_lbl

        # 8. RIFF chunk end
        coff = rng.bounded(512)
        psz = rng.bounded(512)
        rlen = rng.bounded(512)
        if coff > rlen or coff + 8 > rlen or coff + 8 + psz > rlen:
            with raises(ContainerError):
                checked_riff_chunk_end(coff, psz, rlen)
        else:
            pe = coff + 8 + psz
            ne = pe + (psz & 1)
            assert checked_riff_chunk_end(coff, psz, rlen) == (
                pe,
                ne if ne <= rlen else pe,
            )


def register_tests(suite: Suite) -> None:
    """Register all PBT tests with the TAP v14 suite."""
    register_module_tests(suite, "pbt", globals())


if __name__ == "__main__":
    s = Suite()
    register_tests(s)
    raise SystemExit(run_main(s))
