"""Piece-table primitives, fade/crossfade curves, clipboard payload, and
iterative non-destructive piece transformations (``slice``, ``reverse``,
``invert``, ``scale_gain``, ``coalesce``).

All tree traversals (``node_count``, ``xfade_depth``, ``slice``, ``reversed``,
``inverted``, ``scale_gain``) use explicit bounded work stacks with zero Python
recursion (**CWE-674**) and enforce ``MAX_XFADE_DEPTH`` (``32``).
"""

from __future__ import annotations

import math
import struct
from collections.abc import Sequence
from dataclasses import dataclass
from enum import Enum

from audio_edit_core.buffer import BufferId
from audio_edit_core.error import (
    MAX_GAIN,
    MAX_PIECES,
    MAX_TOTAL_FRAMES,
    MAX_XFADE_DEPTH,
    U64_MAX,
    EditError,
    validate_channel_count,
    validate_gain,
    validate_sample_rate,
    validate_u64,
)
from audio_edit_core.warrant_ops import validate_piece_budget_u64

_FRAC_PI_2: float = math.pi * 0.5


class CrossfadeCurve(Enum):
    """Interpolation curve used by ``apply_fade`` and ``crossfade_join``."""

    LINEAR = "Linear"
    EQUAL_POWER = "EqualPower"
    SCURVE = "SCurve"

    def gains_at(self, pos: int, total_frames: int) -> tuple[float, float]:
        """Evaluate ``(left_gain, right_gain)`` at ``pos`` within ``total_frames``."""
        if total_frames <= 1:
            t = 0.5
        else:
            clamped = min(pos, total_frames - 1)
            t = float(clamped) / float(total_frames - 1)
        if self is CrossfadeCurve.LINEAR:
            return (1.0 - t, t)
        if self is CrossfadeCurve.EQUAL_POWER:
            angle = t * _FRAC_PI_2
            return (math.cos(angle), math.sin(angle))
        s = t * t * (3.0 - 2.0 * t)
        return (1.0 - s, s)


class FadeKind(Enum):
    """Direction of a non-destructive fade envelope."""

    FADE_IN = "FadeIn"
    FADE_OUT = "FadeOut"


@dataclass(frozen=True, slots=True)
class SourceSpan:
    """Descriptor referencing an immutable slice of a backing ``AudioSource``."""

    buffer_id: BufferId
    start_frame: int
    len_frames: int
    reversed: bool = False
    inverted: bool = False
    gain: float = 1.0

    def __post_init__(self) -> None:
        if not isinstance(self.buffer_id, BufferId):
            raise EditError.invalid_parameter("buffer_id", "must be a BufferId")
        s = validate_u64(self.start_frame, "span start_frame", field="start_frame")
        ln = validate_u64(self.len_frames, "span len_frames", field="len_frames")
        if ln == 0:
            raise EditError.invalid_parameter("len_frames", "span length must be >= 1")
        if s + ln > U64_MAX:
            raise EditError.arithmetic_overflow("source span end")
        if not isinstance(self.reversed, bool):
            raise EditError.invalid_parameter("reversed", "must be a bool")
        if not isinstance(self.inverted, bool):
            raise EditError.invalid_parameter("inverted", "must be a bool")
        clean_gain = validate_gain(self.gain)
        object.__setattr__(self, "gain", clean_gain)

    def piece_len(self) -> int:
        """Return the number of timeline frames covered by this span."""
        return self.len_frames


@dataclass(frozen=True, slots=True)
class SilencePiece:
    """Pure digital silence (``+0.0`` across all channels)."""

    len_frames: int

    def __post_init__(self) -> None:
        ln = validate_u64(self.len_frames, "silence len_frames", field="len_frames")
        if ln == 0 or ln > MAX_TOTAL_FRAMES:
            raise EditError.invalid_parameter(
                "len_frames", f"silence length {ln} out of [1, {MAX_TOTAL_FRAMES}]"
            )

    def piece_len(self) -> int:
        """Return the number of silent frames."""
        return self.len_frames


@dataclass(frozen=True, slots=True)
class CrossfadePiece:
    """Non-destructive crossfade/fade node blending ``left`` and ``right``."""

    left: tuple[AudioPieceNode, ...]
    right: tuple[AudioPieceNode, ...]
    len_frames: int
    curve: CrossfadeCurve
    window_start: int
    total_xfade_frames: int
    reversed: bool = False

    def __post_init__(self) -> None:
        if isinstance(self.left, (str, bytes, bytearray)) or not isinstance(
            self.left, Sequence
        ):
            raise EditError.invalid_parameter(
                "left", "left must be a sequence of AudioPieceNode"
            )
        if isinstance(self.right, (str, bytes, bytearray)) or not isinstance(
            self.right, Sequence
        ):
            raise EditError.invalid_parameter(
                "right", "right must be a sequence of AudioPieceNode"
            )
        left_tup = tuple(self.left)
        right_tup = tuple(self.right)
        for p in left_tup:
            _validate_piece_node(p, "left")
        for p in right_tup:
            _validate_piece_node(p, "right")
        object.__setattr__(self, "left", left_tup)
        object.__setattr__(self, "right", right_tup)
        ln = validate_u64(self.len_frames, "crossfade len_frames", field="len_frames")
        if ln == 0 or ln > MAX_TOTAL_FRAMES:
            raise EditError.invalid_parameter(
                "len_frames", f"crossfade length {ln} out of [1, {MAX_TOTAL_FRAMES}]"
            )
        ws = validate_u64(
            self.window_start, "crossfade window_start", field="window_start"
        )
        tot = validate_u64(
            self.total_xfade_frames,
            "crossfade total_xfade_frames",
            field="total_xfade_frames",
        )
        if ws + ln > U64_MAX:
            raise EditError.arithmetic_overflow("crossfade window end")
        if ws + ln > tot:
            raise EditError.invalid_parameter(
                "window_start", "crossfade window exceeds total_xfade_frames"
            )
        if not isinstance(self.curve, CrossfadeCurve):
            raise EditError.invalid_parameter("curve", "must be a CrossfadeCurve")
        if not isinstance(self.reversed, bool):
            raise EditError.invalid_parameter("reversed", "must be a bool")
        if sum_piece_frames(left_tup) != ln or sum_piece_frames(right_tup) != ln:
            raise EditError.invalid_parameter(
                "crossfade", "crossfade branch lengths must equal len_frames"
            )
        AudioPiece.xfade_depth(self)

    def piece_len(self) -> int:
        """Return the number of frames covered by this crossfade node."""
        return self.len_frames


AudioPieceNode = SourceSpan | SilencePiece | CrossfadePiece


def _validate_piece_node(piece: object, field: str = "piece") -> AudioPieceNode:
    """Validate that ``piece`` is a valid ``AudioPieceNode``."""
    if not isinstance(piece, (SourceSpan, SilencePiece, CrossfadePiece)):
        raise EditError.invalid_parameter(
            field, "must be a SourceSpan, SilencePiece, or CrossfadePiece"
        )
    return piece


class AudioPiece:
    """Namespace and iterative operations for piece-table nodes."""

    @staticmethod
    def source(span: SourceSpan) -> SourceSpan:
        """Construct a source piece node from a ``SourceSpan``."""
        if not isinstance(span, SourceSpan):
            raise EditError.invalid_parameter("span", "must be a SourceSpan")
        return span

    @staticmethod
    def silence(len_frames: int) -> SilencePiece:
        """Construct a silence piece node."""
        return SilencePiece(len_frames=len_frames)

    @staticmethod
    def crossfade(
        left: Sequence[AudioPieceNode],
        right: Sequence[AudioPieceNode],
        len_frames: int,
        curve: CrossfadeCurve,
        window_start: int,
        total_xfade_frames: int,
        reversed: bool = False,
    ) -> CrossfadePiece:
        """Construct a crossfade piece node."""
        if isinstance(left, (str, bytes, bytearray)) or not isinstance(
            left, Sequence
        ):
            raise EditError.invalid_parameter("left", "must be a sequence of pieces")
        if isinstance(right, (str, bytes, bytearray)) or not isinstance(
            right, Sequence
        ):
            raise EditError.invalid_parameter("right", "must be a sequence of pieces")
        return CrossfadePiece(
            left=tuple(left),
            right=tuple(right),
            len_frames=len_frames,
            curve=curve,
            window_start=window_start,
            total_xfade_frames=total_xfade_frames,
            reversed=reversed,
        )

    @staticmethod
    def len_frames(piece: AudioPieceNode) -> int:
        """Return the timeline frame count of ``piece``."""
        return _validate_piece_node(piece).len_frames

    @staticmethod
    def node_count(piece: AudioPieceNode) -> int:
        """Count all piece nodes in ``piece`` iteratively (``<= MAX_XFADE_DEPTH``)."""
        _validate_piece_node(piece)
        stack: list[tuple[AudioPieceNode, int]] = [(piece, 0)]
        total = 0
        while stack:
            node, depth = stack.pop()
            check_xfade_depth(depth)
            total += 1
            if total > MAX_PIECES:
                raise EditError.limit_exceeded("MAX_PIECES", total, MAX_PIECES)
            if isinstance(node, CrossfadePiece):
                for p in node.right:
                    stack.append((p, depth + 1))
                for p in node.left:
                    stack.append((p, depth + 1))
        return total

    @staticmethod
    def xfade_depth(piece: AudioPieceNode) -> int:
        """Iteratively compute max crossfade nesting depth (``0`` for leaves)."""
        _validate_piece_node(piece)
        stack: list[tuple[AudioPieceNode, int]] = [(piece, 0)]
        max_depth = 0
        while stack:
            node, depth = stack.pop()
            check_xfade_depth(depth)
            if isinstance(node, CrossfadePiece):
                next_d = depth + 1
                check_xfade_depth(next_d)
                if next_d > max_depth:
                    max_depth = next_d
                for p in node.right:
                    stack.append((p, next_d))
                for p in node.left:
                    stack.append((p, next_d))
        return max_depth

    @staticmethod
    def slice(
        piece: AudioPieceNode, sub_start: int, sub_len: int
    ) -> AudioPieceNode:
        """Iteratively slice ``[sub_start, sub_start + sub_len)`` from ``piece``."""
        _validate_piece_node(piece)
        return slice_piece_at_depth(piece, sub_start, sub_len, 0)

    @staticmethod
    def reversed(piece: AudioPieceNode) -> AudioPieceNode:
        """Iteratively reverse ``piece`` (bounded by ``MAX_XFADE_DEPTH``)."""
        _validate_piece_node(piece)
        return reverse_piece_at_depth(piece, 0)

    @staticmethod
    def inverted(piece: AudioPieceNode) -> AudioPieceNode:
        """Iteratively phase-invert ``piece`` (bounded by ``MAX_XFADE_DEPTH``)."""
        _validate_piece_node(piece)
        return invert_piece_at_depth(piece, 0)


def check_xfade_depth(depth: int) -> None:
    """Reject crossfade nesting deeper than ``MAX_XFADE_DEPTH`` (**CWE-674**)."""
    if depth > MAX_XFADE_DEPTH:
        raise EditError.limit_exceeded("MAX_XFADE_DEPTH", depth, MAX_XFADE_DEPTH)


def _slice_leaf(
    piece: SourceSpan | SilencePiece, sub_start: int, sub_len: int
) -> SourceSpan | SilencePiece:
    """Slice a leaf ``SourceSpan`` or ``SilencePiece`` in O(1)."""
    if isinstance(piece, SilencePiece):
        return SilencePiece(len_frames=sub_len)
    sub_end = sub_start + sub_len
    if piece.reversed:
        remaining_high = piece.len_frames - sub_end
        if remaining_high < 0:
            raise EditError.arithmetic_overflow("reversed span offset")
        new_start = piece.start_frame + remaining_high
        if new_start > U64_MAX:
            raise EditError.arithmetic_overflow("reversed span start")
    else:
        new_start = piece.start_frame + sub_start
        if new_start > U64_MAX:
            raise EditError.arithmetic_overflow("span start")
    return SourceSpan(
        buffer_id=piece.buffer_id,
        start_frame=new_start,
        len_frames=sub_len,
        reversed=piece.reversed,
        inverted=piece.inverted,
        gain=piece.gain,
    )


def _find_list_overlaps(
    pieces: Sequence[AudioPieceNode],
    start: int,
    length: int,
) -> list[tuple[AudioPieceNode, int, int]]:
    """Compute ``(piece, local_start, local_len)`` intersections across ``pieces``."""
    if length == 0:
        return []
    end = start + length
    if end > U64_MAX:
        raise EditError.arithmetic_overflow("slice range end")
    overlaps: list[tuple[AudioPieceNode, int, int]] = []
    cursor = 0
    for p in pieces:
        p_len = p.len_frames
        p_end = cursor + p_len
        if p_end > U64_MAX:
            raise EditError.arithmetic_overflow("piece cursor advance")
        if p_end > start and cursor < end:
            local_start = start - cursor if start > cursor else 0
            local_end = min(end, p_end) - cursor
            overlaps.append((p, local_start, local_end - local_start))
        cursor = p_end
        if cursor >= end:
            break
    if cursor < end:
        raise EditError.out_of_bounds("slice_piece_list range exceeds timeline")
    return overlaps


def slice_piece_at_depth(
    piece: AudioPieceNode,
    sub_start: int,
    sub_len: int,
    initial_depth: int = 0,
) -> AudioPieceNode:
    """Iteratively slice ``[sub_start, sub_start + sub_len)`` from ``piece``."""
    s_start = validate_u64(sub_start, "piece slice start", field="sub_start")
    s_len = validate_u64(sub_len, "piece slice len", field="sub_len")

    work: list[tuple[object, ...]] = [("SLICE", piece, s_start, s_len, initial_depth)]
    val_stack: list[AudioPieceNode] = []
    list_stack: list[tuple[AudioPieceNode, ...]] = []

    while work:
        task = work.pop()
        tag = task[0]
        if tag == "SLICE":
            _, node, ns, nlen, depth = task  # type: ignore[misc]
            check_xfade_depth(depth)
            if nlen == 0:
                raise EditError.invalid_parameter(
                    "sub_len", "slice length must be >= 1"
                )
            nend = ns + nlen
            if nend > U64_MAX:
                raise EditError.arithmetic_overflow("piece slice end")
            total = node.len_frames
            if nend > total:
                raise EditError.out_of_bounds("piece slice exceeds piece length")
            if ns == 0 and nlen == total:
                if isinstance(node, CrossfadePiece):
                    check_xfade_depth(depth + AudioPiece.xfade_depth(node))
                val_stack.append(node)
                continue
            if not isinstance(node, CrossfadePiece):
                val_stack.append(_slice_leaf(node, ns, nlen))
                continue

            new_ws = (
                node.window_start + (node.len_frames - nend)
                if node.reversed
                else node.window_start + ns
            )
            if new_ws > U64_MAX:
                raise EditError.arithmetic_overflow("crossfade window start")

            next_d = depth + 1
            check_xfade_depth(next_d)
            left_ov = _find_list_overlaps(node.left, ns, nlen)
            right_ov = _find_list_overlaps(node.right, ns, nlen)
            work.append(
                (
                    "BUILD_XFADE",
                    nlen,
                    node.curve,
                    new_ws,
                    node.total_xfade_frames,
                    node.reversed,
                )
            )
            work.append(("COLLECT", len(right_ov)))
            for cp, cls_, cll in reversed(right_ov):
                work.append(("SLICE", cp, cls_, cll, next_d))
            work.append(("COLLECT", len(left_ov)))
            for cp, cls_, cll in reversed(left_ov):
                work.append(("SLICE", cp, cls_, cll, next_d))
        elif tag == "COLLECT":
            count = task[1]
            assert isinstance(count, int)
            items = [val_stack.pop() for _ in range(count)]
            items.reverse()
            list_stack.append(tuple(items))
        elif tag == "BUILD_XFADE":
            _, nlen, curve, ws, tot_xf, rev = task  # type: ignore[misc]
            right_list = list_stack.pop()
            left_list = list_stack.pop()
            val_stack.append(
                CrossfadePiece(
                    left=left_list,
                    right=right_list,
                    len_frames=nlen,
                    curve=curve,
                    window_start=ws,
                    total_xfade_frames=tot_xf,
                    reversed=rev,
                )
            )

    return val_stack[0]


def slice_piece_list(
    pieces: Sequence[AudioPieceNode],
    start: int,
    length: int,
) -> list[AudioPieceNode]:
    """Iteratively extract ``[start, start + length)`` from ``pieces``."""
    return slice_piece_list_at(pieces, start, length, 0)


def slice_piece_list_at(
    pieces: Sequence[AudioPieceNode],
    start: int,
    length: int,
    depth: int,
) -> list[AudioPieceNode]:
    """Depth-bounded iterative slice across ``pieces`` (**CWE-674**)."""
    check_xfade_depth(depth)
    s = validate_u64(start, "slice start", field="start")
    ln = validate_u64(length, "slice len", field="len")
    overlaps = _find_list_overlaps(pieces, s, ln)
    return [slice_piece_at_depth(p, ls, ll, depth) for p, ls, ll in overlaps]


def reverse_piece_at_depth(
    piece: AudioPieceNode, initial_depth: int = 0
) -> AudioPieceNode:
    """Iteratively return a reversed copy of ``piece`` (**CWE-674**)."""
    work: list[tuple[object, ...]] = [("REV", piece, initial_depth)]
    val_stack: list[AudioPieceNode] = []

    while work:
        task = work.pop()
        tag = task[0]
        if tag == "REV":
            _, node, depth = task  # type: ignore[misc]
            check_xfade_depth(depth)
            if isinstance(node, SourceSpan):
                val_stack.append(
                    SourceSpan(
                        buffer_id=node.buffer_id,
                        start_frame=node.start_frame,
                        len_frames=node.len_frames,
                        reversed=not node.reversed,
                        inverted=node.inverted,
                        gain=node.gain,
                    )
                )
            elif isinstance(node, SilencePiece):
                val_stack.append(node)
            else:
                next_d = depth + 1
                check_xfade_depth(next_d)
                work.append(("BUILD_REV_XF", node, len(node.left), len(node.right)))
                for cp in node.right:
                    work.append(("REV", cp, next_d))
                for cp in node.left:
                    work.append(("REV", cp, next_d))
        elif tag == "BUILD_REV_XF":
            _, node, l_cnt, r_cnt = task  # type: ignore[misc]
            right_rev = tuple([val_stack.pop() for _ in range(r_cnt)][::-1])
            left_rev = tuple([val_stack.pop() for _ in range(l_cnt)][::-1])
            val_stack.append(
                CrossfadePiece(
                    left=left_rev,
                    right=right_rev,
                    len_frames=node.len_frames,
                    curve=node.curve,
                    window_start=node.window_start,
                    total_xfade_frames=node.total_xfade_frames,
                    reversed=not node.reversed,
                )
            )

    return val_stack[0]


def invert_piece_at_depth(
    piece: AudioPieceNode, initial_depth: int = 0
) -> AudioPieceNode:
    """Iteratively return a phase-inverted copy of ``piece`` (**CWE-674**)."""
    work: list[tuple[object, ...]] = [("INV", piece, initial_depth)]
    val_stack: list[AudioPieceNode] = []

    while work:
        task = work.pop()
        tag = task[0]
        if tag == "INV":
            _, node, depth = task  # type: ignore[misc]
            check_xfade_depth(depth)
            if isinstance(node, SourceSpan):
                val_stack.append(
                    SourceSpan(
                        buffer_id=node.buffer_id,
                        start_frame=node.start_frame,
                        len_frames=node.len_frames,
                        reversed=node.reversed,
                        inverted=not node.inverted,
                        gain=node.gain,
                    )
                )
            elif isinstance(node, SilencePiece):
                val_stack.append(node)
            else:
                next_d = depth + 1
                check_xfade_depth(next_d)
                work.append(("BUILD_INV_XF", node, len(node.left), len(node.right)))
                for cp in reversed(node.right):
                    work.append(("INV", cp, next_d))
                for cp in reversed(node.left):
                    work.append(("INV", cp, next_d))
        elif tag == "BUILD_INV_XF":
            _, node, l_cnt, r_cnt = task  # type: ignore[misc]
            right_inv = tuple([val_stack.pop() for _ in range(r_cnt)][::-1])
            left_inv = tuple([val_stack.pop() for _ in range(l_cnt)][::-1])
            val_stack.append(
                CrossfadePiece(
                    left=left_inv,
                    right=right_inv,
                    len_frames=node.len_frames,
                    curve=node.curve,
                    window_start=node.window_start,
                    total_xfade_frames=node.total_xfade_frames,
                    reversed=node.reversed,
                )
            )

    return val_stack[0]


def scale_piece_gain_at_depth(
    piece: AudioPieceNode, factor: float, initial_depth: int = 0
) -> AudioPieceNode:
    """Iteratively multiply gain on all leaf ``SourceSpan`` nodes by ``factor``."""
    clean_factor = validate_gain(factor)
    work: list[tuple[object, ...]] = [("SCALE", piece, initial_depth)]
    val_stack: list[AudioPieceNode] = []

    while work:
        task = work.pop()
        tag = task[0]
        if tag == "SCALE":
            _, node, depth = task  # type: ignore[misc]
            check_xfade_depth(depth)
            if isinstance(node, SourceSpan):
                scaled = node.gain * clean_factor
                if not math.isfinite(scaled) or scaled > MAX_GAIN:
                    raise EditError.invalid_parameter(
                        "gain", f"scaled gain {scaled} exceeds MAX_GAIN ({MAX_GAIN})"
                    )
                val_stack.append(
                    SourceSpan(
                        buffer_id=node.buffer_id,
                        start_frame=node.start_frame,
                        len_frames=node.len_frames,
                        reversed=node.reversed,
                        inverted=node.inverted,
                        gain=scaled,
                    )
                )
            elif isinstance(node, SilencePiece):
                val_stack.append(node)
            else:
                next_d = depth + 1
                check_xfade_depth(next_d)
                work.append(("BUILD_SCALE_XF", node, len(node.left), len(node.right)))
                for cp in reversed(node.right):
                    work.append(("SCALE", cp, next_d))
                for cp in reversed(node.left):
                    work.append(("SCALE", cp, next_d))
        elif tag == "BUILD_SCALE_XF":
            _, node, l_cnt, r_cnt = task  # type: ignore[misc]
            right_scaled = tuple([val_stack.pop() for _ in range(r_cnt)][::-1])
            left_scaled = tuple([val_stack.pop() for _ in range(l_cnt)][::-1])
            val_stack.append(
                CrossfadePiece(
                    left=left_scaled,
                    right=right_scaled,
                    len_frames=node.len_frames,
                    curve=node.curve,
                    window_start=node.window_start,
                    total_xfade_frames=node.total_xfade_frames,
                    reversed=node.reversed,
                )
            )

    return val_stack[0]


def reverse_piece_list(pieces: Sequence[AudioPieceNode]) -> list[AudioPieceNode]:
    """Reverse the playback order of ``pieces`` iteratively."""
    return [reverse_piece_at_depth(p, 0) for p in reversed(pieces)]


def invert_piece_list(pieces: Sequence[AudioPieceNode]) -> list[AudioPieceNode]:
    """Phase-invert every piece in ``pieces`` iteratively."""
    return [invert_piece_at_depth(p, 0) for p in pieces]


def scale_piece_list_gain(
    pieces: Sequence[AudioPieceNode], factor: float
) -> list[AudioPieceNode]:
    """Scale linear gain across every piece in ``pieces`` iteratively."""
    return [scale_piece_gain_at_depth(p, factor, 0) for p in pieces]


def _float_bits(x: float) -> bytes:
    """Return exact IEEE 754 binary64 bit pattern for bit-exact gain comparison."""
    return struct.pack("!d", x)


def _try_merge_source_spans(
    prev: SourceSpan, nxt: SourceSpan
) -> SourceSpan | None:
    """Merge two adjacent compatible ``SourceSpan`` pieces if contiguous."""
    if (
        prev.buffer_id != nxt.buffer_id
        or prev.reversed != nxt.reversed
        or prev.inverted != nxt.inverted
        or _float_bits(prev.gain) != _float_bits(nxt.gain)
    ):
        return None
    combined_len = prev.len_frames + nxt.len_frames
    if combined_len > U64_MAX:
        return None
    if not prev.reversed:
        if prev.start_frame + prev.len_frames == nxt.start_frame:
            return SourceSpan(
                buffer_id=prev.buffer_id,
                start_frame=prev.start_frame,
                len_frames=combined_len,
                reversed=False,
                inverted=prev.inverted,
                gain=prev.gain,
            )
    else:
        if nxt.start_frame + nxt.len_frames == prev.start_frame:
            return SourceSpan(
                buffer_id=prev.buffer_id,
                start_frame=nxt.start_frame,
                len_frames=combined_len,
                reversed=True,
                inverted=prev.inverted,
                gain=prev.gain,
            )
    return None


def coalesce_pieces(pieces: Sequence[AudioPieceNode]) -> list[AudioPieceNode]:
    """Coalesce adjacent compatible ``SourceSpan`` and ``SilencePiece`` nodes."""
    out: list[AudioPieceNode] = []
    for piece in pieces:
        if piece.len_frames == 0:
            continue
        if out:
            last = out[-1]
            if isinstance(last, SilencePiece) and isinstance(piece, SilencePiece):
                combined = last.len_frames + piece.len_frames
                if combined <= MAX_TOTAL_FRAMES:
                    out[-1] = SilencePiece(len_frames=combined)
                    continue
            elif isinstance(last, SourceSpan) and isinstance(piece, SourceSpan):
                merged = _try_merge_source_spans(last, piece)
                if merged is not None:
                    out[-1] = merged
                    continue
        out.append(piece)
    return out


def sum_piece_frames(pieces: Sequence[AudioPieceNode]) -> int:
    """Count total frames across ``pieces`` with overflow and cap checking."""
    total = 0
    for p in pieces:
        total += p.len_frames
        if total > U64_MAX:
            raise EditError.arithmetic_overflow("total timeline frames")
        if total > MAX_TOTAL_FRAMES:
            raise EditError.limit_exceeded("MAX_TOTAL_FRAMES", total, MAX_TOTAL_FRAMES)
    return total


def validate_piece_list_budget(pieces: Sequence[AudioPieceNode]) -> int:
    """Count all piece nodes (including nested crossfade children) <= ``MAX_PIECES``."""
    total = 0
    for p in pieces:
        sub = AudioPiece.node_count(p)
        res = validate_piece_budget_u64(total, sub)
        total = res.pieces
    return total


class AudioClipboard:
    """Non-destructive clipboard payload produced by ``copy`` or ``cut``."""

    __slots__ = ("_sample_rate_hz", "_channel_count", "_len_frames", "_pieces")

    def __init__(
        self,
        sample_rate_hz: int,
        channel_count: int,
        len_frames: int,
        pieces: Sequence[AudioPieceNode],
    ) -> None:
        sr = validate_sample_rate(sample_rate_hz)
        ch = validate_channel_count(channel_count)
        ln = validate_u64(len_frames, "clipboard len_frames", field="len_frames")
        if ln == 0 or ln > MAX_TOTAL_FRAMES:
            raise EditError.invalid_parameter(
                "len_frames",
                f"clipboard len_frames {ln} out of [1, {MAX_TOTAL_FRAMES}]",
            )
        if isinstance(pieces, (str, bytes, bytearray)) or not isinstance(
            pieces, Sequence
        ):
            raise EditError.invalid_parameter(
                "pieces", "clipboard pieces must be a sequence of AudioPieceNode"
            )
        tup = tuple(pieces)
        for p in tup:
            _validate_piece_node(p, "pieces")
        if sum_piece_frames(tup) != ln:
            raise EditError.invalid_parameter(
                "clipboard", "clipboard piece lengths do not sum to len_frames"
            )
        validate_piece_list_budget(tup)
        self._sample_rate_hz = sr
        self._channel_count = ch
        self._len_frames = ln
        self._pieces = tup

    def sample_rate_hz(self) -> int:
        """Return clipboard sample rate in Hertz."""
        return self._sample_rate_hz

    def channel_count(self) -> int:
        """Return clipboard channel count."""
        return self._channel_count

    def len_frames(self) -> int:
        """Return total frame count in this clipboard payload."""
        return self._len_frames

    def pieces(self) -> tuple[AudioPieceNode, ...]:
        """Return the immutable tuple of pieces inside the clipboard."""
        return self._pieces

    def __eq__(self, other: object) -> bool:
        if isinstance(other, AudioClipboard):
            return (
                self._sample_rate_hz == other._sample_rate_hz
                and self._channel_count == other._channel_count
                and self._len_frames == other._len_frames
                and self._pieces == other._pieces
            )
        return NotImplemented
