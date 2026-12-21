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

/// An output path that cannot name a file is refused before the render, and leaves no
/// temporary file: an existing directory, a trailing separator, `..` and `.`.
#[test]
fn an_output_that_is_not_a_file_name_is_refused_before_any_render() {
    let dir = std::env::temp_dir().join(format!("ingotg1-render-dirout-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let d = dir.to_string_lossy().into_owned();
    let sep = std::path::MAIN_SEPARATOR;
    for target in [
        d.clone(),
        format!("{d}{sep}"),
        format!("{d}{sep}y.ppm{sep}"),
        "..".into(),
        ".".into(),
    ] {
        for flag in ["--out", "--vcd"] {
            let mut args: Vec<String> = ["--shader", "S1"].iter().map(|s| s.to_string()).collect();
            if flag == "--vcd" {
                args.extend([
                    "--out".to_string(),
                    dir.join("never.ppm").to_string_lossy().into_owned(),
                ]);
            }
            args.extend([flag.to_string(), target.clone()]);
            let mut out = Vec::new();
            let mut err = Vec::new();
            assert_eq!(run(&args, &mut out, &mut err), 2, "{flag} {target}");
            assert!(
                String::from_utf8_lossy(&err).contains("not a file name"),
                "{flag} {target}"
            );
        }
    }
    let leftovers: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
    assert!(
        leftovers.is_empty(),
        "no temporary file is left: {leftovers:?}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The binary reports a non-UTF-8 argument as a usage error (exit 2), not a panic.
#[cfg(unix)]
#[test]
fn the_binary_exits_two_on_a_non_utf8_argument() {
    use std::os::unix::ffi::OsStrExt;
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_ingotg1-render"))
        .arg("--out")
        .arg(std::ffi::OsStr::from_bytes(b"bad\xff.ppm"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("not valid UTF-8"));
}

/// `--out` and `--vcd` naming the same path is a usage error (exit 2), before any render.
#[test]
fn the_same_path_for_out_and_vcd_is_refused() {
    let args: Vec<String> = ["--shader", "S1", "--out", "x.ppm", "--vcd", "x.ppm"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let mut out = Vec::new();
    let mut err = Vec::new();
    assert_eq!(run(&args, &mut out, &mut err), 2);
    assert!(String::from_utf8_lossy(&err).contains("same path"));
    assert!(out.is_empty());
}

/// Two spellings of one file (`d/../d/x.ppm` and `d/x.ppm`) are caught at run time, before the
/// render, and nothing is written.
#[test]
fn two_spellings_of_one_output_file_are_refused() {
    let dir = std::env::temp_dir().join(format!("ingotg1-render-same-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let plain = dir.join("x.ppm");
    let dotted = dir.join("..").join(dir.file_name().unwrap()).join("x.ppm");
    let args: Vec<String> = [
        "--shader",
        "S1",
        "--out",
        &plain.to_string_lossy(),
        "--vcd",
        &dotted.to_string_lossy(),
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let mut out = Vec::new();
    let mut err = Vec::new();
    assert_eq!(run(&args, &mut out, &mut err), 2);
    assert!(String::from_utf8_lossy(&err).contains("same file"));
    assert!(!plain.exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A write replaces an existing file (overwriting is normal use), leaves no temporary file, and
/// does not follow a symlink planted at the final path: the symlink's target is untouched and the
/// path becomes a regular file.
#[cfg(unix)]
#[test]
fn a_write_replaces_a_symlink_instead_of_following_it() {
    use ingotg1_render::cli::write_output;
    let dir = std::env::temp_dir().join(format!("ingotg1-render-link-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let victim = dir.join("victim.txt");
    std::fs::write(&victim, b"precious").unwrap();
    let target = dir.join("frame.ppm");
    std::os::unix::fs::symlink(&victim, &target).unwrap();

    write_output(&target, b"new bytes").unwrap();
    assert_eq!(std::fs::read(&victim).unwrap(), b"precious", "not followed");
    assert!(!std::fs::symlink_metadata(&target)
        .unwrap()
        .file_type()
        .is_symlink());
    assert_eq!(std::fs::read(&target).unwrap(), b"new bytes");

    // Overwriting a plain file works, and no temporary file is left in the directory.
    write_output(&target, b"third").unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"third");
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["frame.ppm", "victim.txt"]);

    // A squatter at the first temporary name (a planted symlink) is skipped, not followed.
    std::os::unix::fs::symlink(&victim, dir.join(".frame.ppm.tmp0")).unwrap();
    write_output(&target, b"fourth").unwrap();
    assert_eq!(std::fs::read(&victim).unwrap(), b"precious");
    assert_eq!(std::fs::read(&target).unwrap(), b"fourth");
    std::fs::remove_dir_all(&dir).unwrap();
}
