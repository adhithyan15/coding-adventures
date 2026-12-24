"""Zero-CVE hostile-input tests for audio-containers (AUD06)."""

from __future__ import annotations

import contextlib
import math
import struct

from _harness import raises, register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main

from audio_containers import (
    MAX_CHANNELS,
    MAX_CHUNKS,
    MAX_CONTAINER_BYTES,
    MAX_FLAC_BLOCK_SIZE,
    MAX_FLAC_LPC_ORDER,
    MAX_FRAMES,
    MAX_LABELS,
    MAX_TEXT_BYTES,
    MAX_WORK_BUDGET,
    U64_MAX,
    AiffCompression,
    AiffFile,
    AiffMarker,
    AiffVariant,
    AudioByteCount,
    AudioLabel,
    AudioSamples,
    AuEncoding,
    AuFile,
    BextMetadata,
    BitReader,
    BitWriter,
    ChunkCount,
    ContainerError,
    ContainerSize,
    CuePoint,
    Ds64ChunkEntry,
    Ds64Table,
    FlacFile,
    InfoTag,
    LabelCount,
    PartitionCount,
    RiffVariant,
    StreamInfo,
    WavFile,
    WavSampleFormat,
    WorkBudget,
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
    parse_audacity_labels,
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


class _SplitMix64:
    def __init__(self, seed: int) -> None:
        self.state = seed & 0xFFFF_FFFF_FFFF_FFFF

    def next_u64(self) -> int:
        self.state = (self.state + 0x9E37_79B9_7F4A_7C15) & 0xFFFF_FFFF_FFFF_FFFF
        z = self.state
        z = ((z ^ (z >> 30)) * 0xBF58_476D_1CE4_E5B9) & 0xFFFF_FFFF_FFFF_FFFF
        z = ((z ^ (z >> 27)) * 0x94D0_49BB_1331_11EB) & 0xFFFF_FFFF_FFFF_FFFF
        return (z ^ (z >> 31)) & 0xFFFF_FFFF_FFFF_FFFF


def _minimal_samples() -> AudioSamples:
    return AudioSamples.int_pcm(16, [[100, -100, 200, -200]])


def test_hostile_bool_and_type_rejections() -> None:
    for bad in (True, False, "abc", 1.5, None):
        with raises(ContainerError):
            validate_container_bytes(bad)  # type: ignore[arg-type]
    with raises(ContainerError):
        AudioSamples.int_pcm(16, "not-a-sequence")  # type: ignore[arg-type]
    with raises(ContainerError):
        AudioSamples.int_pcm(16, [b"1234"])  # type: ignore[list-item]
    with raises(ContainerError):
        AudioSamples.int_pcm(16, [[True, False]])  # type: ignore[list-item]
    with raises(ContainerError):
        AudioSamples.float32([[True]])  # type: ignore[list-item]
    with raises(ContainerError):
        AudioSamples.float32([[math.nan]])
    with raises(ContainerError):
        AudioSamples.float64([[math.inf]])
    with raises(ContainerError):
        AudioSamples.float32([[1.0e39]])
    with raises(ContainerError):
        parse_wav_rf64("RIFF")  # type: ignore[arg-type]
    with raises(ContainerError):
        parse_wav_rf64(memoryview(b"RIFF")[::2])  # non-contiguous/ok? check format
    with raises(ContainerError):
        parse_wav_rf64(memoryview(bytearray(4)))


def test_hostile_wav_rf64_bwf_rejections() -> None:
    for bad_buf in (
        b"",
        b"RIFF\x04\x00\x00\x00WAVE",
        b"NOPE\x04\x00\x00\x00WAVE",
        b"RIFF\x04\x00\x00\x00XXXX",
        b"RIFF\xff\x00\x00\x00WAVEfmt ",
    ):
        with raises(ContainerError):
            parse_wav_rf64(bad_buf)

    valid_wav = bytearray(
        encode_wav_rf64(
            WavFile(
                variant=RiffVariant.RIFF,
                sample_format=WavSampleFormat.PCM16,
                sample_rate_hz=48_000,
                samples=_minimal_samples(),
            )
        )
    )
    # Duplicate fmt
    dup_fmt = bytearray(valid_wav) + valid_wav[12:36]
    struct.pack_into("<I", dup_fmt, 4, len(dup_fmt) - 8)
    with raises(ContainerError) as e1:
        parse_wav_rf64(dup_fmt)
    assert e1.value.kind == "DuplicateChunk"  # type: ignore[union-attr]

    # Duplicate data
    dup_data = bytearray(valid_wav) + valid_wav[36:]
    struct.pack_into("<I", dup_data, 4, len(dup_data) - 8)
    with raises(ContainerError) as e2:
        parse_wav_rf64(dup_data)
    assert e2.value.kind == "DuplicateChunk"  # type: ignore[union-attr]

    # Invalid block_align
    bad_align = bytearray(valid_wav)
    struct.pack_into("<H", bad_align, 32, 99)
    with raises(ContainerError):
        parse_wav_rf64(bad_align)

    # OOB chunk size
    oob_data = bytearray(valid_wav)
    struct.pack_into("<I", oob_data, 40, 0x1000_0000)
    with raises(ContainerError) as e3:
        parse_wav_rf64(oob_data)
    assert e3.value.kind == "OutOfBounds"  # type: ignore[union-attr]

    # RF64 without ds64 first chunk
    bad_rf64 = bytearray(valid_wav)
    bad_rf64[0:4] = b"RF64"
    with raises(ContainerError):
        parse_wav_rf64(bad_rf64)

    # Non-finite float inside WAV bytes
    f32_wav = bytearray(
        encode_wav_rf64(
            WavFile(
                RiffVariant.RIFF,
                WavSampleFormat.IEEE_FLOAT32,
                48_000,
                AudioSamples.float32([[0.5]]),
            )
        )
    )
    struct.pack_into("<f", f32_wav, len(f32_wav) - 4, math.inf)
    with raises(ContainerError):
        parse_wav_rf64(f32_wav)

    # Overlong bext field
    with raises(ContainerError):
        encode_wav_rf64(
            WavFile(
                RiffVariant.RIFF,
                WavSampleFormat.PCM16,
                48_000,
                _minimal_samples(),
                bext=BextMetadata(originator="x" * 33),
            )
        )


def test_hostile_aiff_and_80bit_extended_float_rejections() -> None:
    hostile_ext80 = [
        bytes([0xC0, 0x0E, 0xAC, 0x44, 0, 0, 0, 0, 0, 0]),  # -44100
        bytes([0x7F, 0xFF, 0xC0, 0, 0, 0, 0, 0, 0, 0]),  # NaN
        bytes([0x7F, 0xFF, 0x80, 0, 0, 0, 0, 0, 0, 0]),  # +Inf
        bytes([0xFF, 0xFF, 0x80, 0, 0, 0, 0, 0, 0, 0]),  # -Inf
        bytes([0x00, 0x00, 0x00, 0, 0, 0, 0, 0, 0, 0]),  # +0.0
        bytes([0x80, 0x00, 0x00, 0, 0, 0, 0, 0, 0, 0]),  # -0.0
        bytes([0x00, 0x00, 0x40, 0, 0, 0, 0, 0, 0, 0]),  # subnormal
        bytes([0x40, 0x0E, 0x20, 0, 0, 0, 0, 0, 0, 0]),  # unnormalized mantissa
        bytes([0x40, 0x4F, 0x80, 0, 0, 0, 0, 0, 0, 0]),  # huge exponent
        bytes([0x40, 0x0A, 0xFA, 0x00, 0, 0, 0, 0, 0, 0]),  # 4000 Hz
        bytes([0x40, 0x0E, 0xAC, 0x44, 0, 0, 0, 0, 0, 1]),  # fractional
    ]
    for b in hostile_ext80:
        with raises(ContainerError):
            decode_extended_80(b)
    with raises(ContainerError):
        encode_extended_80(7_999)
    with raises(ContainerError):
        encode_extended_80(384_001)
    with raises(ContainerError):
        decode_extended_80(b"short")

    valid_aiff = encode_aiff(
        AiffFile(AiffVariant.AIFF, AiffCompression.NONE, 48_000, _minimal_samples())
    )
    with raises(ContainerError):
        parse_aiff(valid_aiff[:-1])
    bad_magic = bytearray(valid_aiff)
    bad_magic[8:12] = b"WAVE"
    with raises(ContainerError) as e:
        parse_aiff(bad_magic)
    assert e.value.kind == "InvalidMagic"  # type: ignore[union-attr]

    with raises(ContainerError):
        AiffMarker(id=1, position=0, name="a" * 256)
    with raises(ContainerError):
        encode_aiff(
            AiffFile(AiffVariant.AIFF, AiffCompression.SOWT, 48_000, _minimal_samples())
        )


def test_hostile_au_snd_rejections() -> None:
    valid_au = bytearray(
        encode_au(AuFile(48_000, AuEncoding.PCM_S16, "test", _minimal_samples()))
    )
    with raises(ContainerError):
        parse_au(valid_au[:10])

    bad_off = bytearray(valid_au)
    struct.pack_into(">I", bad_off, 4, 20)
    with raises(ContainerError):
        parse_au(bad_off)

    bad_enc = bytearray(valid_au)
    struct.pack_into(">I", bad_enc, 12, 99)
    with raises(ContainerError) as e1:
        parse_au(bad_enc)
    assert e1.value.kind == "UnsupportedFormat"  # type: ignore[union-attr]

    bad_sz = bytearray(valid_au)
    struct.pack_into(">I", bad_sz, 8, 0x0010_0000)
    with raises(ContainerError) as e2:
        parse_au(bad_sz)
    assert e2.value.kind == "OutOfBounds"  # type: ignore[union-attr]

    bad_ann = bytearray(valid_au)
    bad_ann[25] = 0x07
    with raises(ContainerError) as e3:
        parse_au(bad_ann)
    assert e3.value.kind == "InvalidText"  # type: ignore[union-attr]

    with raises(ContainerError):
        ulaw_to_linear(256)
    with raises(ContainerError):
        alaw_to_linear(-1)
    with raises(ContainerError):
        linear_to_ulaw(40_000)
    with raises(ContainerError):
        linear_to_alaw(-40_000)


def test_hostile_flac_subset_rejections() -> None:
    valid_flac = bytearray(encode_flac(48_000, _minimal_samples()))
    for cut in range(1, len(valid_flac)):
        with raises(ContainerError):
            parse_flac(valid_flac[:cut])

    bad_crc8 = bytearray(valid_flac)
    bad_crc8[48] ^= 0x01
    with raises(ContainerError) as e1:
        parse_flac(bad_crc8)
    assert e1.value.crc_kind == "CRC-8"  # type: ignore[union-attr]

    bad_crc16 = bytearray(valid_flac)
    bad_crc16[-1] ^= 0xFF
    with raises(ContainerError) as e2:
        parse_flac(bad_crc16)
    assert e2.value.crc_kind == "CRC-16"  # type: ignore[union-attr]

    bad_md5 = bytearray(valid_flac)
    bad_md5[26] ^= 0x55
    with raises(ContainerError) as e3:
        parse_flac(bad_md5)
    assert e3.value.crc_kind == "MD5"  # type: ignore[union-attr]

    # Adversarial FLAC frame with LPC order 12 > block_size 4
    stream = bytearray(b"fLaC")
    stream.append(0x80)
    stream.extend(struct.pack(">I", 34)[1:4])
    stream.extend(struct.pack(">HH", 16, 16))
    stream.extend(b"\x00" * 6)
    packed = (48_000 << 44) | (15 << 36) | 4
    stream.extend(struct.pack(">Q", packed))
    stream.extend(b"\x00" * 16)

    frame = bytearray((0xFF, 0xF8, (6 << 4) | 10, 4 << 1, 0x00, 3))
    frame.append(flac_crc8(frame))
    bw = BitWriter()
    bw.write_bits(0, 1)
    bw.write_bits(32 + 11, 6)  # LPC order 12 > block_size 4
    bw.write_bits(0, 1)
    frame.extend(bw.into_bytes())
    frame.extend(struct.pack(">H", flac_crc16(frame)))
    with raises(ContainerError):
        parse_flac(bytes(stream + frame))

    # Non-zero frame padding bit check
    br = BitReader(b"\x01")
    assert br.read_bits(7) == 0
    with raises(ContainerError):
        br.align_to_byte_zero_pad()

    # Bounded unary zeros (CWE-835)
    br_zeros = BitReader(b"\x00" * 10)
    with raises(ContainerError):
        br_zeros.read_unary_zeros(16)


def test_hostile_labels_and_warrant_bounds() -> None:
    for bad_txt in (
        "1.0\t0.5\tbackwards",
        "nan\t1.0\tnan",
        "inf\t1.0\tinf",
        "0.0\t1.0",
        "0.0\t1.0\textra\tcol",
        "0.0\t1.0\tbad\x00nul",
        "0.0\t1.0\tbad\x07ctrl",
        "1_0.0\t20.0\tunderscore",
    ):
        with raises(ContainerError):
            parse_audacity_labels(bad_txt)

    with raises(ContainerError):
        AudioLabel(-0.1, 1.0, "neg")
    with raises(ContainerError):
        parse_audacity_labels_bytes(b"\xff\xfe")
    with raises(ContainerError):
        format_audacity_labels([AudioLabel(0.0, 1.0, "x")] * (MAX_LABELS + 1))

    with raises(ContainerError):
        validate_container_bytes(0)
    with raises(ContainerError):
        validate_container_bytes(MAX_CONTAINER_BYTES + 1)
    with raises(ContainerError):
        validate_chunk_budget(MAX_CHUNKS, 1)
    with raises(ContainerError):
        validate_chunk_budget(U64_MAX, 1)
    with raises(ContainerError):
        validate_audio_frame_bytes(MAX_FRAMES, MAX_CHANNELS, 8)
    with raises(ContainerError):
        validate_flac_block_bounds(MAX_FLAC_BLOCK_SIZE + 1, 0)
    with raises(ContainerError):
        validate_flac_block_bounds(64, MAX_FLAC_LPC_ORDER + 1)
    with raises(ContainerError):
        validate_flac_rice_partition(1000, 2, 4)
    with raises(ContainerError):
        validate_au_header_bounds(20, 100, 512)
    with raises(ContainerError):
        validate_label_count(MAX_LABELS, 1)
    with raises(ContainerError):
        checked_riff_chunk_end(12, 100, 64)
    with raises(ContainerError):
        WorkBudget(-1)
    with raises(ContainerError):
        WorkBudget(MAX_WORK_BUDGET + 1)
    with raises(ContainerError):
        WorkBudget(10).charge(-1)
    with raises(ContainerError):
        WorkBudget(10).charge(True)  # type: ignore[arg-type]
    assert MAX_TEXT_BYTES == 4_096

    # Additional hostile error paths across error, labels, warrant_ops, wav, aiff, flac
    with raises(ContainerError):
        AudioSamples("bad", 16, [[1]])  # type: ignore[arg-type]
    with raises(ContainerError):
        AudioSamples.int_pcm(17, [[1]])
    with raises(ContainerError):
        AudioSamples.int_pcm(16, [[1, 2], [1]])
    with raises(ContainerError):
        AudioSamples.int_pcm(16, [[40_000]])
    with raises(ContainerError):
        AudioSamples.from_pcm16_interleaved(2, [1, 2, 3])
    with raises(ContainerError):
        parse_audacity_labels(123)  # type: ignore[arg-type]
    with raises(ContainerError):
        parse_audacity_labels("0.0\t1.0\ta\n\n")
    with raises(ContainerError):
        parse_audacity_labels("0.0\t1.0\t" + ("x" * 5_000))
    with raises(ContainerError):
        parse_audacity_labels("0.0\t1.0")
    with raises(ContainerError):
        format_audacity_labels(["bad"])  # type: ignore[list-item]
    with raises(ContainerError):
        validate_chunk_budget(0, -1)
    with raises(ContainerError):
        validate_audio_frame_bytes(10, 0, 2)
    with raises(ContainerError):
        validate_audio_frame_bytes(10, MAX_CHANNELS + 1, 2)
    with raises(ContainerError):
        validate_audio_frame_bytes(10, 2, 5)
    with raises(ContainerError):
        validate_au_header_bounds(24, 100, MAX_CONTAINER_BYTES + 1)
    with raises(ContainerError):
        validate_au_header_bounds(100, 10, 50)
    with raises(ContainerError):
        checked_riff_chunk_end(12, 10, MAX_CONTAINER_BYTES + 1)
    with raises(ContainerError):
        checked_riff_chunk_end(100, 10, 50)
    with raises(ContainerError):
        checked_riff_chunk_end(48, 10, 50)
    with raises(ContainerError):
        BitReader(b"\x00").read_bits(57)
    with raises(ContainerError):
        BitReader(b"\x00").read_signed_bits(0)
    with raises(ContainerError):
        BitWriter().write_bits(0, 57)
    with raises(ContainerError):
        BitWriter().write_signed_bits(0, 0)
    with raises(ContainerError):
        BitWriter().write_unary_zeros(-1)

    # Extra WAV/AIFF/FLAC malformed headers
    bad_ext = (
        b"RIFF\x34\x00\x00\x00WAVEfmt "
        + struct.pack("<I", 40)
        + struct.pack("<HHIIHHHH", 0xFFFE, 1, 48_000, 96_000, 2, 16, 10, 16)
        + struct.pack("<I", 4)
        + b"\x00" * 16
    )
    with raises(ContainerError):
        parse_wav_rf64(bad_ext)
    bad_guid = bytearray(bad_ext)
    struct.pack_into("<H", bad_guid, 36, 22)
    with raises(ContainerError):
        parse_wav_rf64(bad_guid)
    # Missing data chunk in WAV
    min_fmt = struct.pack("<HHIIHH", 1, 1, 48_000, 96_000, 2, 16)
    no_data_wav = b"RIFF\x1c\x00\x00\x00WAVEfmt " + struct.pack("<I", 16) + min_fmt
    with raises(ContainerError):
        parse_wav_rf64(no_data_wav)
    # Missing fmt chunk in WAV
    no_fmt_wav = b"RIFF\x0e\x00\x00\x00WAVEdata\x02\x00\x00\x00\x00\x00"
    with raises(ContainerError):
        parse_wav_rf64(no_fmt_wav)
    # Misaligned data chunk
    misaligned = (
        b"RIFF\x28\x00\x00\x00WAVEfmt "
        + struct.pack("<I", 16)
        + min_fmt
        + b"data\x03\x00\x00\x00\x00\x00\x00\x00"
    )
    with raises(ContainerError):
        parse_wav_rf64(misaligned)
    # AIFF error branches
    with raises(ContainerError):
        parse_aiff(b"FORM\x00\x00\x00\x02AIFF")
    with raises(ContainerError):
        parse_aiff(b"FORM\x00\x00\x00\x04AIFF")  # missing COMM
    # COMM with negative channels
    bad_comm = (
        b"COMM"
        + struct.pack(">IhIh", 18, -1, 1, 16)
        + encode_extended_80(48_000)
    )
    with raises(ContainerError):
        parse_aiff(b"FORM" + struct.pack(">I", 4 + len(bad_comm)) + b"AIFF" + bad_comm)
    # FLAC error branches
    with raises(ContainerError):
        parse_flac(b"NOPE" + b"\x00" * 40)
    with raises(ContainerError):
        parse_flac(b"fLaC\x81\x00\x00\x22" + b"\x00" * 34)
    with raises(ContainerError):
        parse_flac(b"fLaC\xff\x00\x00\x22" + b"\x00" * 34)
    # Invalid STREAMINFO block_size < 16
    bad_si = bytearray(b"fLaC\x80\x00\x00\x22") + bytearray(34)
    struct.pack_into(">HH", bad_si, 8, 4, 4)
    with raises(ContainerError):
        parse_flac(bytes(bad_si))
    # Invalid STREAMINFO bps=32 (unsupported)
    bad_si2 = bytearray(encode_flac(48_000, _minimal_samples())[:42])
    struct.pack_into(">Q", bad_si2, 18, (48_000 << 44) | (31 << 36) | 4)
    with raises(ContainerError):
        parse_flac(bytes(bad_si2))
    # Overlong UTF-8 frame number
    from audio_containers.flac import _read_utf8_u64

    with raises(ContainerError):
        _read_utf8_u64(BitReader(b"\xc0\x80"))
    with raises(ContainerError):
        _read_utf8_u64(BitReader(b"\xff"))
    with raises(ContainerError):
        _read_utf8_u64(BitReader(b"\xc2\x00"))
    # Encode FLAC errors
    with raises(ContainerError):
        encode_flac(48_000, AudioSamples.float32([[0.0]]))
    with raises(ContainerError):
        encode_flac(48_000, AudioSamples.int_pcm(32, [[0]]))
    with raises(ContainerError):
        encode_flac(48_000, AudioSamples.int_pcm(16, [[0]] * 9))


def test_hostile_deep_codec_branches() -> None:
    from audio_containers.error import (
        decode_nul_trimmed_text,
        validate_clean_text,
        validate_u64,
    )
    from audio_containers.wav_rf64 import Ds64ChunkEntry

    # error.py & warrant_ops.py branches
    with raises(ContainerError):
        validate_u64("x", -1)
    with raises(ContainerError):
        validate_u64("x", U64_MAX + 1)
    with raises(ContainerError):
        validate_clean_text("ctx", 123)
    with raises(ContainerError):
        validate_clean_text("ctx", "bad\x01")
    with raises(ContainerError):
        decode_nul_trimmed_text("ctx", b"a\x00b")
    with raises(ContainerError):
        decode_nul_trimmed_text("ctx", b"\xff\xfe")
    with raises(ContainerError):
        decode_nul_trimmed_text("ctx", b"bad\x07")
    with raises(ContainerError):
        decode_nul_trimmed_text("ctx", b"x" * (MAX_TEXT_BYTES + 1))
    with raises(ContainerError):
        AudioSamples("float32", 64, [[0.0]])
    with raises(ContainerError):
        AudioSamples.float32([[0.0], [0.0, 0.0]])
    with raises(ContainerError):
        AudioSamples.float64([[math.nan]])

    # warrant_ops U64 overflow branches
    with raises(ContainerError):
        validate_audio_frame_bytes(MAX_FRAMES + 1, 1, 2)
    with raises(ContainerError):
        validate_label_count(U64_MAX, 1)
    with raises(ContainerError):
        validate_au_header_bounds(U64_MAX, 10, 100)
    with raises(ContainerError):
        validate_au_header_bounds(24, U64_MAX, 100)
    with raises(ContainerError):
        checked_riff_chunk_end(U64_MAX, 10, 100)
    with raises(ContainerError):
        checked_riff_chunk_end(12, U64_MAX, 100)

    # AIFF deep branches
    with raises(ContainerError):
        AiffMarker(id=70_000, position=0, name="x")
    with raises(ContainerError):
        AiffMarker(id=1, position=-1, name="x")
    with raises(ContainerError):
        encode_aiff("bad")  # type: ignore[arg-type]
    with raises(ContainerError):
        encode_aiff(
            AiffFile(
                AiffVariant.AIFC,
                AiffCompression.FL32,
                48_000,
                AudioSamples.int_pcm(16, [[0]]),
            )
        )
    with raises(ContainerError):
        encode_aiff(
            AiffFile(
                AiffVariant.AIFF,
                AiffCompression.NONE,
                48_000,
                AudioSamples.int_pcm(12, [[0]]),
            )
        )
    # AIFF duplicate COMM & bad SSND offset
    comm_ok = (
        b"COMM"
        + struct.pack(">IhIh", 18, 1, 1, 16)
        + encode_extended_80(48_000)
    )
    with raises(ContainerError):
        parse_aiff(
            b"FORM"
            + struct.pack(">I", 4 + len(comm_ok) * 2)
            + b"AIFF"
            + comm_ok
            + comm_ok
        )
    ssnd_oob = b"SSND" + struct.pack(">III", 8, 99, 0)
    with raises(ContainerError):
        parse_aiff(
            b"FORM"
            + struct.pack(">I", 4 + len(comm_ok) + len(ssnd_oob))
            + b"AIFF"
            + comm_ok
            + ssnd_oob
        )
    # AIFF bad AIFC compression & sample_size
    bad_aifc_comm = (
        b"COMM"
        + struct.pack(">IhIh", 22, 1, 1, 16)
        + encode_extended_80(48_000)
        + b"fl32"
    )
    with raises(ContainerError):
        parse_aiff(
            b"FORM"
            + struct.pack(">I", 4 + len(bad_aifc_comm))
            + b"AIFC"
            + bad_aifc_comm
        )
    # AIFF bad MARK truncated
    bad_mark = b"MARK" + struct.pack(">IH", 2, 5)
    with raises(ContainerError):
        parse_aiff(
            b"FORM"
            + struct.pack(">I", 4 + len(comm_ok) + len(bad_mark))
            + b"AIFF"
            + comm_ok
            + bad_mark
        )

    # WAV / RF64 deep branches
    with raises(ContainerError):
        Ds64ChunkEntry(b"bad", 0)
    with raises(ContainerError):
        BextMetadata(umid=b"short")
    with raises(ContainerError):
        BextMetadata(loudness_value=40_000)
    with raises(ContainerError):
        encode_wav_rf64("bad")  # type: ignore[arg-type]
    with raises(ContainerError):
        encode_wav_rf64(
            WavFile(
                RiffVariant.RIFF,
                WavSampleFormat.PCM16,
                48_000,
                AudioSamples.float32([[0.0]]),
            )
        )
    # Bad byte_rate in WAV fmt
    bad_br = struct.pack("<HHIIHH", 1, 1, 48_000, 12345, 2, 16)
    fmt_chunk = b"WAVEfmt " + struct.pack("<I", 16) + bad_br
    with raises(ContainerError):
        parse_wav_rf64(b"RIFF" + struct.pack("<I", 4 + len(fmt_chunk)) + fmt_chunk)
    # Bad ds64 length & RF64 bad header sentinel
    with raises(ContainerError):
        parse_wav_rf64(
            b"RF64\x10\x00\x00\x00WAVEds64\x04\x00\x00\x00\x00\x00\x00\x00"
        )
    bad_ds64 = b"ds64" + struct.pack("<I", 20) + b"\x00" * 20
    with raises(ContainerError):
        parse_wav_rf64(b"RF64\xff\xff\xff\xffWAVE" + bad_ds64)
    # Bad bext truncated, cue truncated, LIST truncated
    bad_bext = b"bext" + struct.pack("<I", 10) + b"\x00" * 10
    with raises(ContainerError):
        parse_wav_rf64(
            b"RIFF" + struct.pack("<I", 4 + len(bad_bext)) + b"WAVE" + bad_bext
        )
    bad_cue = b"cue " + struct.pack("<II", 8, 2) + b"\x00" * 4
    with raises(ContainerError):
        parse_wav_rf64(
            b"RIFF" + struct.pack("<I", 4 + len(bad_cue)) + b"WAVE" + bad_cue
        )
    bad_list = b"LIST" + struct.pack("<I", 2) + b"IN"
    with raises(ContainerError):
        parse_wav_rf64(
            b"RIFF" + struct.pack("<I", 4 + len(bad_list)) + b"WAVE" + bad_list
        )

    # FLAC deep branches: frame header errors, subframe pad bit, wasted bits >= bps
    valid_flac = bytearray(encode_flac(48_000, _minimal_samples()))
    # Bad frame sync
    bad_sync = bytearray(valid_flac)
    bad_sync[42] = 0x00
    with raises(ContainerError):
        parse_flac(bytes(bad_sync))
    # Bad frame sr != streaminfo sr (change sr_code to 9 = 44100)
    bad_sr = bytearray(valid_flac)
    bad_sr[44] = (bad_sr[44] & 0xF0) | 9
    bad_sr[48] = flac_crc8(bad_sr[42:48])
    with raises(ContainerError):
        parse_flac(bytes(bad_sr))
    # Bad frame bps code 3 (reserved)
    bad_bps = bytearray(valid_flac)
    bad_bps[45] = (bad_bps[45] & 0xF1) | (3 << 1)
    bad_bps[48] = flac_crc8(bad_bps[42:48])
    with raises(ContainerError):
        parse_flac(bytes(bad_bps))
    # Bad bs_code 0 (reserved)
    bad_bs = bytearray(valid_flac)
    bad_bs[44] = bad_bs[44] & 0x0F
    bad_bs[48] = flac_crc8(bad_bs[42:48])
    with raises(ContainerError):
        parse_flac(bytes(bad_bs))
    # Total samples mismatch in STREAMINFO
    bad_tot = bytearray(valid_flac)
    struct.pack_into(">Q", bad_tot, 18, (48_000 << 44) | (15 << 36) | 99)
    with raises(ContainerError):
        parse_flac(bytes(bad_tot))

    # Subframe errors: non-zero pad bit, wasted_bits >= bps, reserved subframe type,
    # LPC bad qlp_prec / qlp_shift, and reserved residual coding_method
    for sub_bits in (
        [(1, 1)],  # non-zero pad bit
        [(0, 1), (0, 6), (1, 1), (0, 15), (1, 1)],  # wasted_bits=16 >= 16
        [(0, 1), (2, 6), (0, 1)],  # reserved subframe type 2
        [
            (0, 1),
            (32, 6),
            (0, 1),
            (0, 16),
            (15, 4),  # invalid qlp_prec=15
        ],
        [
            (0, 1),
            (32, 6),
            (0, 1),
            (0, 16),
            (3, 4),
            (-1, 5),  # negative qlp_shift
        ],
        [(0, 1), (8, 6), (0, 1), (2, 2)],  # reserved residual coding method 2
    ):
        hdr = bytearray((0xFF, 0xF8, (6 << 4) | 10, 4 << 1, 0x00, 3))
        hdr.append(flac_crc8(hdr))
        bw = BitWriter()
        for val, width in sub_bits:
            if val < 0:
                bw.write_signed_bits(val, width)
            else:
                bw.write_bits(val, width)
        frm = bytes(hdr) + bw.into_bytes()
        frm = frm + struct.pack(">H", flac_crc16(frm))
        stream = bytearray(valid_flac[:42])
        struct.pack_into(">Q", stream, 18, (48_000 << 44) | (15 << 36) | 4)
        stream[26:42] = b"\x00" * 16
        with raises(ContainerError):
            parse_flac(bytes(stream) + frm)

    # AIFF: bad AIFC sowt/fl64/unknown compression, missing SSND with >0 frames
    for c_tag, bits in ((b"sowt", 12), (b"fl64", 32), (b"XXXX", 16)):
        c_body = (
            b"COMM"
            + struct.pack(">IhIh", 22, 1, 1, bits)
            + encode_extended_80(48_000)
            + c_tag
        )
        with raises(ContainerError):
            parse_aiff(
                b"FORM" + struct.pack(">I", 4 + len(c_body)) + b"AIFC" + c_body
            )
    c_nonzero = (
        b"COMM"
        + struct.pack(">IhIh", 18, 1, 4, 16)
        + encode_extended_80(48_000)
    )
    with raises(ContainerError):
        parse_aiff(
            b"FORM"
            + struct.pack(">I", 4 + len(c_nonzero))
            + b"AIFF"
            + c_nonzero
        )

    # WAV: duplicate bext/cue/ds64, 0xFFFF_FFFF in RIFF, ds64 mismatch
    raw_rf64 = bytearray(
        encode_wav_rf64(
            WavFile(
                RiffVariant.RF64,
                WavSampleFormat.PCM16,
                48_000,
                _minimal_samples(),
            )
        )
    )
    bad_ds64_sz = bytearray(raw_rf64)
    struct.pack_into("<Q", bad_ds64_sz, 28, 999)  # data_size_64 mismatch
    with raises(ContainerError):
        parse_wav_rf64(bytes(bad_ds64_sz))
    bad_ds64_cnt = bytearray(raw_rf64)
    struct.pack_into("<Q", bad_ds64_cnt, 36, 999)  # sample_count_64 mismatch
    with raises(ContainerError):
        parse_wav_rf64(bytes(bad_ds64_cnt))

    # RF64 with ds64 table entry for JUNK chunk (0xFFFF_FFFF) & missing entry
    junk_chunk = b"JUNK\xff\xff\xff\xff\x01\x02\x03\x04"
    fmt_chunk = struct.pack("<HHIIHH", 1, 1, 48_000, 96_000, 2, 16)
    data_chunk = b"\x00\x00\x01\x00"
    body_j = (
        b"WAVE"
        + b"ds64"
        + struct.pack("<I", 40)
        + struct.pack("<QQQI", 0, 4, 2, 1)
        + b"JUNK"
        + struct.pack("<Q", 4)
        + junk_chunk
        + b"fmt "
        + struct.pack("<I", 16)
        + fmt_chunk
        + b"data"
        + struct.pack("<I", 4)
        + data_chunk
    )
    body_j = bytearray(body_j)
    struct.pack_into("<Q", body_j, 12, len(body_j))
    rf64_j = b"RF64\xff\xff\xff\xff" + bytes(body_j)
    assert parse_wav_rf64(rf64_j).samples == AudioSamples.int_pcm(16, [[0, 1]])

    # Missing JUNK entry in ds64 table
    bad_j = bytearray(rf64_j)
    bad_j[40:44] = b"XXXX"
    with raises(ContainerError):
        parse_wav_rf64(bytes(bad_j))

    # 0xFFFF_FFFF chunk sentinel inside plain RIFF rejected
    riff_sentinel = b"RIFF\x18\x00\x00\x00WAVEfmt \xff\xff\xff\xff" + b"\x00" * 8
    with raises(ContainerError):
        parse_wav_rf64(riff_sentinel)

    # AIFF: truncated SSND, duplicate SSND/MARK/NAME/AUTH
    ssnd_short = b"SSND" + struct.pack(">I", 4) + b"\x00" * 4
    with raises(ContainerError):
        parse_aiff(
            b"FORM"
            + struct.pack(">I", 4 + len(c_nonzero) + len(ssnd_short))
            + b"AIFF"
            + c_nonzero
            + ssnd_short
        )
    valid_aiff_full = encode_aiff(
        AiffFile(
            AiffVariant.AIFF,
            AiffCompression.NONE,
            48_000,
            _minimal_samples(),
            name="N",
            author="A",
            markers=[AiffMarker(1, 0, "M")],
        )
    )
    # Duplicate NAME chunk
    dup_name = (
        bytearray(valid_aiff_full)
        + b"NAME"
        + struct.pack(">I", 2)
        + b"hi"
    )
    struct.pack_into(">I", dup_name, 4, len(dup_name) - 8)
    with raises(ContainerError):
        parse_aiff(bytes(dup_name))

    # Duplicate AUTH, MARK, SSND in AIFF
    for extra in (
        b"AUTH" + struct.pack(">I", 2) + b"hi",
        b"MARK" + struct.pack(">IH", 2, 0),
        b"SSND" + struct.pack(">III", 8, 0, 0),
    ):
        dup_aiff = bytearray(valid_aiff_full) + extra
        struct.pack_into(">I", dup_aiff, 4, len(dup_aiff) - 8)
        with raises(ContainerError):
            parse_aiff(bytes(dup_aiff))

    # AIFF MARK invalid UTF-8 & truncated marker entry & truncated NAME
    bad_utf8_mark = b"MARK" + struct.pack(">IHHIB", 10, 1, 1, 0, 2) + b"\xff\xfe"
    with raises(ContainerError):
        parse_aiff(
            b"FORM"
            + struct.pack(">I", 4 + len(comm_ok) + len(bad_utf8_mark))
            + b"AIFF"
            + comm_ok
            + bad_utf8_mark
        )
    bad_name_utf8 = b"NAME" + struct.pack(">I", 2) + b"\xff\xfe"
    with raises(ContainerError):
        parse_aiff(
            b"FORM"
            + struct.pack(">I", 4 + len(comm_ok) + len(bad_name_utf8))
            + b"AIFF"
            + comm_ok
            + bad_name_utf8
        )

    # WAV: duplicate bext, cue, ds64; invalid info_tags / cues / bext element types
    valid_full_wav = bytearray(
        encode_wav_rf64(
            WavFile(
                RiffVariant.RF64,
                WavSampleFormat.PCM16,
                48_000,
                _minimal_samples(),
                bext=BextMetadata(description="d"),
                cues=[CuePoint(1, 0, label="L", note="N")],
                info_tags=[InfoTag(b"INAM", "T")],
            )
        )
    )
    assert parse_wav_rf64(bytes(valid_full_wav)).cues[0].note == "N"
    with raises(ContainerError):
        encode_wav_rf64(
            WavFile(
                RiffVariant.RIFF,
                WavSampleFormat.PCM16,
                48_000,
                _minimal_samples(),
                bext="bad",  # type: ignore[arg-type]
            )
        )
    with raises(ContainerError):
        encode_wav_rf64(
            WavFile(
                RiffVariant.RIFF,
                WavSampleFormat.PCM16,
                48_000,
                _minimal_samples(),
                cues=["bad"],  # type: ignore[list-item]
            )
        )
    with raises(ContainerError):
        encode_wav_rf64(
            WavFile(
                RiffVariant.RIFF,
                WavSampleFormat.PCM16,
                48_000,
                _minimal_samples(),
                info_tags=["bad"],  # type: ignore[list-item]
            )
        )

    # FLAC: frame_ch != channels, frame_bps != bps, header reserved bits != 0,
    # variable block size mismatch, invalid metadata block truncated
    valid_flac = bytearray(encode_flac(48_000, _minimal_samples()))
    bad_ch = bytearray(valid_flac)
    bad_ch[45] = (bad_ch[45] & 0x0F) | (1 << 4)  # 2 channels != 1
    bad_ch[48] = flac_crc8(bad_ch[42:48])
    with raises(ContainerError):
        parse_flac(bytes(bad_ch))
    bad_res0 = bytearray(valid_flac)
    bad_res0[43] = bad_res0[43] | 0x02  # reserved bit 1
    with raises(ContainerError):
        parse_flac(bytes(bad_res0))
    bad_res1 = bytearray(valid_flac)
    bad_res1[45] = bad_res1[45] | 0x01  # trailing reserved bit 1
    with raises(ContainerError):
        parse_flac(bytes(bad_res1))
    bad_bs_max = bytearray(valid_flac)
    bad_bs_max[47] = 200  # block_size 201 > STREAMINFO max_block_size 16
    bad_bs_max[48] = flac_crc8(bad_bs_max[42:48])
    with raises(ContainerError):
        parse_flac(bytes(bad_bs_max))
    bad_sr15 = bytearray(valid_flac)
    bad_sr15[44] = (bad_sr15[44] & 0xF0) | 15
    bad_sr15[48] = flac_crc8(bad_sr15[42:48])
    with raises(ContainerError):
        parse_flac(bytes(bad_sr15))

    # FLAC: sr_code=0, PADDING metadata block + frame_bps mismatch
    s_hi = AudioSamples.int_pcm(16, [[1, -1] * 16])
    raw_hi_sr = encode_flac(96_001, s_hi)
    assert parse_flac(raw_hi_sr).stream_info.sample_rate_hz == 96_001

    # PADDING block before/after STREAMINFO + duplicate STREAMINFO
    si_block = bytearray(valid_flac[4:42])
    si_block[0] = 0x00  # not last
    pad_block = b"\x81\x00\x00\x02\x00\x00"  # last, PADDING (type 1), len 2
    with_pad = b"fLaC" + bytes(si_block) + pad_block + valid_flac[42:]
    assert parse_flac(with_pad).samples == _minimal_samples()
    dup_si = b"fLaC" + bytes(si_block) + b"\x80" + bytes(si_block[1:])
    with raises(ContainerError):
        parse_flac(dup_si)
    # frame_bps != stream_bps (code 1 = 8-bit on 16-bit stream)
    bad_fbps = bytearray(valid_flac)
    bad_fbps[45] = (bad_fbps[45] & 0xF1) | (1 << 1)
    bad_fbps[48] = flac_crc8(bad_fbps[42:48])
    with raises(ContainerError):
        parse_flac(bytes(bad_fbps))

    # labels.py deep branches
    with raises(ContainerError):
        AudioLabel(True, 1.0, "bool")  # type: ignore[arg-type]
    with raises(ContainerError):
        AudioLabel(10**400, 1.0, "huge")
    with raises(ContainerError):
        parse_audacity_labels("abc\t1.0\tx")
    with raises(ContainerError):
        parse_audacity_labels("-1.0\t1.0\tx")
    with raises(ContainerError):
        parse_audacity_labels(" 0.0\t1.0\tx")

    # WAV deep branches: LIST/adtl unknown subchunk, duplicate bext/cue, fmt<16, tag=2
    adtl_unk = b"adtl" + b"ltxt" + struct.pack("<I", 4) + b"\x00\x00\x00\x00"
    cue_chunk = (
        b"cue "
        + struct.pack("<II", 28, 1)
        + struct.pack("<II4sIII", 1, 0, b"data", 0, 0, 0)
    )
    fmt_ok = b"fmt " + struct.pack("<IHHIIHH", 16, 1, 1, 48_000, 96_000, 2, 16)
    data_ok = b"data" + struct.pack("<I", 2) + b"\x00\x00"
    wav_adtl = (
        b"WAVE"
        + fmt_ok
        + cue_chunk
        + b"LIST"
        + struct.pack("<I", len(adtl_unk))
        + adtl_unk
        + data_ok
    )
    assert parse_wav_rf64(
        b"RIFF" + struct.pack("<I", len(wav_adtl)) + wav_adtl
    ).samples == AudioSamples.int_pcm(16, [[0]])

    with raises(ContainerError):
        parse_wav_rf64(b"RIFF\x0c\x00\x00\x00WAVEfmt \x04\x00\x00\x00\x01\x00\x01\x00")
    bad_tag = b"fmt " + struct.pack("<IHHIIHH", 16, 2, 1, 48_000, 96_000, 2, 16)
    with raises(ContainerError):
        parse_wav_rf64(
            b"RIFF" + struct.pack("<I", 4 + len(bad_tag)) + b"WAVE" + bad_tag
        )
    # Duplicate bext & cue
    bext_zero = b"bext" + struct.pack("<I", 602) + b"\x00" * 602
    with raises(ContainerError):
        parse_wav_rf64(
            b"RIFF"
            + struct.pack("<I", 4 + len(bext_zero) * 2)
            + b"WAVE"
            + bext_zero
            + bext_zero
        )
    with raises(ContainerError):
        parse_wav_rf64(
            b"RIFF"
            + struct.pack("<I", 4 + len(cue_chunk) * 2)
            + b"WAVE"
            + cue_chunk
            + cue_chunk
        )

    # More AIFF/WAV/FLAC/AU error branches for >=96% coverage
    # AIFF: COMM wrong len (16 instead of 18), sample_size <= 0, unsupported depth
    bad_comm_len = b"COMM" + struct.pack(">I", 16) + b"\x00" * 16
    with raises(ContainerError):
        parse_aiff(
            b"FORM"
            + struct.pack(">I", 4 + len(bad_comm_len))
            + b"AIFF"
            + bad_comm_len
        )
    bad_comm_bits = (
        b"COMM" + struct.pack(">IhIh", 18, 1, 1, 0) + encode_extended_80(48_000)
    )
    with raises(ContainerError):
        parse_aiff(
            b"FORM"
            + struct.pack(">I", 4 + len(bad_comm_bits))
            + b"AIFF"
            + bad_comm_bits
        )
    bad_comm_depth = (
        b"COMM" + struct.pack(">IhIh", 18, 1, 1, 12) + encode_extended_80(48_000)
    )
    with raises(ContainerError):
        parse_aiff(
            b"FORM"
            + struct.pack(">I", 4 + len(bad_comm_depth))
            + b"AIFF"
            + bad_comm_depth
        )
    # AIFF AIFC NONE 12-bit & FL32 wrong sample_size & truncated compression name
    for payload_c in (
        struct.pack(">hIh", 1, 1, 12) + encode_extended_80(48_000) + b"NONE",
        struct.pack(">hIh", 1, 1, 64) + encode_extended_80(48_000) + b"fl32",
        struct.pack(">hIh", 1, 1, 16) + encode_extended_80(48_000) + b"NONE\x20abc",
    ):
        c_chunk = b"COMM" + struct.pack(">I", len(payload_c)) + payload_c
        with raises(ContainerError):
            parse_aiff(
                b"FORM"
                + struct.pack(">I", 4 + len(c_chunk))
                + b"AIFC"
                + c_chunk
            )

    # WAV: duplicate ds64, ds64 table_len mismatch, bext coding_history > MAX_TEXT_BYTES
    ds64_ok = b"ds64" + struct.pack("<IQQQI", 28, 100, 4, 2, 0)
    with raises(ContainerError):
        parse_wav_rf64(b"RF64\xff\xff\xff\xffWAVE" + ds64_ok + ds64_ok)
    ds64_bad_tbl = b"ds64" + struct.pack("<IQQQI", 28, 100, 4, 2, 1)
    with raises(ContainerError):
        parse_wav_rf64(b"RF64\xff\xff\xff\xffWAVE" + ds64_bad_tbl)
    bext_huge = b"bext" + struct.pack("<I", 602 + 4097) + b"\x00" * (602 + 4097)
    with raises(ContainerError):
        parse_wav_rf64(
            b"RIFF" + struct.pack("<I", 4 + len(bext_huge)) + b"WAVE" + bext_huge
        )

    # FLAC: truncated metadata header/payload, bad min_block_size > max_block_size
    with raises(ContainerError):
        parse_flac(b"fLaC\x00\x00\x00\x22" + b"\x00" * 34 + b"\x00\x00")
    with raises(ContainerError):
        parse_flac(b"fLaC\x80\x00\x00\x22" + b"\x00" * 10 + b"\x00" * 24)
    si_bad_ch = bytearray(valid_flac[:42])
    struct.pack_into(">Q", si_bad_ch, 18, (48_000 << 44) | (7 << 41) | (15 << 36) | 4)
    # 8 channels is valid in STREAMINFO, so frame 1-ch mismatches; test min>max instead:
    si_minmax = bytearray(valid_flac[:42])
    struct.pack_into(">HH", si_minmax, 8, 32, 16)
    with raises(ContainerError):
        parse_flac(bytes(si_minmax))
    # STREAMINFO wrong length (33 bytes)
    with raises(ContainerError):
        parse_flac(b"fLaC\x80\x00\x00\x21" + b"\x00" * 33 + b"\x00" * 8)


def test_hostile_splitmix64_fuzz_corpus() -> None:
    rng = _SplitMix64(0xBAD0_F00D_2026_1224)
    for _ in range(256):
        n = 1 + (rng.next_u64() % 128)
        buf = bytearray(n)
        for i in range(n):
            buf[i] = (rng.next_u64() >> 56) & 0xFF
        for parser in (parse_wav_rf64, parse_aiff, parse_au, parse_flac):
            with contextlib.suppress(ContainerError):
                parser(buf)
        with contextlib.suppress(ContainerError):
            parse_audacity_labels_bytes(buf)


def test_hostile_round1_container_security_hardening() -> None:
    """Regression coverage for Round-1 Findings 7, 8, 9, 10, and 11."""
    samples = _minimal_samples()
    wav_ok = encode_wav_rf64(
        WavFile(RiffVariant.RIFF, WavSampleFormat.PCM16, 48_000, samples)
    )
    aiff_ok = encode_aiff(
        AiffFile(AiffVariant.AIFF, AiffCompression.NONE, 48_000, samples)
    )
    au_ok = encode_au(AuFile(48_000, AuEncoding.PCM_S16, "", samples))
    flac_ok = encode_flac(48_000, samples)

    # Finding 7: reject non-WorkBudget budget arguments on all 8 codecs
    wav_obj = WavFile(RiffVariant.RIFF, WavSampleFormat.PCM16, 48_000, samples)
    aiff_obj = AiffFile(AiffVariant.AIFF, AiffCompression.NONE, 48_000, samples)
    au_obj = AuFile(48_000, AuEncoding.PCM_S16, "", samples)
    for bad_fn in (
        lambda: parse_wav_rf64(wav_ok, budget="evil"),  # type: ignore[arg-type]
        lambda: encode_wav_rf64(wav_obj, budget="evil"),  # type: ignore[arg-type]
        lambda: parse_aiff(aiff_ok, budget="evil"),  # type: ignore[arg-type]
        lambda: encode_aiff(aiff_obj, budget="evil"),  # type: ignore[arg-type]
        lambda: parse_au(au_ok, budget="evil"),  # type: ignore[arg-type]
        lambda: encode_au(au_obj, budget="evil"),  # type: ignore[arg-type]
        lambda: parse_flac(flac_ok, budget="evil"),  # type: ignore[arg-type]
        lambda: encode_flac(48_000, samples, budget="evil"),  # type: ignore[arg-type]
    ):
        with raises(ContainerError):
            bad_fn()

    # Finding 8: 20 x LIST/adtl x 250 labl subchunks must hit cumulative limit
    one_labl = b"labl" + struct.pack("<I", 6) + struct.pack("<I", 1) + b"x\x00"
    adtl_payload = b"adtl" + (one_labl * 250)
    list_chunk = b"LIST" + struct.pack("<I", len(adtl_payload)) + adtl_payload
    fmt_chunk = b"fmt " + struct.pack("<IHHIIHH", 16, 1, 1, 48_000, 96_000, 2, 16)
    data_chunk = b"data" + struct.pack("<I", 8) + (b"\x00" * 8)
    bomb_body = b"WAVE" + fmt_chunk + (list_chunk * 20) + data_chunk
    bomb_riff = b"RIFF" + struct.pack("<I", len(bomb_body)) + bomb_body
    with raises(ContainerError) as exc:
        parse_wav_rf64(bomb_riff)
    assert exc.value.kind == "LimitExceeded"

    # Finding 9: 64 MiB "\n" label flood aborts before encoding; 4090-char roundtrips
    huge_nl = "\n" * (MAX_CONTAINER_BYTES + 1)
    with raises(ContainerError) as exc:
        parse_audacity_labels(huge_nl)
    assert exc.value.kind == "LimitExceeded"
    long_lbl = AudioLabel(0.0, 1.0, "a" * 4090)
    rt = parse_audacity_labels(format_audacity_labels([long_lbl]))
    assert rt[0].label == long_lbl.label

    # Finding 10: FLAC order-32 LPC subframe charges WorkBudget proportional to order
    bw = BitWriter()
    bw.write_bits(0x3FFE, 14)
    bw.write_bits(0, 1)  # reserved bit
    bw.write_bits(0, 1)  # fixed block
    bw.write_bits(6, 4)  # 8-bit (block_size - 1) follows
    bw.write_bits(10, 4)  # 48 kHz
    bw.write_bits(0, 4)  # 1 ch
    bw.write_bits(4, 3)  # 16-bit
    bw.write_bits(0, 1)  # sync bit
    bw.write_bits(0, 8)  # UTF-8 frame 0
    bw.write_bits(63, 8)  # block_size = 64
    hdr = bw.into_bytes()
    bw_frame = BitWriter()
    for b in hdr:
        bw_frame.write_bits(b, 8)
    bw_frame.write_bits(flac_crc8(hdr), 8)
    bw_frame.write_bits(0, 1)  # subframe pad 0
    bw_frame.write_bits(63, 6)  # LPC order = 32
    bw_frame.write_bits(0, 1)  # no wasted bits
    for _ in range(32):
        bw_frame.write_signed_bits(0, 16)
    bw_frame.write_bits(0, 4)  # qlp_prec = 1
    bw_frame.write_signed_bits(0, 5)  # qlp_shift = 0
    for _ in range(32):
        bw_frame.write_signed_bits(0, 1)
    bw_frame.write_bits(0, 2)  # Rice
    bw_frame.write_bits(0, 4)  # partition_order = 0
    bw_frame.write_bits(0, 4)  # rice_param = 0
    for _ in range(32):
        bw_frame.write_bits(1, 1)  # quotient 0, rem 0 -> residual 0
    frame_body = bw_frame.into_bytes()
    frame_bytes = frame_body + struct.pack(">H", flac_crc16(frame_body))
    si_body = (
        struct.pack(">HH", 64, 64)
        + b"\x00\x00\x00"
        + b"\x00\x00\x00"
        + struct.pack(">Q", (48_000 << 44) | (0 << 41) | (15 << 36) | 64)
        + (b"\x00" * 16)
    )
    lpc_flac = b"fLaC\x80\x00\x00\x22" + si_body + frame_bytes
    with raises(ContainerError) as exc:
        parse_flac(lpc_flac, budget=WorkBudget(limit=500))
    assert exc.value.kind == "LimitExceeded"
    parsed_lpc = parse_flac(lpc_flac, budget=WorkBudget(limit=2_000))
    assert parsed_lpc.samples.dimensions() == (1, 64)

    # Finding 11: dataclass invariant & BitWriter range validation
    si_ok = StreamInfo(16, 16, 0, 0, 48_000, 1, 16, 4, b"\x00" * 16)
    for bad_ctor in (
        lambda: ContainerSize(True),  # type: ignore[arg-type]
        lambda: ContainerSize(0),
        lambda: ContainerSize(MAX_CONTAINER_BYTES + 1),
        lambda: ChunkCount(MAX_CHUNKS + 1),
        lambda: AudioByteCount(-1),
        lambda: AudioByteCount(MAX_CONTAINER_BYTES + 1),
        lambda: PartitionCount(3),
        lambda: PartitionCount(65_536),
        lambda: LabelCount(MAX_LABELS + 1),
        lambda: AuFile(1, AuEncoding.PCM_S16, "", samples),
        lambda: AuFile(48_000, "bad", "", samples),  # type: ignore[arg-type]
        lambda: AuFile(
            48_000, AuEncoding.PCM_S16, "a" * (MAX_TEXT_BYTES + 1), samples
        ),
        lambda: AuFile(48_000, AuEncoding.PCM_S16, "", "bad"),  # type: ignore[arg-type]
        lambda: AiffFile(
            "bad", AiffCompression.NONE, 48_000, samples  # type: ignore[arg-type]
        ),
        lambda: AiffFile(
            AiffVariant.AIFF, "bad", 48_000, samples  # type: ignore[arg-type]
        ),
        lambda: AiffFile(
            AiffVariant.AIFF,
            AiffCompression.NONE,
            48_000,
            "bad",  # type: ignore[arg-type]
        ),
        lambda: AiffFile(
            AiffVariant.AIFF,
            AiffCompression.NONE,
            48_000,
            samples,
            name="a" * (MAX_TEXT_BYTES + 1),
        ),
        lambda: AiffFile(
            AiffVariant.AIFF,
            AiffCompression.NONE,
            48_000,
            samples,
            markers=["bad"],  # type: ignore[list-item]
        ),
        lambda: Ds64ChunkEntry(b"bad", 0),
        lambda: Ds64Table(-1, 0, 0),
        lambda: Ds64Table(0, 0, 0, entries=("bad",)),  # type: ignore[arg-type]
        lambda: BextMetadata(description="x\x00y"),
        lambda: BextMetadata(description="a" * 257),
        lambda: CuePoint(0, 0, label="bad\x07"),
        lambda: CuePoint(0, 0, note="bad\x07"),
        lambda: WavFile(
            "bad", WavSampleFormat.PCM16, 48_000, samples  # type: ignore[arg-type]
        ),
        lambda: WavFile(
            RiffVariant.RIFF, "bad", 48_000, samples  # type: ignore[arg-type]
        ),
        lambda: WavFile(
            RiffVariant.RIFF, WavSampleFormat.PCM16, 1, samples
        ),
        lambda: WavFile(
            RiffVariant.RIFF, WavSampleFormat.PCM16, 48_000, "bad"  # type: ignore[arg-type]
        ),
        lambda: WavFile(
            RiffVariant.RIFF,
            WavSampleFormat.PCM16,
            48_000,
            samples,
            ds64="bad",  # type: ignore[arg-type]
        ),
        lambda: WavFile(
            RiffVariant.RIFF,
            WavSampleFormat.PCM16,
            48_000,
            samples,
            bext="bad",  # type: ignore[arg-type]
        ),
        lambda: WavFile(
            RiffVariant.RIFF,
            WavSampleFormat.PCM16,
            48_000,
            samples,
            cues=("bad",),  # type: ignore[arg-type]
        ),
        lambda: WavFile(
            RiffVariant.RIFF,
            WavSampleFormat.PCM16,
            48_000,
            samples,
            info_tags=("bad",),  # type: ignore[arg-type]
        ),
        lambda: StreamInfo(32, 16, 0, 0, 48_000, 1, 16, 0, b"\x00" * 16),
        lambda: StreamInfo(
            16, MAX_FLAC_BLOCK_SIZE + 1, 0, 0, 48_000, 1, 16, 0, b"\x00" * 16
        ),
        lambda: StreamInfo(16, 16, -1, 0, 48_000, 1, 16, 0, b"\x00" * 16),
        lambda: StreamInfo(16, 16, 0, 0, 48_000, 9, 16, 0, b"\x00" * 16),
        lambda: StreamInfo(16, 16, 0, 0, 48_000, 1, 22, 0, b"\x00" * 16),
        lambda: StreamInfo(16, 16, 0, 0, 48_000, 1, 16, -1, b"\x00" * 16),
        lambda: StreamInfo(
            16, 16, 0, 0, 48_000, 1, 16, MAX_FRAMES + 1, b"\x00" * 16
        ),
        lambda: StreamInfo(16, 16, 0, 0, 48_000, 1, 16, 0, b"short"),
        lambda: FlacFile("bad", samples),  # type: ignore[arg-type]
        lambda: FlacFile(si_ok, "evil"),  # type: ignore[arg-type]
    ):
        with raises(ContainerError):
            bad_ctor()

    bw_chk = BitWriter()
    for bad_write in (
        lambda: bw_chk.write_bits(1, 0),
        lambda: bw_chk.write_bits(-1, 4),
        lambda: bw_chk.write_bits(16, 4),
        lambda: bw_chk.write_signed_bits(8, 4),
        lambda: bw_chk.write_signed_bits(-9, 4),
    ):
        with raises(ContainerError):
            bad_write()


def register_tests(suite: Suite) -> None:
    """Register all hostile-input tests with the TAP v14 suite."""
    register_module_tests(suite, "hostile", globals())


if __name__ == "__main__":
    s = Suite()
    register_tests(s)
    raise SystemExit(run_main(s))
