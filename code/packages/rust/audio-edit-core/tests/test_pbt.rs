//! Deterministic SplitMix64 property-based tests for `audio-edit-core` (AUD01).
//!
//! 1. Compares `AudioDocument` (piece-table editor) sample-for-sample against an
//!    independent naive flat-buffer reference editor (`RefEditor`) across random
//!    sequences of `append_source`, `copy`, `cut`, `paste`, `split`, `trim`,
//!    `silence`, `reverse`, `invert`, `apply_fade`, `crossfade_join`,
//!    `snap_to_zero_crossing`, `undo`, and `redo`.
//! 2. Verifies all 8 exact-domain Warrant integer helpers against `u128` oracle
//!    models across thousands of SplitMix64 trials.

use audio_edit_core::{
    canonicalize_sample, cut_length_after, paste_length_after, snap_window_bounds,
    split_piece_bounds, validate_piece_budget_u64, validate_range_u64, validate_undo_depth_u64,
    validate_xfade_u64, AudioClipboard, AudioDocument, AudioSource, CrossfadeCurve, EditError,
    FadeKind, MAX_PIECES, MAX_SNAP_WINDOW, MAX_TOTAL_FRAMES, MAX_UNDO_DEPTH, MAX_XFADE_FRAMES,
};
use std::collections::VecDeque;

struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn bounded(&mut self, n: u64) -> u64 {
        let threshold = n.wrapping_neg() % n;
        loop {
            let x = self.next_u64();
            if x >= threshold {
                return x % n;
            }
        }
    }
}

/// Independent naive flat-buffer reference editor operating directly on
/// `Vec<Vec<f64>>` `[channel][frame]`.
#[derive(Clone)]
struct RefEditor {
    channels: usize,
    buf: Vec<Vec<f64>>,
    undo_stack: VecDeque<Vec<Vec<f64>>>,
    redo_stack: Vec<Vec<Vec<f64>>>,
}

impl RefEditor {
    fn new(channels: usize) -> Self {
        Self {
            channels,
            buf: vec![Vec::new(); channels],
            undo_stack: VecDeque::new(),
            redo_stack: Vec::new(),
        }
    }

    fn total_frames(&self) -> usize {
        self.buf[0].len()
    }

    fn push_undo(&mut self, prev: Vec<Vec<f64>>) {
        if self.undo_stack.len() >= MAX_UNDO_DEPTH {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(prev);
        self.redo_stack.clear();
    }

    fn append_source(&mut self, src: &[Vec<f64>]) {
        let prev = self.buf.clone();
        for (ch, s) in src.iter().enumerate().take(self.channels) {
            self.buf[ch].extend_from_slice(s);
        }
        self.push_undo(prev);
    }

    fn copy(&self, start: usize, len: usize) -> Vec<Vec<f64>> {
        (0..self.channels)
            .map(|ch| self.buf[ch][start..start + len].to_vec())
            .collect()
    }

    fn cut(&mut self, start: usize, len: usize) -> Vec<Vec<f64>> {
        let clip = self.copy(start, len);
        let prev = self.buf.clone();
        for ch in 0..self.channels {
            self.buf[ch].drain(start..start + len);
        }
        self.push_undo(prev);
        clip
    }

    fn paste(&mut self, at: usize, clip: &[Vec<f64>]) {
        let prev = self.buf.clone();
        for (ch, c) in clip.iter().enumerate().take(self.channels) {
            self.buf[ch].splice(at..at, c.iter().copied());
        }
        self.push_undo(prev);
    }

    fn split_noop(&mut self) {
        let prev = self.buf.clone();
        self.push_undo(prev);
    }

    fn trim(&mut self, start: usize, len: usize) {
        let prev = self.buf.clone();
        for ch in 0..self.channels {
            self.buf[ch] = self.buf[ch][start..start + len].to_vec();
        }
        self.push_undo(prev);
    }

    fn silence(&mut self, start: usize, len: usize) {
        let prev = self.buf.clone();
        for ch in 0..self.channels {
            for slot in &mut self.buf[ch][start..start + len] {
                *slot = 0.0;
            }
        }
        self.push_undo(prev);
    }

    fn reverse(&mut self, start: usize, len: usize) {
        let prev = self.buf.clone();
        for ch in 0..self.channels {
            self.buf[ch][start..start + len].reverse();
        }
        self.push_undo(prev);
    }

    fn invert(&mut self, start: usize, len: usize) {
        let prev = self.buf.clone();
        for ch in 0..self.channels {
            for slot in &mut self.buf[ch][start..start + len] {
                *slot = canonicalize_sample("inv", -*slot).unwrap();
            }
        }
        self.push_undo(prev);
    }

    fn apply_fade(&mut self, start: usize, len: usize, kind: FadeKind, curve: CrossfadeCurve) {
        let prev = self.buf.clone();
        for i in 0..len {
            let (lg, rg) = curve.gains_at(i as u64, len as u64);
            let gain = match kind {
                FadeKind::FadeIn => rg,
                FadeKind::FadeOut => lg,
            };
            for ch in 0..self.channels {
                let raw = self.buf[ch][start + i] * gain;
                self.buf[ch][start + i] = canonicalize_sample("fade", raw).unwrap();
            }
        }
        self.push_undo(prev);
    }

    fn crossfade_join(&mut self, at: usize, len: usize, curve: CrossfadeCurve) {
        let prev = self.buf.clone();
        let left_start = at - len;
        for ch in 0..self.channels {
            let mut blended = Vec::with_capacity(len);
            for i in 0..len {
                let (lg, rg) = curve.gains_at(i as u64, len as u64);
                let l_val = self.buf[ch][left_start + i];
                let r_val = self.buf[ch][at + i];
                blended.push(canonicalize_sample("xf", lg * l_val + rg * r_val).unwrap());
            }
            self.buf[ch].splice(left_start..at + len, blended);
        }
        self.push_undo(prev);
    }

    fn snap_to_zero_crossing(&self, frame: usize, max_search: usize) -> usize {
        let lo = frame.saturating_sub(max_search);
        let hi = frame.saturating_add(max_search).min(self.total_frames() - 1);
        let ch0 = &self.buf[0];

        let mut best_zc: Option<(usize, usize)> = None;
        let mut best_min: Option<(f64, usize, usize)> = None;

        for f in lo..=hi {
            let sample = ch0[f];
            let dist = f.abs_diff(frame);
            let is_exact_zero = sample == 0.0;
            let is_sign_change = f > 0
                && ((ch0[f - 1] < 0.0 && sample > 0.0) || (ch0[f - 1] > 0.0 && sample < 0.0));
            if (is_exact_zero || is_sign_change)
                && best_zc.is_none_or(|(bd, bf)| dist < bd || (dist == bd && f < bf))
            {
                best_zc = Some((dist, f));
            }
            let amp = sample.abs();
            if best_min.is_none_or(|(ba, bd, bf)| {
                amp < ba || (amp == ba && (dist < bd || (dist == bd && f < bf)))
            }) {
                best_min = Some((amp, dist, f));
            }
        }
        if let Some((_, f)) = best_zc {
            f
        } else {
            best_min.map(|(_, _, f)| f).unwrap_or(frame)
        }
    }

    fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop_back() else {
            return false;
        };
        if self.redo_stack.len() >= MAX_UNDO_DEPTH {
            self.redo_stack.remove(0);
        }
        let cur = std::mem::replace(&mut self.buf, prev);
        self.redo_stack.push(cur);
        true
    }

    fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        if self.undo_stack.len() >= MAX_UNDO_DEPTH {
            self.undo_stack.pop_front();
        }
        let cur = std::mem::replace(&mut self.buf, next);
        self.undo_stack.push_back(cur);
        true
    }
}

fn gen_source(rng: &mut SplitMix64, sr: u32, channels: usize, frames: usize) -> AudioSource {
    let mut data = Vec::with_capacity(channels);
    for _ in 0..channels {
        let mut ch = Vec::with_capacity(frames);
        for _ in 0..frames {
            let raw = ((rng.bounded(2001) as i64) - 1000) as f64 / 1000.0;
            ch.push(raw);
        }
        data.push(ch);
    }
    AudioSource::new(sr, data).unwrap()
}

fn pick_curve(rng: &mut SplitMix64) -> CrossfadeCurve {
    match rng.bounded(3) {
        0 => CrossfadeCurve::Linear,
        1 => CrossfadeCurve::EqualPower,
        _ => CrossfadeCurve::SCurve,
    }
}

fn assert_doc_matches_ref(doc: &AudioDocument, ref_ed: &RefEditor, step: usize, seed: u64) {
    assert_eq!(
        doc.total_frames() as usize,
        ref_ed.total_frames(),
        "total_frames mismatch at seed={seed:#x} step={step}"
    );
    assert_eq!(
        doc.undo_depth(),
        ref_ed.undo_stack.len(),
        "undo_depth mismatch at seed={seed:#x} step={step}"
    );
    assert_eq!(
        doc.redo_depth(),
        ref_ed.redo_stack.len(),
        "redo_depth mismatch at seed={seed:#x} step={step}"
    );
    let rendered = doc.render_range(0, ref_ed.total_frames()).unwrap();
    for (ch, ch_rendered) in rendered.iter().enumerate().take(ref_ed.channels) {
        assert_eq!(
            ch_rendered.len(),
            ref_ed.buf[ch].len(),
            "channel {ch} len mismatch at seed={seed:#x} step={step}"
        );
        for (i, (&got, &want)) in ch_rendered.iter().zip(ref_ed.buf[ch].iter()).enumerate() {
            assert!(got.is_finite() && (got != 0.0 || got.is_sign_positive()));
            let diff = (got - want).abs();
            assert!(
                diff <= 1e-12,
                "sample mismatch ch={ch} frame={i} got={got} want={want} diff={diff} seed={seed:#x} step={step}"
            );
        }
    }
}

#[test]
fn pbt_piece_table_matches_flat_reference_across_random_edits_undo_redo() {
    let curves_channels = [1usize, 2, 4];
    for run_idx in 0..18u64 {
        let seed = 0x4155_4430_315f_5042_u64.wrapping_add(run_idx.wrapping_mul(0x9e37_79b9));
        let mut rng = SplitMix64::new(seed);
        let ch_count = curves_channels[(run_idx as usize) % curves_channels.len()];
        let sr = 48_000u32;

        let init_len = 40 + rng.bounded(60) as usize;
        let init_src = gen_source(&mut rng, sr, ch_count, init_len);
        let mut doc = AudioDocument::from_source(init_src.clone()).unwrap();
        let mut ref_ed = RefEditor::new(ch_count);
        ref_ed.buf = init_src.channels().to_vec();

        let mut clip_doc: Option<AudioClipboard> = None;
        let mut clip_ref: Option<Vec<Vec<f64>>> = None;

        // Keep fade depth well under MAX_XFADE_DEPTH by limiting fade ops or resetting via cut/silence.
        let mut fade_ops_in_chain = 0usize;

        for step in 0..120usize {
            let n = ref_ed.total_frames();
            let op = rng.bounded(13);
            match op {
                // 0: append_source (when under reasonable length)
                0 if n < 4_000 && doc.buffer_count() < 256 => {
                    let s_len = 5 + rng.bounded(40) as usize;
                    let s = gen_source(&mut rng, sr, ch_count, s_len);
                    ref_ed.append_source(s.channels());
                    doc.append_source(s).unwrap();
                }
                // 1: copy
                1 if n >= 1 => {
                    let start = rng.bounded(n as u64) as usize;
                    let len = 1 + rng.bounded((n - start) as u64) as usize;
                    clip_doc = Some(doc.copy(start as u64, len as u64).unwrap());
                    clip_ref = Some(ref_ed.copy(start, len));
                }
                // 2: cut
                2 if n >= 2 => {
                    let start = rng.bounded(n as u64) as usize;
                    let max_cut = (n - start).min(n - 1);
                    if max_cut >= 1 {
                        let len = 1 + rng.bounded(max_cut as u64) as usize;
                        clip_doc = Some(doc.cut(start as u64, len as u64).unwrap());
                        clip_ref = Some(ref_ed.cut(start, len));
                    }
                }
                // 3: paste
                3 if n < 4_000 => {
                    if let (Some(cd), Some(cr)) = (&clip_doc, &clip_ref) {
                        let at = rng.bounded((n + 1) as u64) as usize;
                        // Avoid exceeding MAX_XFADE_DEPTH if clipboard itself has nested fades.
                        if doc.paste(at as u64, cd).is_ok() {
                            ref_ed.paste(at, cr);
                        }
                    }
                }
                // 4: split
                4 if n >= 2 => {
                    let at = 1 + rng.bounded((n - 1) as u64);
                    doc.split(at).unwrap();
                    ref_ed.split_noop();
                }
                // 5: trim
                5 if n >= 2 => {
                    let start = rng.bounded(n as u64) as usize;
                    let len = 1 + rng.bounded((n - start) as u64) as usize;
                    doc.trim(start as u64, len as u64).unwrap();
                    ref_ed.trim(start, len);
                }
                // 6: silence
                6 if n >= 1 => {
                    let start = rng.bounded(n as u64) as usize;
                    let len = 1 + rng.bounded((n - start) as u64) as usize;
                    doc.silence(start as u64, len as u64).unwrap();
                    ref_ed.silence(start, len);
                }
                // 7: reverse
                7 if n >= 1 => {
                    let start = rng.bounded(n as u64) as usize;
                    let len = 1 + rng.bounded((n - start) as u64) as usize;
                    doc.reverse(start as u64, len as u64).unwrap();
                    ref_ed.reverse(start, len);
                }
                // 8: invert
                8 if n >= 1 => {
                    let start = rng.bounded(n as u64) as usize;
                    let len = 1 + rng.bounded((n - start) as u64) as usize;
                    doc.invert(start as u64, len as u64).unwrap();
                    ref_ed.invert(start, len);
                }
                // 9: apply_fade
                9 if n >= 1 && fade_ops_in_chain < 16 => {
                    let start = rng.bounded(n as u64) as usize;
                    let len = 1 + rng.bounded((n - start) as u64) as usize;
                    let kind = if rng.bounded(2) == 0 {
                        FadeKind::FadeIn
                    } else {
                        FadeKind::FadeOut
                    };
                    let curve = pick_curve(&mut rng);
                    if doc.apply_fade(start as u64, len as u64, kind, curve).is_ok() {
                        ref_ed.apply_fade(start, len, kind, curve);
                        fade_ops_in_chain += 1;
                    }
                }
                // 10: crossfade_join
                10 if n >= 4 && fade_ops_in_chain < 16 => {
                    let at = 1 + rng.bounded((n - 1) as u64) as usize;
                    let max_len = at.min(n - at);
                    if max_len >= 1 {
                        let len = 1 + rng.bounded(max_len as u64) as usize;
                        let curve = pick_curve(&mut rng);
                        if doc.crossfade_join(at as u64, len as u64, curve).is_ok() {
                            ref_ed.crossfade_join(at, len, curve);
                            fade_ops_in_chain += 1;
                        }
                    }
                }
                // 11: undo
                11 => {
                    let d_res = doc.undo();
                    let r_ok = ref_ed.undo();
                    assert_eq!(d_res.is_ok(), r_ok);
                }
                // 12: redo + snap_to_zero_crossing check + sub-range render check
                _ => {
                    let d_res = doc.redo();
                    let r_ok = ref_ed.redo();
                    assert_eq!(d_res.is_ok(), r_ok);

                    if ref_ed.total_frames() >= 1 {
                        let f = rng.bounded(ref_ed.total_frames() as u64) as usize;
                        let w = rng.bounded(32) as usize;
                        let got_zc = doc.snap_to_zero_crossing(f as u64, w as u64).unwrap();
                        let want_zc = ref_ed.snap_to_zero_crossing(f, w);
                        assert_eq!(got_zc as usize, want_zc);

                        let sub_s = rng.bounded(ref_ed.total_frames() as u64) as usize;
                        let sub_l = rng.bounded((ref_ed.total_frames() - sub_s + 1) as u64) as usize;
                        let sub = doc.render_range(sub_s as u64, sub_l).unwrap();
                        for (ch, ch_sub) in sub.iter().enumerate().take(ch_count) {
                            assert_eq!(*ch_sub, ref_ed.buf[ch][sub_s..sub_s + sub_l]);
                        }
                    }
                }
            }
            assert_doc_matches_ref(&doc, &ref_ed, step, seed);
        }
    }
}

#[test]
fn pbt_warrant_integer_ops_match_u128_oracle() {
    let mut rng = SplitMix64::new(0x5741_5252_414e_5438);
    for _ in 0..2_000 {
        let total = rng.bounded(MAX_TOTAL_FRAMES + 1_000);
        let start = rng.bounded(total.saturating_add(500));
        let len = rng.bounded(1_000);
        let r = validate_range_u64(start, len, total);
        if len == 0 {
            assert_eq!(
                r,
                Err(EditError::InvalidParameter {
                    field: "len",
                    reason: "frame range length must be >= 1".to_string()
                })
            );
        } else if total > MAX_TOTAL_FRAMES {
            assert!(matches!(r, Err(EditError::LimitExceeded { .. })));
        } else {
            let end128 = u128::from(start) + u128::from(len);
            if end128 > u128::from(u64::MAX) {
                assert!(matches!(r, Err(EditError::ArithmeticOverflow { .. })));
            } else if end128 > u128::from(total) {
                assert!(matches!(r, Err(EditError::OutOfBounds { .. })));
            } else {
                assert_eq!(r, Ok((start, end128 as u64)));
                assert_eq!(
                    cut_length_after(total, start, len).unwrap().frames,
                    total - len
                );
            }
        }

        let xlen = rng.bounded(MAX_XFADE_FRAMES + 500);
        let xr = validate_xfade_u64(xlen);
        assert_eq!(xr.is_ok(), (1..=MAX_XFADE_FRAMES).contains(&xlen));

        let cur_p = rng.bounded(MAX_PIECES as u64 + 100);
        let delta_p = rng.bounded(200);
        let pr = validate_piece_budget_u64(cur_p, delta_p);
        if cur_p + delta_p <= MAX_PIECES as u64 {
            assert_eq!(pr.unwrap().pieces, cur_p + delta_p);
        } else {
            assert!(matches!(pr, Err(EditError::LimitExceeded { .. })));
        }

        let depth = rng.bounded(MAX_UNDO_DEPTH as u64 + 10);
        let dr = validate_undo_depth_u64(depth);
        if depth > MAX_UNDO_DEPTH as u64 {
            assert!(matches!(dr, Err(EditError::LimitExceeded { .. })));
        } else {
            let step = dr.unwrap();
            assert_eq!(step.depth_after, (depth + 1).min(MAX_UNDO_DEPTH as u64));
            assert_eq!(step.evicted, u64::from(depth == MAX_UNDO_DEPTH as u64));
        }

        let p_start = rng.bounded(10_000);
        let p_len = rng.bounded(1_000);
        let split_at = p_start + rng.bounded(1_200);
        let sr = split_piece_bounds(p_start, p_len, split_at);
        if p_len >= 1 && split_at > p_start && split_at < p_start + p_len {
            let (l, r_len) = sr.unwrap();
            assert_eq!(l + r_len, p_len);
        } else {
            assert!(sr.is_err());
        }

        let p_total = rng.bounded(MAX_TOTAL_FRAMES + 10);
        let p_at = rng.bounded(p_total.saturating_add(10));
        let clip_len = rng.bounded(1_000);
        let pr_len = paste_length_after(p_total, p_at, clip_len);
        let expected_ok = clip_len >= 1
            && p_total <= MAX_TOTAL_FRAMES
            && p_at <= p_total
            && p_total.checked_add(clip_len).is_some_and(|v| v <= MAX_TOTAL_FRAMES);
        assert_eq!(pr_len.is_ok(), expected_ok);

        let s_total = rng.bounded(MAX_TOTAL_FRAMES + 10);
        let s_frame = rng.bounded(s_total.saturating_add(10));
        let s_win = rng.bounded(MAX_SNAP_WINDOW + 100);
        let sw = snap_window_bounds(s_frame, s_win, s_total);
        if s_total <= MAX_TOTAL_FRAMES
            && s_win <= MAX_SNAP_WINDOW
            && s_total > 0
            && s_frame < s_total
        {
            let (lo, hi) = sw.unwrap();
            assert!(lo <= s_frame && s_frame <= hi && hi < s_total);
            assert!(hi - lo <= 2 * MAX_SNAP_WINDOW);
        } else {
            assert!(sw.is_err());
        }
    }
}
