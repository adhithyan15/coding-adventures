"""Hostile-input tests for audio-edit-core (AUD01).

Covers CWE-20 (NaN, +/-Inf, -0.0, subnormals, Python bool trap, invalid rates),
CWE-190/191 (u64 overflows, underflows, OOB ranges), CWE-400 (resource caps,
MAX_RENDER_WORK_FRAMES amplification), CWE-674 (MAX_XFADE_DEPTH), and strict
transactional atomicity on failed edits.
"""

from __future__ import annotations

import math

from _harness import raises, register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main

from audio_edit_core import (
    MAX_BUFFERS,
    MAX_CHANNELS,
    MAX_GAIN,
    MAX_PIECES,
    MAX_RENDER_FRAMES,
    MAX_SAMPLE_AMPLITUDE,
    MAX_SNAP_WINDOW,
    MAX_TOTAL_FRAMES,
    MAX_UNDO_DEPTH,
    MAX_XFADE_DEPTH,
    MAX_XFADE_FRAMES,
    SUBNORMAL_THRESHOLD,
    U64_MAX,
    AudioClipboard,
    AudioDocument,
    AudioPiece,
    AudioSource,
    BufferId,
    CompRegion,
    CrossfadeCurve,
    CrossfadePiece,
    EditError,
    FadeKind,
    SilencePiece,
    SourceSpan,
    canonicalize_sample,
    cut_length_after,
    paste_length_after,
    snap_window_bounds,
    split_piece_bounds,
    validate_gain,
    validate_piece_budget_u64,
    validate_range_u64,
    validate_undo_depth_u64,
    validate_xfade_u64,
)


def _sample_doc(frames: int = 32, channels: int = 2) -> AudioDocument:
    chs = [
        [(float(i + c) / float(max(frames, 1))) * 0.8 - 0.4 for i in range(frames)]
        for c in range(channels)
    ]
    return AudioDocument.from_source(AudioSource(48_000, chs))


def test_hostile_cwe20_nan_inf_subnormal_neg_zero_and_bool_trap() -> None:
    for bad in (float("nan"), float("inf"), float("-inf")):
        with raises(EditError) as exc:
            canonicalize_sample("s", bad)
        assert exc.value.kind == "InvalidParameter"
        with raises(EditError):
            AudioSource(48_000, [[0.1, bad]])
        with raises(EditError):
            validate_gain(bad)

    for b in (True, False):
        with raises(EditError):
            canonicalize_sample("s", b)
        with raises(EditError):
            validate_gain(b)
        with raises(EditError):
            AudioSource(b, [[0.1]])  # type: ignore[arg-type]
        with raises(EditError):
            AudioDocument(48_000, b)  # type: ignore[arg-type]
        with raises(EditError):
            validate_range_u64(b, 1, 10)  # type: ignore[arg-type]
        with raises(EditError):
            BufferId(b)  # type: ignore[arg-type]

    for tiny in (-0.0, 1.0e-31, -1.0e-31, 5.0e-324, -5.0e-324):
        clean = canonicalize_sample("s", tiny)
        assert clean == 0.0
        assert math.copysign(1.0, clean) == 1.0
        src = AudioSource(48_000, [[tiny, 0.5]])
        assert src.sample_at(0, 0) == 0.0
        assert math.copysign(1.0, src.sample_at(0, 0)) == 1.0

    with raises(EditError):
        AudioSource(48_000, [[MAX_SAMPLE_AMPLITUDE + 1.0]])
    with raises(EditError):
        AudioSource(7_999, [[0.1]])
    with raises(EditError):
        AudioSource(384_001, [[0.1]])
    with raises(EditError):
        AudioSource(48_000, [])
    with raises(EditError):
        AudioSource(48_000, [[]])
    with raises(EditError):
        AudioSource(48_000, [[0.1, 0.2], [0.1]])
    with raises(EditError):
        validate_gain(-0.1)
    with raises(EditError):
        validate_gain(MAX_GAIN + 0.1)
    assert SUBNORMAL_THRESHOLD == 1.0e-30


def test_hostile_cwe190_overflow_underflow_and_oob() -> None:
    with raises(EditError) as exc:
        validate_range_u64(U64_MAX, 1, 100)
    assert exc.value.kind == "ArithmeticOverflow"

    with raises(EditError) as exc:
        validate_range_u64(0, 0, 100)
    assert exc.value.kind == "InvalidParameter"

    with raises(EditError) as exc:
        validate_range_u64(90, 11, 100)
    assert exc.value.kind == "OutOfBounds"

    with raises(EditError) as exc:
        validate_piece_budget_u64(U64_MAX, 1)
    assert exc.value.kind == "ArithmeticOverflow"

    with raises(EditError) as exc:
        split_piece_bounds(U64_MAX - 2, 10, U64_MAX)
    assert exc.value.kind == "ArithmeticOverflow"

    with raises(EditError) as exc:
        paste_length_after(MAX_TOTAL_FRAMES, 0, 1)
    assert exc.value.kind == "LimitExceeded"

    with raises(EditError) as exc:
        cut_length_after(100, 90, 11)
    assert exc.value.kind == "OutOfBounds"

    doc = _sample_doc(16, 1)
    with raises(EditError) as exc:
        doc.crossfade_join(2, 4, CrossfadeCurve.LINEAR)
    assert exc.value.kind == "OutOfBounds"
    with raises(EditError) as exc:
        doc.crossfade_join(14, 4, CrossfadeCurve.LINEAR)
    assert exc.value.kind == "OutOfBounds"


def test_hostile_cwe400_caps_and_render_work_budget() -> None:
    with raises(EditError) as exc:
        AudioDocument(48_000, MAX_CHANNELS + 1)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_CHANNELS"

    with raises(EditError) as exc:
        validate_xfade_u64(MAX_XFADE_FRAMES + 1)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_XFADE_FRAMES"

    with raises(EditError) as exc:
        snap_window_bounds(0, MAX_SNAP_WINDOW + 1, 100)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_SNAP_WINDOW"

    with raises(EditError) as exc:
        validate_piece_budget_u64(MAX_PIECES, 1)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_PIECES"

    with raises(EditError) as exc:
        validate_undo_depth_u64(MAX_UNDO_DEPTH + 1)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_UNDO_DEPTH"

    doc = _sample_doc(16, 1)
    with raises(EditError) as exc:
        doc.render_range(0, MAX_RENDER_FRAMES + 1)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_RENDER_FRAMES"

    # MAX_BUFFERS limit
    buf_doc = AudioDocument(48_000, 1)
    tiny_src = AudioSource(48_000, [[0.1]])
    for _ in range(MAX_BUFFERS):
        buf_doc.add_source(tiny_src)
    with raises(EditError) as exc:
        buf_doc.add_source(tiny_src)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_BUFFERS"

    # MAX_RENDER_WORK_FRAMES amplification guard (deep binary crossfade tree)
    small = AudioSource(48_000, [[0.1] * 16_384])
    xf_doc = AudioDocument.from_source(small)
    clip_16k = xf_doc.copy(0, 16_384)
    for _ in range(7):
        xf_doc.paste(xf_doc.total_frames(), clip_16k)
    # 1_048_576? 8 * 16384 = 131072 -> let's crossfade 6 levels of 262_144 using paste
    xf_doc2 = AudioDocument.from_source(small)
    for _ in range(4):
        c_all = xf_doc2.copy(0, xf_doc2.total_frames())
        xf_doc2.paste(xf_doc2.total_frames(), c_all)
    # Now xf_doc2 has 262_144 frames built from 16_384-frame source!
    for _ in range(5):
        cur = xf_doc2.copy(0, 262_144)
        xf_doc2.paste(xf_doc2.total_frames(), cur)
        xf_doc2.crossfade_join(262_144, 262_144, CrossfadeCurve.LINEAR)
    # 5 levels => 2^5 = 32 leaf evals + 31 xfade nodes = 63 * 262144 = 16,515,072
    # Add 1 more level -> 127 * 262144 = 33,292,288 > MAX_RENDER_WORK_FRAMES
    cur = xf_doc2.copy(0, 262_144)
    xf_doc2.paste(xf_doc2.total_frames(), cur)
    xf_doc2.crossfade_join(262_144, 262_144, CrossfadeCurve.LINEAR)
    with raises(EditError) as exc:
        xf_doc2.render_range(0, 262_144)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_RENDER_WORK_FRAMES"


def test_hostile_cwe674_max_xfade_depth_and_undo_eviction() -> None:
    src = AudioSource(48_000, [[0.25] * 8])
    doc = AudioDocument.from_source(src)
    for _ in range(MAX_XFADE_DEPTH):
        doc.apply_fade(0, 8, FadeKind.FADE_IN, CrossfadeCurve.LINEAR)

    # One more nesting level exceeds MAX_XFADE_DEPTH without crashing or recursing
    with raises(EditError) as exc:
        doc.apply_fade(0, 8, FadeKind.FADE_IN, CrossfadeCurve.LINEAR)
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_XFADE_DEPTH"

    # Directly constructed CrossfadePiece deeper than MAX_XFADE_DEPTH fails closed
    node: SilencePiece | CrossfadePiece = SilencePiece(4)
    for _ in range(MAX_XFADE_DEPTH):
        node = CrossfadePiece(
            (node,), (SilencePiece(4),), 4, CrossfadeCurve.LINEAR, 0, 4
        )
    with raises(EditError) as exc:
        CrossfadePiece(
            (node,), (SilencePiece(4),), 4, CrossfadeCurve.LINEAR, 0, 4
        )
    assert exc.value.kind == "LimitExceeded"
    assert exc.value.limit == "MAX_XFADE_DEPTH"

    # Undo eviction at MAX_UNDO_DEPTH
    u_doc = AudioDocument.from_source(AudioSource(48_000, [[0.5] * 16]))
    for i in range(MAX_UNDO_DEPTH + 10):
        u_doc.invert(0, 1 + (i % 4))
    assert u_doc.undo_depth() == MAX_UNDO_DEPTH


def test_hostile_transactional_atomicity_and_wav_prevalidation() -> None:
    doc = _sample_doc(16, 2)
    doc.split(8)
    before_pieces = doc.pieces()
    before_total = doc.total_frames()
    before_undo = doc.undo_depth()

    # Incompatible paste must not mutate doc
    other_sr = AudioDocument.from_source(AudioSource(44_100, [[0.1] * 4, [0.2] * 4]))
    bad_clip = other_sr.copy(0, 4)
    with raises(EditError):
        doc.paste(0, bad_clip)
    assert doc.pieces() == before_pieces
    assert doc.total_frames() == before_total
    assert doc.undo_depth() == before_undo

    # Corrupt clipboard fails closed in AudioClipboard.__init__
    with raises(EditError):
        AudioClipboard(48_000, 2, 99, (SilencePiece(4),))
    with raises(EditError):
        AudioClipboard(48_000, 1, 4, ["evil"])  # type: ignore[list-item]

    # Out-of-bounds cut/trim/slip/roll/slide leave doc intact
    with raises(EditError):
        doc.cut(10, 10)
    with raises(EditError):
        doc.trim(10, 10)
    with raises(EditError):
        doc.slip(0, 8, 100)
    with raises(EditError):
        doc.roll_edit(8, 100)
    with raises(EditError):
        doc.slide(0, 8, 1)
    assert doc.pieces() == before_pieces
    assert doc.total_frames() == before_total
    assert doc.undo_depth() == before_undo

    # WAV export pre-validation fails before rendering on >8 channels or >192kHz
    ch9 = [[0.1] * 4 for _ in range(9)]
    hi_ch = AudioDocument.from_source(AudioSource(48_000, ch9))
    with raises(EditError) as exc:
        hi_ch.export_wav_bytes(0, 4)
    assert exc.value.kind == "PcmExportError"

    hi_sr = AudioDocument.from_source(AudioSource(384_000, [[0.1] * 4]))
    with raises(EditError) as exc:
        hi_sr.export_wav_bytes(0, 4)
    assert exc.value.kind == "PcmExportError"

    # Comping hostile errors
    with raises(EditError):
        AudioDocument.comp_takes(48_000, 1, [], [])
    with raises(EditError):
        AudioDocument.comp_takes(
            48_000,
            1,
            [AudioSource(48_000, [[0.1] * 4])],
            [CompRegion(BufferId(9), 0, 2)],
        )

    # Silent peak/loudness normalize rejects silence
    s_doc = AudioDocument.from_source(AudioSource(48_000, [[0.0] * 4800]))
    with raises(EditError):
        s_doc.peak_normalize(0, 4800)
    with raises(EditError):
        s_doc.loudness_normalize(0, 4800)


def test_hostile_additional_coverage_guards() -> None:
    # BufferId and AudioSource guards
    b0 = BufferId(0)
    b1 = BufferId(1)
    assert b0 < b1
    assert hash(b0) == hash(0)
    assert repr(b0) == "BufferId(0)"
    assert b0 != "0"
    with raises(EditError):
        BufferId(-1)
    with raises(EditError):
        AudioSource(48_000, "not-seq")  # type: ignore[arg-type]
    with raises(EditError):
        AudioSource(48_000, ["bad"])  # type: ignore[list-item]
    with raises(EditError):
        AudioSource(48_000, [[0.1], "bad"])  # type: ignore[list-item]
    s = AudioSource(48_000, [[0.1, -0.2]])
    assert s == AudioSource(48_000, [[0.1, -0.2]])
    assert s != "x"
    assert "AudioSource" in repr(s)
    with raises(EditError):
        s.sample_at(True, 0)  # type: ignore[arg-type]
    with raises(EditError):
        s.sample_at(5, 0)
    with raises(EditError):
        s.sample_at(0, 99)

    # Large integer / OverflowError in canonicalize_sample and validate_u64
    with raises(EditError):
        canonicalize_sample("x", 10**400)
    with raises(EditError):
        validate_range_u64(0, 1, MAX_TOTAL_FRAMES + 1)
    with raises(EditError):
        validate_xfade_u64(0)
    with raises(EditError):
        paste_length_after(100, 0, 0)
    with raises(EditError):
        paste_length_after(100, 101, 1)
    with raises(EditError):
        snap_window_bounds(0, 4, 0)
    with raises(EditError):
        snap_window_bounds(5, 2, 5)
    with raises(EditError):
        split_piece_bounds(10, 0, 10)
    with raises(EditError):
        split_piece_bounds(10, 5, 10)

    # Piece constructors and validation errors
    with raises(EditError):
        AudioPiece.source("bad")  # type: ignore[arg-type]
    with raises(EditError):
        SilencePiece(0)
    with raises(EditError):
        SourceSpan(b0, 0, 0)
    with raises(EditError):
        SourceSpan(b0, 0, 2, reversed="no")  # type: ignore[arg-type]
    with raises(EditError):
        SourceSpan(b0, 0, 2, inverted="no")  # type: ignore[arg-type]
    with raises(EditError):
        CrossfadePiece((), (), 0, CrossfadeCurve.LINEAR, 0, 1)
    with raises(EditError):
        CrossfadePiece((), (), 2, CrossfadeCurve.LINEAR, 2, 2)
    with raises(EditError):
        CrossfadePiece((), (), 2, "bad", 0, 2)  # type: ignore[arg-type]
    with raises(EditError):
        CrossfadePiece((), (), 2, CrossfadeCurve.LINEAR, 0, 2, reversed="x")  # type: ignore[arg-type]
    with raises(EditError):
        AudioPiece.slice(SilencePiece(4), 0, 0)
    with raises(EditError):
        AudioPiece.slice(SilencePiece(4), 2, 5)

    # Document / WAV prevalidation edge cases
    doc = _sample_doc(16, 1)
    with raises(EditError):
        doc.render_range(0, -1)
    with raises(EditError):
        doc.render_range(10, 10)
    with raises(EditError):
        doc.export_wav_bytes(0, 0)
    with raises(EditError):
        doc.export_wav_bytes(0, MAX_RENDER_FRAMES + 1)
    with raises(EditError):
        doc.insert_buffer_span(0, BufferId(99), 0, 1)
    with raises(EditError):
        doc.split(0)
    with raises(EditError):
        doc.apply_fade(0, 4, "bad", CrossfadeCurve.LINEAR)  # type: ignore[arg-type]
    with raises(EditError):
        doc.apply_fade(0, 4, FadeKind.FADE_IN, "bad")  # type: ignore[arg-type]
    with raises(EditError):
        doc.crossfade_join(4, 2, "bad")  # type: ignore[arg-type]
    with raises(EditError):
        doc.peak_normalize(0, 4, 50.0)
    with raises(EditError):
        doc.loudness_normalize(0, 4, 10.0)
    with raises(EditError):
        doc.roll_edit(0, 1)
    with raises(EditError):
        doc.roll_edit(8, -20)
    with raises(EditError):
        doc.slide(0, 4, -1)
    with raises(EditError):
        doc.slide(12, 4, 1)
    with raises(EditError):
        doc.slide(4, 4, -10)
    with raises(EditError):
        doc.slide(4, 4, 100)
    # 60s WAV duration limit at 8kHz * 1ch -> 480_000 samples max
    chunk_8k = AudioSource(8_000, [[0.1] * 60_000])
    big_8k = AudioDocument.from_source(chunk_8k)
    clip_8k = big_8k.copy(0, 60_000)
    for _ in range(8):
        big_8k.paste(big_8k.total_frames(), clip_8k)
    with raises(EditError) as exc:
        big_8k.export_wav_bytes(0, 480_001)
    assert exc.value.kind == "PcmExportError"

    # Additional hostile comp_takes, validate_piece_tree, and slip/roll errors
    with raises(EditError):
        AudioDocument.comp_takes(
            48_000,
            1,
            [AudioSource(48_000, [[0.1] * 4])],
            [CompRegion(b0, 0, 2)],
            crossfade_frames=True,  # type: ignore[arg-type]
        )
    with raises(EditError):
        AudioDocument.comp_takes(
            48_000,
            1,
            [AudioSource(48_000, [[0.1] * 4])],
            [CompRegion(b0, 0, 2)],
            curve="bad",  # type: ignore[arg-type]
        )
    with raises(EditError):
        AudioDocument.comp_takes(
            48_000,
            1,
            [AudioSource(48_000, [[0.1] * 4])],
            ["bad"],  # type: ignore[list-item]
        )
    with raises(EditError):
        doc.slip(0, 4, -5)
    with raises(EditError):
        doc.add_source("bad")  # type: ignore[arg-type]
    with raises(EditError):
        doc.append_source("bad")  # type: ignore[arg-type]
    with raises(EditError):
        AudioDocument.from_source("bad")  # type: ignore[arg-type]
    with raises(EditError):
        doc.paste(0, "bad")  # type: ignore[arg-type]
    with raises(EditError):
        doc.get_source("bad")  # type: ignore[arg-type]
    with raises(EditError):
        doc.insert_buffer_span(0, "bad", 0, 1)  # type: ignore[arg-type]
    # Corrupt CrossfadePiece branch validation (Finding 1 & Finding 2)
    with raises(EditError):
        CrossfadePiece(123, (SilencePiece(4),), 4, CrossfadeCurve.LINEAR, 0, 4)  # type: ignore[arg-type]
    with raises(EditError):
        CrossfadePiece(
            ("not_a_piece",), (SilencePiece(4),), 4, CrossfadeCurve.LINEAR, 0, 4  # type: ignore[arg-type]
        )
    with raises(EditError):
        CrossfadePiece(
            (SilencePiece(2),), (SilencePiece(4),), 4, CrossfadeCurve.LINEAR, 0, 4
        )
    with raises(EditError):
        AudioPiece.len_frames("evil")  # type: ignore[arg-type]
    with raises(EditError):
        AudioPiece.node_count("evil")  # type: ignore[arg-type]
    with raises(EditError):
        AudioPiece.xfade_depth("evil")  # type: ignore[arg-type]
    with raises(EditError):
        AudioPiece.slice("evil", 0, 1)  # type: ignore[arg-type]
    with raises(EditError):
        AudioPiece.reversed("evil")  # type: ignore[arg-type]
    with raises(EditError):
        AudioPiece.inverted("evil")  # type: ignore[arg-type]
    with raises(EditError):
        AudioPiece.crossfade("bad", [SilencePiece(1)], 1, CrossfadeCurve.LINEAR, 0, 1)  # type: ignore[arg-type]
    with raises(EditError):
        CompRegion("evil", 0, 5)  # type: ignore[arg-type]
    with raises(EditError):
        AudioDocument.comp_takes(48_000, 1, 123, 456)  # type: ignore[arg-type]
    with raises(EditError):
        doc.measure_peak("bad")  # type: ignore[arg-type]
    with raises(EditError):
        doc.measure_lufs("bad")  # type: ignore[arg-type]
    from audio_edit_core import EditCommand, UndoRedoCommandStack
    from audio_edit_core.render import render_range_from_pieces

    with raises(EditError):
        EditCommand("", (), 0, (), 0)
    with raises(EditError):
        UndoRedoCommandStack().push("str")  # type: ignore[arg-type]
    with raises(EditError):
        render_range_from_pieces([], [], True, 1, 0, 0, 0)  # type: ignore[arg-type]
    with raises(EditError):
        render_range_from_pieces([], [], 1000, 1, 0, 0, 0)
    with raises(EditError):
        render_range_from_pieces([], [], 1, True, 0, 0, 0)  # type: ignore[arg-type]
    with raises(EditError):
        render_range_from_pieces([], [], 1, 1, True, 0, 0)  # type: ignore[arg-type]
    with raises(EditError):
        render_range_from_pieces("bad", [], 1, 1, 0, 0, 0)  # type: ignore[arg-type]
    with raises(EditError):
        render_range_from_pieces(["bad"], [], 1, 1, 0, 0, 0)  # type: ignore[list-item]
    with raises(EditError):
        render_range_from_pieces([], "bad", 1, 1, 0, 0, 0)  # type: ignore[arg-type]
    with raises(EditError):
        render_range_from_pieces([], ["bad"], 1, 1, 0, 0, 0)  # type: ignore[list-item]
    with raises(EditError):
        render_range_from_pieces([], [], 1, 2, 0, 0, 0)
    with raises(EditError):
        render_range_from_pieces([], [], 1, 1, MAX_TOTAL_FRAMES + 1, 0, 0)
    with raises(EditError):
        CrossfadePiece(
            (SilencePiece(1),), 123, 1, CrossfadeCurve.LINEAR, 0, 1  # type: ignore[arg-type]
        )
    with raises(EditError):
        CrossfadePiece(
            (SilencePiece(1),),
            ("bad",),  # type: ignore[arg-type]
            1,
            CrossfadeCurve.LINEAR,
            0,
            1,
        )
    with raises(EditError):
        CrossfadePiece(
            (SilencePiece(1),),
            (SilencePiece(1),),
            MAX_TOTAL_FRAMES + 1,
            CrossfadeCurve.LINEAR,
            0,
            MAX_TOTAL_FRAMES + 1,
        )
    with raises(EditError):
        AudioPiece.crossfade(
            [SilencePiece(1)], "bad", 1, CrossfadeCurve.LINEAR, 0, 1  # type: ignore[arg-type]
        )
    with raises(EditError):
        AudioClipboard(48_000, 1, MAX_TOTAL_FRAMES + 1, ())
    with raises(EditError):
        AudioClipboard(48_000, 1, 1, "bad")  # type: ignore[arg-type]
    with raises(EditError):
        EditCommand("x", "bad", 0, (), 0)  # type: ignore[arg-type]
    with raises(EditError):
        EditCommand("x", ["bad"], 0, (), 0)  # type: ignore[list-item]
    with raises(EditError):
        EditCommand("x", (), MAX_TOTAL_FRAMES + 1, (), 0)
    with raises(EditError):
        CompRegion(b0, 0, 0)
    with raises(EditError):
        CompRegion(b0, U64_MAX, 2)
    with raises(EditError):
        doc.measure_peak(100)
    with raises(EditError):
        doc.measure_lufs(100)
    with raises(EditError):
        AudioDocument.comp_takes(
            48_000,
            1,
            [AudioSource(48_000, [[0.1]])] * (MAX_BUFFERS + 1),
            [CompRegion(b0, 0, 1)],
        )
    with raises(EditError):
        AudioDocument.comp_takes(
            48_000,
            1,
            [AudioSource(48_000, [[0.1]])],
            [CompRegion(b0, 0, 1)] * (MAX_PIECES + 1),
        )
    # Excessive gain scaling in normalize
    tiny_doc = AudioDocument.from_source(AudioSource(48_000, [[1.0e-5] * 100]))
    with raises(EditError):
        tiny_doc.peak_normalize(0, 100, target_peak_db=0.0)


def register_tests(suite: Suite) -> None:
    """Register all hostile-input tests."""
    register_module_tests(suite, "hostile_inputs", globals())


if __name__ == "__main__":
    s = Suite()
    register_tests(s)
    raise SystemExit(run_main(s))
