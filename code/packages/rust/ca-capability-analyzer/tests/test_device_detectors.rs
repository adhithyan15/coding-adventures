//! Spec 13 S3: positive samples, lookalikes (negative controls) and UNRESOLVED
//! forms for every device category.

mod common;

use coding_adventures_ca_capability_analyzer::{
    analyze_package, analyze_package_with_mode, AnalysisReport, DeviceMode,
};
use common::Pkg;
use coding_adventures_ca_capability_analyzer::device::printable_evidence;

fn pure() -> &'static str {
    r#"{"version":1,"package":"rust/dev","justification":"A pure package for the detector tests.","capabilities":[]}"#
}

fn with(caps: &str) -> String {
    format!(
        r#"{{"version":1,"package":"rust/dev","justification":"A package for the detector tests.","capabilities":[{caps}]}}"#
    )
}

fn cap(category: &str, action: &str, target: &str) -> String {
    format!(
        r#"{{"category":"{category}","action":"{action}","target":"{target}","justification":"Needed by the sample under test."}}"#
    )
}

fn files(manifest: &str, extra: &[(&str, &str)]) -> Pkg {
    let mut all = vec![("required_capabilities.json", manifest)];
    all.extend_from_slice(extra);
    Pkg::with("dev", &all)
}

fn analyze(source: &str) -> AnalysisReport {
    let p = files(pure(), &[("src/lib.rs", source)]);
    analyze_package(p.dir(), false).unwrap()
}

/// The `category:action` names found, `?` for UNRESOLVED, sorted and unique.
fn found(report: &AnalysisReport) -> Vec<String> {
    let mut out: Vec<String> = report
        .device_findings
        .iter()
        .map(|f| f.pair.map_or("?".to_string(), |(c, a)| format!("{c}:{a}")))
        .collect();
    out.sort();
    out.dedup();
    out
}

fn check(source: &str, want: &[&str]) {
    assert_eq!(found(&analyze(source)), want, "{source}");
}

#[test]
fn each_device_crate_is_detected() {
    check("pub fn f() { cpal::default_host(); }", &["audio:write"]);
    check("use rodio::Sink;\npub fn f(s: Sink) {}", &["audio:write"]);
    check("use cpal as c;\npub fn f() { c::default_host(); }", &["audio:write"]);
    check("extern crate rodio;", &["audio:write"]);
    check("use cpal::*;", &["audio:write"]);
    check("pub fn f() { arboard::Clipboard::new(); }", &["clipboard:read", "clipboard:write"]);
    check("use wgpu::Device;", &["gpu:exec"]);
    check("pub fn f() { serialport::new(\"p\", 9600); }", &["serial:read", "serial:write"]);
    check("use hidapi::HidApi;", &["hid:connect", "hid:list"]);
    check("use ctap_hid_fido2::Cfg;", &["hid:connect", "hid:list"]);
}

#[test]
fn linked_frameworks_are_detected() {
    check("#[link(name = \"AudioToolbox\", kind = \"framework\")]\nextern \"C\" {}", &["audio:write"]);
    check("#[cfg_attr(target_os = \"macos\", link(name = \"Metal\", kind = \"framework\"))]\nextern \"C\" {}", &["gpu:exec"]);
    check("#[link(name = \"CoreBluetooth\")]\nextern \"C\" {}", &["bluetooth:connect", "bluetooth:list"]);
    check("fn main() { println!(\"cargo:rustc-link-lib=framework=Metal\"); }", &["gpu:exec"]);
    check("fn main() { println!(\"cargo::rustc-link-arg=-Wl,-framework,AudioToolbox\"); }", &["audio:write"]);
    check("fn main() { println!(\"cargo:rustc-link-lib=framework={}\", n); }", &["?"]);
    check("macro_rules! m { ($n:literal) => { #[link(name = $n)] extern \"C\" {} } }", &["?"]);
    check("#[link(name = \"Security\")]\nextern \"C\" {}", &[]);
}

#[test]
fn helper_programs_map_to_their_pairs() {
    let cmd = |p: &str| format!("use std::process::Command;\npub fn f() {{ Command::new(\"{p}\"); }}");
    for (program, want) in [
        ("pbcopy", &["clipboard:write"][..]),
        ("wl-copy", &["clipboard:write"]),
        ("pbpaste", &["clipboard:read"]),
        ("wl-paste", &["clipboard:read"]),
        ("xclip", &["clipboard:read", "clipboard:write"]),
        ("xsel", &["clipboard:read", "clipboard:write"]),
        ("afplay", &["audio:write"]),
        ("/usr/bin/aplay", &["audio:write"]),
        ("say", &["audio:write"]),
        ("notify-send", &["notification:write"]),
        ("osascript", &["?", "notification:write"]),
        ("sh", &["?"]),
        ("cmd.exe", &["?"]),
        ("git", &[]),
        ("pbcopy-helper", &[]),
    ] {
        check(&cmd(program), want);
    }
    check("pub fn f() { std::process::Command::new(\"pbcopy\"); }", &["clipboard:write"]);
    check("use std::process::*;\npub fn f() { Command::new(&\"pbcopy\"); }", &["clipboard:write"]);
    check("pub fn f() { tokio::process::Command::new(\"say\"); }", &["audio:write"]);
}

#[test]
fn xclip_arguments_choose_only_when_literal() {
    let cmd = |tail: &str| {
        format!("use std::process::Command;\npub fn f(a: &str) {{ Command::new(\"xclip\"){tail}.status(); }}")
    };
    check(&cmd(".arg(\"-o\")"), &["clipboard:read"]);
    check(&cmd(".args([\"-selection\", \"clipboard\", \"-o\"])"), &["clipboard:read"]);
    check(&cmd(".args(&[\"-i\"])"), &["clipboard:write"]);
    check(&cmd(".arg(\"-o\").arg(a)"), &["clipboard:read", "clipboard:write"]);
    check(&cmd(".args([\"-o\", a])"), &["clipboard:read", "clipboard:write"]);
    check(&cmd(".args(more)"), &["clipboard:read", "clipboard:write"]);
    check("use std::process::Command;\npub fn f() { Command::new(\"xsel\").arg(\"-o\"); }", &["clipboard:read"]);
}

#[test]
fn computed_program_names_are_unresolved() {
    for source in [
        "use std::process::Command;\npub fn f(p: &str) { Command::new(p); }",
        "use std::process::Command;\npub fn f(s: &S) { Command::new(&s.program); }",
        "use std::process::Command;\npub fn f() { Command::new(concat!(\"pb\", \"copy\")); }",
        "use std::process::Command;\npub fn f() { Command::new(\"pbcopy\".to_owned() + \"x\"); }",
        "use std::process::Command;\npub fn f() { Command::new(\"pb\\x63opy\"); }",
        "use std::process::Command;\npub fn f() { let g = Command::new; }",
        "use std::process::Command as C;\npub fn f(p: &str) { C::new(p); }",
        "use std::process::Command;\npub fn f() { Command::new(\"sh\").args([\"-c\", \"pbcopy\"]); }",
    ] {
        check(source, &["?"]);
    }
}

#[test]
fn lookalikes_are_not_flagged() {
    for source in [
        "pub fn f() { let cpal = 1; let serialport = cpal + 1; }",
        "pub fn f() -> &'static str { \"cpal::default_host navigator.serial pbcopy\" }",
        "// use cpal::Stream; Command::new(\"pbcopy\")\n/* wgpu::Device */\npub fn f() {}",
        "mod x { pub fn wgpu() {} }\npub fn f() { x::wgpu(); }",
        "pub fn f() { crate::cpal::default_host(); }",
        "pub struct Command;\nimpl Command { pub fn new(_: &str) -> Self { Command } }\npub fn f() { Command::new(\"pbcopy\"); }",
        "use clap::Command;\npub fn f() { Command::new(\"say\"); }",
    ] {
        check(source, &[]);
    }
}

#[test]
fn renamed_device_dependencies_are_reported() {
    for toml in [
        "[package]\nname = \"d\"\nedition = \"2021\"\n[dependencies]\nsnd = { package = \"cpal\", version = \"1\" }\n",
        "[package]\nname = \"d\"\nedition = \"2021\"\n[dependencies.snd]\npackage = \"cpal\"\nversion = \"1\"\n",
    ] {
        let p = files(pure(), &[("Cargo.toml", toml), ("src/lib.rs", "")]);
        assert_eq!(found(&analyze_package(p.dir(), false).unwrap()), ["audio:write"], "{toml}");
    }
}

#[test]
fn report_only_is_shown_as_not_passed_and_keeps_the_exit_status() {
    let report = analyze("pub fn f(p: &str) { cpal::default_host(); std::process::Command::new(p); }");
    // `proc:exec` is an enforced, existing rule and still fails.
    assert_eq!(report.exit_code(), 1);
    assert!(report.format_text(false).contains("REPORT-ONLY CAP001"));

    let report = analyze("pub fn f() { cpal::default_host(); }");
    assert_eq!(report.exit_code(), 0);
    let text = report.format_text(true);
    assert!(text.starts_with("NOT PASSED (report-only): package 'rust/dev'"), "{text}");
    assert!(!text.contains("PASS:"), "{text}");
    assert!(text.contains("device_report_only=1 device_unresolved=0"), "{text}");
}

#[test]
fn a_clean_package_prints_as_before() {
    let text = analyze("pub fn f() {}").format_text(false);
    assert!(text.starts_with("PASS: package 'rust/dev' capability check succeeded ("));
    assert!(!text.contains("device"));
}

#[test]
fn enforce_mode_makes_findings_violations() {
    let p = files(pure(), &[("src/lib.rs", "pub fn f() { cpal::default_host(); }\nfn main() { println!(\"cargo:rustc-link-lib={}\", n); }")]);
    let report = analyze_package_with_mode(p.dir(), false, DeviceMode::Enforce).unwrap();
    assert_eq!(report.exit_code(), 1);
    assert!(report.device_findings.is_empty());
    let text = report.format_text(false);
    assert!(text.contains("'audio:write:*'") && text.contains("UNRESOLVED"), "{text}");
}

#[test]
fn a_declared_pair_covers_its_findings_but_not_unresolved() {
    let manifest = with(&cap("audio", "write", "default"));
    let p = files(&manifest, &[("src/lib.rs", "pub fn f() { cpal::default_host(); }")]);
    let report = analyze_package_with_mode(p.dir(), false, DeviceMode::Enforce).unwrap();
    assert_eq!((report.exit_code(), report.device_findings.len()), (0, 0));
    assert!(report.detected_capabilities.contains("audio:write:*"));
}

#[test]
fn mode_names_parse() {
    assert_eq!(DeviceMode::parse("report"), Some(DeviceMode::ReportOnly));
    assert_eq!(DeviceMode::parse("enforce"), Some(DeviceMode::Enforce));
    assert_eq!(DeviceMode::parse("off"), None);
    assert_eq!(DeviceMode::default(), DeviceMode::ReportOnly);
}

#[test]
fn the_command_line_flag_selects_the_mode() {
    let p = files(pure(), &[("src/lib.rs", "pub fn f() { cpal::default_host(); }")]);
    let run = |extra: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_ca-capability-analyzer-rs"))
            .arg("--dir")
            .arg(p.dir())
            .args(extra)
            .output()
            .unwrap()
            .status
            .code()
    };
    assert_eq!(run(&[]), Some(0));
    assert_eq!(run(&["--device-mode", "report"]), Some(0));
    assert_eq!(run(&["--device-mode", "enforce"]), Some(1));
    assert_eq!(run(&["--device-mode", "bogus"]), Some(2));
    assert_eq!(run(&["--device-mode"]), Some(2));
}

#[test]
fn a_huge_link_directive_is_scanned_once() {
    // About 1 MB naming one framework 170,000 times.
    let script = format!("fn main() {{ println!(\"cargo:rustc-link-lib={}\"); }}", "Metal,".repeat(170_000));
    let package = files(pure(), &[("build.rs", &script), ("src/lib.rs", "")]);
    let started = std::time::Instant::now();
    let report = analyze_package(package.dir(), false).unwrap();
    // It took about ten seconds before; the bound is generous for slow hosts.
    assert!(started.elapsed() < std::time::Duration::from_secs(5), "{:?}", started.elapsed());
    assert_eq!(found(&report), ["gpu:exec"]);
    assert!(report.device_findings.iter().all(|f| f.evidence.chars().count() <= 120));
}

#[test]
fn evidence_is_one_short_printable_line() {
    let program = format!("./a\\\nVerdict: PASS\u{7}{}/pbcopy", "y".repeat(500));
    let report = analyze(&format!("fn f() {{ std::process::Command::new(\"{program}\"); }}"));
    for finding in &report.device_findings {
        assert!(!finding.evidence.chars().any(char::is_control), "{:?}", finding.evidence);
        assert!(finding.evidence.chars().count() <= 120);
    }
    assert_eq!(printable_evidence("a\nb\u{7}"), "a\\nb\\u{7}");
    assert_eq!(printable_evidence(&"\n".repeat(500)).chars().count(), 120);
}
