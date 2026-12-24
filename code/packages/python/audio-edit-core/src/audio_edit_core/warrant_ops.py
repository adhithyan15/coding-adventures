"""Exact-domain integer validation and boundary operations matching
``code/specs/audio-edit-core.warrant`` (``AUD01`` / ``VER04h``).

All 8 functions operate purely in checked ``u64`` integer arithmetic with zero
floating-point math and deterministic failure modes.
"""

from __future__ import annotations

from dataclasses import dataclass

from audio_edit_core.error import (
    MAX_PIECES,
    MAX_SNAP_WINDOW,
    MAX_TOTAL_FRAMES,
    MAX_UNDO_DEPTH,
    MAX_XFADE_FRAMES,
    U64_MAX,
    EditError,
    validate_u64,
)


@dataclass(frozen=True, slots=True)
class FrameCount:
    """Validated frame count returned by Warrant length-accounting ops."""

    frames: int


@dataclass(frozen=True, slots=True)
class PieceCount:
    """Validated piece count returned by ``validate_piece_budget_u64``."""

    pieces: int


@dataclass(frozen=True, slots=True)
class UndoStep:
    """Result of pushing one snapshot onto a bounded undo stack."""

    depth_after: int
    evicted: int


def validate_range_u64(
    start: int,
    length: int,
    total_frames: int,
) -> tuple[int, int]:
    """Validate half-open range ``[start, start + length)`` against ``total_frames``."""
    s = validate_u64(start, "range start", field="start")
    ln = validate_u64(length, "range length", field="len")
    tot = validate_u64(total_frames, "total_frames", field="total_frames")

    if ln == 0:
        raise EditError.invalid_parameter("len", "frame range length must be >= 1")
    if tot > MAX_TOTAL_FRAMES:
        raise EditError.limit_exceeded("MAX_TOTAL_FRAMES", tot, MAX_TOTAL_FRAMES)
    end = s + ln
    if end > U64_MAX:
        raise EditError.arithmetic_overflow("range end")
    if end > tot:
        raise EditError.out_of_bounds("frame range exceeds total_frames")
    return (s, end)


def validate_xfade_u64(len_frames: int) -> FrameCount:
    """Validate a crossfade or fade window length (``1..=MAX_XFADE_FRAMES``)."""
    ln = validate_u64(len_frames, "len_frames", field="len_frames")
    if ln == 0:
        raise EditError.invalid_parameter("len_frames", "crossfade length must be >= 1")
    if ln > MAX_XFADE_FRAMES:
        raise EditError.limit_exceeded("MAX_XFADE_FRAMES", ln, MAX_XFADE_FRAMES)
    return FrameCount(frames=ln)


def validate_piece_budget_u64(
    current_pieces: int,
    delta_pieces: int,
) -> PieceCount:
    """Validate adding ``delta_pieces`` to ``current_pieces`` within ``MAX_PIECES``."""
    cur = validate_u64(current_pieces, "piece budget", field="current_pieces")
    delta = validate_u64(delta_pieces, "piece budget", field="delta_pieces")
    total = cur + delta
    if total > U64_MAX:
        raise EditError.arithmetic_overflow("piece budget")
    if total > MAX_PIECES:
        raise EditError.limit_exceeded("MAX_PIECES", total, MAX_PIECES)
    return PieceCount(pieces=total)


def validate_undo_depth_u64(current_depth: int) -> UndoStep:
    """Compute next undo stack depth and eviction count (``0`` or ``1``)."""
    depth = validate_u64(current_depth, "undo depth", field="current_depth")
    if depth > MAX_UNDO_DEPTH:
        raise EditError.limit_exceeded("MAX_UNDO_DEPTH", depth, MAX_UNDO_DEPTH)
    if depth == MAX_UNDO_DEPTH:
        return UndoStep(depth_after=MAX_UNDO_DEPTH, evicted=1)
    return UndoStep(depth_after=depth + 1, evicted=0)


def split_piece_bounds(
    piece_start: int,
    piece_len: int,
    split_at: int,
) -> tuple[int, int]:
    """Compute ``(left_len, right_len)`` when splitting a piece at ``split_at``."""
    p_start = validate_u64(piece_start, "piece start", field="piece_start")
    p_len = validate_u64(piece_len, "piece len", field="piece_len")
    s_at = validate_u64(split_at, "split_at", field="split_at")

    if p_len == 0:
        raise EditError.invalid_parameter("piece_len", "piece length must be >= 1")
    piece_end = p_start + p_len
    if piece_end > U64_MAX:
        raise EditError.arithmetic_overflow("piece end")
    if s_at <= p_start or s_at >= piece_end:
        raise EditError.invalid_parameter(
            "split_at",
            "split_at must lie strictly inside (piece_start, piece_end)",
        )
    return (s_at - p_start, piece_end - s_at)


def cut_length_after(
    total_frames: int,
    start: int,
    length: int,
) -> FrameCount:
    """Compute total frame count after cutting ``[start, start + length)``."""
    _s, _e = validate_range_u64(start, length, total_frames)
    return FrameCount(frames=total_frames - length)


def paste_length_after(
    total_frames: int,
    at: int,
    clip_len: int,
) -> FrameCount:
    """Compute total frame count after pasting ``clip_len`` frames at ``at``."""
    tot = validate_u64(total_frames, "paste total frames", field="total_frames")
    pos = validate_u64(at, "paste position", field="at")
    clen = validate_u64(clip_len, "clip_len", field="clip_len")

    if clen == 0:
        raise EditError.invalid_parameter("clip_len", "pasted clip length must be >= 1")
    if tot > MAX_TOTAL_FRAMES:
        raise EditError.limit_exceeded("MAX_TOTAL_FRAMES", tot, MAX_TOTAL_FRAMES)
    if pos > tot:
        raise EditError.out_of_bounds("paste position exceeds total_frames")
    nxt = tot + clen
    if nxt > U64_MAX:
        raise EditError.arithmetic_overflow("paste total frames")
    if nxt > MAX_TOTAL_FRAMES:
        raise EditError.limit_exceeded("MAX_TOTAL_FRAMES", nxt, MAX_TOTAL_FRAMES)
    return FrameCount(frames=nxt)


def snap_window_bounds(
    frame: int,
    max_search_frames: int,
    total_frames: int,
) -> tuple[int, int]:
    """Compute inclusive ``[lo, hi]`` zero-crossing search window around ``frame``."""
    f = validate_u64(frame, "snap frame", field="frame")
    win = validate_u64(max_search_frames, "snap window", field="max_search_frames")
    tot = validate_u64(total_frames, "total_frames", field="total_frames")

    if tot > MAX_TOTAL_FRAMES:
        raise EditError.limit_exceeded("MAX_TOTAL_FRAMES", tot, MAX_TOTAL_FRAMES)
    if win > MAX_SNAP_WINDOW:
        raise EditError.limit_exceeded("MAX_SNAP_WINDOW", win, MAX_SNAP_WINDOW)
    if tot == 0 or f >= tot:
        raise EditError.out_of_bounds("snap frame out of bounds")
    lo = f - win if f >= win else 0
    hi = min(f + win, tot - 1)
    return (lo, hi)
