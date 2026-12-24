"""Transactional non-destructive piece-table audio editor (``AudioDocument``),
gap-free comping (``CompRegion``), command-pattern undo/redo stack, and
loudness/peak normalization (``AUD01``).

Every mutating operation validates preconditions and builds the next piece table
in local variables before committing, guaranteeing strict transactional
atomicity on error.
"""

from __future__ import annotations

import math
from collections import deque
from collections.abc import Sequence
from dataclasses import dataclass

from audio_edit_core.buffer import AudioSource, BufferId
from audio_edit_core.edit import (
    AudioClipboard,
    AudioPiece,
    AudioPieceNode,
    CrossfadeCurve,
    CrossfadePiece,
    FadeKind,
    SilencePiece,
    SourceSpan,
    coalesce_pieces,
    invert_piece_list,
    reverse_piece_list,
    scale_piece_list_gain,
    slice_piece_list,
    sum_piece_frames,
    validate_piece_list_budget,
)
from audio_edit_core.error import (
    MAX_BUFFERS,
    MAX_GAIN,
    MAX_PIECES,
    MAX_RENDER_WORK_FRAMES,
    MAX_TOTAL_FRAMES,
    MAX_UNDO_DEPTH,
    MAX_XFADE_DEPTH,
    U64_MAX,
    EditError,
    canonicalize_sample,
    validate_channel_count,
    validate_gain,
    validate_sample_rate,
    validate_signed_int,
    validate_u64,
)
from audio_edit_core.render import (
    RENDER_CHUNK_FRAMES,
    encode_wav_bytes,
    render_range_from_pieces,
    validate_wav_export_limits,
)
from audio_edit_core.warrant_ops import (
    cut_length_after,
    paste_length_after,
    snap_window_bounds,
    split_piece_bounds,
    validate_range_u64,
    validate_xfade_u64,
)


@dataclass(frozen=True, slots=True)
class _TimelineSnapshot:
    pieces: tuple[AudioPieceNode, ...]
    total_frames: int
    command: str


@dataclass(frozen=True, slots=True)
class EditCommand:
    """Recorded command entry on an ``UndoRedoCommandStack``."""

    name: str
    pieces_before: tuple[AudioPieceNode, ...]
    total_before: int
    pieces_after: tuple[AudioPieceNode, ...]
    total_after: int

    def __post_init__(self) -> None:
        if not isinstance(self.name, str) or not self.name:
            raise EditError.invalid_parameter("name", "must be a non-empty string")
        for attr in ("pieces_before", "pieces_after"):
            seq = getattr(self, attr)
            if isinstance(seq, (str, bytes, bytearray)) or not isinstance(
                seq, Sequence
            ):
                raise EditError.invalid_parameter(
                    attr, f"{attr} must be a sequence of AudioPieceNode"
                )
            tup = tuple(seq)
            for p in tup:
                if not isinstance(p, (SourceSpan, SilencePiece, CrossfadePiece)):
                    raise EditError.invalid_parameter(
                        attr, f"{attr} must contain only AudioPieceNode"
                    )
            object.__setattr__(self, attr, tup)
        tb = validate_u64(self.total_before, "total_before", field="total_before")
        ta = validate_u64(self.total_after, "total_after", field="total_after")
        if tb > MAX_TOTAL_FRAMES or ta > MAX_TOTAL_FRAMES:
            raise EditError.limit_exceeded(
                "MAX_TOTAL_FRAMES", max(tb, ta), MAX_TOTAL_FRAMES
            )


class UndoRedoCommandStack:
    """Bounded undo/redo command stack capped at ``MAX_UNDO_DEPTH`` (``256``)."""

    __slots__ = ("_undo", "_redo")

    def __init__(self) -> None:
        self._undo: deque[EditCommand] = deque()
        self._redo: deque[EditCommand] = deque()

    def undo_depth(self) -> int:
        """Number of commands available to undo."""
        return len(self._undo)

    def redo_depth(self) -> int:
        """Number of commands available to redo."""
        return len(self._redo)

    def can_undo(self) -> bool:
        """Return ``True`` when at least one undoable command exists."""
        return bool(self._undo)

    def can_redo(self) -> bool:
        """Return ``True`` when at least one redoable command exists."""
        return bool(self._redo)

    def undo_names(self) -> tuple[str, ...]:
        """Return command names in the undo stack from oldest to newest."""
        return tuple(cmd.name for cmd in self._undo)

    def redo_names(self) -> tuple[str, ...]:
        """Return command names in the redo stack from oldest to newest."""
        return tuple(cmd.name for cmd in self._redo)

    def push(self, command: EditCommand) -> None:
        """Push a newly executed command, evicting oldest if at ``MAX_UNDO_DEPTH``."""
        if not isinstance(command, EditCommand):
            raise EditError.invalid_parameter("command", "must be an EditCommand")
        if len(self._undo) >= MAX_UNDO_DEPTH:
            self._undo.popleft()
        self._undo.append(command)
        self._redo.clear()

    def pop_undo(self) -> EditCommand:
        """Pop the most recent command to undo and move it to redo."""
        if not self._undo:
            raise EditError.empty_undo_stack()
        cmd = self._undo.pop()
        if len(self._redo) >= MAX_UNDO_DEPTH:
            self._redo.popleft()
        self._redo.append(cmd)
        return cmd

    def pop_redo(self) -> EditCommand:
        """Pop the most recently undone command to redo and move it to undo."""
        if not self._redo:
            raise EditError.empty_redo_stack()
        cmd = self._redo.pop()
        if len(self._undo) >= MAX_UNDO_DEPTH:
            self._undo.popleft()
        self._undo.append(cmd)
        return cmd


@dataclass(frozen=True, slots=True)
class CompRegion:
    """Take selection descriptor for gap-free comping via ``comp_takes``."""

    buffer_id: BufferId
    start_frame: int
    len_frames: int
    gain: float = 1.0

    def __post_init__(self) -> None:
        if not isinstance(self.buffer_id, BufferId):
            raise EditError.invalid_parameter("buffer_id", "must be a BufferId")
        sf = validate_u64(self.start_frame, "start_frame", field="start_frame")
        lf = validate_u64(self.len_frames, "len_frames", field="len_frames")
        if lf == 0 or lf > MAX_TOTAL_FRAMES:
            raise EditError.invalid_parameter(
                "len_frames", f"len_frames {lf} out of [1, {MAX_TOTAL_FRAMES}]"
            )
        if sf + lf > U64_MAX:
            raise EditError.arithmetic_overflow("comp region end")
        object.__setattr__(self, "gain", validate_gain(self.gain))


class _KWeightingChannel:
    """Self-contained ITU-R BS.1770-4 K-weighting two-stage biquad filter."""

    __slots__ = (
        "_s_b0",
        "_s_b1",
        "_s_b2",
        "_s_a1",
        "_s_a2",
        "_h_b0",
        "_h_b1",
        "_h_b2",
        "_h_a1",
        "_h_a2",
        "_sz1",
        "_sz2",
        "_hz1",
        "_hz2",
    )

    def __init__(self, sample_rate_hz: int) -> None:
        fs = float(sample_rate_hz)
        # Stage 1: pre-filter high-shelf (+3.9998 dB around 1681.97 Hz)
        db = 3.999843853973347
        f0 = 1681.974450955533
        q1 = 0.7071752369554196
        k1 = math.tan(math.pi * f0 / fs)
        vh = 10.0 ** (db / 20.0)
        vb = vh ** 0.4996667741545416
        a0_1 = 1.0 + k1 / q1 + k1 * k1
        self._s_b0 = (vh + vb * k1 / q1 + k1 * k1) / a0_1
        self._s_b1 = 2.0 * (k1 * k1 - vh) / a0_1
        self._s_b2 = (vh - vb * k1 / q1 + k1 * k1) / a0_1
        self._s_a1 = 2.0 * (k1 * k1 - 1.0) / a0_1
        self._s_a2 = (1.0 - k1 / q1 + k1 * k1) / a0_1

        # Stage 2: RLB high-pass (~38.135 Hz)
        f2 = 38.13547087602444
        q2 = 0.5003270373238773
        k2 = math.tan(math.pi * f2 / fs)
        a0_2 = 1.0 + k2 / q2 + k2 * k2
        self._h_b0 = 1.0 / a0_2
        self._h_b1 = -2.0 / a0_2
        self._h_b2 = 1.0 / a0_2
        self._h_a1 = 2.0 * (k2 * k2 - 1.0) / a0_2
        self._h_a2 = (1.0 - k2 / q2 + k2 * k2) / a0_2

        self._sz1 = 0.0
        self._sz2 = 0.0
        self._hz1 = 0.0
        self._hz2 = 0.0

    def step(self, x: float) -> float:
        y1 = self._s_b0 * x + self._sz1
        self._sz1 = self._s_b1 * x - self._s_a1 * y1 + self._sz2
        self._sz2 = self._s_b2 * x - self._s_a2 * y1

        y2 = self._h_b0 * y1 + self._hz1
        self._hz1 = self._h_b1 * y1 - self._h_a1 * y2 + self._hz2
        self._hz2 = self._h_b2 * y1 - self._h_a2 * y2
        return y2


class AudioDocument:
    """Non-destructive multi-channel piece-table audio clip editor (``AUD01``)."""

    __slots__ = (
        "_sample_rate_hz",
        "_channel_count",
        "_sources",
        "_pieces",
        "_total_frames",
        "_undo_stack",
        "_redo_stack",
    )

    def __init__(self, sample_rate_hz: int, channel_count: int) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        ch = validate_channel_count(channel_count)
        self._sample_rate_hz: int = sr
        self._channel_count: int = ch
        self._sources: list[AudioSource] = []
        self._pieces: list[AudioPieceNode] = []
        self._total_frames: int = 0
        self._undo_stack: deque[_TimelineSnapshot] = deque()
        self._redo_stack: deque[_TimelineSnapshot] = deque()

    @classmethod
    def new(cls, sample_rate_hz: int, channel_count: int) -> AudioDocument:
        """Construct an empty ``AudioDocument``."""
        return cls(sample_rate_hz, channel_count)

    @classmethod
    def from_source(cls, source: AudioSource) -> AudioDocument:
        """Construct an ``AudioDocument`` initialized with one backing source."""
        if not isinstance(source, AudioSource):
            raise EditError.invalid_parameter("source", "must be an AudioSource")
        doc = cls(source.sample_rate_hz(), source.channel_count())
        length = source.len_frames()
        bid = doc.add_source(source)
        doc._pieces.append(
            SourceSpan(
                buffer_id=bid,
                start_frame=0,
                len_frames=length,
                reversed=False,
                inverted=False,
                gain=1.0,
            )
        )
        doc._total_frames = length
        return doc

    @classmethod
    def comp_takes(
        cls,
        sample_rate_hz: int,
        channel_count: int,
        sources: Sequence[AudioSource],
        regions: Sequence[CompRegion],
        *,
        crossfade_frames: int = 0,
        curve: CrossfadeCurve = CrossfadeCurve.EQUAL_POWER,
    ) -> AudioDocument:
        """Assemble a gap-free comped timeline from multiple aligned take ``regions``.

        Validates that all sources match ``(sample_rate_hz, channel_count)``,
        that ``regions`` is non-empty, and optionally places smooth crossfades of
        ``crossfade_frames`` at take boundaries without introducing gaps.
        """
        doc = cls(sample_rate_hz, channel_count)
        if isinstance(sources, (str, bytes, bytearray)) or not isinstance(
            sources, Sequence
        ):
            raise EditError.invalid_parameter(
                "sources", "sources must be a sequence of AudioSource"
            )
        if len(sources) > MAX_BUFFERS:
            raise EditError.limit_exceeded(
                "MAX_BUFFERS", len(sources), MAX_BUFFERS
            )
        for src in sources:
            doc.add_source(src)
        if isinstance(regions, (str, bytes, bytearray)) or not isinstance(
            regions, Sequence
        ):
            raise EditError.invalid_parameter(
                "regions", "regions must be a sequence of CompRegion"
            )
        if not regions:
            raise EditError.invalid_parameter(
                "regions", "comp_takes requires at least one CompRegion"
            )
        if len(regions) > MAX_PIECES:
            raise EditError.limit_exceeded(
                "MAX_PIECES", len(regions), MAX_PIECES
            )
        xf_len = validate_u64(
            crossfade_frames, "crossfade_frames", field="crossfade_frames"
        )
        if xf_len > 0:
            validate_xfade_u64(xf_len)
        if not isinstance(curve, CrossfadeCurve):
            raise EditError.invalid_parameter("curve", "must be a CrossfadeCurve")

        pieces: list[AudioPieceNode] = []
        for idx, reg in enumerate(regions):
            if not isinstance(reg, CompRegion):
                raise EditError.invalid_parameter("regions", "must be CompRegion")
            bid_val = reg.buffer_id.as_u32()
            if bid_val >= len(doc._sources):
                raise EditError.not_found("AudioSource", bid_val)
            src = doc._sources[bid_val]
            validate_gain(reg.gain)
            validate_range_u64(reg.start_frame, reg.len_frames, src.len_frames())
            span = SourceSpan(
                buffer_id=reg.buffer_id,
                start_frame=reg.start_frame,
                len_frames=reg.len_frames,
                gain=reg.gain,
            )
            pieces.append(span)
            if xf_len > 0 and idx > 0 and len(pieces) >= 2:
                prev_piece = pieces[-2]
                cur_piece = pieces[-1]
                if prev_piece.len_frames >= xf_len and cur_piece.len_frames >= xf_len:
                    pieces.pop()
                    pieces.pop()
                    if prev_piece.len_frames > xf_len:
                        pieces.append(
                            AudioPiece.slice(
                                prev_piece, 0, prev_piece.len_frames - xf_len
                            )
                        )
                    xf_left = AudioPiece.slice(
                        prev_piece, prev_piece.len_frames - xf_len, xf_len
                    )
                    xf_right = AudioPiece.slice(cur_piece, 0, xf_len)
                    pieces.append(
                        CrossfadePiece(
                            left=(xf_left,),
                            right=(xf_right,),
                            len_frames=xf_len,
                            curve=curve,
                            window_start=0,
                            total_xfade_frames=xf_len,
                        )
                    )
                    if cur_piece.len_frames > xf_len:
                        pieces.append(
                            AudioPiece.slice(
                                cur_piece, xf_len, cur_piece.len_frames - xf_len
                            )
                        )

        coalesced = coalesce_pieces(pieces)
        total = sum_piece_frames(coalesced)
        validate_piece_list_budget(coalesced)
        doc._pieces = coalesced
        doc._total_frames = total
        return doc

    def sample_rate_hz(self) -> int:
        """Return document sample rate in Hertz."""
        return self._sample_rate_hz

    def channel_count(self) -> int:
        """Return document channel count."""
        return self._channel_count

    def total_frames(self) -> int:
        """Return total timeline duration in frames."""
        return self._total_frames

    def piece_count(self) -> int:
        """Return number of top-level pieces in the timeline."""
        return len(self._pieces)

    def node_count(self) -> int:
        """Return total piece nodes (including nested crossfade children)."""
        return validate_piece_list_budget(self._pieces)

    def buffer_count(self) -> int:
        """Return number of registered backing buffers."""
        return len(self._sources)

    def undo_depth(self) -> int:
        """Return current number of entries on the undo stack."""
        return len(self._undo_stack)

    def redo_depth(self) -> int:
        """Return current number of entries on the redo stack."""
        return len(self._redo_stack)

    def undo_history(self) -> tuple[str, ...]:
        """Return command labels on the undo stack from oldest to newest."""
        return tuple(s.command for s in self._undo_stack)

    def redo_history(self) -> tuple[str, ...]:
        """Return command labels on the redo stack from oldest to newest."""
        return tuple(s.command for s in self._redo_stack)

    def pieces(self) -> tuple[AudioPieceNode, ...]:
        """Return immutable view of top-level pieces."""
        return tuple(self._pieces)

    def get_source(self, buffer_id: BufferId) -> AudioSource | None:
        """Return registered ``AudioSource`` by ``BufferId``, or ``None``."""
        if not isinstance(buffer_id, BufferId):
            raise EditError.invalid_parameter("buffer_id", "must be a BufferId")
        idx = buffer_id.as_u32()
        if idx >= len(self._sources):
            return None
        return self._sources[idx]

    def add_source(self, source: AudioSource) -> BufferId:
        """Register an immutable ``AudioSource`` without inserting it onto timeline."""
        if not isinstance(source, AudioSource):
            raise EditError.invalid_parameter("source", "must be an AudioSource")
        self._check_source_compat(source)
        if len(self._sources) >= MAX_BUFFERS:
            raise EditError.limit_exceeded(
                "MAX_BUFFERS", len(self._sources) + 1, MAX_BUFFERS
            )
        bid = BufferId(len(self._sources))
        self._sources.append(source)
        return bid

    def append_source(self, source: AudioSource) -> BufferId:
        """Atomically register an ``AudioSource`` and append it to the timeline."""
        if not isinstance(source, AudioSource):
            raise EditError.invalid_parameter("source", "must be an AudioSource")
        self._check_source_compat(source)
        if len(self._sources) >= MAX_BUFFERS:
            raise EditError.limit_exceeded(
                "MAX_BUFFERS", len(self._sources) + 1, MAX_BUFFERS
            )
        add_len = source.len_frames()
        next_total = paste_length_after(
            self._total_frames, self._total_frames, add_len
        ).frames
        next_id = BufferId(len(self._sources))
        next_pieces = list(self._pieces)
        next_pieces.append(
            SourceSpan(
                buffer_id=next_id,
                start_frame=0,
                len_frames=add_len,
                reversed=False,
                inverted=False,
                gain=1.0,
            )
        )
        next_pieces = coalesce_pieces(next_pieces)
        validate_piece_list_budget(next_pieces)

        self._sources.append(source)
        self._commit_edit(next_pieces, next_total, "append_source")
        return next_id

    def insert_buffer_span(
        self,
        at: int,
        buffer_id: BufferId,
        start_frame: int,
        len_frames: int,
        gain: float = 1.0,
    ) -> None:
        """Insert a slice of a registered buffer at timeline frame ``at``."""
        clean_gain = validate_gain(gain)
        if not isinstance(buffer_id, BufferId):
            raise EditError.invalid_parameter("buffer_id", "must be a BufferId")
        bid = buffer_id.as_u32()
        if bid >= len(self._sources):
            raise EditError.not_found("AudioSource", bid)
        src = self._sources[bid]
        validate_range_u64(start_frame, len_frames, src.len_frames())
        next_total = paste_length_after(self._total_frames, at, len_frames).frames

        span = SourceSpan(
            buffer_id=buffer_id,
            start_frame=start_frame,
            len_frames=len_frames,
            reversed=False,
            inverted=False,
            gain=clean_gain,
        )
        next_pieces = coalesce_pieces(self._build_insert_pieces(at, [span]))
        validate_piece_list_budget(next_pieces)
        self._commit_edit(next_pieces, next_total, "insert_buffer_span")

    def copy(self, start: int, length: int) -> AudioClipboard:
        """Copy ``[start, start + length)`` into an ``AudioClipboard``."""
        validate_range_u64(start, length, self._total_frames)
        pieces = slice_piece_list(self._pieces, start, length)
        return AudioClipboard(
            self._sample_rate_hz,
            self._channel_count,
            length,
            pieces,
        )

    def cut(self, start: int, length: int) -> AudioClipboard:
        """Cut ``[start, start + length)`` and return ``AudioClipboard``."""
        next_total = cut_length_after(self._total_frames, start, length).frames
        cut_pieces = slice_piece_list(self._pieces, start, length)
        end = start + length
        next_pieces: list[AudioPieceNode] = []
        if start > 0:
            next_pieces.extend(slice_piece_list(self._pieces, 0, start))
        if end < self._total_frames:
            next_pieces.extend(
                slice_piece_list(self._pieces, end, self._total_frames - end)
            )
        next_pieces = coalesce_pieces(next_pieces)
        validate_piece_list_budget(next_pieces)
        self._commit_edit(next_pieces, next_total, "cut")
        return AudioClipboard(
            self._sample_rate_hz,
            self._channel_count,
            length,
            cut_pieces,
        )

    def ripple_delete(self, start: int, length: int) -> None:
        """Remove ``[start, start + length)`` and ripple-shift later clips left."""
        next_total = cut_length_after(self._total_frames, start, length).frames
        end = start + length
        next_pieces: list[AudioPieceNode] = []
        if start > 0:
            next_pieces.extend(slice_piece_list(self._pieces, 0, start))
        if end < self._total_frames:
            next_pieces.extend(
                slice_piece_list(self._pieces, end, self._total_frames - end)
            )
        next_pieces = coalesce_pieces(next_pieces)
        validate_piece_list_budget(next_pieces)
        self._commit_edit(next_pieces, next_total, "ripple_delete")

    def paste(self, at: int, clipboard: AudioClipboard) -> None:
        """Paste ``clipboard`` at timeline frame ``at``."""
        if not isinstance(clipboard, AudioClipboard):
            raise EditError.invalid_parameter("clipboard", "must be an AudioClipboard")
        if clipboard.sample_rate_hz() != self._sample_rate_hz:
            raise EditError.invalid_parameter(
                "sample_rate_hz",
                f"clipboard sample rate {clipboard.sample_rate_hz()} Hz does not "
                f"match document {self._sample_rate_hz} Hz",
            )
        if clipboard.channel_count() != self._channel_count:
            raise EditError.invalid_parameter(
                "channel_count",
                f"clipboard channels {clipboard.channel_count()} does not match "
                f"document {self._channel_count}",
            )
        actual_len = sum_piece_frames(clipboard.pieces())
        if actual_len != clipboard.len_frames():
            raise EditError.invalid_parameter(
                "clipboard", "clipboard piece lengths do not sum to len_frames"
            )
        next_total = paste_length_after(
            self._total_frames, at, clipboard.len_frames()
        ).frames
        self._validate_piece_tree(clipboard.pieces())
        next_pieces = coalesce_pieces(self._build_insert_pieces(at, clipboard.pieces()))
        validate_piece_list_budget(next_pieces)
        self._commit_edit(next_pieces, next_total, "paste")

    def ripple_insert(self, at: int, clipboard: AudioClipboard) -> None:
        """Insert ``clipboard`` at ``at`` and ripple-shift later clips right."""
        self.paste(at, clipboard)

    def split(self, at: int) -> None:
        """Split the piece containing ``at`` (``0 < at < total_frames``)."""
        pos = validate_u64(at, "split position", field="at")
        if self._total_frames < 2 or pos == 0 or pos >= self._total_frames:
            raise EditError.invalid_parameter(
                "at", "split point must lie strictly inside (0, total_frames)"
            )
        next_pieces: list[AudioPieceNode] = []
        cursor = 0
        for piece in self._pieces:
            p_len = piece.len_frames
            p_end = cursor + p_len
            if pos > cursor and pos < p_end:
                left_len, right_len = split_piece_bounds(cursor, p_len, pos)
                next_pieces.append(AudioPiece.slice(piece, 0, left_len))
                next_pieces.append(AudioPiece.slice(piece, left_len, right_len))
            else:
                next_pieces.append(piece)
            cursor = p_end
        validate_piece_list_budget(next_pieces)
        self._commit_edit(next_pieces, self._total_frames, "split")

    def trim(self, start: int, length: int) -> None:
        """Trim the timeline to keep only ``[start, start + length)``."""
        validate_range_u64(start, length, self._total_frames)
        next_pieces = coalesce_pieces(slice_piece_list(self._pieces, start, length))
        validate_piece_list_budget(next_pieces)
        self._commit_edit(next_pieces, length, "trim")

    def silence(self, start: int, length: int) -> None:
        """Replace ``[start, start + length)`` with pure digital silence."""
        validate_range_u64(start, length, self._total_frames)
        replacement = [SilencePiece(len_frames=length)]
        next_pieces = coalesce_pieces(
            self._build_replace_pieces(start, length, replacement)
        )
        validate_piece_list_budget(next_pieces)
        self._commit_edit(next_pieces, self._total_frames, "silence")

    def reverse(self, start: int, length: int) -> None:
        """Non-destructively reverse ``[start, start + length)``."""
        validate_range_u64(start, length, self._total_frames)
        target = slice_piece_list(self._pieces, start, length)
        reversed_target = reverse_piece_list(target)
        next_pieces = coalesce_pieces(
            self._build_replace_pieces(start, length, reversed_target)
        )
        validate_piece_list_budget(next_pieces)
        self._commit_edit(next_pieces, self._total_frames, "reverse")

    def invert(self, start: int, length: int) -> None:
        """Non-destructively phase-invert ``[start, start + length)``."""
        validate_range_u64(start, length, self._total_frames)
        target = slice_piece_list(self._pieces, start, length)
        inverted_target = invert_piece_list(target)
        next_pieces = coalesce_pieces(
            self._build_replace_pieces(start, length, inverted_target)
        )
        validate_piece_list_budget(next_pieces)
        self._commit_edit(next_pieces, self._total_frames, "invert")

    def slip(self, start: int, length: int, delta_frames: int) -> None:
        """Slip backing source offsets inside ``[start, start + length)``.

        Preserves timeline position and duration while sliding the underlying
        audio content inside its backing buffer(s). Fails closed if any leaf
        ``SourceSpan`` would move outside ``[0, source.len_frames()]``.
        """
        validate_range_u64(start, length, self._total_frames)
        delta = validate_signed_int(delta_frames, "delta_frames")
        if delta == 0:
            return
        target = slice_piece_list(self._pieces, start, length)
        slipped = self._slip_piece_list(target, delta)
        next_pieces = coalesce_pieces(
            self._build_replace_pieces(start, length, slipped)
        )
        validate_piece_list_budget(next_pieces)
        self._commit_edit(next_pieces, self._total_frames, "slip")

    def roll_edit(self, at: int, delta_frames: int) -> None:
        """Roll edit boundary at ``at`` by ``delta_frames``, preserving total duration.

        - ``delta_frames > 0`` extends the piece ending at ``at`` rightward by
          ``delta_frames`` and trims ``delta_frames`` from ``[at, at + delta_frames)``.
        - ``delta_frames < 0`` trims ``|delta_frames|`` from ``[at - d, at)`` and
          extends the piece starting at ``at`` leftward into ``[at - d, at)``.
        """
        pos = validate_u64(at, "roll_edit position", field="at")
        delta = validate_signed_int(delta_frames, "delta_frames")
        if pos == 0 or pos >= self._total_frames:
            raise EditError.invalid_parameter(
                "at", "roll_edit boundary must lie strictly inside (0, total_frames)"
            )
        if delta == 0:
            return

        if delta > 0:
            if pos + delta >= self._total_frames:
                raise EditError.out_of_bounds(
                    "roll_edit positive delta exceeds right region"
                )
            left_piece, _ = self._piece_at_end(pos)
            ext = self._extend_piece_right(left_piece, delta)
            next_pieces: list[AudioPieceNode] = []
            next_pieces.extend(slice_piece_list(self._pieces, 0, pos))
            next_pieces.append(ext)
            rem = self._total_frames - (pos + delta)
            if rem > 0:
                next_pieces.extend(slice_piece_list(self._pieces, pos + delta, rem))
        else:
            d = -delta
            if d >= pos:
                raise EditError.out_of_bounds(
                    "roll_edit negative delta exceeds left region"
                )
            right_piece, _ = self._piece_at_start(pos)
            ext = self._extend_piece_left(right_piece, d)
            next_pieces = []
            if pos - d > 0:
                next_pieces.extend(slice_piece_list(self._pieces, 0, pos - d))
            next_pieces.append(ext)
            next_pieces.extend(
                slice_piece_list(self._pieces, pos, self._total_frames - pos)
            )

        next_pieces = coalesce_pieces(next_pieces)
        validate_piece_list_budget(next_pieces)
        self._commit_edit(next_pieces, self._total_frames, "roll_edit")

    def slide(self, start: int, length: int, delta_frames: int) -> None:
        """Slide ``[start, start + length)`` by ``delta_frames``, keeping total frames.

        Neighbors before and after the region absorb the delta cleanly (expanding
        from backing headroom or silence on one side, trimming on the other).
        """
        validate_range_u64(start, length, self._total_frames)
        delta = validate_signed_int(delta_frames, "delta_frames")
        if delta == 0:
            return
        end = start + length
        target = slice_piece_list(self._pieces, start, length)

        if delta > 0:
            if start == 0:
                raise EditError.out_of_bounds(
                    "slide right requires a preceding region to expand"
                )
            if end + delta > self._total_frames:
                raise EditError.out_of_bounds(
                    "slide right exceeds following timeline frames"
                )
            left_piece, _ = self._piece_at_end(start)
            left_ext = self._extend_piece_right(left_piece, delta)
            next_pieces: list[AudioPieceNode] = []
            next_pieces.extend(slice_piece_list(self._pieces, 0, start))
            next_pieces.append(left_ext)
            next_pieces.extend(target)
            tail_start = end + delta
            if tail_start < self._total_frames:
                next_pieces.extend(
                    slice_piece_list(
                        self._pieces, tail_start, self._total_frames - tail_start
                    )
                )
        else:
            d = -delta
            if end == self._total_frames:
                raise EditError.out_of_bounds(
                    "slide left requires a following region to expand"
                )
            if d > start:
                raise EditError.out_of_bounds(
                    "slide left exceeds preceding timeline frames"
                )
            right_piece, _ = self._piece_at_start(end)
            right_ext = self._extend_piece_left(right_piece, d)
            next_pieces = []
            if start - d > 0:
                next_pieces.extend(slice_piece_list(self._pieces, 0, start - d))
            next_pieces.extend(target)
            next_pieces.append(right_ext)
            next_pieces.extend(
                slice_piece_list(self._pieces, end, self._total_frames - end)
            )

        next_pieces = coalesce_pieces(next_pieces)
        validate_piece_list_budget(next_pieces)
        self._commit_edit(next_pieces, self._total_frames, "slide")

    def apply_fade(
        self,
        start: int,
        length: int,
        kind: FadeKind,
        curve: CrossfadeCurve,
    ) -> None:
        """Apply a non-destructive fade over ``[start, start + length)``."""
        if not isinstance(kind, FadeKind):
            raise EditError.invalid_parameter("kind", "must be a FadeKind")
        if not isinstance(curve, CrossfadeCurve):
            raise EditError.invalid_parameter("curve", "must be a CrossfadeCurve")
        validate_xfade_u64(length)
        validate_range_u64(start, length, self._total_frames)
        target = slice_piece_list(self._pieces, start, length)

        if kind is FadeKind.FADE_IN:
            left: tuple[AudioPieceNode, ...] = (SilencePiece(len_frames=length),)
            right: tuple[AudioPieceNode, ...] = tuple(target)
        else:
            left = tuple(target)
            right = (SilencePiece(len_frames=length),)

        faded = CrossfadePiece(
            left=left,
            right=right,
            len_frames=length,
            curve=curve,
            window_start=0,
            total_xfade_frames=length,
            reversed=False,
        )
        AudioPiece.xfade_depth(faded)
        replaced = self._build_replace_pieces(start, length, [faded])
        next_pieces = coalesce_pieces(replaced)
        validate_piece_list_budget(next_pieces)
        self._commit_edit(next_pieces, self._total_frames, "apply_fade")

    def crossfade_join(
        self,
        at: int,
        length: int,
        curve: CrossfadeCurve,
    ) -> None:
        """Overlap and crossfade ``[at - length, at)`` with ``[at, at + length)``."""
        if not isinstance(curve, CrossfadeCurve):
            raise EditError.invalid_parameter("curve", "must be a CrossfadeCurve")
        validate_xfade_u64(length)
        pos = validate_u64(at, "crossfade_join position", field="at")
        if pos < length:
            raise EditError.out_of_bounds(
                "crossfade_join left window precedes frame 0"
            )
        right_end = pos + length
        if right_end > U64_MAX:
            raise EditError.arithmetic_overflow("crossfade_join right window end")
        if right_end > self._total_frames:
            raise EditError.out_of_bounds(
                "crossfade_join right window exceeds total_frames"
            )

        left_start = pos - length
        window_total = length * 2
        left = slice_piece_list(self._pieces, left_start, length)
        right = slice_piece_list(self._pieces, pos, length)
        xfade = CrossfadePiece(
            left=tuple(left),
            right=tuple(right),
            len_frames=length,
            curve=curve,
            window_start=0,
            total_xfade_frames=length,
            reversed=False,
        )
        AudioPiece.xfade_depth(xfade)
        next_pieces = coalesce_pieces(
            self._build_replace_pieces(left_start, window_total, [xfade])
        )
        validate_piece_list_budget(next_pieces)
        next_total = self._total_frames - length
        self._commit_edit(next_pieces, next_total, "crossfade_join")

    def measure_peak(self, start: int = 0, length: int | None = None) -> float:
        """Measure peak absolute sample amplitude across ``[start, start + length)``."""
        s = validate_u64(start, "measure start", field="start")
        if s > self._total_frames:
            raise EditError.out_of_bounds("measure_peak start exceeds total_frames")
        ln = (
            (self._total_frames - s)
            if length is None
            else validate_u64(length, "measure length", field="length")
        )
        validate_range_u64(s, ln, self._total_frames)
        peak = 0.0
        done = 0
        work_used = 0
        while done < ln:
            step = min(ln - done, RENDER_CHUNK_FRAMES)
            work_used += step
            if work_used > MAX_RENDER_WORK_FRAMES:
                raise EditError.limit_exceeded(
                    "MAX_RENDER_WORK_FRAMES", work_used, MAX_RENDER_WORK_FRAMES
                )
            chunk = self.render_range(s + done, step)
            for ch_buf in chunk:
                for sample in ch_buf:
                    a = abs(sample)
                    if a > peak:
                        peak = a
            done += step
        return canonicalize_sample("peak", peak)

    def measure_lufs(self, start: int = 0, length: int | None = None) -> float:
        """Measure ITU-R BS.1770-4 loudness in LUFS for ``[start, start + length)``."""
        s = validate_u64(start, "measure start", field="start")
        if s > self._total_frames:
            raise EditError.out_of_bounds("measure_lufs start exceeds total_frames")
        ln = (
            (self._total_frames - s)
            if length is None
            else validate_u64(length, "measure length", field="length")
        )
        validate_range_u64(s, ln, self._total_frames)
        filters = [
            _KWeightingChannel(self._sample_rate_hz)
            for _ in range(self._channel_count)
        ]
        # 400 ms gating block with 100 ms step (75% overlap) per ITU-R BS.1770-4
        block_len = max(1, round(0.4 * self._sample_rate_hz))
        hop_len = max(1, round(0.1 * self._sample_rate_hz))

        # Accumulate per-hop mean-square energy incrementally without full-buffer copy.
        sub_energies: list[float] = []
        sub_counts: list[int] = []
        cur_sum = 0.0
        cur_cnt = 0
        total_sq = 0.0
        total_cnt = 0

        done = 0
        work_used = 0
        while done < ln:
            step = min(ln - done, RENDER_CHUNK_FRAMES)
            work_used += step
            if work_used > MAX_RENDER_WORK_FRAMES:
                raise EditError.limit_exceeded(
                    "MAX_RENDER_WORK_FRAMES", work_used, MAX_RENDER_WORK_FRAMES
                )
            chunk = self.render_range(s + done, step)
            for i in range(step):
                frame_energy = 0.0
                for ch in range(self._channel_count):
                    kw = filters[ch].step(chunk[ch][i])
                    # BS.1770 channel weighting (1.0 L/R/C, 1.41 surround)
                    weight = 1.41 if ch in (3, 4) else 1.0
                    frame_energy += weight * kw * kw
                cur_sum += frame_energy
                cur_cnt += 1
                total_sq += frame_energy
                total_cnt += 1
                if cur_cnt == hop_len:
                    sub_energies.append(cur_sum)
                    sub_counts.append(cur_cnt)
                    cur_sum = 0.0
                    cur_cnt = 0
            done += step
        if cur_cnt > 0:
            sub_energies.append(cur_sum)
            sub_counts.append(cur_cnt)

        sub_per_block = max(1, round(block_len / hop_len))
        if len(sub_energies) < sub_per_block:
            mean_e = total_sq / float(max(1, total_cnt))
            if mean_e <= 1.0e-12:
                return -120.0
            return -0.691 + 10.0 * math.log10(mean_e)

        block_powers: list[float] = []
        for idx in range(0, len(sub_energies) - sub_per_block + 1):
            e_sum = sum(sub_energies[idx : idx + sub_per_block])
            c_sum = sum(sub_counts[idx : idx + sub_per_block])
            p = e_sum / float(c_sum)
            if p > 0.0 and (-0.691 + 10.0 * math.log10(p)) > -70.0:
                block_powers.append(p)
        if not block_powers:
            return -120.0
        abs_mean = sum(block_powers) / float(len(block_powers))
        rel_gate = -0.691 + 10.0 * math.log10(abs_mean) - 10.0
        gated = [
            p for p in block_powers if (-0.691 + 10.0 * math.log10(p)) >= rel_gate
        ]
        if not gated:
            return -120.0
        final_power = sum(gated) / float(len(gated))
        return -0.691 + 10.0 * math.log10(final_power)

    def peak_normalize(
        self,
        start: int,
        length: int,
        target_peak_db: float = -1.0,
    ) -> float:
        """Normalize ``[start, start + length)`` to ``target_peak_db``.

        Returns the applied linear gain multiplier. Fails closed if the signal
        is pure digital silence or the required gain exceeds ``MAX_GAIN``.
        """
        db = canonicalize_sample("target_peak_db", target_peak_db)
        if db > 24.0 or db < -120.0:
            raise EditError.invalid_parameter(
                "target_peak_db", f"{db} out of range [-120.0, 24.0]"
            )
        validate_range_u64(start, length, self._total_frames)
        peak = self.measure_peak(start, length)
        if peak <= 0.0:
            raise EditError.invalid_parameter(
                "target_peak_db", "cannot peak-normalize silent region"
            )
        target_amp = 10.0 ** (db / 20.0)
        factor = validate_gain(target_amp / peak)
        target = slice_piece_list(self._pieces, start, length)
        scaled = scale_piece_list_gain(target, factor)
        next_pieces = coalesce_pieces(
            self._build_replace_pieces(start, length, scaled)
        )
        validate_piece_list_budget(next_pieces)
        self._commit_edit(next_pieces, self._total_frames, "peak_normalize")
        return factor

    def loudness_normalize(
        self,
        start: int,
        length: int,
        target_lufs: float = -14.0,
    ) -> float:
        """Normalize ``[start, start + length)`` to ``target_lufs`` LUFS."""
        lufs = canonicalize_sample("target_lufs", target_lufs)
        if lufs > 0.0 or lufs < -70.0:
            raise EditError.invalid_parameter(
                "target_lufs", f"{lufs} out of range [-70.0, 0.0]"
            )
        validate_range_u64(start, length, self._total_frames)
        measured = self.measure_lufs(start, length)
        if measured <= -119.0:
            raise EditError.invalid_parameter(
                "target_lufs", "cannot loudness-normalize silent region"
            )
        gain_db = lufs - measured
        raw_factor = 10.0 ** (gain_db / 20.0)
        if not math.isfinite(raw_factor) or raw_factor > MAX_GAIN:
            raise EditError.invalid_parameter(
                "gain",
                f"required gain factor {raw_factor} exceeds MAX_GAIN ({MAX_GAIN})",
            )
        factor = validate_gain(raw_factor)
        target = slice_piece_list(self._pieces, start, length)
        scaled = scale_piece_list_gain(target, factor)
        next_pieces = coalesce_pieces(
            self._build_replace_pieces(start, length, scaled)
        )
        validate_piece_list_budget(next_pieces)
        self._commit_edit(next_pieces, self._total_frames, "loudness_normalize")
        return factor

    def snap_to_zero_crossing(
        self, frame: int, max_search_frames: int
    ) -> int:
        """Find nearest zero crossing on channel 0 within ``+-max_search_frames``."""
        lo, hi = snap_window_bounds(frame, max_search_frames, self._total_frames)
        look = 1 if lo > 0 else 0
        render_lo = lo - look
        win_len = (hi - render_lo) + 1
        rendered = render_range_from_pieces(
            self._pieces,
            self._sources,
            self._channel_count,
            1,
            self._total_frames,
            render_lo,
            win_len,
        )
        ch0 = rendered[0]

        best_zc: tuple[int, int] | None = None
        best_min: tuple[float, int, int] | None = None

        for idx, sample in enumerate(ch0):
            if idx < look:
                continue
            abs_frame = render_lo + idx
            dist = abs(abs_frame - frame)
            is_exact_zero = sample == 0.0
            is_sign_change = idx > 0 and (
                (ch0[idx - 1] < 0.0 and sample > 0.0)
                or (ch0[idx - 1] > 0.0 and sample < 0.0)
            )
            if (is_exact_zero or is_sign_change) and (
                best_zc is None
                or dist < best_zc[0]
                or (dist == best_zc[0] and abs_frame < best_zc[1])
            ):
                best_zc = (dist, abs_frame)

            abs_amp = abs(sample)
            if best_min is None or (
                abs_amp < best_min[0]
                or (
                    abs_amp == best_min[0]
                    and (
                        dist < best_min[1]
                        or (dist == best_min[1] and abs_frame < best_min[2])
                    )
                )
            ):
                best_min = (abs_amp, dist, abs_frame)

        if best_zc is not None:
            return best_zc[1]
        if best_min is not None:
            return best_min[2]
        return frame

    def undo(self) -> None:
        """Restore the most recent snapshot from the bounded undo stack."""
        if not self._undo_stack:
            raise EditError.empty_undo_stack()
        prev = self._undo_stack.pop()
        if len(self._redo_stack) >= MAX_UNDO_DEPTH:
            self._redo_stack.popleft()
        self._redo_stack.append(
            _TimelineSnapshot(
                pieces=tuple(self._pieces),
                total_frames=self._total_frames,
                command=prev.command,
            )
        )
        self._pieces = list(prev.pieces)
        self._total_frames = prev.total_frames

    def redo(self) -> None:
        """Re-apply the most recently undone snapshot from the redo stack."""
        if not self._redo_stack:
            raise EditError.empty_redo_stack()
        nxt = self._redo_stack.pop()
        if len(self._undo_stack) >= MAX_UNDO_DEPTH:
            self._undo_stack.popleft()
        self._undo_stack.append(
            _TimelineSnapshot(
                pieces=tuple(self._pieces),
                total_frames=self._total_frames,
                command=nxt.command,
            )
        )
        self._pieces = list(nxt.pieces)
        self._total_frames = nxt.total_frames

    def render_range(self, start_frame: int, num_frames: int) -> list[list[float]]:
        """Render ``[start_frame, start_frame + num_frames)`` to channels."""
        return render_range_from_pieces(
            self._pieces,
            self._sources,
            self._channel_count,
            self._channel_count,
            self._total_frames,
            start_frame,
            num_frames,
        )

    def export_wav_bytes(self, start_frame: int, num_frames: int) -> bytes:
        """Render ``[start_frame, start_frame + num_frames)`` as 16-bit PCM WAV."""
        if (
            isinstance(num_frames, bool)
            or not isinstance(num_frames, int)
            or num_frames <= 0
        ):
            raise EditError.invalid_parameter(
                "num_frames", "export_wav_bytes requires at least 1 frame"
            )
        validate_wav_export_limits(
            self._sample_rate_hz, self._channel_count, num_frames
        )
        rendered = self.render_range(start_frame, num_frames)
        return encode_wav_bytes(
            self._sample_rate_hz, self._channel_count, rendered, num_frames
        )

    def _check_source_compat(self, source: AudioSource) -> None:
        if source.sample_rate_hz() != self._sample_rate_hz:
            raise EditError.invalid_parameter(
                "sample_rate_hz",
                f"source sample rate {source.sample_rate_hz()} Hz does not match "
                f"document {self._sample_rate_hz} Hz",
            )
        if source.channel_count() != self._channel_count:
            raise EditError.invalid_parameter(
                "channel_count",
                f"source channel count {source.channel_count()} does not match "
                f"document {self._channel_count}",
            )

    def _commit_edit(
        self, next_pieces: list[AudioPieceNode], next_total: int, command: str
    ) -> None:
        if len(self._undo_stack) >= MAX_UNDO_DEPTH:
            self._undo_stack.popleft()
        self._undo_stack.append(
            _TimelineSnapshot(
                pieces=tuple(self._pieces),
                total_frames=self._total_frames,
                command=command,
            )
        )
        self._pieces = next_pieces
        self._total_frames = next_total
        self._redo_stack.clear()

    def _build_insert_pieces(
        self, at: int, inserted: Sequence[AudioPieceNode]
    ) -> list[AudioPieceNode]:
        pos = validate_u64(at, "insert position", field="at")
        if pos > self._total_frames:
            raise EditError.out_of_bounds("insert position exceeds total_frames")
        out: list[AudioPieceNode] = []
        if pos > 0:
            out.extend(slice_piece_list(self._pieces, 0, pos))
        out.extend(inserted)
        if pos < self._total_frames:
            out.extend(
                slice_piece_list(self._pieces, pos, self._total_frames - pos)
            )
        return out

    def _build_replace_pieces(
        self,
        start: int,
        length: int,
        replacement: Sequence[AudioPieceNode],
    ) -> list[AudioPieceNode]:
        end = start + length
        if end > U64_MAX:
            raise EditError.arithmetic_overflow("replace range end")
        if end > self._total_frames:
            raise EditError.out_of_bounds("replace range exceeds total_frames")
        out: list[AudioPieceNode] = []
        if start > 0:
            out.extend(slice_piece_list(self._pieces, 0, start))
        out.extend(replacement)
        if end < self._total_frames:
            out.extend(
                slice_piece_list(self._pieces, end, self._total_frames - end)
            )
        return out

    def _validate_piece_tree(self, root_pieces: Sequence[AudioPieceNode]) -> None:
        stack: list[tuple[AudioPieceNode, int]] = [(p, 0) for p in root_pieces]
        while stack:
            piece, depth = stack.pop()
            if depth > MAX_XFADE_DEPTH:
                raise EditError.limit_exceeded(
                    "MAX_XFADE_DEPTH", depth, MAX_XFADE_DEPTH
                )
            if isinstance(piece, SourceSpan):
                bid = piece.buffer_id.as_u32()
                if bid >= len(self._sources):
                    raise EditError.not_found("AudioSource", bid)
                src = self._sources[bid]
                validate_gain(piece.gain)
                validate_range_u64(
                    piece.start_frame, piece.len_frames, src.len_frames()
                )
            elif isinstance(piece, SilencePiece):
                if piece.len_frames == 0 or piece.len_frames > MAX_TOTAL_FRAMES:
                    raise EditError.invalid_parameter(
                        "len_frames", "silence piece length out of bounds"
                    )
            else:
                if piece.len_frames == 0 or piece.len_frames > MAX_TOTAL_FRAMES:
                    raise EditError.invalid_parameter(
                        "len_frames", "crossfade piece length out of bounds"
                    )
                if piece.window_start + piece.len_frames > piece.total_xfade_frames:
                    raise EditError.invalid_parameter(
                        "window_start",
                        "crossfade window exceeds total_xfade_frames",
                    )
                if (
                    sum_piece_frames(piece.left) != piece.len_frames
                    or sum_piece_frames(piece.right) != piece.len_frames
                ):
                    raise EditError.invalid_parameter(
                        "crossfade", "crossfade branch length mismatch"
                    )
                for child in piece.left:
                    stack.append((child, depth + 1))
                for child in piece.right:
                    stack.append((child, depth + 1))

    def _slip_piece_list(
        self, pieces: Sequence[AudioPieceNode], delta: int
    ) -> list[AudioPieceNode]:
        """Iteratively slip ``SourceSpan`` start_frames by ``delta``."""
        work: list[tuple[object, ...]] = [
            ("SLIP", p, 0) for p in reversed(pieces)
        ]
        val_stack: list[AudioPieceNode] = []
        while work:
            task = work.pop()
            tag = task[0]
            if tag == "SLIP":
                _, node, depth = task  # type: ignore[misc]
                if depth > MAX_XFADE_DEPTH:
                    raise EditError.limit_exceeded(
                        "MAX_XFADE_DEPTH", depth, MAX_XFADE_DEPTH
                    )
                if isinstance(node, SilencePiece):
                    val_stack.append(node)
                elif isinstance(node, SourceSpan):
                    bid = node.buffer_id.as_u32()
                    if bid >= len(self._sources):
                        raise EditError.not_found("AudioSource", bid)
                    src = self._sources[bid]
                    new_start = node.start_frame + delta
                    if new_start < 0 or new_start + node.len_frames > src.len_frames():
                        raise EditError.out_of_bounds(
                            "slip delta exceeds backing AudioSource bounds"
                        )
                    val_stack.append(
                        SourceSpan(
                            buffer_id=node.buffer_id,
                            start_frame=new_start,
                            len_frames=node.len_frames,
                            reversed=node.reversed,
                            inverted=node.inverted,
                            gain=node.gain,
                        )
                    )
                else:
                    work.append(
                        ("BUILD_SLIP_XF", node, len(node.left), len(node.right))
                    )
                    for cp in reversed(node.right):
                        work.append(("SLIP", cp, depth + 1))
                    for cp in reversed(node.left):
                        work.append(("SLIP", cp, depth + 1))
            else:
                _, node, l_cnt, r_cnt = task  # type: ignore[misc]
                right_slipped = tuple(
                    [val_stack.pop() for _ in range(r_cnt)][::-1]
                )
                left_slipped = tuple(
                    [val_stack.pop() for _ in range(l_cnt)][::-1]
                )
                val_stack.append(
                    CrossfadePiece(
                        left=left_slipped,
                        right=right_slipped,
                        len_frames=node.len_frames,
                        curve=node.curve,
                        window_start=node.window_start,
                        total_xfade_frames=node.total_xfade_frames,
                        reversed=node.reversed,
                    )
                )
        return val_stack

    def _piece_at_end(self, pos: int) -> tuple[AudioPieceNode, int]:
        cursor = 0
        for idx, p in enumerate(self._pieces):
            p_end = cursor + p.len_frames
            if p_end >= pos:
                return (p, idx)
            cursor = p_end
        raise EditError.out_of_bounds("no piece found ending at boundary")

    def _piece_at_start(self, pos: int) -> tuple[AudioPieceNode, int]:
        cursor = 0
        for idx, p in enumerate(self._pieces):
            p_end = cursor + p.len_frames
            if cursor <= pos < p_end:
                return (p, idx)
            cursor = p_end
        raise EditError.out_of_bounds("no piece found starting at boundary")

    def _extend_piece_right(self, piece: AudioPieceNode, delta: int) -> AudioPieceNode:
        if isinstance(piece, SilencePiece):
            return SilencePiece(len_frames=delta)
        if isinstance(piece, SourceSpan):
            bid = piece.buffer_id.as_u32()
            src = self._sources[bid]
            if not piece.reversed:
                new_start = piece.start_frame + piece.len_frames
                if new_start + delta > src.len_frames():
                    raise EditError.out_of_bounds(
                        "roll/slide extension exceeds backing source length"
                    )
            else:
                if piece.start_frame < delta:
                    raise EditError.out_of_bounds(
                        "roll/slide reversed extension precedes backing source frame 0"
                    )
                new_start = piece.start_frame - delta
            return SourceSpan(
                buffer_id=piece.buffer_id,
                start_frame=new_start,
                len_frames=delta,
                reversed=piece.reversed,
                inverted=piece.inverted,
                gain=piece.gain,
            )
        raise EditError.invalid_parameter(
            "roll_edit", "cannot extend across CrossfadePiece boundary"
        )

    def _extend_piece_left(self, piece: AudioPieceNode, delta: int) -> AudioPieceNode:
        if isinstance(piece, SilencePiece):
            return SilencePiece(len_frames=delta)
        if isinstance(piece, SourceSpan):
            bid = piece.buffer_id.as_u32()
            src = self._sources[bid]
            if not piece.reversed:
                if piece.start_frame < delta:
                    raise EditError.out_of_bounds(
                        "roll/slide extension precedes backing source frame 0"
                    )
                new_start = piece.start_frame - delta
            else:
                new_start = piece.start_frame + piece.len_frames
                if new_start + delta > src.len_frames():
                    raise EditError.out_of_bounds(
                        "roll/slide reversed extension exceeds backing source length"
                    )
            return SourceSpan(
                buffer_id=piece.buffer_id,
                start_frame=new_start,
                len_frames=delta,
                reversed=piece.reversed,
                inverted=piece.inverted,
                gain=piece.gain,
            )
        raise EditError.invalid_parameter(
            "roll_edit", "cannot extend across CrossfadePiece boundary"
        )
