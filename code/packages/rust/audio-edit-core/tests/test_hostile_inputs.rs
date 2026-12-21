//! Zero-CVE hostile-input test suite for `audio-edit-core` (AUD01).
//!
//! Exercises all four CWE families and transactional invariants:
//! - **CWE-20**: NaN / ±Inf / `-0.0` / subnormals, invalid sample rates,
//!   zero-length operations, mismatched channel counts, invalid gains.
//! - **CWE-190 / CWE-191**: `u64::MAX` additions, underflows (`at < len`), OOB ranges.
//! - **CWE-400**: `MAX_CHANNELS+1`, `MAX_BUFFERS+1`, `MAX_PIECES+1`,
//!   `MAX_TOTAL_FRAMES+1`, `MAX_UNDO_DEPTH+1`, `MAX_XFADE_FRAMES+1`,
//!   `MAX_SNAP_WINDOW+1`, `MAX_RENDER_FRAMES+1`.
//! - **CWE-674**: `MAX_XFADE_DEPTH+1` nested crossfade/fade guard.
//! - **Transactional Atomicity**: every failed `&mut self` edit leaves the
//!   document byte-for-byte identical.

use audio_edit_core::{
    canonicalize_sample, cut_length_after, paste_length_after, snap_window_bounds,
    split_piece_bounds, validate_gain, validate_piece_budget_u64, validate_range_u64,
    validate_undo_depth_u64, validate_xfade_u64, AudioDocument, AudioPiece, AudioSource,
    BufferId, CrossfadeCurve, EditError, FadeKind, MAX_BUFFERS, MAX_CHANNELS, MAX_GAIN,
    MAX_PIECES, MAX_RENDER_FRAMES, MAX_RENDER_WORK_FRAMES, MAX_SAMPLE_AMPLITUDE,
    MAX_SNAP_WINDOW, MAX_TOTAL_FRAMES, MAX_UNDO_DEPTH, MAX_XFADE_DEPTH, MAX_XFADE_FRAMES,
    SUBNORMAL_THRESHOLD,
};

fn sample_doc(frames: usize, channels: usize) -> AudioDocument {
    let chs = (0..channels)
        .map(|c| {
            (0..frames)
                .map(|i| (((i + c) as f64) / (frames.max(1) as f64)) * 0.8 - 0.4)
                .collect()
        })
        .collect();
    let src = AudioSource::new(48_000, chs).unwrap();
    AudioDocument::from_source(src).unwrap()
}

#[test]
fn hostile_cwe20_nan_inf_subnormal_neg_zero_and_degenerate_inputs() {
    // Non-finite samples rejected.
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(matches!(
            canonicalize_sample("s", bad),
            Err(EditError::InvalidParameter { .. })
        ));
        assert!(matches!(
            AudioSource::new(48_000, vec![vec![0.1, bad]]),
            Err(EditError::InvalidParameter { .. })
        ));
        assert!(matches!(
            validate_gain(bad),
            Err(EditError::InvalidParameter { .. })
        ));
    }

    // Subnormals and -0.0 flushed to +0.0.
    for tiny in [-0.0_f64, 1.0e-31, -1.0e-31, 5.0e-324, -5.0e-324] {
        let clean = canonicalize_sample("s", tiny).unwrap();
        assert_eq!(clean, 0.0);
        assert!(clean.is_sign_positive());

        let src = AudioSource::new(48_000, vec![vec![tiny, 0.5]]).unwrap();
        let s0 = src.sample_at(0, 0).unwrap();
        assert_eq!(s0, 0.0);
        assert!(s0.is_sign_positive());
    }
    assert_eq!(
        canonicalize_sample("s", SUBNORMAL_THRESHOLD).unwrap(),
        SUBNORMAL_THRESHOLD
    );

    // Invalid sample rates, channel counts, mismatched channel lengths, empty channels.
    for bad_sr in [0, 1, 7_999, 384_001, u32::MAX] {
        assert!(AudioSource::new(bad_sr, vec![vec![0.0]]).is_err());
        assert!(AudioDocument::new(bad_sr, 1).is_err());
    }
    assert!(AudioSource::new(48_000, vec![]).is_err());
    assert!(AudioSource::new(48_000, vec![vec![]]).is_err());
    assert!(AudioSource::new(48_000, vec![vec![0.1, 0.2], vec![0.1]]).is_err());
    assert!(AudioDocument::new(48_000, 0).is_err());

    // Invalid gains.
    assert!(validate_gain(-0.01).is_err());
    assert!(validate_gain(MAX_GAIN + 0.01).is_err());

    // Zero-length / degenerate edit operations rejected without mutation.
    let mut doc = sample_doc(16, 2);
    let snap = doc.clone();

    assert!(doc.copy(0, 0).is_err());
    assert!(doc.cut(0, 0).is_err());
    assert!(doc.trim(0, 0).is_err());
    assert!(doc.silence(0, 0).is_err());
    assert!(doc.reverse(0, 0).is_err());
    assert!(doc.invert(0, 0).is_err());
    assert!(doc
        .apply_fade(0, 0, FadeKind::FadeIn, CrossfadeCurve::Linear)
        .is_err());
    assert!(doc.crossfade_join(4, 0, CrossfadeCurve::Linear).is_err());
    assert!(doc.split(0).is_err());
    assert!(doc.split(16).is_err());
    assert!(doc.export_wav_bytes(0, 0).is_err());
    assert!(matches!(doc.undo(), Err(EditError::EmptyUndoStack)));
    assert!(matches!(doc.redo(), Err(EditError::EmptyRedoStack)));
    assert_eq!(doc, snap);

    // Mismatched clipboard sample rate / channel count rejected atomically.
    let other_sr_doc = AudioDocument::from_source(
        AudioSource::new(44_100, vec![vec![0.1; 4], vec![0.2; 4]]).unwrap(),
    )
    .unwrap();
    let other_sr_clip = other_sr_doc.copy(0, 4).unwrap();
    assert!(doc.paste(0, &other_sr_clip).is_err());

    let mono_doc =
        AudioDocument::from_source(AudioSource::new(48_000, vec![vec![0.1; 4]]).unwrap()).unwrap();
    let mono_clip = mono_doc.copy(0, 4).unwrap();
    assert!(doc.paste(0, &mono_clip).is_err());

    // Unknown BufferId rejected atomically.
    assert!(matches!(
        doc.insert_buffer_span(0, BufferId(99), 0, 2, 1.0),
        Err(EditError::NotFound { id: 99, .. })
    ));
    assert_eq!(doc, snap);
}

#[test]
fn hostile_cwe190_191_overflow_underflow_and_oob_ranges() {
    // Direct Warrant helper overflow/OOB guards.
    assert!(matches!(
        validate_range_u64(u64::MAX, 1, 100),
        Err(EditError::ArithmeticOverflow { .. })
    ));
    assert!(matches!(
        validate_range_u64(u64::MAX - 5, 10, 100),
        Err(EditError::ArithmeticOverflow { .. })
    ));
    assert!(matches!(
        validate_range_u64(90, 11, 100),
        Err(EditError::OutOfBounds { .. })
    ));
    assert!(matches!(
        validate_piece_budget_u64(u64::MAX, 1),
        Err(EditError::ArithmeticOverflow { .. })
    ));
    assert!(matches!(
        split_piece_bounds(u64::MAX - 4, 10, u64::MAX - 2),
        Err(EditError::ArithmeticOverflow { .. })
    ));
    assert!(matches!(
        cut_length_after(100, u64::MAX, 1),
        Err(EditError::ArithmeticOverflow { .. })
    ));
    assert!(matches!(
        paste_length_after(100, 50, u64::MAX),
        Err(EditError::ArithmeticOverflow { .. })
    ));
    assert!(matches!(
        snap_window_bounds(0, 4, 0),
        Err(EditError::OutOfBounds { .. })
    ));
    assert!(matches!(
        snap_window_bounds(10, 4, 10),
        Err(EditError::OutOfBounds { .. })
    ));

    // Document-level overflow, underflow, and OOB with atomic rollback check.
    let mut doc = sample_doc(32, 1);
    let snap = doc.clone();

    assert!(doc.cut(u64::MAX, 1).is_err());
    assert!(doc.cut(30, 3).is_err());
    assert!(doc.copy(u64::MAX - 2, 5).is_err());
    assert!(doc.trim(30, 5).is_err());
    assert!(doc.silence(u64::MAX, 1).is_err());
    assert!(doc.reverse(31, 2).is_err());
    assert!(doc.invert(u64::MAX - 1, 2).is_err());
    assert!(doc
        .apply_fade(28, 5, FadeKind::FadeOut, CrossfadeCurve::SCurve)
        .is_err());
    // Underflow guard: at < len.
    assert!(matches!(
        doc.crossfade_join(3, 4, CrossfadeCurve::Linear),
        Err(EditError::OutOfBounds { .. })
    ));
    // Overflow / OOB on right window of crossfade_join.
    assert!(doc
        .crossfade_join(u64::MAX, 2, CrossfadeCurve::Linear)
        .is_err());
    assert!(doc.crossfade_join(30, 3, CrossfadeCurve::Linear).is_err());
    assert!(doc.render_range(u64::MAX, 1).is_err());
    assert!(doc.render_range(30, 3).is_err());
    assert!(doc.snap_to_zero_crossing(32, 4).is_err());

    let clip = doc.copy(0, 4).unwrap();
    assert!(doc.paste(33, &clip).is_err());

    assert_eq!(doc, snap);
}

#[test]
fn hostile_cwe400_all_resource_caps_enforced() {
    // MAX_CHANNELS + 1
    assert!(matches!(
        AudioSource::new(48_000, vec![vec![0.0]; MAX_CHANNELS + 1]),
        Err(EditError::LimitExceeded {
            limit: "MAX_CHANNELS",
            ..
        })
    ));
    assert!(matches!(
        AudioDocument::new(48_000, MAX_CHANNELS + 1),
        Err(EditError::LimitExceeded {
            limit: "MAX_CHANNELS",
            ..
        })
    ));

    // MAX_BUFFERS + 1
    let mut doc_buf = AudioDocument::new(48_000, 1).unwrap();
    let unit_src = AudioSource::new(48_000, vec![vec![0.1]]).unwrap();
    for _ in 0..MAX_BUFFERS {
        doc_buf.add_source(unit_src.clone()).unwrap();
    }
    let snap_buf = doc_buf.clone();
    assert!(matches!(
        doc_buf.add_source(unit_src.clone()),
        Err(EditError::LimitExceeded {
            limit: "MAX_BUFFERS",
            ..
        })
    ));
    assert!(matches!(
        doc_buf.append_source(unit_src),
        Err(EditError::LimitExceeded {
            limit: "MAX_BUFFERS",
            ..
        })
    ));
    assert_eq!(doc_buf, snap_buf);

    // MAX_TOTAL_FRAMES + 1 (both via warrant helper and via AudioDocument paste)
    assert!(matches!(
        paste_length_after(MAX_TOTAL_FRAMES, 0, 1),
        Err(EditError::LimitExceeded {
            limit: "MAX_TOTAL_FRAMES",
            ..
        })
    ));
    let mut doc_big = AudioDocument::new(48_000, 1).unwrap();
    let big_src = AudioSource::new(48_000, vec![vec![0.25; MAX_RENDER_FRAMES]]).unwrap();
    doc_big.append_source(big_src).unwrap();
    // 256 * 1_048_576 == 268_435_456 == MAX_TOTAL_FRAMES.
    let clip_1m = doc_big.copy(0, MAX_RENDER_FRAMES as u64).unwrap();
    for _ in 0..255 {
        doc_big.paste(doc_big.total_frames(), &clip_1m).unwrap();
    }
    assert_eq!(doc_big.total_frames(), MAX_TOTAL_FRAMES);
    let snap_big = doc_big.clone();
    let clip_1 = doc_big.copy(0, 1).unwrap();
    assert!(matches!(
        doc_big.paste(0, &clip_1),
        Err(EditError::LimitExceeded {
            limit: "MAX_TOTAL_FRAMES",
            ..
        })
    ));
    assert_eq!(doc_big, snap_big);

    // MAX_PIECES + 1 (double alternating 1-frame spans in 15 pastes -> 65_536 pieces, then 65_537th fails atomically).
    let mut doc_pieces = AudioDocument::new(48_000, 1).unwrap();
    let src_a = AudioSource::new(48_000, vec![vec![0.5]]).unwrap();
    let src_b = AudioSource::new(48_000, vec![vec![-0.5]]).unwrap();
    let buf_id = doc_pieces.append_source(src_a).unwrap();
    doc_pieces.append_source(src_b).unwrap();
    for _ in 0..15 {
        let clip = doc_pieces.copy(0, doc_pieces.total_frames()).unwrap();
        doc_pieces.paste(doc_pieces.total_frames(), &clip).unwrap();
    }
    assert_eq!(doc_pieces.piece_count(), MAX_PIECES);
    let snap_pieces = doc_pieces.clone();
    assert!(matches!(
        doc_pieces.insert_buffer_span(0, buf_id, 0, 1, 0.5),
        Err(EditError::LimitExceeded {
            limit: "MAX_PIECES",
            ..
        })
    ));
    // Splitting an interior piece? Every piece is 1 frame, so test split on a 2-frame piece when at cap:
    // Verify cut/paste of 1 more piece also fails atomically.
    let extra_clip = doc_pieces.copy(0, 1).unwrap();
    assert!(matches!(
        doc_pieces.paste(1, &extra_clip),
        Err(EditError::LimitExceeded {
            limit: "MAX_PIECES",
            ..
        })
    ));
    assert_eq!(doc_pieces, snap_pieces);

    // MAX_UNDO_DEPTH + 1 (oldest evicted cleanly, never exceeds 256).
    assert!(matches!(
        validate_undo_depth_u64((MAX_UNDO_DEPTH as u64) + 1),
        Err(EditError::LimitExceeded {
            limit: "MAX_UNDO_DEPTH",
            ..
        })
    ));
    let mut doc_undo = sample_doc(32, 1);
    for step in 0..(MAX_UNDO_DEPTH + 44) {
        let pos = (step % 32) as u64;
        doc_undo.silence(pos, 1).unwrap();
        assert!(doc_undo.undo_depth() <= MAX_UNDO_DEPTH);
    }
    assert_eq!(doc_undo.undo_depth(), MAX_UNDO_DEPTH);
    for _ in 0..MAX_UNDO_DEPTH {
        doc_undo.undo().unwrap();
    }
    assert!(matches!(doc_undo.undo(), Err(EditError::EmptyUndoStack)));

    // MAX_XFADE_FRAMES + 1
    assert!(matches!(
        validate_xfade_u64(MAX_XFADE_FRAMES + 1),
        Err(EditError::LimitExceeded {
            limit: "MAX_XFADE_FRAMES",
            ..
        })
    ));
    assert!(matches!(
        doc_big.apply_fade(0, MAX_XFADE_FRAMES + 1, FadeKind::FadeIn, CrossfadeCurve::Linear),
        Err(EditError::LimitExceeded {
            limit: "MAX_XFADE_FRAMES",
            ..
        })
    ));

    // MAX_SNAP_WINDOW + 1
    assert!(matches!(
        doc_big.snap_to_zero_crossing(100, MAX_SNAP_WINDOW + 1),
        Err(EditError::LimitExceeded {
            limit: "MAX_SNAP_WINDOW",
            ..
        })
    ));

    // MAX_RENDER_FRAMES + 1
    assert!(matches!(
        doc_big.render_range(0, MAX_RENDER_FRAMES + 1),
        Err(EditError::LimitExceeded {
            limit: "MAX_RENDER_FRAMES",
            ..
        })
    ));

    // CWE-674: MAX_XFADE_DEPTH + 1 nested fades rejected atomically.
    let mut doc_depth = sample_doc(16, 1);
    for _ in 0..MAX_XFADE_DEPTH {
        doc_depth
            .apply_fade(0, 16, FadeKind::FadeIn, CrossfadeCurve::Linear)
            .unwrap();
    }
    let snap_depth = doc_depth.clone();
    assert!(matches!(
        doc_depth.apply_fade(0, 16, FadeKind::FadeIn, CrossfadeCurve::Linear),
        Err(EditError::LimitExceeded {
            limit: "MAX_XFADE_DEPTH",
            ..
        })
    ));
    assert_eq!(doc_depth, snap_depth);

    // WAV export rejects channels > pcm_audio::MAX_CHANNELS (8) or sr > 192 kHz cleanly.
    let doc_9ch = sample_doc(8, 9);
    assert!(matches!(
        doc_9ch.export_wav_bytes(0, 8),
        Err(EditError::PcmExportError(_))
    ));
    let doc_384k =
        AudioDocument::from_source(AudioSource::new(384_000, vec![vec![0.1; 8]]).unwrap()).unwrap();
    assert!(matches!(
        doc_384k.export_wav_bytes(0, 8),
        Err(EditError::PcmExportError(_))
    ));
}

// ---------------------------------------------------------------------------
// Round-1 audit regressions (#652): render amplification DoS, nested-piece
// depth guards, zero-crossing boundary, and unbounded source amplitude.
// ---------------------------------------------------------------------------

/// Build a document whose piece table is a binary crossfade tree of the given
/// `depth` over `frames` frames: `copy -> paste -> crossfade_join` doubles the
/// tree each round while keeping `node_count <= MAX_PIECES` and
/// `xfade_depth <= MAX_XFADE_DEPTH`.
fn amplification_doc(sample_rate: u32, frames: usize, depth: usize) -> AudioDocument {
    let src = AudioSource::new(
        sample_rate,
        vec![(0..frames).map(|i| ((i % 17) as f64) / 17.0 - 0.5).collect()],
    )
    .unwrap();
    let mut doc = AudioDocument::from_source(src).unwrap();
    let f = frames as u64;
    for _ in 0..depth {
        let clip = doc.copy(0, f).unwrap();
        doc.paste(f, &clip).unwrap();
        doc.crossfade_join(f, f, CrossfadeCurve::Linear).unwrap();
    }
    assert_eq!(doc.total_frames(), f);
    doc
}

#[test]
fn regression_finding1_render_work_budget_stops_crossfade_amplification() {
    // depth-14 binary tree: 32,767 nodes (<= MAX_PIECES), depth 14 (<= MAX_XFADE_DEPTH),
    // yet 16,384 leaves are re-evaluated over the same 4,096 frames.
    let doc = amplification_doc(48_000, 4_096, 14);
    assert!(doc.node_count().unwrap() <= MAX_PIECES);
    let snap = doc.clone();

    assert!(matches!(
        doc.render_range(0, 4_096),
        Err(EditError::LimitExceeded {
            limit: "MAX_RENDER_WORK_FRAMES",
            max,
            ..
        }) if max == MAX_RENDER_WORK_FRAMES
    ));
    assert!(matches!(
        doc.snap_to_zero_crossing(2_048, 2_047),
        Err(EditError::LimitExceeded {
            limit: "MAX_RENDER_WORK_FRAMES",
            ..
        })
    ));
    assert!(matches!(
        doc.export_wav_bytes(0, 4_096),
        Err(EditError::LimitExceeded {
            limit: "MAX_RENDER_WORK_FRAMES",
            ..
        })
    ));
    assert_eq!(doc, snap, "failed renders never mutate the document");

    // A shallow tree and a plain full-size render stay well inside the budget.
    let shallow = amplification_doc(48_000, 4_096, 4);
    assert_eq!(shallow.render_range(0, 4_096).unwrap()[0].len(), 4_096);
    let plain = AudioDocument::from_source(
        AudioSource::new(48_000, vec![vec![0.25; MAX_RENDER_FRAMES]]).unwrap(),
    )
    .unwrap();
    assert_eq!(
        plain.render_range(0, MAX_RENDER_FRAMES).unwrap()[0].len(),
        MAX_RENDER_FRAMES
    );
}

#[test]
fn regression_finding1_export_prevalidates_pcm_limits_before_rendering() {
    // 384 kHz exceeds the pcm-audio export ceiling: the export must fail with the
    // PCM error *without* first paying for the (budget-exceeding) render.
    let doc = amplification_doc(384_000, 4_096, 14);
    assert!(matches!(
        doc.render_range(0, 4_096),
        Err(EditError::LimitExceeded {
            limit: "MAX_RENDER_WORK_FRAMES",
            ..
        })
    ));
    assert!(matches!(
        doc.export_wav_bytes(0, 4_096),
        Err(EditError::PcmExportError(_))
    ));

    // Interleaved-sample and duration ceilings are also pre-checked.
    let long = AudioDocument::from_source(
        AudioSource::new(8_000, vec![vec![0.1; MAX_RENDER_FRAMES]]).unwrap(),
    )
    .unwrap();
    // 1,048,576 frames at 8 kHz is ~131 s > pcm-audio MAX_DURATION_SECONDS (60 s).
    assert!(matches!(
        long.export_wav_bytes(0, MAX_RENDER_FRAMES),
        Err(EditError::PcmExportError(_))
    ));
}

/// `depth` nested crossfades whose innermost left branch is silence.
fn nested_crossfade(depth: usize) -> AudioPiece {
    let mut cur = AudioPiece::Silence { len_frames: 4 };
    for _ in 0..depth {
        cur = AudioPiece::Crossfade {
            left: vec![cur],
            right: vec![AudioPiece::Silence { len_frames: 4 }],
            len_frames: 4,
            curve: CrossfadeCurve::Linear,
            window_start: 0,
            total_xfade_frames: 4,
            reversed: false,
        };
    }
    cur
}

#[test]
fn regression_finding2_piece_methods_enforce_max_xfade_depth() {
    // Exactly MAX_XFADE_DEPTH nested crossfades are accepted by every method.
    let ok = nested_crossfade(MAX_XFADE_DEPTH);
    assert!(ok.slice(1, 2).is_ok());
    assert!(ok.slice(0, 4).is_ok());
    assert!(ok.reversed().is_ok());
    assert!(ok.inverted().is_ok());

    // One level deeper (and far deeper) is rejected before any deep copy.
    for depth in [MAX_XFADE_DEPTH + 1, MAX_XFADE_DEPTH + 5] {
        let deep = nested_crossfade(depth);
        for res in [
            deep.slice(1, 2),
            deep.slice(0, 4),
            deep.reversed(),
            deep.inverted(),
        ] {
            assert!(matches!(
                res,
                Err(EditError::LimitExceeded {
                    limit: "MAX_XFADE_DEPTH",
                    ..
                })
            ));
        }
    }
}

#[test]
fn regression_finding3_snap_detects_sign_change_at_window_start() {
    // ch0 = [0.5, -0.8, -0.4, -0.3]; query frame 2, radius 1 -> window [1, 3].
    // The only crossing is +0.5 -> -0.8 at frame 1 == lo (> 0).
    let doc = AudioDocument::from_source(
        AudioSource::new(48_000, vec![vec![0.5, -0.8, -0.4, -0.3]]).unwrap(),
    )
    .unwrap();
    assert_eq!(doc.snap_to_zero_crossing(2, 1).unwrap(), 1);

    // Multi-channel documents only read (and render) channel 0.
    let stereo = AudioDocument::from_source(
        AudioSource::new(
            48_000,
            vec![vec![0.5, -0.8, -0.4, -0.3], vec![0.1, 0.2, 0.3, 0.4]],
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(stereo.snap_to_zero_crossing(2, 1).unwrap(), 1);
}

#[test]
fn regression_finding4_source_amplitude_is_bounded() {
    for bad in [f64::MAX, -f64::MAX, MAX_SAMPLE_AMPLITUDE * 1.000_001] {
        assert!(matches!(
            AudioSource::new(48_000, vec![vec![0.0, bad]]),
            Err(EditError::InvalidParameter { field: "sample", .. })
        ));
    }
    // The boundary itself is valid and renders finitely through the worst-case
    // EqualPower crossfade and the maximum clip gain.
    let src = AudioSource::new(
        48_000,
        vec![vec![MAX_SAMPLE_AMPLITUDE, -MAX_SAMPLE_AMPLITUDE, MAX_SAMPLE_AMPLITUDE, -MAX_SAMPLE_AMPLITUDE]],
    )
    .unwrap();
    let mut doc = AudioDocument::from_source(src).unwrap();
    let id = BufferId(0);
    doc.insert_buffer_span(4, id, 0, 4, MAX_GAIN).unwrap();
    doc.crossfade_join(4, 2, CrossfadeCurve::EqualPower).unwrap();
    let rendered = doc.render_range(0, doc.total_frames() as usize).unwrap();
    assert!(rendered[0].iter().all(|x| x.is_finite()));
}
