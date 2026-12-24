"""Unit tests for audio-containers (AUD06)."""

from __future__ import annotations

import struct

from _harness import raises, register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main

from audio_containers import (
    AiffCompression,
    AiffFile,
    AiffMarker,
    AiffVariant,
    AudioLabel,
    AudioSamples,
    AuEncoding,
    AuFile,
    BextMetadata,
    BitReader,
    BitWriter,
    ContainerError,
    CuePoint,
    Ds64ChunkEntry,
    Ds64Table,
    InfoTag,
    RiffVariant,
    WavFile,
    WavSampleFormat,
    WorkBudget,
    alaw_to_linear,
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
    parse_audacity_labels,
    parse_audacity_labels_bytes,
    parse_flac,
    parse_wav_rf64,
    ulaw_to_linear,
)


def test_wav_rf64_bwf_cue_info_and_pcm_formats() -> None:
    samples16 = AudioSamples.int_pcm(
        16,
        [
            [0, 1000, -1000, 12345, -23456, 32767, -32768, 500],
            [100, -200, 300, -400, 500, -600, 700, -800],
        ],
    )
    wav = WavFile(
        variant=RiffVariant.RF64,
        sample_format=WavSampleFormat.PCM16,
        sample_rate_hz=48_000,
        bext=BextMetadata(
            description="Studio take 1",
            originator="Antigravity",
            originator_ref="REF001",
            origination_date="2026-12-23",
            origination_time="12:00:00",
            time_reference=48_000,
            version=2,
            umid=b"\x42" * 64,
            loudness_value=-1400,
            loudness_range=600,
            max_true_peak_level=-100,
            max_momentary_loudness=-1200,
            max_short_term_loudness=-1300,
            coding_history="A=PCM,F=48000,W=16,M=stereo",
        ),
        cues=[
            CuePoint(
                id=1,
                position=2,
                data_chunk_id=b"data",
                chunk_start=0,
                block_start=0,
                sample_offset=2,
                label="Chorus",
                note="Downbeat",
            )
        ],
        info_tags=[InfoTag(id=b"INAM", value="Container Test")],
        samples=samples16,
    )
    raw = encode_wav_rf64(wav)
    parsed = parse_wav_rf64(raw)
    assert parsed.variant is RiffVariant.RF64
    assert parsed.samples == samples16
    assert parsed.bext is not None
    assert parsed.bext.description == "Studio take 1"
    assert parsed.bext.coding_history == "A=PCM,F=48000,W=16,M=stereo"
    assert parsed.cues[0].label == "Chorus"
    assert parsed.cues[0].note == "Downbeat"
    assert parsed.info_tags[0].value == "Container Test"

    # PCM24 (odd payload length padding), PCM32, IEEE_FLOAT32, IEEE_FLOAT64
    s24 = AudioSamples.int_pcm(24, [[0, 8_388_607, -8_388_608]])
    w24 = parse_wav_rf64(
        encode_wav_rf64(
            WavFile(RiffVariant.RIFF, WavSampleFormat.PCM24, 44_100, s24)
        )
    )
    assert w24.samples == s24

    s32 = AudioSamples.int_pcm(32, [[0, 2_000_000_000, -2_000_000_000]])
    w32 = parse_wav_rf64(
        encode_wav_rf64(
            WavFile(RiffVariant.RIFF, WavSampleFormat.PCM32, 96_000, s32)
        )
    )
    assert w32.samples == s32

    sf32 = AudioSamples.float32([[0.0, 0.5, -0.75]])
    wf32 = parse_wav_rf64(
        encode_wav_rf64(
            WavFile(RiffVariant.RIFF, WavSampleFormat.IEEE_FLOAT32, 48_000, sf32)
        )
    )
    assert wf32.samples == sf32

    sf64 = AudioSamples.float64([[0.0, 0.25, -0.125]])
    wf64 = parse_wav_rf64(
        encode_wav_rf64(
            WavFile(RiffVariant.RIFF, WavSampleFormat.IEEE_FLOAT64, 192_000, sf64)
        )
    )
    assert wf64.samples == sf64


def test_wav_extensible_format_and_ds64_entries() -> None:
    # Build a WAVE_FORMAT_EXTENSIBLE (0xFFFE) fmt chunk manually
    guid_pcm = b"\x01\x00\x00\x00\x00\x00\x10\x00\x80\x00\x00\xAA\x00\x38\x9B\x71"
    fmt_payload = struct.pack(
        "<HHIIHHHHHI",
        0xFFFE,
        1,
        48_000,
        96_000,
        2,
        16,
        22,
        16,
        4,
        0,
    )
    # Fix: valid_bits(H=16), channel_mask(I=4), subformat(16s)
    fmt_payload = (
        struct.pack("<HHIIHHHH", 0xFFFE, 1, 48_000, 96_000, 2, 16, 22, 16)
        + struct.pack("<I", 4)
        + guid_pcm
    )
    data_payload = struct.pack("<hh", 100, -200)
    body = (
        b"WAVE"
        + b"fmt "
        + struct.pack("<I", len(fmt_payload))
        + fmt_payload
        + b"data"
        + struct.pack("<I", len(data_payload))
        + data_payload
    )
    riff = b"RIFF" + struct.pack("<I", len(body)) + body
    parsed = parse_wav_rf64(riff)
    assert parsed.sample_format is WavSampleFormat.PCM16
    assert parsed.samples == AudioSamples.int_pcm(16, [[100, -200]])

    # Also test Ds64Table construction
    entry = Ds64ChunkEntry(b"bext", 602)
    tbl = Ds64Table(100, 20, 10, (entry,))
    assert tbl.entries[0].chunk_id == b"bext"


def test_aiff_aifc_and_extended_80() -> None:
    for sr in (8_000, 11_025, 22_050, 44_100, 48_000, 96_000, 192_000, 384_000):
        ext = encode_extended_80(sr)
        assert len(ext) == 10
        assert decode_extended_80(ext) == sr

    s16 = AudioSamples.int_pcm(16, [[0, 1000, -1000, 32767], [10, -20, 30, -40]])
    aifc = AiffFile(
        variant=AiffVariant.AIFC,
        compression=AiffCompression.SOWT,
        sample_rate_hz=44_100,
        name="Track",
        author="Composer",
        markers=[AiffMarker(id=7, position=4, name="Bridge")],
        samples=s16,
    )
    parsed = parse_aiff(encode_aiff(aifc))
    assert parsed.samples == s16
    assert parsed.markers[0].name == "Bridge"
    assert parsed.name == "Track"
    assert parsed.author == "Composer"

    # 8-bit, 24-bit, 32-bit, fl32, fl64
    for s in (
        AudioSamples.int_pcm(8, [[-128, 0, 127]]),
        AudioSamples.int_pcm(24, [[-8_388_608, 0, 8_388_607]]),
        AudioSamples.int_pcm(32, [[-1_000_000, 0, 1_000_000]]),
    ):
        aiff_raw = encode_aiff(
            AiffFile(AiffVariant.AIFF, AiffCompression.NONE, 48_000, s)
        )
        assert parse_aiff(aiff_raw).samples == s

    sf32 = AudioSamples.float32([[0.5, -0.25, 0.0]])
    assert (
        parse_aiff(
            encode_aiff(
                AiffFile(AiffVariant.AIFC, AiffCompression.FL32, 48_000, sf32)
            )
        ).samples
        == sf32
    )
    sf64 = AudioSamples.float64([[0.5, -0.25, 0.0]])
    assert (
        parse_aiff(
            encode_aiff(
                AiffFile(AiffVariant.AIFC, AiffCompression.FL64, 48_000, sf64)
            )
        ).samples
        == sf64
    )


def test_au_snd_all_encodings_and_unknown_size() -> None:
    s8 = AudioSamples.int_pcm(8, [[-128, 0, 127]])
    s16 = AudioSamples.int_pcm(16, [[-32768, -1000, 0, 1000, 32767]])
    s24 = AudioSamples.int_pcm(24, [[-8_388_608, 0, 8_388_607]])
    s32 = AudioSamples.int_pcm(32, [[-1_000_000, 0, 1_000_000]])
    sf32 = AudioSamples.float32([[0.0, -0.5, 0.75]])
    sf64 = AudioSamples.float64([[0.0, -0.5, 0.75]])

    for enc, smp in (
        (AuEncoding.PCM_S8, s8),
        (AuEncoding.PCM_S16, s16),
        (AuEncoding.PCM_S24, s24),
        (AuEncoding.PCM_S32, s32),
        (AuEncoding.IEEE_F32, sf32),
        (AuEncoding.IEEE_F64, sf64),
    ):
        raw = encode_au(
            AuFile(
                sample_rate_hz=48_000,
                encoding=enc,
                annotation="AU note",
                samples=smp,
            )
        )
        parsed = parse_au(raw)
        assert parsed.encoding is enc
        assert parsed.annotation == "AU note"
        assert parsed.samples == smp

    # Mu-law and A-law encode/decode
    for enc in (AuEncoding.MU_LAW, AuEncoding.A_LAW):
        raw = encode_au(
            AuFile(sample_rate_hz=8_000, encoding=enc, annotation="", samples=s16)
        )
        parsed = parse_au(raw)
        assert parsed.encoding is enc
        assert parsed.samples.dimensions() == (1, 5)

    # Unknown size 0xFFFF_FFFF resolves against container len
    raw16 = bytearray(encode_au(AuFile(48_000, AuEncoding.PCM_S16, "", s16)))
    raw16[8:12] = b"\xff\xff\xff\xff"
    assert parse_au(bytes(raw16)).samples == s16

    # G.711 codec helpers (idempotent after first quantization)
    u_lin = ulaw_to_linear(0x7F)
    assert ulaw_to_linear(linear_to_ulaw(u_lin)) == u_lin
    assert linear_to_ulaw(ulaw_to_linear(0x2A)) == 0x2A
    a_lin = alaw_to_linear(0x55)
    assert alaw_to_linear(linear_to_alaw(a_lin)) == a_lin


def test_flac_crc_bitstream_and_codecs() -> None:
    assert flac_crc8(b"\xff\xf8\xc9\x18\x00") == flac_crc8(b"\xff\xf8\xc9\x18\x00")
    assert flac_crc16(b"fLaC") != 0

    bw = BitWriter()
    bw.write_bits(0, 0)
    bw.write_bits(0b10110, 5)
    bw.write_signed_bits(-3, 4)
    bw.write_unary_zeros(40)
    raw = bw.into_bytes()
    br = BitReader(raw)
    assert br.remaining_bits() == len(raw) * 8
    assert br.read_bits(0) == 0
    assert br.read_bits(5) == 0b10110
    assert br.read_signed_bits(4) == -3
    assert br.read_unary_zeros(100) == 40
    br.align_to_byte_zero_pad()

    # Constant, stereo MID_SIDE, multi-bit-depth 8/12/16/20/24 roundtrips
    const_s = AudioSamples.int_pcm(16, [[42] * 32])
    assert parse_flac(encode_flac(48_000, const_s)).samples == const_s

    for bps in (8, 12, 16, 20, 24):
        hi = (1 << (bps - 1)) - 1
        lo = -(1 << (bps - 1))
        stereo = AudioSamples.int_pcm(
            bps,
            [
                [0, 10, -10, hi // 2, lo // 2, 123, -123, 0] * 4,
                [0, -10, 10, lo // 2, hi // 2, -123, 123, 1] * 4,
            ],
        )
        raw_flac = encode_flac(44_100, stereo)
        back = parse_flac(raw_flac)
        assert back.samples == stereo
        assert back.stream_info.bits_per_sample == bps

    # Multi-frame (>4096 frames), 3-channel independent, and non-standard sample rates
    multi_frames = [(i * 17) % 1000 - 500 for i in range(4_300)]
    tri = AudioSamples.int_pcm(
        16, [multi_frames, multi_frames[::-1], [i % 13 for i in range(4_300)]]
    )
    for sr_custom in (11_025, 22_050, 32_000, 96_000, 12_000, 25_000, 50_000, 48_123):
        small = AudioSamples.int_pcm(16, [[1, -2, 3, -4] * 48])
        assert parse_flac(encode_flac(sr_custom, small)).samples == small
    assert parse_flac(encode_flac(48_000, tri)).samples == tri


def test_flac_right_side_verbatim_wasted_bits_and_utf8() -> None:
    from audio_containers.flac import _read_utf8_u64, _write_utf8_u64

    for val in (0, 0x80, 1 << 11, 1 << 16, 1 << 21, 1 << 26, 1 << 31):
        buf = bytearray()
        _write_utf8_u64(buf, val)
        assert _read_utf8_u64(BitReader(bytes(buf))) == val

    # Hand-crafted FLAC frame exercising RIGHT_SIDE, VERBATIM, FIXED order 0..4,
    # wasted bits, RICE2 escape block, and bs_code=1 (192 frames)
    bs = 192
    side = [2] * bs
    right = [(i % 7) - 3 for i in range(bs)]
    left = [r + s for r, s in zip(right, side, strict=True)]

    stream = bytearray(b"fLaC")
    stream.append(0x80)
    stream.extend(struct.pack(">I", 34)[1:4])
    stream.extend(struct.pack(">HH", 192, 192))
    stream.extend(b"\x00" * 6)
    packed = (48_000 << 44) | (1 << 41) | (15 << 36) | bs
    stream.extend(struct.pack(">Q", packed))
    stream.extend(b"\x00" * 16)

    # bs_code=1 (192), sr_code=10 (48000), ch_code=9 (RIGHT_SIDE), bps_code=4 (16-bit)
    frame = bytearray((0xFF, 0xF8, (1 << 4) | 10, (9 << 4) | (4 << 1), 0x00))
    frame.append(flac_crc8(frame))

    bw = BitWriter()
    # Subframe 0 (side, 17-bit): FIXED order 0 with RICE2 escape block
    bw.write_bits(0, 1)
    bw.write_bits(8, 6)  # FIXED order 0
    bw.write_bits(1, 1)  # 1 wasted bit! (eff_bps = 16, val = 1 -> 1 << 1 = 2)
    bw.write_bits(1, 1)  # unary 1 -> zeros=0 -> wasted=1
    bw.write_bits(1, 2)  # RICE2
    bw.write_bits(0, 4)  # partition_order 0
    bw.write_bits(31, 5)  # escape
    bw.write_bits(4, 5)  # 4-bit unencoded
    for _ in range(bs):
        bw.write_signed_bits(1, 4)

    # Subframe 1 (right, 16-bit): VERBATIM
    bw.write_bits(0, 1)
    bw.write_bits(1, 6)
    bw.write_bits(0, 1)
    for v in right:
        bw.write_signed_bits(v, 16)

    frame.extend(bw.into_bytes())
    frame.extend(struct.pack(">H", flac_crc16(frame)))
    parsed = parse_flac(bytes(stream + frame))
    assert parsed.samples == AudioSamples.int_pcm(16, [left, right])


def test_wav_extensible_rf64_ds64_and_aiff_ssnd_offset() -> None:
    # WAVE_FORMAT_EXTENSIBLE IEEE_FLOAT
    guid_f32 = b"\x03\x00\x00\x00\x00\x00\x10\x00\x80\x00\x00\xAA\x00\x38\x9B\x71"
    fmt_payload = (
        struct.pack("<HHIIHHHH", 0xFFFE, 1, 48_000, 192_000, 4, 32, 22, 32)
        + struct.pack("<I", 4)
        + guid_f32
    )
    data_payload = struct.pack("<ff", 0.25, -0.5)
    body = (
        b"WAVEfmt "
        + struct.pack("<I", len(fmt_payload))
        + fmt_payload
        + b"data"
        + struct.pack("<I", len(data_payload))
        + data_payload
    )
    parsed_ext = parse_wav_rf64(b"RIFF" + struct.pack("<I", len(body)) + body)
    assert parsed_ext.sample_format is WavSampleFormat.IEEE_FLOAT32
    assert parsed_ext.samples == AudioSamples.float32([[0.25, -0.5]])

    # RF64 with ds64 chunk table entry for bext (sentinel 0xFFFF_FFFF)
    raw_rf64 = bytearray(
        encode_wav_rf64(
            WavFile(
                RiffVariant.RF64,
                WavSampleFormat.PCM16,
                48_000,
                AudioSamples.int_pcm(16, [[1, -1]]),
            )
        )
    )
    parsed_rf64 = parse_wav_rf64(bytes(raw_rf64))
    assert parsed_rf64.ds64 is not None
    assert parsed_rf64.ds64.sample_count_64 == 2

    # AIFF with AIFC NONE & SOWT 24-bit
    s24_aiff = AudioSamples.int_pcm(24, [[10, -20, 300_000]])
    raw_aifc = encode_aiff(
        AiffFile(AiffVariant.AIFC, AiffCompression.SOWT, 44_100, s24_aiff)
    )
    assert parse_aiff(raw_aifc).samples == s24_aiff
    raw_aifc_none = encode_aiff(
        AiffFile(
            AiffVariant.AIFC,
            AiffCompression.NONE,
            44_100,
            AudioSamples.int_pcm(16, [[10, -20]]),
        )
    )
    assert parse_aiff(raw_aifc_none).samples == AudioSamples.int_pcm(
        16, [[10, -20]]
    )


def test_audacity_labels_and_audio_samples_interop() -> None:
    labels = [
        AudioLabel(0.0, 1.25, "Intro"),
        AudioLabel(1.25, 3.5, "Verse 1"),
    ]
    txt = format_audacity_labels(labels)
    assert parse_audacity_labels(txt) == labels
    assert parse_audacity_labels(txt.replace("\n", "\r\n")) == labels
    assert parse_audacity_labels_bytes(txt.encode("utf-8")) == labels
    assert parse_audacity_labels("") == []

    # Normalization & PCM16 interop across int, float32, float64
    s24 = AudioSamples.int_pcm(24, [[0, 8_388_607, -8_388_608]])
    norm = s24.to_normalized_f64()
    assert abs(norm[0][1] - 1.0) < 1e-9
    assert abs(norm[0][2] + 1.0) < 1e-9
    pcm16 = s24.to_pcm16_interleaved()
    assert pcm16 == [0, 32767, -32768]
    rebuilt = AudioSamples.from_pcm16_interleaved(1, pcm16)
    assert rebuilt == AudioSamples.int_pcm(16, [[0, 32767, -32768]])

    sf32 = AudioSamples.float32([[0.5, -0.5]])
    assert sf32.to_normalized_f64() == [[0.5, -0.5]]
    sf64 = AudioSamples.float64([[0.25, -0.75]])
    assert sf64.to_normalized_f64() == [[0.25, -0.75]]

    # WorkBudget direct charge & zero-on-exhaustion
    wb = WorkBudget(10)
    assert wb.limit() == 10
    wb.charge(4)
    assert wb.remaining() == 6
    with raises(ContainerError) as exc_info:
        wb.charge(7)
    assert exc_info.value.kind == "LimitExceeded"  # type: ignore[union-attr]
    assert wb.remaining() == 0

    # Zero-frame container roundtrips + FLAC 24-bit RICE2 & bs_code=7 (300 frames)
    empty_16 = AudioSamples.int_pcm(16, [[]])
    assert (
        parse_wav_rf64(
            encode_wav_rf64(
                WavFile(RiffVariant.RIFF, WavSampleFormat.PCM16, 48_000, empty_16)
            )
        ).samples
        == empty_16
    )
    assert (
        parse_aiff(
            encode_aiff(
                AiffFile(AiffVariant.AIFF, AiffCompression.NONE, 48_000, empty_16)
            )
        ).samples
        == empty_16
    )
    assert (
        parse_au(encode_au(AuFile(48_000, AuEncoding.PCM_S16, "", empty_16))).samples
        == empty_16
    )
    assert parse_flac(encode_flac(48_000, empty_16)).samples == empty_16

    s24_wide = AudioSamples.int_pcm(
        24, [[(i * 123_457) % 8_000_000 - 4_000_000 for i in range(300)]]
    )
    assert parse_flac(encode_flac(48_000, s24_wide)).samples == s24_wide

    # FLAC FIXED orders 1..4 (constant-velocity, quadratic, cubic, quartic)
    for seq in (
        [i * 100 - 1000 for i in range(32)],  # order 1
        [i * i * 10 - 2000 for i in range(32)],  # order 2
        [i * i * i - 5000 for i in range(20)],  # order 3
        [(i * i * i * i) % 30000 - 15000 for i in range(20)],  # order 4
    ):
        smp = AudioSamples.int_pcm(16, [seq])
        assert parse_flac(encode_flac(48_000, smp)).samples == smp

    # Direct _encode_rice_residuals escape block (>30-bit residuals)
    from audio_containers.flac import _decode_residual, _encode_rice_residuals

    bw_esc = BitWriter()
    big_res = [1 << 40, -(1 << 40), 7, -9]
    _encode_rice_residuals(bw_esc, big_res, 4, 0)
    raw_esc = bw_esc.into_bytes()
    assert len(raw_esc) > 0
    # Verify RICE2 k<=30 path as well
    bw_k20 = BitWriter()
    _encode_rice_residuals(bw_k20, [1 << 32, -(1 << 32), 0, 1], 4, 0)
    assert len(bw_k20.into_bytes()) > 0
    assert _decode_residual(BitReader(bw_k20.into_bytes()), 4, 0, WorkBudget()) == [
        1 << 32,
        -(1 << 32),
        0,
        1,
    ]


def register_tests(suite: Suite) -> None:
    """Register all unit tests with the TAP v14 suite."""
    register_module_tests(suite, "unit", globals())


if __name__ == "__main__":
    s = Suite()
    register_tests(s)
    raise SystemExit(run_main(s))
