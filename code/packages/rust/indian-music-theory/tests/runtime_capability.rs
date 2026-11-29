//! VER08b runtime capability conformance for `indian-music-theory`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure
//! computation). On non-Linux hosts the gate reports `NOT-LIVE` (RCG010)
//! without failing unless `RCG_STRICT=1` is set.

use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use indian_music_theory::{
    configure_lower_zone, encode_midi_messages, export_ornament_note, generate_meend_curve,
    melakarta_swaras, mpe_pitch_bend_14bit, parse_scl, shruti_ratio, tihai_solve, MeendKind,
    DEFAULT_MPE_BEND_RANGE_SEMITONES,
};
use std::path::PathBuf;

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    let scl_doc = "! 5-limit\n5-limit\n2\n5/4\n2/1\n".to_string();

    Box::new(move || {
        let mut checks = vec![
            check(
                "shruti_ratio: valid and hostile boundary",
                shruti_ratio(0).is_ok() && shruti_ratio(21).is_ok() && shruti_ratio(22).is_err(),
            ),
            check(
                "melakarta_swaras: valid 1..=72 and hostile rejections",
                (1..=72).all(|n| melakarta_swaras(n).is_ok())
                    && melakarta_swaras(0).is_err()
                    && melakarta_swaras(73).is_err(),
            ),
            check(
                "tihai_solve: Teental landing on Sam",
                tihai_solve(16, 5, 1)
                    .map(|p| p.start_beat == 15 && p.total_span == 17)
                    .unwrap_or(false)
                    && tihai_solve(0, 4, 0).is_err(),
            ),
            check(
                "parse_scl: pure bounded parse",
                parse_scl(&scl_doc).map(|s| s.degrees.len() == 2).unwrap_or(false),
            ),
        ];
        let curve_ok = generate_meend_curve(0.0, 200.0, 0.25, 8, MeendKind::SmoothCosine)
            .and_then(|curve| {
                let mut ev = configure_lower_zone(2, DEFAULT_MPE_BEND_RANGE_SEMITONES)?;
                ev.extend(export_ornament_note(1, 60, 100, &curve, DEFAULT_MPE_BEND_RANGE_SEMITONES)?);
                encode_midi_messages(&ev)
            })
            .map(|b| !b.is_empty())
            .unwrap_or(false);
        checks.push(check("mpe: curve + MIDI byte export", curve_ok));
        checks.push(check(
            "mpe_pitch_bend_14bit: center and boundary checks",
            mpe_pitch_bend_14bit(0, 48) == Ok(8192) && mpe_pitch_bend_14bit(4801, 48).is_err(),
        ));
        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/indian-music-theory",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
