//! VER08b runtime capability conformance for `audio-edit-core`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure
//! computation). This test proves it at run time: the full public API is
//! exercised inside a process sandboxed to the minimal armed baseline.
//!
//! On non-Linux hosts (including Windows) the gate reports `NOT-LIVE` (RCG010);
//! set `RCG_STRICT=1` on Linux to turn not-live into failure.

use audio_edit_core::{
    cut_length_after, paste_length_after, snap_window_bounds, split_piece_bounds,
    validate_piece_budget_u64, validate_range_u64, validate_undo_depth_u64, validate_xfade_u64,
    AudioDocument, AudioSource, CrossfadeCurve, FadeKind,
};
use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use std::path::PathBuf;

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    let s1 = AudioSource::new(
        48_000,
        vec![
            vec![0.5, 0.25, -0.25, -0.5, 0.0, 0.3, 0.6, 0.9],
            vec![-0.5, -0.25, 0.25, 0.5, 0.0, -0.3, -0.6, -0.9],
        ],
    )
    .unwrap();
    let s2 = AudioSource::new(
        48_000,
        vec![
            vec![0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8],
            vec![-0.1, -0.2, -0.3, -0.4, -0.5, -0.6, -0.7, -0.8],
        ],
    )
    .unwrap();

    Box::new(move || {
        let mut checks = Vec::new();

        checks.push(check(
            "warrant integer ops valid & hostile",
            validate_range_u64(10, 20, 100) == Ok((10, 30))
                && validate_range_u64(0, 0, 100).is_err()
                && validate_xfade_u64(480).map(|f| f.frames == 480).unwrap_or(false)
                && validate_piece_budget_u64(10, 2).map(|p| p.pieces == 12).unwrap_or(false)
                && validate_undo_depth_u64(256).map(|u| u.evicted == 1).unwrap_or(false)
                && split_piece_bounds(10, 40, 25) == Ok((15, 25))
                && cut_length_after(100, 10, 20).map(|f| f.frames == 80).unwrap_or(false)
                && paste_length_after(100, 50, 20).map(|f| f.frames == 120).unwrap_or(false)
                && snap_window_bounds(5, 10, 16) == Ok((0, 15)),
        ));

        let mut doc = AudioDocument::from_source(s1.clone()).unwrap();
        let append_ok = doc.append_source(s2.clone()).is_ok();
        let split_ok = doc.split(8).is_ok();
        let copy_clip = doc.copy(2, 4).unwrap();
        let cut_ok = doc.cut(0, 2).is_ok();
        let paste_ok = doc.paste(2, &copy_clip).is_ok();
        let fade_ok = doc
            .apply_fade(0, 4, FadeKind::FadeIn, CrossfadeCurve::SCurve)
            .is_ok();
        let xfade_ok = doc.crossfade_join(8, 2, CrossfadeCurve::EqualPower).is_ok();
        let rev_ok = doc.reverse(0, 4).is_ok();
        let inv_ok = doc.invert(0, 4).is_ok();
        let sil_ok = doc.silence(0, 2).is_ok();
        let zc_ok = doc.snap_to_zero_crossing(4, 4).is_ok();
        let undo_ok = doc.undo().is_ok();
        let redo_ok = doc.redo().is_ok();
        let total = doc.total_frames() as usize;
        let wav_ok = doc
            .export_wav_bytes(0, total)
            .map(|b| b.starts_with(b"RIFF"))
            .unwrap_or(false);

        checks.push(check(
            "document full editing & WAV export lifecycle",
            append_ok
                && split_ok
                && cut_ok
                && paste_ok
                && fade_ok
                && xfade_ok
                && rev_ok
                && inv_ok
                && sil_ok
                && zc_ok
                && undo_ok
                && redo_ok
                && wav_ok,
        ));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/audio-edit-core",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
