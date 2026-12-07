//! Full-size versions of the reviewer's proofs of concept, release builds
//! only (a debug build is 10-50x slower and the timings would be
//! meaningless).  Every shape runs in its own process (`examples/worst_case`)
//! so that its `VmHWM` high-water mark belongs to it alone, and must stay
//! within the envelope below, whether the builder accepts or refuses it.
//!
//! Run with `cargo test --release -p hnl-builder --test hostile_release`.

#![cfg(all(not(debug_assertions), target_os = "linux"))]

use std::path::PathBuf;
use std::process::Command;

/// Wall-clock ceiling per shape, seconds.
const MAX_SECS: f64 = 2.0;
/// Memory ceiling per shape, KiB (256 MiB).
const MAX_KB: u64 = 256 * 1024;
/// Documented figure for the *raised* shape (net-bit limit lifted to the
/// format ceiling, a million one-bit nets): the builder needs ~65 MB, the
/// rest is `Netlist::validate()` in the format crate, which `finish()` runs.
const WIRES_1M_RAISED_KB: u64 = 320 * 1024;
/// ... and its time ceiling.
const WIRES_1M_RAISED_SECS: f64 = 2.5;

fn example() -> PathBuf {
    let exe = std::env::current_exe().expect("current_exe");
    let target = exe
        .parent()
        .and_then(|p| p.parent())
        .expect("target dir")
        .to_path_buf();
    target.join("examples").join("worst_case")
}

fn field<'a>(line: &'a str, key: &str) -> &'a str {
    line.split_whitespace()
        .find_map(|w| w.strip_prefix(key))
        .unwrap_or("")
}

/// Shapes run one at a time: timings are meaningless under CPU contention.
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn shape(name: &str) -> (String, f64, u64) {
    let _guard = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let out = Command::new(example())
        .arg(name)
        .output()
        .expect("run worst_case example");
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let line = text.lines().next().unwrap_or("").to_string();
    assert!(line.starts_with("shape="), "bad output for {name}: {text}");
    let verdict = field(&line, "verdict=").to_string();
    let secs: f64 = field(&line, "secs=").parse().expect("secs");
    let kb: u64 = field(&line, "hwm_kb=").parse().expect("hwm");
    (verdict, secs, kb)
}

fn check(name: &str, expect_ok: bool) {
    let (verdict, secs, kb) = shape(name);
    assert_eq!(
        verdict == "ok",
        expect_ok,
        "{name}: unexpected verdict {verdict}"
    );
    assert!(secs <= MAX_SECS, "{name}: {secs}s exceeds {MAX_SECS}s");
    assert!(kb <= MAX_KB, "{name}: {kb} KiB exceeds {MAX_KB} KiB");
}

#[test]
fn accepted_shapes_fit_the_envelope() {
    for s in [
        "wires_250k",
        "cells_100k",
        "regfile_512x32",
        "ports_61x4096",
        "modules_4096",
        "ports_99k_instance",
        "ports_150k_instance",
        "long_names",
    ] {
        check(s, true);
    }
}

#[test]
fn refused_shapes_are_refused_inside_the_envelope() {
    for s in [
        "fanout_outputs",
        "empty_instances",
        "gather_instances",
        "wide_instance_outputs",
        "hier_doubling",
        "total_bits",
    ] {
        check(s, false);
    }
}

/// Not a default: a caller who raises `max_nets` to the format ceiling gets a
/// million one-bit wires, and pays for it at `finish()`.  The README quotes
/// this figure; this test pins it.
#[test]
fn raised_to_ceiling_wires_stay_under_the_documented_figure() {
    let (verdict, secs, kb) = shape("wires_1m_raised");
    assert_eq!(verdict, "ok");
    assert!(secs <= WIRES_1M_RAISED_SECS, "{secs}s");
    assert!(
        kb <= WIRES_1M_RAISED_KB,
        "{kb} KiB exceeds the documented figure"
    );
    assert!(
        kb > MAX_KB,
        "if this now fits the default envelope, drop the README caveat"
    );
}
