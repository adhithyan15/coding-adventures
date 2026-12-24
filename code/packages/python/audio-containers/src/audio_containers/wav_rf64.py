"""WAV / RF64 / Broadcast Wave Format (BWF) parser and encoder (``AUD06``).

Supports:
- Standard ``RIFF`` + ``WAVE`` and 64-bit ``RF64`` + ``WAVE`` (``ds64`` size table)
- ``fmt `` chunk: PCM ``16``/``24``/``32``-bit, IEEE float ``32``/``64``-bit, and
  ``WAVE_FORMAT_EXTENSIBLE`` (``0xFFFE``) with PCM / IEEE-float subformat GUIDs
- ``bext`` Broadcast Wave metadata (EBU Tech 3285)
- ``cue `` cue points paired with ``LIST/adtl/labl`` (and ``note``) labels
- ``LIST/INFO`` metadata tags (``INAM``, ``IART``, ``ICRD``, ``ICMT``, ``ISFT``, etc.)
- ``data`` audio chunk with checked bounds and strict rejection of duplicates,
  truncation, out-of-bounds offsets, and invalid alignment.
"""

from __future__ import annotations

import struct
from collections.abc import Sequence
from dataclasses import dataclass, field
from enum import Enum

from audio_containers.error import (
    MAX_CHUNKS,
    MAX_FRAMES,
    MAX_LABELS,
    MAX_TEXT_BYTES,
    U32_MAX,
    AudioSamples,
    ContainerError,
    WorkBudget,
    checked_alloc_len,
    decode_nul_trimmed_text,
    resolve_work_budget,
    validate_bytes_input,
    validate_channel_count,
    validate_clean_text,
    validate_finite_f32,
    validate_finite_f64,
    validate_int_no_bool,
    validate_sample_rate,
    validate_sequence_bounds,
    validate_u64,
)
from audio_containers.warrant_ops import (
    checked_riff_chunk_end,
    validate_audio_frame_bytes,
    validate_chunk_budget,
    validate_container_bytes,
    validate_label_count,
)

_RIFF_MAGIC: bytes = b"RIFF"
_RF64_MAGIC: bytes = b"RF64"
_WAVE_TYPE: bytes = b"WAVE"
_FORMAT_PCM: int = 1
_FORMAT_IEEE_FLOAT: int = 3
_FORMAT_EXTENSIBLE: int = 0xFFFE
_KSDATAFORMAT_SUBTYPE_PCM: bytes = (
    b"\x01\x00\x00\x00\x00\x00\x10\x00\x80\x00\x00\xAA\x00\x38\x9B\x71"
)
_KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: bytes = (
    b"\x03\x00\x00\x00\x00\x00\x10\x00\x80\x00\x00\xAA\x00\x38\x9B\x71"
)


class RiffVariant(Enum):
    """Container framing variant (``RIFF`` or ``RF64``)."""

    RIFF = "RIFF"
    RF64 = "RF64"


class WavSampleFormat(Enum):
    """Wire sample encoding inside a WAV/RF64 ``data`` chunk."""

    PCM16 = "pcm16"
    PCM24 = "pcm24"
    PCM32 = "pcm32"
    IEEE_FLOAT32 = "ieee_float32"
    IEEE_FLOAT64 = "ieee_float64"

    def bits_per_sample(self) -> int:
        """Bits per sample on disk."""
        if self is WavSampleFormat.PCM16:
            return 16
        if self is WavSampleFormat.PCM24:
            return 24
        if self in (WavSampleFormat.PCM32, WavSampleFormat.IEEE_FLOAT32):
            return 32
        return 64

    def bytes_per_sample(self) -> int:
        """Bytes per sample on disk."""
        return self.bits_per_sample() // 8

    def format_tag(self) -> int:
        """Standard ``wFormatTag`` (1 for PCM, 3 for IEEE float)."""
        if self in (
            WavSampleFormat.PCM16,
            WavSampleFormat.PCM24,
            WavSampleFormat.PCM32,
        ):
            return _FORMAT_PCM
        return _FORMAT_IEEE_FLOAT


def _validate_fourcc(field: str, val: object) -> bytes:
    if not isinstance(val, (bytes, bytearray)):
        raise ContainerError.invalid_parameter(
            field, f"FourCC must be 4 bytes, got {type(val).__name__}"
        )
    b = bytes(val)
    if len(b) != 4:
        raise ContainerError.invalid_parameter(
            field, f"FourCC must be 4 bytes, got {len(b)}"
        )
    return b


@dataclass(frozen=True, slots=True)
class Ds64ChunkEntry:
    """Extra 64-bit chunk size entry inside an RF64 ``ds64`` table."""

    chunk_id: bytes
    chunk_size: int

    def __post_init__(self) -> None:
        cid = _validate_fourcc("chunk_id", self.chunk_id)
        sz = validate_u64("chunk_size", self.chunk_size)
        object.__setattr__(self, "chunk_id", cid)
        object.__setattr__(self, "chunk_size", sz)


@dataclass(frozen=True, slots=True)
class Ds64Table:
    """Parsed RF64 ``ds64`` 64-bit size table."""

    riff_size_64: int
    data_size_64: int
    sample_count_64: int
    entries: tuple[Ds64ChunkEntry, ...] = ()

    def __post_init__(self) -> None:
        validate_u64("riff_size_64", self.riff_size_64)
        validate_u64("data_size_64", self.data_size_64)
        validate_u64("sample_count_64", self.sample_count_64)
        seq = validate_sequence_bounds(self.entries, "entries", MAX_CHUNKS)
        for entry in seq:
            if not isinstance(entry, Ds64ChunkEntry):
                raise ContainerError.invalid_parameter(
                    "entries",
                    f"expected Ds64ChunkEntry, got {type(entry).__name__}",
                )
        object.__setattr__(self, "entries", tuple(seq))


@dataclass(frozen=True, slots=True)
class BextMetadata:
    """Broadcast Wave Format (``bext``) chunk metadata (EBU Tech 3285)."""

    description: str = ""
    originator: str = ""
    originator_ref: str = ""
    origination_date: str = ""
    origination_time: str = ""
    time_reference: int = 0
    version: int = 1
    umid: bytes = b"\x00" * 64
    loudness_value: int = 0
    loudness_range: int = 0
    max_true_peak_level: int = 0
    max_momentary_loudness: int = 0
    max_short_term_loudness: int = 0
    coding_history: str = ""

    def __post_init__(self) -> None:
        if not isinstance(self.umid, (bytes, bytearray)) or len(self.umid) != 64:
            raise ContainerError.invalid_parameter(
                "umid", "bext umid must be exactly 64 bytes"
            )
        object.__setattr__(self, "umid", bytes(self.umid))
        for f_name, max_bytes in (
            ("description", 256),
            ("originator", 32),
            ("originator_ref", 32),
            ("origination_date", 10),
            ("origination_time", 8),
            ("coding_history", MAX_TEXT_BYTES),
        ):
            txt = validate_clean_text(f_name, getattr(self, f_name))
            raw_len = len(txt.encode("utf-8"))
            if raw_len > max_bytes:
                raise ContainerError.limit_exceeded(f_name, raw_len, max_bytes)
        validate_u64("time_reference", self.time_reference)
        ver = validate_int_no_bool("version", self.version)
        if ver < 0 or ver > 0xFFFF:
            raise ContainerError.invalid_parameter("version", "out of u16")
        for f_name in (
            "loudness_value",
            "loudness_range",
            "max_true_peak_level",
            "max_momentary_loudness",
            "max_short_term_loudness",
        ):
            val = validate_int_no_bool(f_name, getattr(self, f_name))
            if val < -32768 or val > 32767:
                raise ContainerError.invalid_parameter(f_name, "out of i16")


@dataclass(frozen=True, slots=True)
class CuePoint:
    """Cue point parsed from ``cue `` paired with optional ``adtl`` text."""

    id: int
    position: int
    data_chunk_id: bytes = b"data"
    chunk_start: int = 0
    block_start: int = 0
    sample_offset: int = 0
    label: str | None = None
    note: str | None = None

    def __post_init__(self) -> None:
        object.__setattr__(
            self,
            "data_chunk_id",
            _validate_fourcc("data_chunk_id", self.data_chunk_id),
        )
        for name in (
            "id",
            "position",
            "chunk_start",
            "block_start",
            "sample_offset",
        ):
            v = validate_int_no_bool(name, getattr(self, name))
            if v < 0 or v > U32_MAX:
                raise ContainerError.invalid_parameter(name, "out of u32")
        if self.label is not None:
            validate_clean_text("label", self.label)
        if self.note is not None:
            validate_clean_text("note", self.note)


@dataclass(frozen=True, slots=True)
class InfoTag:
    """Metadata tag entry inside ``LIST/INFO``."""

    id: bytes
    value: str

    def __post_init__(self) -> None:
        object.__setattr__(self, "id", _validate_fourcc("id", self.id))
        validate_clean_text("LIST/INFO tag", self.value)


@dataclass(frozen=True, slots=True)
class WavFile:
    """Decoded or encodable WAV / RF64 / BWF container."""

    variant: RiffVariant
    sample_format: WavSampleFormat
    sample_rate_hz: int
    samples: AudioSamples
    ds64: Ds64Table | None = None
    bext: BextMetadata | None = None
    cues: Sequence[CuePoint] = field(default_factory=tuple)
    info_tags: Sequence[InfoTag] = field(default_factory=tuple)

    def __post_init__(self) -> None:
        if not isinstance(self.variant, RiffVariant):
            raise ContainerError.invalid_parameter(
                "variant", "expected RiffVariant"
            )
        if not isinstance(self.sample_format, WavSampleFormat):
            raise ContainerError.invalid_parameter(
                "sample_format", "expected WavSampleFormat"
            )
        validate_sample_rate(self.sample_rate_hz)
        if not isinstance(self.samples, AudioSamples):
            raise ContainerError.invalid_parameter(
                "samples", "expected AudioSamples"
            )
        if self.ds64 is not None and not isinstance(self.ds64, Ds64Table):
            raise ContainerError.invalid_parameter(
                "ds64", "expected Ds64Table or None"
            )
        if self.bext is not None and not isinstance(self.bext, BextMetadata):
            raise ContainerError.invalid_parameter(
                "bext", "expected BextMetadata or None"
            )
        cues_seq = validate_sequence_bounds(self.cues, "cues", MAX_LABELS)
        for cue in cues_seq:
            if not isinstance(cue, CuePoint):
                raise ContainerError.invalid_parameter(
                    "cues", f"expected CuePoint, got {type(cue).__name__}"
                )
        tags_seq = validate_sequence_bounds(
            self.info_tags, "info_tags", MAX_CHUNKS
        )
        for tag in tags_seq:
            if not isinstance(tag, InfoTag):
                raise ContainerError.invalid_parameter(
                    "info_tags", f"expected InfoTag, got {type(tag).__name__}"
                )
        object.__setattr__(self, "cues", tuple(cues_seq))
        object.__setattr__(self, "info_tags", tuple(tags_seq))


@dataclass(frozen=True, slots=True)
class _FmtInfo:
    sample_format: WavSampleFormat
    channels: int
    sample_rate_hz: int
    block_align: int


@dataclass(frozen=True, slots=True)
class _AdtlEntry:
    cue_id: int
    is_note: bool
    text: str


def _parse_ds64(payload: memoryview) -> Ds64Table:
    if len(payload) < 28:
        raise ContainerError.truncated_input(
            "RF64 ds64 chunk", 28, len(payload)
        )
    riff_size_64, data_size_64, sample_count_64, table_len = (
        struct.unpack_from("<QQQI", payload, 0)
    )
    validate_chunk_budget(0, table_len)
    expected_len = 28 + table_len * 12
    if len(payload) != expected_len:
        raise ContainerError.malformed_chunk(
            "ds64",
            f"ds64 length {len(payload)} does not match table_len {table_len}",
        )
    entries: list[Ds64ChunkEntry] = []
    for i in range(table_len):
        off = 28 + i * 12
        cid = bytes(payload[off : off + 4])
        csz = struct.unpack_from("<Q", payload, off + 4)[0]
        entries.append(Ds64ChunkEntry(chunk_id=cid, chunk_size=csz))
    return Ds64Table(
        riff_size_64=riff_size_64,
        data_size_64=data_size_64,
        sample_count_64=sample_count_64,
        entries=tuple(entries),
    )


def _parse_fmt(payload: memoryview) -> _FmtInfo:
    if len(payload) < 16:
        raise ContainerError.truncated_input(
            "WAV fmt chunk", 16, len(payload)
        )
    (
        format_tag,
        channels_u16,
        raw_sr,
        byte_rate,
        block_align,
        bits_per_sample,
    ) = struct.unpack_from("<HHIIHH", payload, 0)
    channels = validate_channel_count(channels_u16)
    sample_rate_hz = validate_sample_rate(raw_sr)

    if format_tag == _FORMAT_EXTENSIBLE:
        if len(payload) < 40:
            raise ContainerError.truncated_input(
                "WAV WAVE_FORMAT_EXTENSIBLE fmt chunk", 40, len(payload)
            )
        cb_size = struct.unpack_from("<H", payload, 16)[0]
        if cb_size < 22:
            raise ContainerError.malformed_chunk(
                "fmt ", f"WAVE_FORMAT_EXTENSIBLE cbSize {cb_size} < 22"
            )
        subformat = bytes(payload[24:40])
        if subformat == _KSDATAFORMAT_SUBTYPE_PCM:
            effective_tag = _FORMAT_PCM
        elif subformat == _KSDATAFORMAT_SUBTYPE_IEEE_FLOAT:
            effective_tag = _FORMAT_IEEE_FLOAT
        else:
            raise ContainerError.unsupported_format(
                "unsupported WAVE_FORMAT_EXTENSIBLE subformat GUID"
            )
    else:
        effective_tag = format_tag

    fmt_map = {
        (_FORMAT_PCM, 16): WavSampleFormat.PCM16,
        (_FORMAT_PCM, 24): WavSampleFormat.PCM24,
        (_FORMAT_PCM, 32): WavSampleFormat.PCM32,
        (_FORMAT_IEEE_FLOAT, 32): WavSampleFormat.IEEE_FLOAT32,
        (_FORMAT_IEEE_FLOAT, 64): WavSampleFormat.IEEE_FLOAT64,
    }
    sample_format = fmt_map.get((effective_tag, bits_per_sample))
    if sample_format is None:
        raise ContainerError.unsupported_format(
            f"unsupported WAV format_tag={effective_tag} "
            f"bits_per_sample={bits_per_sample}"
        )

    expected_block_align = channels_u16 * sample_format.bytes_per_sample()
    if block_align != expected_block_align:
        raise ContainerError.malformed_chunk(
            "fmt ",
            f"invalid block_align {block_align}, expected {expected_block_align}",
        )
    expected_byte_rate = sample_rate_hz * expected_block_align
    if byte_rate != expected_byte_rate:
        raise ContainerError.malformed_chunk(
            "fmt ",
            f"invalid byte_rate {byte_rate}, expected {expected_byte_rate}",
        )
    return _FmtInfo(
        sample_format=sample_format,
        channels=channels,
        sample_rate_hz=sample_rate_hz,
        block_align=block_align,
    )


def _parse_bext(payload: memoryview) -> BextMetadata:
    if len(payload) < 602:
        raise ContainerError.truncated_input("BWF bext chunk", 602, len(payload))
    coding_slice = payload[602:]
    if len(coding_slice) > MAX_TEXT_BYTES:
        raise ContainerError.limit_exceeded(
            "MAX_TEXT_BYTES", len(coding_slice), MAX_TEXT_BYTES
        )
    description = decode_nul_trimmed_text("bext.description", payload[0:256])
    originator = decode_nul_trimmed_text("bext.originator", payload[256:288])
    originator_ref = decode_nul_trimmed_text(
        "bext.originator_ref", payload[288:320]
    )
    origination_date = decode_nul_trimmed_text(
        "bext.origination_date", payload[320:330]
    )
    origination_time = decode_nul_trimmed_text(
        "bext.origination_time", payload[330:338]
    )
    time_ref_lo, time_ref_hi, version = struct.unpack_from("<IIH", payload, 338)
    time_reference = (time_ref_hi << 32) | time_ref_lo
    umid = bytes(payload[348:412])
    lv, lr, mtp, mml, mstl = struct.unpack_from("<hhhhh", payload, 412)
    coding_history = decode_nul_trimmed_text("bext.coding_history", coding_slice)
    return BextMetadata(
        description=description,
        originator=originator,
        originator_ref=originator_ref,
        origination_date=origination_date,
        origination_time=origination_time,
        time_reference=time_reference,
        version=version,
        umid=umid,
        loudness_value=lv,
        loudness_range=lr,
        max_true_peak_level=mtp,
        max_momentary_loudness=mml,
        max_short_term_loudness=mstl,
        coding_history=coding_history,
    )


def _parse_cue(payload: memoryview) -> list[CuePoint]:
    if len(payload) < 4:
        raise ContainerError.truncated_input("WAV cue chunk", 4, len(payload))
    count = struct.unpack_from("<I", payload, 0)[0]
    validate_label_count(0, count)
    expected = 4 + count * 24
    if len(payload) != expected:
        raise ContainerError.malformed_chunk(
            "cue ", f"cue chunk length {len(payload)} != expected {expected}"
        )
    cues: list[CuePoint] = []
    for i in range(count):
        off = 4 + i * 24
        cid, position = struct.unpack_from("<II", payload, off)
        dcid = bytes(payload[off + 8 : off + 12])
        cstart, bstart, soff = struct.unpack_from("<III", payload, off + 12)
        cues.append(
            CuePoint(
                id=cid,
                position=position,
                data_chunk_id=dcid,
                chunk_start=cstart,
                block_start=bstart,
                sample_offset=soff,
            )
        )
    return cues


def _parse_list_chunk(
    payload: memoryview,
    chunk_count: int,
    labl_count: int,
    note_count: int,
    work: WorkBudget,
    info_tags: list[InfoTag],
    adtl_entries: list[_AdtlEntry],
) -> tuple[int, int, int]:
    if len(payload) < 4:
        raise ContainerError.truncated_input(
            "WAV LIST chunk", 4, len(payload)
        )
    list_type = bytes(payload[0:4])
    list_len = len(payload)
    pos = 4

    while pos < list_len:
        work.charge(1)
        chunk_count = validate_chunk_budget(chunk_count, 1).chunks
        if pos + 8 > len(payload):
            raise ContainerError.truncated_input(
                "WAV LIST subchunk header", pos + 8, len(payload)
            )
        sub_id = bytes(payload[pos : pos + 4])
        sub_size = struct.unpack_from("<I", payload, pos + 4)[0]
        sub_end, next_pos = checked_riff_chunk_end(pos, sub_size, list_len)
        sub_payload = payload[pos + 8 : sub_end]

        if list_type == b"INFO":
            value = decode_nul_trimmed_text("LIST/INFO tag", sub_payload)
            info_tags.append(InfoTag(id=sub_id, value=value))
        elif list_type == b"adtl" and sub_id in (b"labl", b"note"):
            if len(sub_payload) < 4:
                raise ContainerError.truncated_input(
                    "LIST/adtl cue text", 4, len(sub_payload)
                )
            if sub_id == b"note":
                note_count = validate_label_count(note_count, 1).count
            else:
                labl_count = validate_label_count(labl_count, 1).count
            cue_id = struct.unpack_from("<I", sub_payload, 0)[0]
            text = decode_nul_trimmed_text("LIST/adtl text", sub_payload[4:])
            adtl_entries.append(
                _AdtlEntry(
                    cue_id=cue_id,
                    is_note=(sub_id == b"note"),
                    text=text,
                )
            )

        if next_pos <= pos:
            raise ContainerError.malformed_chunk(
                sub_id.decode("latin1"), "zero-progress LIST subchunk"
            )
        pos = next_pos

    return chunk_count, labl_count, note_count


def parse_wav_rf64(
    data: bytes | bytearray | memoryview,
    budget: WorkBudget | None = None,
) -> WavFile:
    """Parse a ``RIFF``/``RF64`` + ``WAVE`` buffer into a validated ``WavFile``."""
    mv = validate_bytes_input(data, "WAV container")
    work = resolve_work_budget(budget)
    validate_container_bytes(len(mv))
    if len(mv) < 12:
        raise ContainerError.truncated_input("WAV header", 12, len(mv))

    magic = bytes(mv[0:4])
    if magic == _RIFF_MAGIC:
        variant = RiffVariant.RIFF
    elif magic == _RF64_MAGIC:
        variant = RiffVariant.RF64
    else:
        raise ContainerError.invalid_magic("RIFF/RF64", magic)

    form_type = bytes(mv[8:12])
    if form_type != _WAVE_TYPE:
        raise ContainerError.invalid_magic("WAVE", form_type)

    header_size = struct.unpack_from("<I", mv, 4)[0]
    if variant is RiffVariant.RIFF:
        if header_size < 4:
            raise ContainerError.malformed_chunk(
                "RIFF", f"RIFF size {header_size} < 4"
            )
        total = header_size + 8
        if total > len(mv):
            raise ContainerError.truncated_input("RIFF container", total, len(mv))
        container_len = total
    else:
        if header_size != U32_MAX:
            raise ContainerError.malformed_chunk(
                "RF64",
                f"RF64 header size must be 0xFFFF_FFFF, got 0x{header_size:08x}",
            )
        container_len = len(mv)

    chunk_count = 0
    labl_count = 0
    note_count = 0
    offset = 12
    ds64: Ds64Table | None = None
    fmt: _FmtInfo | None = None
    bext: BextMetadata | None = None
    cues: list[CuePoint] | None = None
    info_tags: list[InfoTag] = []
    adtl_entries: list[_AdtlEntry] = []
    data_span: tuple[int, int] | None = None
    first_chunk = True

    while offset < container_len:
        work.charge(1)
        chunk_count = validate_chunk_budget(chunk_count, 1).chunks
        if offset + 8 > len(mv):
            raise ContainerError.truncated_input(
                "WAV chunk header", offset + 8, len(mv)
            )
        cid = bytes(mv[offset : offset + 4])
        raw_size = struct.unpack_from("<I", mv, offset + 4)[0]

        if variant is RiffVariant.RF64 and first_chunk and cid != b"ds64":
            raise ContainerError.malformed_chunk(
                cid.decode("latin1"),
                "RF64 requires ds64 as the first chunk after WAVE",
            )
        first_chunk = False

        if raw_size == U32_MAX:
            if variant is not RiffVariant.RF64:
                raise ContainerError.malformed_chunk(
                    cid.decode("latin1"),
                    "0xFFFF_FFFF chunk size sentinel is only valid in RF64",
                )
            if ds64 is None:
                raise ContainerError.malformed_chunk(
                    cid.decode("latin1"),
                    "0xFFFF_FFFF chunk encountered before ds64",
                )
            if cid == b"data":
                payload_size = ds64.data_size_64
            else:
                match = next(
                    (e.chunk_size for e in ds64.entries if e.chunk_id == cid),
                    None,
                )
                if match is None:
                    raise ContainerError.malformed_chunk(
                        cid.decode("latin1"),
                        "chunk missing from ds64 size table",
                    )
                payload_size = match
        else:
            payload_size = raw_size

        payload_end, next_off = checked_riff_chunk_end(
            offset, payload_size, container_len
        )
        payload_start = offset + 8
        payload = mv[payload_start:payload_end]

        if cid == b"ds64":
            if ds64 is not None:
                raise ContainerError.duplicate_chunk(cid)
            table = _parse_ds64(payload)
            if variant is RiffVariant.RF64:
                declared = table.riff_size_64 + 8
                if declared > len(mv):
                    raise ContainerError.truncated_input(
                        "RF64 ds64 declared container", declared, len(mv)
                    )
                if declared < payload_end:
                    raise ContainerError.malformed_chunk(
                        "ds64",
                        "ds64 riff_size_64 smaller than ds64 chunk itself",
                    )
                container_len = declared
            ds64 = table
        elif cid == b"fmt ":
            if fmt is not None:
                raise ContainerError.duplicate_chunk(cid)
            fmt = _parse_fmt(payload)
        elif cid == b"bext":
            if bext is not None:
                raise ContainerError.duplicate_chunk(cid)
            bext = _parse_bext(payload)
        elif cid == b"cue ":
            if cues is not None:
                raise ContainerError.duplicate_chunk(cid)
            cues = _parse_cue(payload)
        elif cid == b"LIST":
            chunk_count, labl_count, note_count = _parse_list_chunk(
                payload,
                chunk_count,
                labl_count,
                note_count,
                work,
                info_tags,
                adtl_entries,
            )
        elif cid == b"data":
            if data_span is not None:
                raise ContainerError.duplicate_chunk(cid)
            data_span = (payload_start, len(payload))

        if next_off <= offset:
            raise ContainerError.malformed_chunk(
                cid.decode("latin1"), "zero-progress WAV chunk"
            )
        offset = next_off

    if variant is RiffVariant.RF64 and ds64 is None:
        raise ContainerError.malformed_chunk(
            "RF64", "missing required ds64 chunk"
        )
    if fmt is None:
        raise ContainerError.malformed_chunk(
            "WAVE", "missing required fmt chunk"
        )
    if data_span is None:
        raise ContainerError.malformed_chunk(
            "WAVE", "missing required data chunk"
        )

    data_start, data_len = data_span
    if data_len % fmt.block_align != 0:
        raise ContainerError.malformed_chunk(
            "data",
            f"data chunk size {data_len} is not a multiple of block_align "
            f"{fmt.block_align}",
        )
    frame_count = data_len // fmt.block_align
    if frame_count > MAX_FRAMES:
        raise ContainerError.limit_exceeded("MAX_FRAMES", frame_count, MAX_FRAMES)
    validate_audio_frame_bytes(
        frame_count, fmt.channels, fmt.sample_format.bytes_per_sample()
    )

    if ds64 is not None:
        if ds64.data_size_64 != data_len:
            raise ContainerError.malformed_chunk(
                "ds64",
                f"ds64 data_size_64 ({ds64.data_size_64}) != data ({data_len})",
            )
        if ds64.sample_count_64 != frame_count:
            raise ContainerError.malformed_chunk(
                "ds64",
                f"ds64 sample_count_64 ({ds64.sample_count_64}) != {frame_count}",
            )

    work.charge(frame_count * fmt.channels + 1)
    data_bytes = mv[data_start : data_start + data_len]
    samples = _decode_wav_samples(
        fmt.sample_format, fmt.channels, frame_count, data_bytes
    )

    final_cues = list(cues) if cues is not None else []
    if adtl_entries and final_cues:
        cue_index: dict[int, int] = {}
        for idx, cue in enumerate(final_cues):
            cue_index.setdefault(cue.id, idx)
        for entry in adtl_entries:
            idx = cue_index.get(entry.cue_id)
            if idx is not None:
                c = final_cues[idx]
                if entry.is_note:
                    final_cues[idx] = CuePoint(
                        id=c.id,
                        position=c.position,
                        data_chunk_id=c.data_chunk_id,
                        chunk_start=c.chunk_start,
                        block_start=c.block_start,
                        sample_offset=c.sample_offset,
                        label=c.label,
                        note=entry.text,
                    )
                else:
                    final_cues[idx] = CuePoint(
                        id=c.id,
                        position=c.position,
                        data_chunk_id=c.data_chunk_id,
                        chunk_start=c.chunk_start,
                        block_start=c.block_start,
                        sample_offset=c.sample_offset,
                        label=entry.text,
                        note=c.note,
                    )

    return WavFile(
        variant=variant,
        sample_format=fmt.sample_format,
        sample_rate_hz=fmt.sample_rate_hz,
        ds64=ds64,
        bext=bext,
        cues=tuple(final_cues),
        info_tags=tuple(info_tags),
        samples=samples,
    )


def _decode_wav_samples(
    fmt: WavSampleFormat,
    channels: int,
    frame_count: int,
    data_bytes: memoryview,
) -> AudioSamples:
    if fmt in (WavSampleFormat.PCM16, WavSampleFormat.PCM24, WavSampleFormat.PCM32):
        chs: list[list[int]] = [[] for _ in range(channels)]
        pos = 0
        if fmt is WavSampleFormat.PCM16:
            for _ in range(frame_count):
                for c in range(channels):
                    chs[c].append(struct.unpack_from("<h", data_bytes, pos)[0])
                    pos += 2
        elif fmt is WavSampleFormat.PCM24:
            for _ in range(frame_count):
                for c in range(channels):
                    b2 = data_bytes[pos + 2]
                    sign_ext = 0xFF if (b2 & 0x80) != 0 else 0x00
                    chs[c].append(
                        struct.unpack(
                            "<i",
                            bytes(
                                (data_bytes[pos], data_bytes[pos + 1], b2, sign_ext)
                            ),
                        )[0]
                    )
                    pos += 3
        else:
            for _ in range(frame_count):
                for c in range(channels):
                    chs[c].append(struct.unpack_from("<i", data_bytes, pos)[0])
                    pos += 4
        return AudioSamples.int_pcm(fmt.bits_per_sample(), chs)
    if fmt is WavSampleFormat.IEEE_FLOAT32:
        fchs: list[list[float]] = [[] for _ in range(channels)]
        pos = 0
        for _ in range(frame_count):
            for c in range(channels):
                fchs[c].append(
                    validate_finite_f32(
                        struct.unpack_from("<f", data_bytes, pos)[0]
                    )
                )
                pos += 4
        return AudioSamples.float32(fchs)
    fchs = [[] for _ in range(channels)]
    pos = 0
    for _ in range(frame_count):
        for c in range(channels):
            fchs[c].append(
                validate_finite_f64(
                    struct.unpack_from("<d", data_bytes, pos)[0]
                )
            )
            pos += 8
    return AudioSamples.float64(fchs)


def _push_riff_chunk(out: bytearray, cid: bytes, payload: bytes) -> None:
    if len(payload) > U32_MAX:
        raise ContainerError.arithmetic_overflow("WAV chunk size")
    out.extend(cid)
    out.extend(struct.pack("<I", len(payload)))
    out.extend(payload)
    if (len(payload) & 1) == 1:
        out.append(0)


def _write_fixed_ascii(
    dst: bytearray, text: str, width: int, field_name: str
) -> None:
    validate_clean_text(field_name, text)
    raw = text.encode("utf-8")
    if len(raw) > width:
        raise ContainerError.limit_exceeded(field_name, len(raw), width)
    dst.extend(raw)
    dst.extend(b"\x00" * (width - len(raw)))


def encode_wav_rf64(file: WavFile, budget: WorkBudget | None = None) -> bytes:
    """Encode a ``WavFile`` into canonical ``RIFF/WAVE`` or ``RF64/WAVE`` bytes."""
    if not isinstance(file, WavFile):
        raise ContainerError.invalid_parameter("file", "expected WavFile")
    if not isinstance(file.variant, RiffVariant):
        raise ContainerError.invalid_parameter(
            "variant", "expected RiffVariant"
        )
    if not isinstance(file.sample_format, WavSampleFormat):
        raise ContainerError.invalid_parameter(
            "sample_format", "expected WavSampleFormat"
        )
    work = resolve_work_budget(budget)
    sr = validate_sample_rate(file.sample_rate_hz)
    channels, frame_count = file.samples.dimensions()
    bps = file.sample_format.bytes_per_sample()

    _validate_wav_sample_match(file.sample_format, file.samples)
    data_bytes_count = validate_audio_frame_bytes(frame_count, channels, bps).bytes
    data_len = checked_alloc_len(data_bytes_count, "WAV data payload")
    work.charge(frame_count * channels + 1)

    body = bytearray(_WAVE_TYPE)
    chunk_count = 0

    if file.variant is RiffVariant.RF64:
        chunk_count = validate_chunk_budget(chunk_count, 1).chunks
        body.extend(b"ds64")
        body.extend(struct.pack("<I", 28))
        ds64_payload_offset: int | None = len(body)
        body.extend(b"\x00" * 28)
    else:
        ds64_payload_offset = None

    chunk_count = validate_chunk_budget(chunk_count, 1).chunks
    block_align = channels * bps
    byte_rate = sr * block_align
    fmt_payload = struct.pack(
        "<HHIIHH",
        file.sample_format.format_tag(),
        channels,
        sr,
        byte_rate,
        block_align,
        file.sample_format.bits_per_sample(),
    )
    _push_riff_chunk(body, b"fmt ", fmt_payload)

    if file.bext is not None:
        b = file.bext
        if not isinstance(b, BextMetadata):
            raise ContainerError.invalid_parameter("bext", "expected BextMetadata")
        chunk_count = validate_chunk_budget(chunk_count, 1).chunks
        validate_clean_text("bext.coding_history", b.coding_history)
        bext_buf = bytearray()
        _write_fixed_ascii(bext_buf, b.description, 256, "bext.description")
        _write_fixed_ascii(bext_buf, b.originator, 32, "bext.originator")
        _write_fixed_ascii(bext_buf, b.originator_ref, 32, "bext.originator_ref")
        _write_fixed_ascii(bext_buf, b.origination_date, 10, "bext.origination_date")
        _write_fixed_ascii(bext_buf, b.origination_time, 8, "bext.origination_time")
        bext_buf.extend(
            struct.pack(
                "<IIH",
                b.time_reference & 0xFFFF_FFFF,
                (b.time_reference >> 32) & 0xFFFF_FFFF,
                b.version,
            )
        )
        bext_buf.extend(b.umid)
        bext_buf.extend(
            struct.pack(
                "<hhhhh",
                b.loudness_value,
                b.loudness_range,
                b.max_true_peak_level,
                b.max_momentary_loudness,
                b.max_short_term_loudness,
            )
        )
        bext_buf.extend(b"\x00" * (602 - len(bext_buf)))
        if b.coding_history:
            bext_buf.extend(b.coding_history.encode("utf-8"))
            bext_buf.append(0)
        _push_riff_chunk(body, b"bext", bytes(bext_buf))

    info_seq = validate_sequence_bounds(file.info_tags, "MAX_CHUNKS", 4_096)
    if info_seq:
        chunk_count = validate_chunk_budget(chunk_count, 1).chunks
        chunk_count = validate_chunk_budget(chunk_count, len(info_seq)).chunks
        list_buf = bytearray(b"INFO")
        for idx, tag in enumerate(info_seq):
            if not isinstance(tag, InfoTag):
                raise ContainerError.invalid_parameter(
                    f"info_tags[{idx}]", "expected InfoTag"
                )
            validate_clean_text("LIST/INFO tag", tag.value)
            _push_riff_chunk(
                list_buf, tag.id, tag.value.encode("utf-8") + b"\x00"
            )
        _push_riff_chunk(body, b"LIST", bytes(list_buf))

    cues_seq = validate_sequence_bounds(file.cues, "MAX_LABELS", 16_384)
    if cues_seq:
        chunk_count = validate_chunk_budget(chunk_count, 1).chunks
        validate_label_count(0, len(cues_seq))
        cue_buf = bytearray(struct.pack("<I", len(cues_seq)))
        adtl_buf = bytearray(b"adtl")
        has_adtl = False
        for idx, c in enumerate(cues_seq):
            if not isinstance(c, CuePoint):
                raise ContainerError.invalid_parameter(
                    f"cues[{idx}]", "expected CuePoint"
                )
            cue_buf.extend(
                struct.pack(
                    "<II4sIII",
                    c.id,
                    c.position,
                    c.data_chunk_id,
                    c.chunk_start,
                    c.block_start,
                    c.sample_offset,
                )
            )
            if c.label is not None:
                validate_clean_text("LIST/adtl/labl", c.label)
                p = struct.pack("<I", c.id) + c.label.encode("utf-8") + b"\x00"
                _push_riff_chunk(adtl_buf, b"labl", p)
                has_adtl = True
            if c.note is not None:
                validate_clean_text("LIST/adtl/note", c.note)
                p = struct.pack("<I", c.id) + c.note.encode("utf-8") + b"\x00"
                _push_riff_chunk(adtl_buf, b"note", p)
                has_adtl = True
        _push_riff_chunk(body, b"cue ", bytes(cue_buf))
        if has_adtl:
            chunk_count = validate_chunk_budget(chunk_count, 1).chunks
            _push_riff_chunk(body, b"LIST", bytes(adtl_buf))

    validate_chunk_budget(chunk_count, 1)
    body.extend(b"data")
    body.extend(
        struct.pack(
            "<I",
            U32_MAX if file.variant is RiffVariant.RF64 else data_len,
        )
    )
    _encode_wav_samples(
        body, file.sample_format, file.samples, channels, frame_count
    )
    if (data_len & 1) == 1:
        body.append(0)

    validate_container_bytes(len(body) + 8)
    if ds64_payload_offset is not None:
        struct.pack_into(
            "<QQQI",
            body,
            ds64_payload_offset,
            len(body),
            data_bytes_count,
            frame_count,
            0,
        )

    out = bytearray(8 + len(body))
    if file.variant is RiffVariant.RIFF:
        out[0:4] = _RIFF_MAGIC
        struct.pack_into("<I", out, 4, len(body))
    else:
        out[0:4] = _RF64_MAGIC
        struct.pack_into("<I", out, 4, U32_MAX)
    out[8:] = body
    return bytes(out)


def _validate_wav_sample_match(
    fmt: WavSampleFormat, samples: AudioSamples
) -> None:
    ok = (
        (
            fmt is WavSampleFormat.PCM16
            and samples.kind == "int"
            and samples.bits_per_sample == 16
        )
        or (
            fmt is WavSampleFormat.PCM24
            and samples.kind == "int"
            and samples.bits_per_sample == 24
        )
        or (
            fmt is WavSampleFormat.PCM32
            and samples.kind == "int"
            and samples.bits_per_sample == 32
        )
        or (fmt is WavSampleFormat.IEEE_FLOAT32 and samples.kind == "float32")
        or (fmt is WavSampleFormat.IEEE_FLOAT64 and samples.kind == "float64")
    )
    if not ok:
        raise ContainerError.invalid_parameter(
            "samples", "AudioSamples variant does not match WavSampleFormat"
        )


def _encode_wav_samples(
    body: bytearray,
    fmt: WavSampleFormat,
    samples: AudioSamples,
    channels: int,
    frame_count: int,
) -> None:
    chs = samples.channels
    if fmt is WavSampleFormat.PCM16:
        for f in range(frame_count):
            for c in range(channels):
                body.extend(struct.pack("<h", int(chs[c][f])))
    elif fmt is WavSampleFormat.PCM24:
        for f in range(frame_count):
            for c in range(channels):
                b = struct.pack("<i", int(chs[c][f]))
                body.extend(b[0:3])
    elif fmt is WavSampleFormat.PCM32:
        for f in range(frame_count):
            for c in range(channels):
                body.extend(struct.pack("<i", int(chs[c][f])))
    elif fmt is WavSampleFormat.IEEE_FLOAT32:
        for f in range(frame_count):
            for c in range(channels):
                body.extend(struct.pack("<f", validate_finite_f32(chs[c][f])))
    else:
        for f in range(frame_count):
            for c in range(channels):
                body.extend(struct.pack("<d", validate_finite_f64(chs[c][f])))
