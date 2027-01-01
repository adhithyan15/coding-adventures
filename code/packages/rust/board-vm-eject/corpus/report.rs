//! The BVM25 corpus report, shared by the example that prints it and the test
//! that compares it with the checked-in copy. It reads no file and no
//! argument: everything it reports on is compiled in or handed to it.

use std::fmt::Write as _;

use board_vm_ir::{decode_next, parse_module, validate, Feature, FeatureSet, Module, Op};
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

/// The BVM26 D1 sensor drivers' modules. The drivers (`board-vm-drivers`)
/// send these exact bytes: their conformance transcripts are generated from
/// the emitter and tested against it.
const DRIVERS: &str = include_str!("../../../../fixtures/board-vm/devices/d1_transcripts.json");

/// The hex string of every `"module"` member.
fn transcript_modules(json: &str) -> Vec<Vec<u8>> {
    json.split("\"module\": \"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .map(|hex| {
            (0..hex.len() / 2)
                .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).expect("hex"))
                .collect()
        })
        .collect()
}

/// A name that moves with a module's bytes and with nothing else: the FNV-1a
/// hash of them. (A line number names a different program after any edit
/// above it.)
fn id(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0x811C_9DC5u32, |hash, &byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    });
    format!("{hash:08x}")
}

/// Every `[0x42, 0x56, 0x4D, 0x31, ...]` literal in `source`. A literal
/// holding anything but numbers is skipped.
fn literals(source: &str) -> Vec<Vec<u8>> {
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
            found.push(bytes);
        }
        from = end;
    }
    found
}

/// Everything a board could offer, so that no program is refused for a
/// capability.
fn every_capability() -> FeatureSet {
    FeatureSet::blink_mvp()
        .with(Feature::Pwm)
        .with(Feature::Adc)
        .with(Feature::Dac)
        .with(Feature::I2c)
        .with(Feature::Spi)
        .with(Feature::Uart)
        .with(Feature::LedMatrix)
        .with(Feature::Can)
        .with(Feature::Rtc)
        .with(Feature::Watchdog)
        .with(Feature::Storage)
        .with(Feature::Tcp)
        .with(Feature::Udp)
        .with(Feature::Wifi)
        .with(Feature::Dns)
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

/// The programs the repository holds, then `extra`, each once.
fn programs(extra: &[(String, Vec<u8>)]) -> Vec<(String, Vec<u8>)> {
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
    let golden = GOLDEN
        .iter()
        .flat_map(|(source, text)| literals(text).into_iter().map(move |b| (*source, b)));
    let drivers = transcript_modules(DRIVERS)
        .into_iter()
        .map(|bytes| ("d1-driver", bytes));
    let mut seen = std::collections::BTreeSet::new();
    for (source, bytes) in golden.chain(drivers) {
        if seen.insert(bytes.clone()) {
            programs.push((format!("{source} {}", id(&bytes)), bytes));
        }
    }
    programs.extend_from_slice(extra);
    programs
}

/// The whole report, as the checked-in file holds it.
pub fn report(extra: &[(String, Vec<u8>)]) -> String {
    let programs = programs(extra);
    let mut out = String::new();
    let _ = writeln!(out, "BVM25 fast-form corpus report");
    let _ = writeln!(
        out,
        "regenerate: cargo run -p board-vm-eject --example bvm25_corpus"
    );
    let mut workspace = Box::new(Workspace::new());
    for (title, port) in [
        ("max_stack 32 (64 frame slots)", Port::for_max_stack(32, 64)),
        ("max_stack 16 (32 frame slots)", Port::for_max_stack(16, 20)),
    ] {
        let _ = writeln!(out, "\n== {title} ==");
        let mut totals = std::collections::BTreeMap::<String, u32>::new();
        for (name, bytes) in &programs {
            let (text, form) = line(name, bytes, port, &mut workspace);
            let _ = writeln!(out, "{text}");
            *totals.entry(form).or_default() += 1;
        }
        let _ = writeln!(out, "\ntotals over {} programs: {totals:?}", programs.len());
    }
    out
}
