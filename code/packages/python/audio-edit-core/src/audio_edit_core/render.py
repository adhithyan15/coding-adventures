"""Iterative chunked piece-table renderer and canonical PCM RIFF/WAVE exporter.

Every render call carries a ``MAX_RENDER_WORK_FRAMES`` budget charged directly
on every piece evaluation (leaf or crossfade node) so deeply nested crossfades
fail closed instead of amplifying CPU work (**CWE-400 / CWE-407**).

Zero Python call-stack recursion is used (**CWE-674**); nested crossfade trees
are evaluated via an explicit bounded task stack.
"""

from __future__ import annotations

import struct
from collections.abc import Sequence

from audio_edit_core.buffer import AudioSource
from audio_edit_core.edit import (
    AudioPieceNode,
    CrossfadePiece,
    SilencePiece,
    SourceSpan,
)
from audio_edit_core.error import (
    MAX_RENDER_FRAMES,
    MAX_RENDER_WORK_FRAMES,
    MAX_TOTAL_FRAMES,
    MAX_XFADE_DEPTH,
    U64_MAX,
    EditError,
    canonicalize_sample,
    validate_channel_count,
    validate_u64,
)

RENDER_CHUNK_FRAMES: int = 4_096
"""Bounded per-chunk scratch frame window inside crossfade rendering."""

# Canonical pcm-audio WAV format limits (matching MUS01 Stage 5 / AUD01).
PCM_MAX_CHANNELS: int = 8
PCM_MAX_SAMPLE_RATE_HZ: int = 192_000
PCM_MAX_SAMPLES: int = 2_880_000
PCM_MAX_DURATION_SECONDS: float = 60.0
PCM_MAX_WAV_BYTES: int = 67_108_864
_PCM16_MIN: int = -32_768
_PCM16_MAX: int = 32_767


class _RenderCtx:
    """Immutable render parameters plus remaining per-call work budget."""

    __slots__ = ("sources", "doc_channels", "out_channels", "budget")

    def __init__(
        self,
        sources: Sequence[AudioSource],
        doc_channels: int,
        out_channels: int,
    ) -> None:
        self.sources = sources
        self.doc_channels = doc_channels
        self.out_channels = out_channels
        self.budget = MAX_RENDER_WORK_FRAMES

    def charge(self, frames: int) -> None:
        """Charge ``frames`` directly against budget; never roll back on error."""
        if frames > self.budget:
            actual = (MAX_RENDER_WORK_FRAMES - self.budget) + frames
            raise EditError.limit_exceeded(
                "MAX_RENDER_WORK_FRAMES", actual, MAX_RENDER_WORK_FRAMES
            )
        self.budget -= frames


def render_range_from_pieces(
    pieces: Sequence[AudioPieceNode],
    sources: Sequence[AudioSource],
    channel_count: int,
    out_channels: int,
    total_frames: int,
    start_frame: int,
    num_frames: int,
) -> list[list[float]]:
    """Iteratively render ``[start_frame, start_frame + num_frames)``."""
    if isinstance(pieces, (str, bytes, bytearray)) or not isinstance(
        pieces, Sequence
    ):
        raise EditError.invalid_parameter(
            "pieces", "pieces must be a sequence of AudioPieceNode"
        )
    for p in pieces:
        if not isinstance(p, (SourceSpan, SilencePiece, CrossfadePiece)):
            raise EditError.invalid_parameter(
                "pieces", "each piece must be an AudioPieceNode"
            )
    if isinstance(sources, (str, bytes, bytearray)) or not isinstance(
        sources, Sequence
    ):
        raise EditError.invalid_parameter(
            "sources", "sources must be a sequence of AudioSource"
        )
    for src in sources:
        if not isinstance(src, AudioSource):
            raise EditError.invalid_parameter("sources", "must contain AudioSource")
    ch_cnt = validate_channel_count(channel_count)
    if isinstance(out_channels, bool) or not isinstance(out_channels, int):
        raise EditError.invalid_parameter(
            "out_channels", "out_channels must be an integer"
        )
    if out_channels <= 0 or out_channels > ch_cnt:
        raise EditError.invalid_parameter(
            "out_channels",
            "rendered channel count must be in 1..=document channels",
        )
    tot_frames = validate_u64(
        total_frames, "render total_frames", field="total_frames"
    )
    if tot_frames > MAX_TOTAL_FRAMES:
        raise EditError.limit_exceeded(
            "MAX_TOTAL_FRAMES", tot_frames, MAX_TOTAL_FRAMES
        )
    s_frame = validate_u64(start_frame, "render start_frame", field="start_frame")
    if (
        isinstance(num_frames, bool)
        or not isinstance(num_frames, int)
        or num_frames < 0
    ):
        raise EditError.invalid_parameter(
            "num_frames", "num_frames must be a non-negative integer"
        )
    if num_frames > MAX_RENDER_FRAMES:
        raise EditError.limit_exceeded(
            "MAX_RENDER_FRAMES", num_frames, MAX_RENDER_FRAMES
        )
    if s_frame + num_frames > U64_MAX:
        raise EditError.arithmetic_overflow("render range end")
    if s_frame + num_frames > tot_frames:
        raise EditError.out_of_bounds("render_range exceeds document total_frames")

    out: list[list[float]] = [[0.0] * num_frames for _ in range(out_channels)]
    if num_frames == 0:
        return out

    ctx = _RenderCtx(sources, ch_cnt, out_channels)
    _render_pieces_iterative(ctx, pieces, s_frame, num_frames, out, 0)
    return out


def _render_leaf_piece(
    ctx: _RenderCtx,
    piece: SourceSpan | SilencePiece,
    local_start: int,
    local_len: int,
    out: list[list[float]],
    out_offset: int,
) -> None:
    """Render a leaf ``SilencePiece`` or ``SourceSpan`` into ``out``."""
    out_channels = ctx.out_channels
    if isinstance(piece, SilencePiece):
        for ch in range(out_channels):
            buf = out[ch]
            for i in range(out_offset, out_offset + local_len):
                buf[i] = 0.0
        return

    bid = piece.buffer_id.as_u32()
    if bid >= len(ctx.sources):
        raise EditError.not_found("AudioSource", bid)
    src = ctx.sources[bid]
    if src.channel_count() != ctx.doc_channels:
        raise EditError.invalid_parameter(
            "channel_count", "source channel count mismatch"
        )
    src_end = piece.start_frame + piece.len_frames
    if src_end > U64_MAX:
        raise EditError.arithmetic_overflow("source span end")
    if src_end > src.len_frames():
        raise EditError.out_of_bounds("source span exceeds backing buffer")

    src_channels = src.channels()
    gain = piece.gain
    inverted = piece.inverted
    if piece.reversed:
        base_rev = src_end - 1 - local_start
        for ch in range(out_channels):
            src_ch = src_channels[ch]
            dst_ch = out[ch]
            for i in range(local_len):
                raw = src_ch[base_rev - i] * gain
                signed = -raw if inverted else raw
                dst_ch[out_offset + i] = canonicalize_sample("rendered_sample", signed)
    else:
        base_fwd = piece.start_frame + local_start
        for ch in range(out_channels):
            src_ch = src_channels[ch]
            dst_ch = out[ch]
            for i in range(local_len):
                raw = src_ch[base_fwd + i] * gain
                signed = -raw if inverted else raw
                dst_ch[out_offset + i] = canonicalize_sample("rendered_sample", signed)


def _render_pieces_iterative(
    ctx: _RenderCtx,
    root_pieces: Sequence[AudioPieceNode],
    root_start: int,
    root_len: int,
    root_out: list[list[float]],
    root_base: int,
) -> None:
    """Evaluate a piece list tree iteratively using an explicit work stack."""
    stack: list[tuple[object, ...]] = [
        ("LIST", root_pieces, root_start, root_len, root_out, root_base, 0)
    ]
    out_channels = ctx.out_channels

    while stack:
        task = stack.pop()
        tag = task[0]

        if tag == "LIST":
            _, pieces, start_f, n_frames, out_buf, out_base, depth = task  # type: ignore[misc]
            if depth > MAX_XFADE_DEPTH:
                raise EditError.limit_exceeded(
                    "MAX_XFADE_DEPTH", depth, MAX_XFADE_DEPTH
                )
            end_f = start_f + n_frames
            if end_f > U64_MAX:
                raise EditError.arithmetic_overflow("render slice end")
            cursor = 0
            hits: list[tuple[AudioPieceNode, int, int, int]] = []
            for piece in pieces:
                p_len = piece.len_frames
                p_end = cursor + p_len
                if p_end > U64_MAX:
                    raise EditError.arithmetic_overflow("render cursor advance")
                if p_end > start_f and cursor < end_f:
                    local_start = start_f - cursor if start_f > cursor else 0
                    local_end = min(end_f, p_end) - cursor
                    local_len = local_end - local_start
                    out_offset = out_base + (max(cursor, start_f) - start_f)
                    hits.append((piece, local_start, local_len, out_offset))
                cursor = p_end
                if cursor >= end_f:
                    break
            for piece, ls, ll, oo in reversed(hits):
                stack.append(("SINGLE", piece, ls, ll, out_buf, oo, depth))

        elif tag == "SINGLE":
            _, piece, local_start, local_len, out_buf, out_offset, depth = task  # type: ignore[misc]
            ctx.charge(local_len)
            if not isinstance(piece, CrossfadePiece):
                _render_leaf_piece(
                    ctx, piece, local_start, local_len, out_buf, out_offset
                )
            else:
                chunk_cap = min(RENDER_CHUNK_FRAMES, local_len)
                left_chunk = [[0.0] * chunk_cap for _ in range(out_channels)]
                right_chunk = [[0.0] * chunk_cap for _ in range(out_channels)]
                stack.append(
                    (
                        "XFADE_STEP",
                        piece,
                        local_start,
                        local_len,
                        0,
                        left_chunk,
                        right_chunk,
                        out_buf,
                        out_offset,
                        depth,
                    )
                )

        elif tag == "XFADE_STEP":
            (
                _,
                xf,
                local_start,
                local_len,
                done,
                left_chunk,
                right_chunk,
                out_buf,
                out_offset,
                depth,
            ) = task  # type: ignore[misc]
            if done >= local_len:
                continue
            step = min(local_len - done, RENDER_CHUNK_FRAMES)
            for ch in range(out_channels):
                left_chunk[ch][:step] = [0.0] * step
                right_chunk[ch][:step] = [0.0] * step
            chunk_start = local_start + done
            next_done = done + step
            if next_done < local_len:
                stack.append(
                    (
                        "XFADE_STEP",
                        xf,
                        local_start,
                        local_len,
                        next_done,
                        left_chunk,
                        right_chunk,
                        out_buf,
                        out_offset,
                        depth,
                    )
                )
            stack.append(
                (
                    "XFADE_COMBINE",
                    xf,
                    chunk_start,
                    step,
                    left_chunk,
                    right_chunk,
                    out_buf,
                    out_offset + done,
                )
            )
            stack.append(
                ("LIST", xf.right, chunk_start, step, right_chunk, 0, depth + 1)
            )
            stack.append(
                ("LIST", xf.left, chunk_start, step, left_chunk, 0, depth + 1)
            )

        elif tag == "XFADE_COMBINE":
            _, xf, chunk_start, step, left_chunk, right_chunk, out_buf, dst_base = task  # type: ignore[misc]
            curve = xf.curve
            xf_len = xf.len_frames
            ws = xf.window_start
            tot_xf = xf.total_xfade_frames
            rev = xf.reversed
            for i in range(step):
                local_idx = chunk_start + i
                if rev:
                    tail = (xf_len - 1) - local_idx
                    if tail < 0:
                        raise EditError.arithmetic_overflow("reversed crossfade index")
                    curve_pos = ws + tail
                else:
                    curve_pos = ws + local_idx
                lg, rg = curve.gains_at(curve_pos, tot_xf)
                for ch in range(out_channels):
                    mixed = lg * left_chunk[ch][i] + rg * right_chunk[ch][i]
                    out_buf[ch][dst_base + i] = canonicalize_sample(
                        "crossfade_sample", mixed
                    )


def validate_wav_export_limits(
    sample_rate_hz: int,
    channel_count: int,
    num_frames: int,
) -> None:
    """Validate all ``pcm-audio`` WAV export bounds before rendering any sample."""
    if (
        isinstance(num_frames, bool)
        or not isinstance(num_frames, int)
        or num_frames <= 0
    ):
        raise EditError.invalid_parameter(
            "num_frames", "export_wav_bytes requires at least 1 frame"
        )
    if num_frames > MAX_RENDER_FRAMES:
        raise EditError.limit_exceeded(
            "MAX_RENDER_FRAMES", num_frames, MAX_RENDER_FRAMES
        )
    if channel_count <= 0 or channel_count > PCM_MAX_CHANNELS:
        raise EditError.pcm_export_error(
            f"channel count {channel_count} exceeds pcm-audio "
            f"MAX_CHANNELS ({PCM_MAX_CHANNELS})"
        )
    if sample_rate_hz > PCM_MAX_SAMPLE_RATE_HZ:
        raise EditError.pcm_export_error(
            f"sample rate {sample_rate_hz} Hz exceeds pcm-audio "
            f"MAX_SAMPLE_RATE_HZ ({PCM_MAX_SAMPLE_RATE_HZ})"
        )
    total_samples = num_frames * channel_count
    if total_samples > PCM_MAX_SAMPLES:
        raise EditError.pcm_export_error(
            f"interleaved sample count {total_samples} exceeds pcm-audio "
            f"MAX_SAMPLES ({PCM_MAX_SAMPLES})"
        )
    duration = float(total_samples) / float(sample_rate_hz)
    if duration > PCM_MAX_DURATION_SECONDS:
        raise EditError.pcm_export_error(
            f"duration {duration} s exceeds pcm-audio "
            f"MAX_DURATION_SECONDS ({PCM_MAX_DURATION_SECONDS})"
        )
    data_bytes = total_samples * 2
    wav_bytes = 44 + data_bytes
    if wav_bytes > PCM_MAX_WAV_BYTES:
        raise EditError.pcm_export_error(
            f"WAV byte size {wav_bytes} exceeds MAX_WAV_BYTES ({PCM_MAX_WAV_BYTES})"
        )


def _quantize_pcm16(sample: float) -> int:
    """Quantize a finite float sample into signed 16-bit PCM matching ``pcm-audio``."""
    bounded = min(1.0, max(-1.0, sample))
    if bounded >= 0.0:
        raw = int(round(bounded * _PCM16_MAX))
    else:
        raw = int(round(bounded * abs(_PCM16_MIN)))
    return max(_PCM16_MIN, min(_PCM16_MAX, raw))


def encode_wav_bytes(
    sample_rate_hz: int,
    channel_count: int,
    rendered: Sequence[Sequence[float]],
    num_frames: int,
) -> bytes:
    """Encode ``[channel][frame]`` samples to canonical 16-bit PCM RIFF/WAVE."""
    validate_wav_export_limits(sample_rate_hz, channel_count, num_frames)
    data_bytes = num_frames * channel_count * 2
    riff_chunk_size = 36 + data_bytes
    block_align = channel_count * 2
    byte_rate = sample_rate_hz * block_align

    header = struct.pack(
        "<4sI4s4sIHHIIHH4sI",
        b"RIFF",
        riff_chunk_size,
        b"WAVE",
        b"fmt ",
        16,
        1,  # PCM
        channel_count,
        sample_rate_hz,
        byte_rate,
        block_align,
        16,
        b"data",
        data_bytes,
    )
    pcm_samples: list[int] = []
    for frame in range(num_frames):
        for ch in range(channel_count):
            pcm_samples.append(_quantize_pcm16(rendered[ch][frame]))
    payload = struct.pack(f"<{len(pcm_samples)}h", *pcm_samples)
    return header + payload
