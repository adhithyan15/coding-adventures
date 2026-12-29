//! # What the fast form makes of the programs we have
//!
//! BVM25 sets limits (join depth, late targets, words per byte, jump reach)
//! before anyone has measured which real programs meet them. This tool
//! translates every program it can find and says, for each, whether it gets
//! an image, why not, and how close it came to the limits:
//!
//! ```text
//!   golden SDK modules (byte arrays in board-vm-host and board-vm-client)
//!   benchmark workloads (the ESP32 bench's toggle, mix, pulse)      ──> translate ──> one line each
//!   any module files named on the command line
//! ```
//!
//! There is no Python or TypeScript compiler to bytecode in this repository
//! (those SDKs are clients that send the host crate's modules), so the golden
//! modules stand for them.
//!
//! Run: `cargo run -p board-vm-eject --example bvm25_corpus [file.bvm ...]`

use board_vm_ir::{decode_next, parse_module, validate, CapabilitySet, Module, Op};
use board_vm_runtime::fast::{form_of, Port, Workspace, MAX_CODE_WORDS};

/// The bench's workload builders are a module of another (hardware) crate;
/// including the file shares the one definition without pulling that crate's
/// serial-port dependency in.
#[path = "../../../../fixtures/board-vm/esp32-bench/host/src/workloads.rs"]
#[allow(dead_code)]
mod workloads;

/// Sources that hold golden modules as byte array literals.
const GOLDEN: [(&str, &str); 2] = [
    (
        "board-vm-host",
        include_str!("../../board-vm-host/src/lib.rs"),
    ),
    (
        "board-vm-client",
        include_str!("../../board-vm-client/tests/upload_identity_oracle.rs"),
    ),
];

/// Every `[0x42, 0x56, 0x4D, 0x31, ...]` literal in `source`: the bytes, and
/// the line it starts on. A literal holding anything but numbers is skipped.
fn literals(source: &str) -> Vec<(usize, Vec<u8>)> {
    let lower = source.to_ascii_lowercase();
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = lower[from..].find("0x42, 0x56, 0x4d, 0x31") {
        let start = from + at;
        let end = lower[start..].find(']').map_or(lower.len(), |e| start + e);
        let bytes: Option<Vec<u8>> = lower[start..end]
            .split(',')
            .map(str::trim)
            .filter(|token| !token.is_empty())
            .map(|token| u8::from_str_radix(token.strip_prefix("0x")?, 16).ok())
            .collect();
        if let Some(bytes) = bytes {
            found.push((source[..start].lines().count(), bytes));
        }
        from = end;
    }
    found
}

/// Everything a board could offer, so that no program is refused for a
/// capability.
fn every_capability() -> CapabilitySet {
    CapabilitySet::blink_mvp()
        .with_pwm()
        .with_adc()
        .with_dac()
        .with_i2c()
        .with_spi()
        .with_uart()
        .with_led_matrix()
        .with_can()
        .with_rtc()
        .with_watchdog()
        .with_storage()
        .with_network_tcp()
        .with_network_udp()
        .with_network_wifi()
        .with_network_dns()
}

fn instructions(module: &Module<'_>) -> (u32, bool) {
    let (mut count, mut loops, mut ip) = (0, false, 0);
    while let Ok((op, next)) = decode_next(module.code, ip) {
        count += 1;
        loops |= matches!(
            op,
            Op::JumpS8(o) | Op::JumpIfFalseS8(o) | Op::JumpIfTrueS8(o) if o < 0
        );
        ip = next;
    }
    (count, loops)
}

fn line(name: &str, bytes: &[u8], port: Port, workspace: &mut Workspace) -> (String, String) {
    let module = match parse_module(bytes) {
        Ok(module) => module,
        Err(error) => {
            return (
                format!("{name}: does not parse: {error:?}"),
                "unparsed".into(),
            )
        }
    };
    if let Err(error) = validate(&module, every_capability(), port.max_stack) {
        return (
            format!("{name}: refused by validate: {error:?}"),
            "invalid".into(),
        );
    }
    let (count, loops) = instructions(&module);
    let head = format!(
        "{name}: {} code bytes, {count} instructions, loop {}",
        module.code.len(),
        if loops { "yes" } else { "no" }
    );
    let mut words = vec![0; MAX_CODE_WORDS];
    match form_of(&module, every_capability(), port, &mut words, workspace) {
        Ok(info) => {
            let high = info.high_water;
            (
                format!(
                    "{head}\n    fast: {} words ({:.2} per byte, {} prologue), {} passes, \
                     {} constants, keepable {}\n    high water: live targets {}, late targets {}, \
                     pending jumps {}, join depth {}; jumps that did not fit: none",
                    info.words,
                    f64::from(info.words) / module.code.len() as f64,
                    info.prologue_words,
                    info.passes,
                    info.constants,
                    info.keepable,
                    high.live_targets,
                    high.late_targets,
                    high.pending_jumps,
                    high.join_depth,
                ),
                "fast".into(),
            )
        }
        Err(reason) => (
            format!("{head}\n    stack interpreter: {reason:?}"),
            format!("{reason:?}"),
        ),
    }
}

fn main() {
    let mut programs: Vec<(String, Vec<u8>)> = Vec::new();
    for (name, build) in [
        ("toggle", workloads::toggle()),
        ("mix", workloads::mix()),
        ("pulse", workloads::pulse()),
        ("edit", workloads::edit(1)),
    ] {
        programs.push((
            format!("bench {name}"),
            build.expect("the workloads assemble"),
        ));
    }
    for (source, text) in GOLDEN {
        for (line, bytes) in literals(text) {
            programs.push((format!("{source} line {line}"), bytes));
        }
    }
    for path in std::env::args().skip(1) {
        match std::fs::read(&path) {
            Ok(bytes) => programs.push((path, bytes)),
            Err(error) => {
                eprintln!("{path}: {error}");
                std::process::exit(1);
            }
        }
    }

    println!("BVM25 fast-form corpus report");
    println!("regenerate: cargo run -p board-vm-eject --example bvm25_corpus");
    let mut workspace = Box::new(Workspace::new());
    for (title, port) in [
        ("max_stack 32 (64 frame slots)", Port::for_max_stack(32, 64)),
        ("max_stack 16 (32 frame slots)", Port::for_max_stack(16, 20)),
    ] {
        println!("\n== {title} ==");
        let mut totals = std::collections::BTreeMap::<String, u32>::new();
        for (name, bytes) in &programs {
            let (text, form) = line(name, bytes, port, &mut workspace);
            println!("{text}");
            *totals.entry(form).or_default() += 1;
        }
        println!("\ntotals over {} programs: {totals:?}", programs.len());
    }
}
