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
/// The one shape allowed to exceed [`MAX_KB`]: a million one-bit nets.  The
/// builder itself needs ~65 MB for it; the rest is `Netlist::validate()` in
/// the format crate, which `finish()` runs (fail closed).
const WIRES_1M_KB: u64 = 320 * 1024;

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

fn shape(name: &str) -> (String, f64, u64) {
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
    let cap = if name == "wires_1m" {
        WIRES_1M_KB
    } else {
        MAX_KB
    };
    assert!(kb <= cap, "{name}: {kb} KiB exceeds {cap} KiB");
}

#[test]
fn accepted_shapes_fit_the_envelope() {
    for s in [
        "wires_1m",
        "cells_100k",
        "regfile_512x32",
        "ports_244x4096",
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
