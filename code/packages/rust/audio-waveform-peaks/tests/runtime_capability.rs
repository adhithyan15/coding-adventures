//! VER08b runtime capability conformance for `audio-waveform-peaks`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure
//! computation). This test proves it at run time: the full public API is
//! exercised inside a process sandboxed to the minimal armed baseline.
//!
//! On non-Linux hosts (including Windows) the gate reports `NOT-LIVE` (RCG010);
//! set `RCG_STRICT=1` on Linux to turn not-live into failure.

use audio_waveform_peaks::{
    compute_bucket_span_u64, dirty_stft_frame_bounds_u64, select_mip_level_u64,
    validate_chunk_bounds_u64, validate_frame_range_u64, validate_tile_budget_u64,
    validate_work_budget_u64, SpectrogramCache, SpectrogramConfig, WaveformPyramid, WindowType,
    WorkBudget,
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
    let ch0: Vec<f32> = (0..512)
        .map(|i| ((i as f32) * 0.08).sin() * 0.75)
        .collect();
    let ch1: Vec<f32> = (0..512)
        .map(|i| ((i as f32) * 0.08).cos() * 0.5)
        .collect();

    Box::new(move || {
        let mut checks = Vec::new();

        checks.push(check(
            "warrant integer ops valid & hostile",
            validate_frame_range_u64(10, 200, 512) == Ok((10, 200))
                && validate_chunk_bounds_u64(100, 50).map(|f| f.frames == 150).unwrap_or(false)
                && select_mip_level_u64(10, 20).map(|m| m.level == 3 && m.stride == 8).unwrap_or(false)
                && select_mip_level_u64(0, 20).is_err()
                && compute_bucket_span_u64(0, 100, 10, 2) == Ok((20, 30))
                && validate_tile_budget_u64(4, 4, 10).map(|t| t.tiles == 26).unwrap_or(false)
                && validate_work_budget_u64(100, 40).map(|b| b.remaining == 60).unwrap_or(false)
                && dirty_stft_frame_bounds_u64(64, 128, 64, 32, 15).is_ok(),
        ));

        let mut pyr = WaveformPyramid::from_samples(48_000, &[&ch0, &ch1]).unwrap();
        let dirty_ok = pyr.update_dirty_range(64, &[&[0.1_f32; 16], &[-0.1_f32; 16]]).is_ok();
        let q_peaks_ok = pyr
            .query_peaks(0, 0, 512, 16)
            .map(|r| r.peaks.len() == 16)
            .unwrap_or(false);

        let cfg = SpectrogramConfig::new(48_000, 64, 32, WindowType::Hann, 8, 16, -120.0).unwrap();
        let mut spec = SpectrogramCache::from_samples(cfg, &ch0).unwrap();
        let spec_dirty_ok = spec.update_dirty_range(64, &[0.2_f32; 32]).is_ok();
        let mut budget = WorkBudget::new(1_000_000).unwrap();
        let q_tiles_ok = spec
            .query_tiles_with_budget(0, 512, 0, spec.freq_bins(), 8, 16, &mut budget)
            .map(|r| !r.summary.is_empty() && budget.spent() > 0)
            .unwrap_or(false);

        checks.push(check(
            "waveform pyramid & spectrogram LOD cache lifecycle",
            dirty_ok && q_peaks_ok && spec_dirty_ok && q_tiles_ok,
        ));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/audio-waveform-peaks",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
