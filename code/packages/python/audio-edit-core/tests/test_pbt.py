"""Deterministic SplitMix64 property-based tests & Warrant oracle checks (AUD01)."""

from __future__ import annotations

from collections import deque

from _harness import register_module_tests
from coding_adventures_test_bootstrap import Suite, run_main

from audio_edit_core import (
    MAX_PIECES,
    MAX_SNAP_WINDOW,
    MAX_TOTAL_FRAMES,
    MAX_UNDO_DEPTH,
    MAX_XFADE_FRAMES,
    U64_MAX,
    AudioDocument,
    AudioSource,
    CrossfadeCurve,
    EditError,
    FadeKind,
    canonicalize_sample,
    cut_length_after,
    paste_length_after,
    snap_window_bounds,
    split_piece_bounds,
    validate_piece_budget_u64,
    validate_range_u64,
    validate_undo_depth_u64,
    validate_xfade_u64,
)

_MASK64 = 0xFFFF_FFFF_FFFF_FFFF


class SplitMix64:
    """Deterministic 64-bit SplitMix64 PRNG matching the Rust PBT harness."""

    def __init__(self, seed: int) -> None:
        self.state = seed & _MASK64

    def next_u64(self) -> int:
        self.state = (self.state + 0x9E37_79B9_7F4A_7C15) & _MASK64
        z = self.state
        z = ((z ^ (z >> 30)) * 0xBF58_476D_1CE4_E5B9) & _MASK64
        z = ((z ^ (z >> 27)) * 0x94D0_49BB_1331_11EB) & _MASK64
        return (z ^ (z >> 31)) & _MASK64

    def bounded(self, n: int) -> int:
        threshold = ((-n) & _MASK64) % n
        while True:
            x = self.next_u64()
            if x >= threshold:
                return x % n


class _RefEditor:
    """Independent flat-buffer reference editor matching Rust ``RefEditor``."""

    def __init__(self, channels: int) -> None:
        self.channels = channels
        self.buf: list[list[float]] = [[] for _ in range(channels)]
        self.undo_stack: deque[list[list[float]]] = deque()
        self.redo_stack: list[list[list[float]]] = []

    def total_frames(self) -> int:
        return len(self.buf[0])

    def _snapshot(self) -> list[list[float]]:
        return [list(ch) for ch in self.buf]

    def _push_undo(self, prev: list[list[float]]) -> None:
        if len(self.undo_stack) >= MAX_UNDO_DEPTH:
            self.undo_stack.popleft()
        self.undo_stack.append(prev)
        self.redo_stack.clear()

    def append_source(self, src: tuple[tuple[float, ...], ...]) -> None:
        prev = self._snapshot()
        for ch in range(self.channels):
            self.buf[ch].extend(src[ch])
        self._push_undo(prev)

    def copy(self, start: int, length: int) -> list[list[float]]:
        return [self.buf[ch][start : start + length] for ch in range(self.channels)]

    def cut(self, start: int, length: int) -> list[list[float]]:
        clip = self.copy(start, length)
        prev = self._snapshot()
        for ch in range(self.channels):
            del self.buf[ch][start : start + length]
        self._push_undo(prev)
        return clip

    def paste(self, at: int, clip: list[list[float]]) -> None:
        prev = self._snapshot()
        for ch in range(self.channels):
            self.buf[ch][at:at] = clip[ch]
        self._push_undo(prev)

    def split_noop(self) -> None:
        self._push_undo(self._snapshot())

    def trim(self, start: int, length: int) -> None:
        prev = self._snapshot()
        for ch in range(self.channels):
            self.buf[ch] = self.buf[ch][start : start + length]
        self._push_undo(prev)

    def silence(self, start: int, length: int) -> None:
        prev = self._snapshot()
        for ch in range(self.channels):
            self.buf[ch][start : start + length] = [0.0] * length
        self._push_undo(prev)

    def reverse(self, start: int, length: int) -> None:
        prev = self._snapshot()
        for ch in range(self.channels):
            self.buf[ch][start : start + length] = list(
                reversed(self.buf[ch][start : start + length])
            )
        self._push_undo(prev)

    def invert(self, start: int, length: int) -> None:
        prev = self._snapshot()
        for ch in range(self.channels):
            for i in range(start, start + length):
                self.buf[ch][i] = canonicalize_sample("inv", -self.buf[ch][i])
        self._push_undo(prev)

    def apply_fade(
        self, start: int, length: int, kind: FadeKind, curve: CrossfadeCurve
    ) -> None:
        prev = self._snapshot()
        for i in range(length):
            lg, rg = curve.gains_at(i, length)
            g = rg if kind is FadeKind.FADE_IN else lg
            for ch in range(self.channels):
                self.buf[ch][start + i] = canonicalize_sample(
                    "fade", self.buf[ch][start + i] * g
                )
        self._push_undo(prev)

    def crossfade_join(self, at: int, length: int, curve: CrossfadeCurve) -> None:
        prev = self._snapshot()
        left_start = at - length
        for ch in range(self.channels):
            blended = []
            for i in range(length):
                lg, rg = curve.gains_at(i, length)
                mixed = lg * self.buf[ch][left_start + i] + rg * self.buf[ch][at + i]
                blended.append(canonicalize_sample("xf", mixed))
            self.buf[ch][left_start : at + length] = blended
        self._push_undo(prev)

    def snap_to_zero_crossing(self, frame: int, max_search: int) -> int:
        lo = max(0, frame - max_search)
        hi = min(frame + max_search, self.total_frames() - 1)
        ch0 = self.buf[0]
        best_zc: tuple[int, int] | None = None
        best_min: tuple[float, int, int] | None = None
        for f in range(lo, hi + 1):
            s = ch0[f]
            dist = abs(f - frame)
            is_zc = s == 0.0 or (
                f > 0 and ((ch0[f - 1] < 0.0 < s) or (ch0[f - 1] > 0.0 > s))
            )
            if is_zc and (
                best_zc is None
                or dist < best_zc[0]
                or (dist == best_zc[0] and f < best_zc[1])
            ):
                best_zc = (dist, f)
            amp = abs(s)
            if best_min is None or (
                amp < best_min[0]
                or (
                    amp == best_min[0]
                    and (
                        dist < best_min[1]
                        or (dist == best_min[1] and f < best_min[2])
                    )
                )
            ):
                best_min = (amp, dist, f)
        if best_zc is not None:
            return best_zc[1]
        assert best_min is not None
        return best_min[2]

    def undo(self) -> bool:
        if not self.undo_stack:
            return False
        prev = self.undo_stack.pop()
        if len(self.redo_stack) >= MAX_UNDO_DEPTH:
            self.redo_stack.pop(0)
        self.redo_stack.append(self.buf)
        self.buf = prev
        return True

    def redo(self) -> bool:
        if not self.redo_stack:
            return False
        nxt = self.redo_stack.pop()
        if len(self.undo_stack) >= MAX_UNDO_DEPTH:
            self.undo_stack.popleft()
        self.undo_stack.append(self.buf)
        self.buf = nxt
        return True


def _gen_source(rng: SplitMix64, sr: int, channels: int, frames: int) -> AudioSource:
    data = [
        [float(rng.bounded(2001) - 1000) / 1000.0 for _ in range(frames)]
        for _ in range(channels)
    ]
    return AudioSource(sr, data)


def _pick_curve(rng: SplitMix64) -> CrossfadeCurve:
    return (CrossfadeCurve.LINEAR, CrossfadeCurve.EQUAL_POWER, CrossfadeCurve.SCURVE)[
        rng.bounded(3)
    ]


def test_pbt_piece_table_matches_flat_reference_editor() -> None:
    rng = SplitMix64(0xA0D1_5EED_0000_0001)
    for seed_idx in range(12):
        ch = 1 + rng.bounded(4)
        init_frames = 16 + rng.bounded(32)
        src = _gen_source(rng, 48_000, ch, init_frames)
        doc = AudioDocument.from_source(src)
        ref = _RefEditor(ch)
        ref.append_source(src.channels())
        ref.undo_stack.clear()

        clip = None
        ref_clip = None

        for step in range(45):
            tot = ref.total_frames()
            op = rng.bounded(13)
            if op == 0 or tot < 4:
                extra = _gen_source(rng, 48_000, ch, 8 + rng.bounded(16))
                doc.append_source(extra)
                ref.append_source(extra.channels())
            elif op == 1:
                start = rng.bounded(tot)
                ln = 1 + rng.bounded(tot - start)
                clip = doc.copy(start, ln)
                ref_clip = ref.copy(start, ln)
            elif op == 2 and tot > 2:
                start = rng.bounded(tot - 1)
                ln = 1 + rng.bounded(min(tot - start, tot - 1))
                clip = doc.cut(start, ln)
                ref_clip = ref.cut(start, ln)
            elif op == 3 and clip is not None and ref_clip is not None:
                at = rng.bounded(tot + 1)
                doc.paste(at, clip)
                ref.paste(at, ref_clip)
            elif op == 4 and tot >= 2:
                at = 1 + rng.bounded(tot - 1)
                doc.split(at)
                ref.split_noop()
            elif op == 5 and tot >= 4:
                start = rng.bounded(tot - 2)
                ln = 2 + rng.bounded(tot - start - 1)
                doc.trim(start, ln)
                ref.trim(start, ln)
            elif op == 6:
                start = rng.bounded(tot)
                ln = 1 + rng.bounded(tot - start)
                doc.silence(start, ln)
                ref.silence(start, ln)
            elif op == 7:
                start = rng.bounded(tot)
                ln = 1 + rng.bounded(tot - start)
                doc.reverse(start, ln)
                ref.reverse(start, ln)
            elif op == 8:
                start = rng.bounded(tot)
                ln = 1 + rng.bounded(tot - start)
                doc.invert(start, ln)
                ref.invert(start, ln)
            elif op == 9:
                start = rng.bounded(tot)
                ln = 1 + rng.bounded(min(tot - start, 16))
                kind = FadeKind.FADE_IN if rng.bounded(2) == 0 else FadeKind.FADE_OUT
                curve = _pick_curve(rng)
                doc.apply_fade(start, ln, kind, curve)
                ref.apply_fade(start, ln, kind, curve)
            elif op == 10 and tot >= 4:
                max_len = tot // 2
                ln = 1 + rng.bounded(min(max_len, 8))
                at = ln + rng.bounded(tot - 2 * ln + 1)
                curve = _pick_curve(rng)
                doc.crossfade_join(at, ln, curve)
                ref.crossfade_join(at, ln, curve)
            elif op == 11:
                assert (doc.undo_depth() > 0) == ref.undo()
                if doc.undo_depth() > 0:
                    doc.undo()
            else:
                if doc.redo_depth() > 0:
                    doc.redo()
                    assert ref.redo()

            assert (
                doc.total_frames() == ref.total_frames()
            ), f"seed={seed_idx} step={step}"
            assert doc.undo_depth() == len(ref.undo_stack)
            assert doc.redo_depth() == len(ref.redo_stack)
            rendered = doc.render_range(0, ref.total_frames())
            for c_idx in range(ch):
                for f_idx in range(ref.total_frames()):
                    assert abs(rendered[c_idx][f_idx] - ref.buf[c_idx][f_idx]) <= 1e-12

            if ref.total_frames() > 0:
                q_frame = rng.bounded(ref.total_frames())
                q_win = rng.bounded(16)
                assert doc.snap_to_zero_crossing(
                    q_frame, q_win
                ) == ref.snap_to_zero_crossing(q_frame, q_win)


def test_pbt_warrant_exact_domain_oracle_parity() -> None:
    rng = SplitMix64(0xA0D1_FFFF_1111_2222)
    for _ in range(500):
        s = rng.next_u64()
        ln = rng.bounded(1000)
        tot = rng.bounded(MAX_TOTAL_FRAMES + 100)
        try:
            res = validate_range_u64(s, ln, tot)
            assert ln >= 1 and tot <= MAX_TOTAL_FRAMES and s + ln <= tot
            assert res == (s, s + ln)
        except EditError as err:
            if ln == 0:
                assert err.kind == "InvalidParameter"
            elif tot > MAX_TOTAL_FRAMES:
                assert err.kind == "LimitExceeded"
            elif s + ln > U64_MAX:
                assert err.kind == "ArithmeticOverflow"
            else:
                assert err.kind == "OutOfBounds"

        xlen = rng.bounded(MAX_XFADE_FRAMES + 50)
        try:
            fc = validate_xfade_u64(xlen)
            assert 1 <= xlen <= MAX_XFADE_FRAMES and fc.frames == xlen
        except EditError as err:
            assert (xlen == 0 and err.kind == "InvalidParameter") or (
                xlen > MAX_XFADE_FRAMES and err.kind == "LimitExceeded"
            )

        cur_p = rng.bounded(MAX_PIECES + 10)
        delta_p = rng.bounded(32)
        try:
            pc = validate_piece_budget_u64(cur_p, delta_p)
            assert cur_p + delta_p <= MAX_PIECES and pc.pieces == cur_p + delta_p
        except EditError as err:
            assert err.kind == "LimitExceeded"

        d = rng.bounded(MAX_UNDO_DEPTH + 10)
        try:
            step = validate_undo_depth_u64(d)
            assert d <= MAX_UNDO_DEPTH
            if d == MAX_UNDO_DEPTH:
                assert step.depth_after == MAX_UNDO_DEPTH and step.evicted == 1
            else:
                assert step.depth_after == d + 1 and step.evicted == 0
        except EditError as err:
            assert d > MAX_UNDO_DEPTH and err.kind == "LimitExceeded"

        p_start = rng.bounded(10_000)
        p_len = rng.bounded(500)
        s_at = p_start + rng.bounded(600)
        try:
            l_len, r_len = split_piece_bounds(p_start, p_len, s_at)
            assert l_len + r_len == p_len and l_len >= 1 and r_len >= 1
        except EditError as err:
            assert err.kind == "InvalidParameter"

        # cut / paste / snap bounds
        c_tot = rng.bounded(2000)
        c_start = rng.bounded(2500)
        c_len = rng.bounded(500)
        try:
            cf = cut_length_after(c_tot, c_start, c_len)
            assert cf.frames == c_tot - c_len
        except EditError:
            assert c_len == 0 or c_start + c_len > c_tot

        p_tot = rng.bounded(MAX_TOTAL_FRAMES + 5)
        p_at = rng.bounded(MAX_TOTAL_FRAMES + 5)
        p_clip = rng.bounded(32)
        try:
            pf = paste_length_after(p_tot, p_at, p_clip)
            assert pf.frames == p_tot + p_clip <= MAX_TOTAL_FRAMES
        except EditError:
            assert (
                p_clip == 0
                or p_tot > MAX_TOTAL_FRAMES
                or p_at > p_tot
                or p_tot + p_clip > MAX_TOTAL_FRAMES
            )

        sn_tot = rng.bounded(200)
        sn_f = rng.bounded(210)
        sn_w = rng.bounded(MAX_SNAP_WINDOW + 10)
        try:
            lo, hi = snap_window_bounds(sn_f, sn_w, sn_tot)
            assert 0 <= lo <= sn_f <= hi < sn_tot
        except EditError:
            assert sn_w > MAX_SNAP_WINDOW or sn_tot == 0 or sn_f >= sn_tot


def register_tests(suite: Suite) -> None:
    """Register all PBT tests."""
    register_module_tests(suite, "pbt", globals())


if __name__ == "__main__":
    s = Suite()
    register_tests(s)
    raise SystemExit(run_main(s))
