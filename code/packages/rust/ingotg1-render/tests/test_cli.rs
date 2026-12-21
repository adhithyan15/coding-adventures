//! The command line's file handling, in the debug profile. Nothing here renders a frame: a
//! missing output directory is refused before the 420,000-clock render starts.

use ingotg1_render::cli::run;

/// An output path whose directory does not exist is refused with exit code 2 and the path in
/// the message, and no file is created.
#[test]
fn an_unwritable_output_is_a_reported_error_before_any_render() {
    let dir = std::env::temp_dir().join(format!("ingotg1-render-missing-{}", std::process::id()));
    let target = dir.join("no-such-subdir").join("x.ppm");
    let args: Vec<String> = ["--shader", "S1", "--out"]
        .iter()
        .map(|s| s.to_string())
        .chain([target.to_string_lossy().into_owned()])
        .collect();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = run(&args, &mut out, &mut err);
    assert_eq!(code, 2);
    assert!(String::from_utf8_lossy(&err).contains("cannot write"));
    assert!(!target.exists());
    assert!(out.is_empty(), "nothing is reported as written");
}

/// A VCD path in a missing directory is refused the same way, before the render.
#[test]
fn a_missing_vcd_directory_is_refused_before_any_render() {
    let target = std::env::temp_dir()
        .join(format!("ingotg1-render-missing-vcd-{}", std::process::id()))
        .join("no-such-subdir")
        .join("x.vcd");
    let args: Vec<String> = [
        "--shader",
        "S1",
        "--out",
        "ingotg1-render-never-written.ppm",
        "--vcd",
    ]
    .iter()
    .map(|s| s.to_string())
    .chain([target.to_string_lossy().into_owned()])
    .collect();
    let mut out = Vec::new();
    let mut err = Vec::new();
    assert_eq!(run(&args, &mut out, &mut err), 2);
    assert!(String::from_utf8_lossy(&err).contains("cannot write"));
}

/// The binary itself: `--help` prints the usage on standard output and exits 0.
#[test]
fn the_binary_prints_usage_and_exits_zero_for_help() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_ingotg1-render"))
        .arg("--help")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&out.stdout).contains("usage:"));
}

/// The binary refuses an unknown option with exit code 2 and the reason on standard error.
#[test]
fn the_binary_exits_two_on_a_usage_error() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_ingotg1-render"))
        .arg("--bogus")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("unknown argument"));
}
