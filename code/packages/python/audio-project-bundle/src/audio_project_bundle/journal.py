"""Checksummed incremental autosave and recovery journal (``AUD10``).

Wire format (``AJR1``, version ``1``):

- Header (6 bytes): ``b"AJR1" | version_u16_le (1)``
- Entry (81 + N bytes): ``seq_u64_le | op_u8 | payload_len_u32_le |
  prev_chain_sha256 (32B) | entry_sha256 (32B) | frame_crc32c_u32_le |
  payload (payload_len bytes)``

Every entry chains via ``prev_chain_sha256`` and authenticates both its framing
(Castagnoli CRC32C) and its semantic record (``entry_sha256``).
"""

from __future__ import annotations

import struct
from collections.abc import Sequence
from dataclasses import dataclass
from enum import IntEnum

from audio_project_bundle.budget import WorkBudget, resolve_work_budget
from audio_project_bundle.checksum import Sha256Hasher, crc32c_update
from audio_project_bundle.error import (
    MAX_JOURNAL_BYTES,
    MAX_JOURNAL_ENTRIES,
    MAX_JOURNAL_PAYLOAD_BYTES,
    MAX_LABELS,
    MAX_TRACKS,
    BundleError,
    validate_bytes_input,
    validate_project_name,
    validate_sequence_bounds,
    validate_u32,
    validate_u64,
)
from audio_project_bundle.interchange import (
    EdlFrameRate,
    parse_audacity_labels,
    parse_cmx3600_edl,
)
from audio_project_bundle.json_canon import parse_json_budgeted
from audio_project_bundle.manifest import AssetRef, ProjectManifest

_JOURNAL_MAGIC: bytes = b"AJR1"
_JOURNAL_VERSION: int = 1
_JOURNAL_HEADER_BYTES: int = 6
_ENTRY_HEADER_BYTES: int = 81
_GENESIS_SHA256: bytes = b"\x00" * 32


class JournalOpKind(IntEnum):
    """Incremental autosave operation kinds recorded in the recovery journal."""

    CHECKPOINT_MANIFEST = 1
    ADD_ASSET = 2
    REMOVE_ASSET = 3
    UPDATE_METADATA = 4
    ADD_LABEL = 5
    UPDATE_EDL = 6


def _validate_digest32(field: str, raw: object) -> bytes:
    mv = validate_bytes_input(raw, field, 32, "MAX_ASSET_ID_BYTES")
    if len(mv) != 32:
        raise BundleError.invalid_input(field, "expected 32-byte digest")
    return bytes(mv)


@dataclass(frozen=True, slots=True)
class JournalEntry:
    """One checksummed entry in an :class:`AutosaveJournal`."""

    seq: int
    op_kind: JournalOpKind
    payload: bytes
    prev_chain_sha256: bytes
    entry_sha256: bytes
    frame_crc32c: int

    def __post_init__(self) -> None:
        validate_u64("seq", self.seq)
        if not isinstance(self.op_kind, JournalOpKind):
            raise BundleError.invalid_input(
                "op_kind",
                f"expected JournalOpKind, got {type(self.op_kind).__name__}",
            )
        p_mv = validate_bytes_input(
            self.payload,
            "payload",
            MAX_JOURNAL_PAYLOAD_BYTES,
            "MAX_JOURNAL_PAYLOAD_BYTES",
        )
        prev_b = _validate_digest32("prev_chain_sha256", self.prev_chain_sha256)
        ent_b = _validate_digest32("entry_sha256", self.entry_sha256)
        crc = validate_u32("frame_crc32c", self.frame_crc32c)
        verify_budget = WorkBudget()
        expected_sha = _compute_entry_sha256(
            self.seq, self.op_kind, p_mv, prev_b, verify_budget
        )
        expected_crc = _compute_frame_crc32c(
            self.seq, self.op_kind, p_mv, prev_b, ent_b, verify_budget
        )
        if ent_b != expected_sha or crc != expected_crc:
            raise BundleError.checksum_mismatch(self.seq)
        object.__setattr__(self, "payload", bytes(p_mv))
        object.__setattr__(self, "prev_chain_sha256", prev_b)
        object.__setattr__(self, "entry_sha256", ent_b)


@dataclass(frozen=True, slots=True)
class RecoveryStopReason:
    """Why :meth:`AutosaveJournal.recover_from_bytes` stopped reading."""

    kind: str
    seq: int | None = None
    expected: int | None = None
    actual: int | None = None

    def __post_init__(self) -> None:
        if self.kind not in (
            "CleanEof",
            "TruncatedTail",
            "CorruptEntryAt",
            "SequenceErrorAt",
        ):
            raise BundleError.invalid_input(
                "stop_reason", f"unsupported kind {self.kind!r}"
            )
        if self.kind in ("CleanEof", "TruncatedTail"):
            if (
                self.seq is not None
                or self.expected is not None
                or self.actual is not None
            ):
                raise BundleError.invalid_input(
                    "stop_reason", f"{self.kind} takes no seq/expected/actual"
                )
        elif self.kind == "CorruptEntryAt":
            validate_u64("seq", self.seq)
            if self.expected is not None or self.actual is not None:
                raise BundleError.invalid_input(
                    "stop_reason", "CorruptEntryAt takes only seq"
                )
        else:
            validate_u64("expected", self.expected)
            validate_u64("actual", self.actual)
            if self.seq is not None:
                raise BundleError.invalid_input(
                    "stop_reason", "SequenceErrorAt takes only expected/actual"
                )

    @classmethod
    def clean_eof(cls) -> RecoveryStopReason:
        """Reached exact end of buffer cleanly with zero corrupt tail."""
        return cls("CleanEof")

    @classmethod
    def truncated_tail(cls) -> RecoveryStopReason:
        """Crash-truncated partial frame at tail."""
        return cls("TruncatedTail")

    @classmethod
    def corrupt_entry_at(cls, seq: int) -> RecoveryStopReason:
        """CRC32C, SHA-256 chain, or op-tag corruption at ``seq``."""
        return cls("CorruptEntryAt", seq=seq)

    @classmethod
    def sequence_error_at(
        cls, expected: int, actual: int
    ) -> RecoveryStopReason:
        """Non-monotonic sequence number encountered at ``actual``."""
        return cls("SequenceErrorAt", expected=expected, actual=actual)


@dataclass(frozen=True, slots=True)
class JournalRecovery:
    """Deterministic prefix recovery result."""

    entries: tuple[JournalEntry, ...]
    head_sha256: bytes
    bytes_consumed: int
    stop_reason: RecoveryStopReason

    def __post_init__(self) -> None:
        seq_entries = validate_sequence_bounds(
            self.entries, "MAX_JOURNAL_ENTRIES", MAX_JOURNAL_ENTRIES
        )
        norm: list[JournalEntry] = []
        for idx, e in enumerate(seq_entries):
            if not isinstance(e, JournalEntry):
                raise BundleError.invalid_input(
                    f"entries[{idx}]",
                    f"expected JournalEntry, got {type(e).__name__}",
                )
            norm.append(e)
        head = _validate_digest32("head_sha256", self.head_sha256)
        bc = validate_u64("bytes_consumed", self.bytes_consumed)
        if bc > MAX_JOURNAL_BYTES:
            raise BundleError.limit_exceeded(
                "MAX_JOURNAL_BYTES", bc, MAX_JOURNAL_BYTES
            )
        if not isinstance(self.stop_reason, RecoveryStopReason):
            raise BundleError.invalid_input(
                "stop_reason",
                f"expected RecoveryStopReason, got {type(self.stop_reason).__name__}",
            )
        object.__setattr__(self, "entries", tuple(norm))
        object.__setattr__(self, "head_sha256", head)


def _compute_entry_sha256(
    seq: int,
    op_kind: JournalOpKind,
    payload: bytes | bytearray | memoryview,
    prev_chain_sha256: bytes,
    budget: WorkBudget,
) -> bytes:
    blocks = max(1, (len(payload) + 64 + 63) // 64)
    budget.charge(blocks)
    h = Sha256Hasher()
    h.update(b"AUD10-JOURNAL-ENTRY-v1\0")
    h.update(struct.pack("<QBI", seq, int(op_kind), len(payload)))
    h.update(payload)
    h.update(prev_chain_sha256)
    return h.finalize()


def _compute_frame_crc32c(
    seq: int,
    op_kind: JournalOpKind,
    payload: bytes | bytearray | memoryview,
    prev_chain_sha256: bytes,
    entry_sha256: bytes,
    budget: WorkBudget,
) -> int:
    total = 77 + len(payload)
    work = max(1, (total + 63) // 64)
    budget.charge(work)
    crc = 0xFFFF_FFFF
    crc = crc32c_update(crc, struct.pack("<QBI", seq, int(op_kind), len(payload)))
    crc = crc32c_update(crc, prev_chain_sha256)
    crc = crc32c_update(crc, entry_sha256)
    crc = crc32c_update(crc, payload)
    return crc ^ 0xFFFF_FFFF


class AutosaveJournal:
    """In-memory checksummed incremental autosave and recovery journal."""

    __slots__ = ("_entries", "_head_sha256")

    def __init__(self) -> None:
        self._entries: list[JournalEntry] = []
        self._head_sha256: bytes = _GENESIS_SHA256

    @classmethod
    def new(cls) -> AutosaveJournal:
        """Construct an empty journal with genesis chain hash."""
        return cls()

    def entries(self) -> tuple[JournalEntry, ...]:
        """Return tuple of all appended entries."""
        return tuple(self._entries)

    def head_sha256(self) -> bytes:
        """Return current chain head SHA-256 (32 zero bytes when empty)."""
        return self._head_sha256

    def append(
        self,
        op_kind: JournalOpKind,
        payload: bytes | bytearray | memoryview,
        budget: WorkBudget | None = None,
    ) -> JournalEntry:
        """Append one checksummed entry under ``budget``."""
        b = resolve_work_budget(budget)
        b.charge(1)
        if not isinstance(op_kind, JournalOpKind):
            raise BundleError.invalid_input(
                "op_kind",
                f"expected JournalOpKind, got {type(op_kind).__name__}",
            )
        if len(self._entries) >= MAX_JOURNAL_ENTRIES:
            raise BundleError.limit_exceeded(
                "MAX_JOURNAL_ENTRIES",
                len(self._entries) + 1,
                MAX_JOURNAL_ENTRIES,
            )
        mv = validate_bytes_input(
            payload,
            "payload",
            MAX_JOURNAL_PAYLOAD_BYTES,
            "MAX_JOURNAL_PAYLOAD_BYTES",
        )
        b.charge_alloc(_ENTRY_HEADER_BYTES + len(mv))

        payload_bytes = bytes(mv)
        seq = len(self._entries)
        prev_chain_sha256 = self._head_sha256
        entry_sha256 = _compute_entry_sha256(
            seq, op_kind, payload_bytes, prev_chain_sha256, b
        )
        frame_crc32c = _compute_frame_crc32c(
            seq, op_kind, payload_bytes, prev_chain_sha256, entry_sha256, b
        )
        entry = JournalEntry(
            seq=seq,
            op_kind=op_kind,
            payload=payload_bytes,
            prev_chain_sha256=prev_chain_sha256,
            entry_sha256=entry_sha256,
            frame_crc32c=frame_crc32c,
        )
        self._head_sha256 = entry_sha256
        self._entries.append(entry)
        return entry

    def encode_bytes(self, budget: WorkBudget | None = None) -> bytes:
        """Encode the entire journal to framed ``AJR1`` bytes under ``budget``."""
        b = resolve_work_budget(budget)
        b.charge(1)
        if len(self._entries) > MAX_JOURNAL_ENTRIES:
            raise BundleError.limit_exceeded(
                "MAX_JOURNAL_ENTRIES", len(self._entries), MAX_JOURNAL_ENTRIES
            )
        total = _JOURNAL_HEADER_BYTES
        expected_prev = _GENESIS_SHA256
        for seq_idx, entry in enumerate(self._entries):
            if entry.seq != seq_idx:
                raise BundleError.sequence_error(seq_idx, entry.seq)
            if len(entry.payload) > MAX_JOURNAL_PAYLOAD_BYTES:
                raise BundleError.limit_exceeded(
                    "MAX_JOURNAL_PAYLOAD_BYTES",
                    len(entry.payload),
                    MAX_JOURNAL_PAYLOAD_BYTES,
                )
            if entry.prev_chain_sha256 != expected_prev:
                raise BundleError.checksum_mismatch(entry.seq)
            expected_sha = _compute_entry_sha256(
                entry.seq,
                entry.op_kind,
                entry.payload,
                entry.prev_chain_sha256,
                b,
            )
            if expected_sha != entry.entry_sha256:
                raise BundleError.checksum_mismatch(entry.seq)
            expected_crc = _compute_frame_crc32c(
                entry.seq,
                entry.op_kind,
                entry.payload,
                entry.prev_chain_sha256,
                entry.entry_sha256,
                b,
            )
            if expected_crc != entry.frame_crc32c:
                raise BundleError.checksum_mismatch(entry.seq)
            expected_prev = entry.entry_sha256
            total += _ENTRY_HEADER_BYTES + len(entry.payload)

        if total > MAX_JOURNAL_BYTES:
            raise BundleError.limit_exceeded(
                "MAX_JOURNAL_BYTES", total, MAX_JOURNAL_BYTES
            )
        b.charge_both(max(1, len(self._entries)), total)

        out = bytearray(_JOURNAL_HEADER_BYTES)
        out[0:4] = _JOURNAL_MAGIC
        struct.pack_into("<H", out, 4, _JOURNAL_VERSION)
        for e in self._entries:
            out.extend(struct.pack("<QBI", e.seq, int(e.op_kind), len(e.payload)))
            out.extend(e.prev_chain_sha256)
            out.extend(e.entry_sha256)
            out.extend(struct.pack("<I", e.frame_crc32c))
            out.extend(e.payload)
        return bytes(out)

    @classmethod
    def verify_bytes_strict(
        cls,
        data: bytes | bytearray | memoryview,
        budget: WorkBudget | None = None,
    ) -> AutosaveJournal:
        """Strictly decode and verify every entry in ``data``; fails closed."""
        rec = cls.recover_from_bytes(data, budget)
        if rec.stop_reason.kind == "CleanEof":
            j = cls()
            j._entries = list(rec.entries)
            j._head_sha256 = rec.head_sha256
            return j
        if rec.stop_reason.kind == "TruncatedTail":
            raise BundleError.invalid_input(
                "journal", "truncated journal frame at tail"
            )
        if rec.stop_reason.kind == "CorruptEntryAt":
            assert rec.stop_reason.seq is not None
            raise BundleError.checksum_mismatch(rec.stop_reason.seq)
        assert rec.stop_reason.expected is not None
        assert rec.stop_reason.actual is not None
        raise BundleError.sequence_error(
            rec.stop_reason.expected, rec.stop_reason.actual
        )

    @classmethod
    def recover_from_bytes(
        cls,
        data: bytes | bytearray | memoryview,
        budget: WorkBudget | None = None,
    ) -> JournalRecovery:
        """Recover the longest contiguous valid entry prefix from ``data``."""
        b = resolve_work_budget(budget)
        b.charge(1)
        mv = validate_bytes_input(
            data, "journal", MAX_JOURNAL_BYTES, "MAX_JOURNAL_BYTES"
        )
        n = len(mv)
        if n < _JOURNAL_HEADER_BYTES:
            raise BundleError.invalid_input(
                "journal", "journal smaller than 6-byte AJR1 header"
            )
        if bytes(mv[:4]) != _JOURNAL_MAGIC:
            raise BundleError.invalid_input(
                "journal", "invalid AJR1 journal magic"
            )
        (version,) = struct.unpack_from("<H", mv, 4)
        if version != _JOURNAL_VERSION:
            raise BundleError.invalid_input(
                "journal", f"unsupported journal version {version}"
            )

        offset = _JOURNAL_HEADER_BYTES
        expected_seq = 0
        expected_prev = _GENESIS_SHA256
        entries: list[JournalEntry] = []
        stop_reason = RecoveryStopReason.clean_eof()

        while offset < n:
            b.charge(1)
            if len(entries) >= MAX_JOURNAL_ENTRIES:
                raise BundleError.limit_exceeded(
                    "MAX_JOURNAL_ENTRIES",
                    len(entries) + 1,
                    MAX_JOURNAL_ENTRIES,
                )
            if offset + _ENTRY_HEADER_BYTES > n:
                stop_reason = RecoveryStopReason.truncated_tail()
                break

            seq, op_raw, payload_len = struct.unpack_from("<QBI", mv, offset)
            if seq != expected_seq:
                stop_reason = RecoveryStopReason.sequence_error_at(
                    expected_seq, seq
                )
                break
            try:
                op_kind = JournalOpKind(op_raw)
            except ValueError:
                stop_reason = RecoveryStopReason.corrupt_entry_at(seq)
                break
            if payload_len > MAX_JOURNAL_PAYLOAD_BYTES:
                stop_reason = RecoveryStopReason.corrupt_entry_at(seq)
                break
            frame_end = offset + _ENTRY_HEADER_BYTES + payload_len
            if frame_end > n:
                stop_reason = RecoveryStopReason.truncated_tail()
                break

            prev_chain_sha256 = bytes(mv[offset + 13 : offset + 45])
            if prev_chain_sha256 != expected_prev:
                stop_reason = RecoveryStopReason.corrupt_entry_at(seq)
                break
            entry_sha256 = bytes(mv[offset + 45 : offset + 77])
            (frame_crc32c,) = struct.unpack_from("<I", mv, offset + 77)
            payload_mv = mv[offset + _ENTRY_HEADER_BYTES : frame_end]

            actual_crc = _compute_frame_crc32c(
                seq, op_kind, payload_mv, prev_chain_sha256, entry_sha256, b
            )
            if actual_crc != frame_crc32c:
                stop_reason = RecoveryStopReason.corrupt_entry_at(seq)
                break
            actual_sha = _compute_entry_sha256(
                seq, op_kind, payload_mv, prev_chain_sha256, b
            )
            if actual_sha != entry_sha256:
                stop_reason = RecoveryStopReason.corrupt_entry_at(seq)
                break

            b.charge_alloc(_ENTRY_HEADER_BYTES + payload_len)
            entries.append(
                JournalEntry(
                    seq=seq,
                    op_kind=op_kind,
                    payload=bytes(payload_mv),
                    prev_chain_sha256=prev_chain_sha256,
                    entry_sha256=entry_sha256,
                    frame_crc32c=frame_crc32c,
                )
            )
            expected_prev = entry_sha256
            expected_seq += 1
            offset = frame_end

        return JournalRecovery(
            entries=tuple(entries),
            head_sha256=expected_prev,
            bytes_consumed=offset,
            stop_reason=stop_reason,
        )

    @classmethod
    def replay_manifest(
        cls,
        base: ProjectManifest,
        entries: Sequence[JournalEntry],
        budget: WorkBudget | None = None,
    ) -> ProjectManifest:
        """Replay a sequence of verified journal entries onto ``base``."""
        b = resolve_work_budget(budget)
        b.charge(1)
        if not isinstance(base, ProjectManifest):
            raise BundleError.invalid_input(
                "base", f"expected ProjectManifest, got {type(base).__name__}"
            )
        seq_entries = validate_sequence_bounds(
            entries, "MAX_JOURNAL_ENTRIES", MAX_JOURNAL_ENTRIES
        )
        for idx, e in enumerate(seq_entries):
            if not isinstance(e, JournalEntry):
                raise BundleError.invalid_input(
                    f"entries[{idx}]",
                    f"expected JournalEntry, got {type(e).__name__}",
                )

        if (
            seq_entries
            and isinstance(seq_entries[0], JournalEntry)
            and seq_entries[0].op_kind is JournalOpKind.CHECKPOINT_MANIFEST
        ):
            manifest = ProjectManifest.new(
                "checkpoint-pending", 48_000, EdlFrameRate.FPS_30, 0
            )
        else:
            assets_bytes = sum(
                128
                + len(a.asset_id.encode("ascii"))
                + len(a.rel_path.as_str().encode("utf-8"))
                for a in base.assets
            )
            labels_bytes = sum(
                32 + len(lbl.text.encode("utf-8")) for lbl in base.labels
            )
            edl_bytes = 0
            if base.edl is not None:
                edl_bytes = len(base.edl.title.encode("utf-8")) + sum(
                    128
                    + len(ev.reel.encode("ascii"))
                    + len(ev.track.encode("ascii"))
                    + (len(ev.clip_name.encode("utf-8")) if ev.clip_name else 0)
                    + (len(ev.comment.encode("utf-8")) if ev.comment else 0)
                    for ev in base.edl.events
                )
            clone_bytes = (
                len(base.schema_version.encode("utf-8"))
                + len(base.project_name.encode("utf-8"))
                + assets_bytes
                + labels_bytes
                + edl_bytes
            )
            clone_work = (
                1
                + len(base.assets)
                + len(base.labels)
                + (len(base.edl.events) if base.edl is not None else 0)
            )
            b.charge_both(clone_work, clone_bytes)
            manifest = ProjectManifest(
                project_name=base.project_name,
                sample_rate_hz=base.sample_rate_hz,
                frame_rate=base.frame_rate,
                tracks_count=base.tracks_count,
                schema_version=base.schema_version,
                assets=list(base.assets),
                labels=list(base.labels),
                edl=base.edl,
            )

        expected_prev = _GENESIS_SHA256
        for seq_idx, entry in enumerate(seq_entries):
            assert isinstance(entry, JournalEntry)
            b.charge(1)
            if entry.seq != seq_idx:
                raise BundleError.sequence_error(seq_idx, entry.seq)
            if len(entry.payload) > MAX_JOURNAL_PAYLOAD_BYTES:
                raise BundleError.limit_exceeded(
                    "MAX_JOURNAL_PAYLOAD_BYTES",
                    len(entry.payload),
                    MAX_JOURNAL_PAYLOAD_BYTES,
                )
            if entry.prev_chain_sha256 != expected_prev:
                raise BundleError.checksum_mismatch(entry.seq)
            expected_sha = _compute_entry_sha256(
                entry.seq,
                entry.op_kind,
                entry.payload,
                entry.prev_chain_sha256,
                b,
            )
            if expected_sha != entry.entry_sha256:
                raise BundleError.checksum_mismatch(entry.seq)
            expected_crc = _compute_frame_crc32c(
                entry.seq,
                entry.op_kind,
                entry.payload,
                entry.prev_chain_sha256,
                entry.entry_sha256,
                b,
            )
            if expected_crc != entry.frame_crc32c:
                raise BundleError.checksum_mismatch(entry.seq)

            if entry.op_kind is JournalOpKind.CHECKPOINT_MANIFEST:
                manifest = ProjectManifest.from_json_bytes(entry.payload, b)
            elif entry.op_kind is JournalOpKind.ADD_ASSET:
                val = parse_json_budgeted(entry.payload, b)
                asset = AssetRef.from_json_value(val, b)
                manifest.add_asset(asset, b)
            elif entry.op_kind is JournalOpKind.REMOVE_ASSET:
                try:
                    asset_id = entry.payload.decode("utf-8")
                except UnicodeDecodeError as exc:
                    raise BundleError.invalid_input(
                        "asset_id", "RemoveAsset payload must be UTF-8"
                    ) from exc
                manifest.remove_asset(asset_id, b)
            elif entry.op_kind is JournalOpKind.UPDATE_METADATA:
                val = parse_json_budgeted(entry.payload, b)
                if not isinstance(val, dict):
                    raise BundleError.invalid_input(
                        "metadata",
                        "UpdateMetadata payload must be a JSON object",
                    )
                if not val:
                    raise BundleError.invalid_input(
                        "metadata", "UpdateMetadata payload must not be empty"
                    )
                for key in val:
                    if key not in ("project_name", "tracks_count"):
                        raise BundleError.invalid_input(
                            "metadata", f"unknown metadata key '{key}'"
                        )
                if "project_name" in val:
                    name = val["project_name"]
                    if not isinstance(name, str):
                        raise BundleError.invalid_input(
                            "project_name", "project_name must be a string"
                        )
                    validate_project_name(name)
                    manifest.project_name = name
                if "tracks_count" in val:
                    tracks = val["tracks_count"]
                    if (
                        isinstance(tracks, bool)
                        or not isinstance(tracks, int)
                        or tracks < 0
                    ):
                        raise BundleError.invalid_input(
                            "tracks_count",
                            "tracks_count must be an unsigned integer",
                        )
                    if tracks > MAX_TRACKS:
                        raise BundleError.limit_exceeded(
                            "MAX_TRACKS", tracks, MAX_TRACKS
                        )
                    manifest.tracks_count = tracks
            elif entry.op_kind is JournalOpKind.ADD_LABEL:
                try:
                    txt = entry.payload.decode("utf-8")
                except UnicodeDecodeError as exc:
                    raise BundleError.invalid_input(
                        "labels", "AddLabel payload must be UTF-8"
                    ) from exc
                parsed = parse_audacity_labels(txt, b)
                if len(manifest.labels) + len(parsed) > MAX_LABELS:
                    raise BundleError.limit_exceeded(
                        "MAX_LABELS",
                        len(manifest.labels) + len(parsed),
                        MAX_LABELS,
                    )
                if (
                    manifest.labels
                    and parsed
                    and parsed[0].start_sec < manifest.labels[-1].start_sec
                ):
                    raise BundleError.malformed_exchange(
                        1, "appended label precedes existing label start_sec"
                    )
                manifest.labels.extend(parsed)
            else:
                try:
                    edl_txt = entry.payload.decode("utf-8")
                except UnicodeDecodeError as exc:
                    raise BundleError.invalid_input(
                        "edl", "UpdateEdl payload must be UTF-8"
                    ) from exc
                manifest.edl = parse_cmx3600_edl(
                    edl_txt, manifest.frame_rate, b
                )

            expected_prev = entry.entry_sha256

        return manifest
