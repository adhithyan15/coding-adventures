"""Unit tests for audio-edit-core (AUD01)."""

from __future__ import annotations

import math
import struct

from _harness import raises, register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main

from audio_edit_core import (
    AudioDocument,
    AudioPiece,
    AudioSource,
    BufferId,
    CompRegion,
    CrossfadeCurve,
    EditCommand,
    EditError,
    FadeKind,
    SilencePiece,
    SourceSpan,
    UndoRedoCommandStack,
)


def _ramp_source(sr: int, frames: int) -> AudioSource:
    ch0: list[float] = []
    ch1: list[float] = []
    denom = float(max(frames, 2) - 1)
    for i in range(frames):
        v = -0.8 + 1.6 * float(i) / denom
        ch0.append(v)
        ch1.append(-v)
    return AudioSource(sr, [ch0, ch1])


def test_non_destructive_cut_copy_paste_split_trim_undo_redo() -> None:
    src = _ramp_source(48_000, 100)
    orig = src.channels()
    doc = AudioDocument.from_source(src)
    assert doc.total_frames() == 100
    assert doc.piece_count() == 1
    assert doc.sample_rate_hz() == 48_000
    assert doc.channel_count() == 2
    assert doc.buffer_count() == 1
    assert doc.node_count() == 1

    doc.split(40)
    assert doc.piece_count() == 2
    assert doc.total_frames() == 100

    clip = doc.copy(10, 20)
    assert clip.len_frames() == 20

    cut_clip = doc.cut(20, 30)
    assert cut_clip.len_frames() == 30
    assert doc.total_frames() == 70

    doc.paste(10, clip)
    assert doc.total_frames() == 90

    doc.trim(5, 50)
    assert doc.total_frames() == 50

    assert doc.undo_history() == ("split", "cut", "paste", "trim")
    doc.undo()
    assert doc.total_frames() == 90
    doc.undo()
    assert doc.total_frames() == 70
    doc.undo()
    assert doc.total_frames() == 100
    doc.undo()
    assert doc.piece_count() == 1
    with raises(EditError) as exc:
        doc.undo()
    assert exc.value.kind == "EmptyUndoStack"

    doc.redo()
    doc.redo()
    assert doc.total_frames() == 70
    assert len(doc.redo_history()) == 2
    doc.silence(0, 10)
    assert doc.redo_depth() == 0
    with raises(EditError) as exc:
        doc.redo()
    assert exc.value.kind == "EmptyRedoStack"

    stored = doc.get_source(BufferId(0))
    assert stored is not None
    assert stored.channels() == orig
    assert doc.get_source(BufferId(99)) is None


def test_reverse_invert_fades_crossfade_join_and_wav_export() -> None:
    s1 = AudioSource(48_000, [[0.2, 0.4, 0.6, 0.8]])
    s2 = AudioSource(48_000, [[-0.8, -0.6, -0.4, -0.2]])
    doc = AudioDocument.from_source(s1)
    doc.append_source(s2)
    assert doc.total_frames() == 8

    doc.invert(0, 4)
    assert doc.render_range(0, 4)[0] == [-0.2, -0.4, -0.6, -0.8]

    doc.reverse(0, 4)
    assert doc.render_range(0, 4)[0] == [-0.8, -0.6, -0.4, -0.2]

    doc.apply_fade(0, 4, FadeKind.FADE_IN, CrossfadeCurve.LINEAR)
    r_fade = doc.render_range(0, 4)[0]
    assert r_fade[0] == 0.0
    assert abs(r_fade[3] - (-0.2)) < 1e-12

    doc.apply_fade(4, 4, FadeKind.FADE_OUT, CrossfadeCurve.SCURVE)
    doc.crossfade_join(4, 2, CrossfadeCurve.EQUAL_POWER)
    assert doc.total_frames() == 6

    wav = doc.export_wav_bytes(0, 6)
    assert wav[:4] == b"RIFF"
    assert wav[8:12] == b"WAVE"
    (riff_size,) = struct.unpack("<I", wav[4:8])
    assert riff_size == len(wav) - 8
    (audio_fmt, channels, sr, _br, _ba, bps) = struct.unpack("<HHIIHH", wav[20:36])
    assert (audio_fmt, channels, sr, bps) == (1, 1, 48_000, 16)
    (data_size,) = struct.unpack("<I", wav[40:44])
    assert data_size == 12


def test_snap_to_zero_crossing_tie_breaking() -> None:
    src = AudioSource(
        48_000, [[0.5, 0.5, 0.5, -0.5, -0.5, -0.5, -0.5, 0.0, 0.4]]
    )
    doc = AudioDocument.from_source(src)
    assert doc.snap_to_zero_crossing(4, 4) == 3
    assert doc.snap_to_zero_crossing(6, 4) == 7

    tie_src = AudioSource(48_000, [[0.5, 0.0, 0.5, 0.5, 0.5, 0.0, 0.5]])
    tie_doc = AudioDocument.from_source(tie_src)
    assert tie_doc.snap_to_zero_crossing(3, 4) == 1

    # No zero crossing: picks minimum |sample|
    no_zc = AudioSource(48_000, [[0.9, 0.2, 0.8, 0.2, 0.9]])
    no_zc_doc = AudioDocument.from_source(no_zc)
    assert no_zc_doc.snap_to_zero_crossing(2, 2) == 1


def test_slip_ripple_roll_slide_comping_and_normalize() -> None:
    s1 = AudioSource(48_000, [[float(i) / 100.0 for i in range(20)]])
    s2 = AudioSource(48_000, [[-float(i + 1) / 100.0 for i in range(20)]])
    doc = AudioDocument.new(48_000, 1)
    b0 = doc.add_source(s1)
    b1 = doc.add_source(s2)

    doc.insert_buffer_span(0, b0, 5, 10, gain=1.0)
    assert doc.render_range(0, 10)[0] == [float(i) / 100.0 for i in range(5, 15)]

    # Slip forward by 3 and backward by 2
    doc.slip(0, 10, 3)
    assert doc.render_range(0, 10)[0] == [float(i) / 100.0 for i in range(8, 18)]
    doc.slip(0, 10, -2)
    assert doc.render_range(0, 10)[0] == [float(i) / 100.0 for i in range(6, 16)]

    # Add second region so we can roll and slide
    doc.insert_buffer_span(10, b1, 5, 10, gain=1.0)
    assert doc.total_frames() == 20
    doc.roll_edit(10, 2)
    assert doc.total_frames() == 20
    assert doc.render_range(10, 2)[0] == [0.16, 0.17]
    doc.roll_edit(12, -3)
    assert doc.total_frames() == 20

    # Slide middle region right/left between silence/source neighbors
    s3 = AudioSource(48_000, [[0.5] * 10])
    doc2 = AudioDocument.from_source(s3)
    doc2.silence(0, 4)
    doc2.silence(7, 3)
    # Timeline: Silence(4), Source(4..7), Silence(3)
    doc2.slide(4, 3, 2)
    assert doc2.total_frames() == 10
    assert doc2.render_range(0, 10)[0] == [0.0] * 6 + [0.5] * 3 + [0.0]
    doc2.slide(6, 3, -2)
    assert doc2.render_range(0, 10)[0] == [0.0] * 4 + [0.5] * 3 + [0.0] * 3

    # Ripple delete & ripple insert
    clip = doc2.copy(4, 3)
    doc2.ripple_delete(0, 4)
    assert doc2.total_frames() == 6
    doc2.ripple_insert(0, clip)
    assert doc2.total_frames() == 9

    # Gap-free comping with crossfade
    comp = AudioDocument.comp_takes(
        48_000,
        1,
        [s1, s2],
        [CompRegion(b0, 0, 8), CompRegion(b1, 0, 8)],
        crossfade_frames=2,
        curve=CrossfadeCurve.EQUAL_POWER,
    )
    assert comp.total_frames() == 14

    # Peak & loudness normalize
    tone = [
        0.25 * math.sin(2.0 * math.pi * 1000.0 * i / 48_000.0)
        for i in range(4800)
    ]
    tdoc = AudioDocument.from_source(AudioSource(48_000, [tone]))
    g = tdoc.peak_normalize(0, 4800, target_peak_db=-6.0)
    assert abs(tdoc.measure_peak() - (10.0 ** (-6.0 / 20.0))) < 1e-3
    assert g > 1.0
    # Multi-block BS.1770 gating test (>= 0.4s at 8kHz = 3200 frames)
    sr_8k = 8_000
    tone_8k = [
        0.2 * math.sin(2.0 * math.pi * 500.0 * i / sr_8k) for i in range(4_800)
    ]
    doc_8k = AudioDocument.from_source(AudioSource(sr_8k, [tone_8k]))
    lufs_8k = doc_8k.measure_lufs()
    assert -30.0 < lufs_8k < -5.0
    doc_8k.loudness_normalize(0, 4_800, target_lufs=-16.0)
    assert abs(doc_8k.measure_lufs() - (-16.0)) < 0.2

    # Zero-delta no-ops & reversed crossfade/slip/undo-redo command stack coverage
    doc_8k.slip(0, 100, 0)
    doc_8k.roll_edit(100, 0)
    doc_8k.slide(100, 100, 0)
    doc_8k.apply_fade(0, 8, FadeKind.FADE_IN, CrossfadeCurve.EQUAL_POWER)
    doc_8k.slip(0, 8, 1)
    doc_8k.reverse(0, 8)
    doc_8k.invert(0, 8)
    assert len(doc_8k.render_range(0, 8)[0]) == 8
    assert CrossfadeCurve.LINEAR.gains_at(0, 1) == (0.5, 0.5)
    assert doc_8k.render_range(0, 0) == [[]]

    # Reversed span coalescing & negative roll/slide across source/silence
    rev_src = AudioSource(48_000, [[float(i) / 20.0 for i in range(16)]])
    rdoc = AudioDocument.from_source(rev_src)
    rdoc.reverse(0, 16)
    rdoc.split(8)
    assert rdoc.piece_count() == 2
    rdoc.invert(0, 16)
    rdoc.invert(0, 16)
    assert rdoc.piece_count() == 1
    rdoc.silence(0, 4)
    rdoc.roll_edit(4, -2)
    assert rdoc.total_frames() == 16
    rdoc.roll_edit(2, 2)
    assert rdoc.total_frames() == 16

    # UndoRedoCommandStack empty errors & eviction
    stk = UndoRedoCommandStack()
    with raises(EditError) as exc:
        stk.pop_undo()
    assert exc.value.kind == "EmptyUndoStack"
    with raises(EditError) as exc:
        stk.pop_redo()
    assert exc.value.kind == "EmptyRedoStack"
    for i in range(260):
        stk.push(EditCommand(f"c{i}", (SilencePiece(2),), 2, (SilencePiece(2),), 2))
    assert stk.undo_depth() == 256
    for _ in range(256):
        stk.pop_undo()
    assert stk.redo_depth() == 256

    # Multi-chunk crossfade rendering (> 4096 frames), slip on crossfade,
    # and peak_normalize scaling across Silence + CrossfadePiece
    ch5_mono = [
        0.1 * math.sin(2.0 * math.pi * 440.0 * i / 8_000.0) for i in range(6_000)
    ]
    ch5 = [list(ch5_mono) for _ in range(5)]
    doc5 = AudioDocument.from_source(AudioSource(8_000, ch5))
    doc5.apply_fade(0, 5_000, FadeKind.FADE_IN, CrossfadeCurve.EQUAL_POWER)
    doc5.silence(5_000, 500)
    doc5.slip(0, 5_500, 10)
    doc5.peak_normalize(0, 6_000, target_peak_db=-3.0)
    lufs5 = doc5.measure_lufs(0, 6_000)
    assert lufs5 > -60.0
    rendered5 = doc5.render_range(0, 6_000)
    assert len(rendered5) == 5 and len(rendered5[0]) == 6_000

    # AudioClipboard equality & SilencePiece slice/invert/reverse
    c1 = doc5.copy(0, 10)
    c2 = doc5.copy(0, 10)
    assert c1 == c2 and c1 != "x"
    sil_only = AudioDocument.from_source(AudioSource(8_000, [[0.0] * 4_000]))
    assert sil_only.measure_lufs() == -120.0


def test_audio_piece_helpers_and_command_stack() -> None:
    span = AudioPiece.source(SourceSpan(BufferId(0), 2, 6, reversed=False, gain=1.0))
    sil = AudioPiece.silence(6)
    xf = AudioPiece.crossfade([span], [sil], 6, CrossfadeCurve.LINEAR, 0, 6)
    assert AudioPiece.len_frames(xf) == 6
    assert AudioPiece.node_count(xf) == 3
    assert AudioPiece.xfade_depth(xf) == 1
    assert AudioPiece.xfade_depth(span) == 0

    sliced = AudioPiece.slice(xf, 1, 3)
    assert AudioPiece.len_frames(sliced) == 3
    rev = AudioPiece.reversed(xf)
    inv = AudioPiece.inverted(xf)
    assert AudioPiece.len_frames(rev) == 6
    assert AudioPiece.len_frames(inv) == 6

    stk = UndoRedoCommandStack()
    assert not stk.can_undo()
    assert not stk.can_redo()
    cmd = EditCommand("test", (SilencePiece(4),), 4, (span,), 6)
    stk.push(cmd)
    assert stk.can_undo()
    assert stk.undo_names() == ("test",)
    popped = stk.pop_undo()
    assert popped == cmd
    assert stk.can_redo()
    assert stk.redo_names() == ("test",)
    redone = stk.pop_redo()
    assert redone == cmd


def register_tests(suite: Suite) -> None:
    """Register all unit tests with ``coding_adventures_test_bootstrap``."""
    register_module_tests(suite, "unit", globals())


if __name__ == "__main__":
    s = Suite()
    register_tests(s)
    raise SystemExit(run_main(s))
