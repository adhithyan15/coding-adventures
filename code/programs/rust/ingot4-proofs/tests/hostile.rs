//! Tampered and hostile receipts, the file layer, and the command line.

use hw_proof::Code;
use ingot4_proofs::cli::{
    main_with, parse, read_receipt, report, run, run_with, temp_name, validate_path, write_receipt,
    Cmd, DEFAULT_RECEIPT, MAX_RECEIPT, TEMP_ATTEMPTS,
};
use ingot4_proofs::{check_bytes, compare_receipt, generate, Blocks, Specs};
use std::fs;
use std::path::PathBuf;

const COMMITTED: &str = include_str!("../receipts/blocks.txt");

fn blocks() -> Blocks {
    Blocks::build().expect("the blocks build")
}

/// The receipt the program regenerates, **once** for the whole test binary: regenerating means
/// re-solving and re-checking every certificate (about 0.8 s in release, several seconds in debug),
/// so the tamper cases below compare against this text instead of regenerating each time.
/// `committed_receipt_is_the_generated_one` and the end-to-end `check_bytes` cases keep the
/// regeneration path itself under test.
fn generated() -> &'static str {
    static G: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    G.get_or_init(|| {
        generate(&blocks(), &Specs::default())
            .expect("the claims pass")
            .text
    })
}

fn refused(bytes: &[u8]) -> hw_proof::Failure {
    compare_receipt(generated(), bytes).expect_err("a bad receipt is refused")
}

#[test]
fn the_committed_receipt_is_the_generated_one_and_check_bytes_regenerates() {
    assert_eq!(generated(), COMMITTED);
    compare_receipt(generated(), COMMITTED.as_bytes()).unwrap();
    // End to end through `check_bytes` (which regenerates): current, one stale byte, one
    // non-UTF-8 byte (refused without regenerating).
    let (b, s) = (blocks(), Specs::default());
    check_bytes(&b, &s, COMMITTED.as_bytes()).unwrap();
    let mut t = COMMITTED.as_bytes().to_vec();
    t[40] = if t[40] == b'x' { b'y' } else { b'x' };
    let e = check_bytes(&b, &s, &t).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw09));
    assert!(e.to_string().contains("stale"), "{e}");
    t[40] = 0xFF;
    let e = check_bytes(&b, &s, &t).unwrap_err();
    assert!(e.to_string().contains("UTF-8"), "{e}");
}

#[test]
fn a_difference_message_masks_a_forbidden_word_and_marks_an_overlong_line() {
    let e = refused(
        COMMITTED
            .replacen("hw-proof 1", &format!("all {}ified ok", "ver"), 1)
            .as_bytes(),
    );
    // The engine's echo overwrites the forbidden word with `*`: it never reaches the message.
    let m = e.to_string();
    assert!(
        !m.to_ascii_lowercase().contains(&format!("{}ified", "ver")),
        "{m}"
    );
    assert!(m.contains("********"), "{m}");
    let long = format!("{}{}", "z".repeat(300), COMMITTED);
    let e = refused(long.as_bytes()).to_string();
    assert!(e.contains("..."), "{e}");
    let e = refused(COMMITTED.replacen("chip", "ch\u{e9}ip", 1).as_bytes()).to_string();
    assert!(e.is_ascii() && e.contains('?'), "{e}");
}

/// A fresh empty directory for one test: an unpredictable name, created with `create_dir`, so
/// it fails if the name exists (nothing planted beforehand is ever reused).
fn scratch(name: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let d = std::env::temp_dir().join(format!(
        "ingot4-proofs-{}-{nanos}-{}-{name}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&d).expect("a fresh scratch directory (the name must not exist)");
    d
}

fn args(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

// ------------------------------------------------------ tampered receipts --

#[test]
fn a_tampered_receipt_fails_with_hw09_naming_the_line() {
    let bytes = COMMITTED.as_bytes();
    let mut tried = 0;
    // One byte flipped at every 100th position. Each case is a comparison against the receipt
    // generated once (`generated`), so every case is cheap and none is sampled down per profile.
    for pos in (0..bytes.len()).step_by(100) {
        let mut t = bytes.to_vec();
        t[pos] = if t[pos] == b'x' { b'y' } else { b'x' };
        let e = refused(&t);
        assert_eq!(e.code(), Some(Code::Hw09), "byte {pos}: {e}");
        assert!(e.to_string().contains("stale"), "{e}");
        tried += 1;
    }
    assert!(tried >= 100, "{tried} positions tried");
    // One digit of one digest, in every row.
    for row in COMMITTED.lines().filter(|l| l.starts_with("claim ")) {
        let at = row.find("cnf ").or_else(|| row.find("spec ")).unwrap() + 6;
        let mut forged = row.to_string();
        forged.replace_range(at..at + 1, if &row[at..at + 1] == "0" { "1" } else { "0" });
        let e = refused(COMMITTED.replace(row, &forged).as_bytes());
        assert_eq!(e.code(), Some(Code::Hw09));
    }
}

#[test]
fn edited_verdicts_and_controls_are_stale_not_trusted() {
    // `check` regenerates; it never reads a status from the file.
    for t in [
        COMMITTED.replacen("verdict unsat", "verdict enumerated-equal", 1),
        COMMITTED.replacen("control sat", "control killed", 1),
        COMMITTED.replacen("conj-controls 2/2", "conj-controls 1/2", 1),
        COMMITTED.replacen("domain full", "domain restricted:x", 1),
        COMMITTED.replacen("collapsed no", "collapsed constant-fold", 1),
    ] {
        assert_ne!(t, COMMITTED);
        assert_eq!(refused(t.as_bytes()).code(), Some(Code::Hw09));
    }
}

// ------------------------------------------------------- hostile inputs --

#[test]
fn malformed_receipts_are_refused_cleanly() {
    let long_line = "x".repeat(200_000);
    let mut non_utf8 = COMMITTED.as_bytes().to_vec();
    non_utf8[10] = 0xFF;
    let mut cases: Vec<(&str, Vec<u8>)> = vec![
        ("empty", vec![]),
        ("a single newline", b"\n".to_vec()),
        (
            "truncated by one byte",
            COMMITTED.as_bytes()[..COMMITTED.len() - 1].to_vec(),
        ),
        (
            "truncated in half",
            COMMITTED.as_bytes()[..COMMITTED.len() / 2].to_vec(),
        ),
        (
            "header only",
            COMMITTED
                .lines()
                .take(4)
                .collect::<Vec<_>>()
                .join("\n")
                .into_bytes(),
        ),
        ("one extra byte", [COMMITTED.as_bytes(), b" "].concat()),
        (
            "extra row",
            format!("{COMMITTED}claim extra\n").into_bytes(),
        ),
        (
            "a second copy",
            format!("{COMMITTED}{COMMITTED}").into_bytes(),
        ),
        (
            "CRLF line ends",
            COMMITTED.replace('\n', "\r\n").into_bytes(),
        ),
        ("non-UTF-8", non_utf8),
        ("a lone continuation byte", vec![0x80]),
        ("NUL bytes", vec![0; 4096]),
        ("a huge line", long_line.clone().into_bytes()),
        (
            "a huge line in place of the end",
            format!("{}{long_line}\n", &COMMITTED[..COMMITTED.len() - 4]).into_bytes(),
        ),
        (
            "a huge row",
            COMMITTED
                .replacen("claim ", &format!("claim {long_line}"), 1)
                .into_bytes(),
        ),
        (
            "control characters",
            COMMITTED
                .replacen("claim ", "claim \u{1}\u{7f}", 1)
                .into_bytes(),
        ),
    ];
    // Every prefix of the first lines, to the byte (cheap: the regeneration is the cost, so a few).
    for n in [1, 2, 3, 5, 17, 100] {
        cases.push(("a short prefix", COMMITTED.as_bytes()[..n].to_vec()));
    }
    for (what, bytes) in cases {
        let e = refused(&bytes);
        assert_eq!(e.code(), Some(Code::Hw09), "{what}: {e}");
        let msg = e.to_string();
        // A message stays one short line of printable text, whatever the input was.
        assert!(
            msg.len() < 1000 && !msg.contains('\n') && msg.is_ascii(),
            "{what}: {msg:?}"
        );
    }
    assert!(refused(&[0xFF, 0xFE]).to_string().contains("UTF-8"));
}

// ------------------------------------------------------------ file layer --

#[test]
fn the_file_layer_refuses_what_it_should_and_reads_what_it_should() {
    let d = scratch("files");
    // Path rules.
    assert!(validate_path(&PathBuf::from("receipts/blocks.txt")).is_ok());
    assert!(validate_path(&PathBuf::from("")).is_err());
    assert!(validate_path(&PathBuf::from("../x")).is_err());
    assert!(validate_path(&PathBuf::from("a/../b")).is_err());
    assert!(validate_path(&PathBuf::from("a".repeat(5000))).is_err());
    assert!(validate_path(&PathBuf::from("a\0b")).is_err());
    // A missing file, a directory.
    assert!(read_receipt(&d.join("missing")).is_err());
    assert!(read_receipt(&d).unwrap_err().contains("regular file"));
    assert!(read_receipt(&PathBuf::from("../x")).is_err());
    // An oversized file is refused before it is read; one at the cap is read.
    let big = d.join("big");
    fs::write(&big, vec![b'a'; MAX_RECEIPT as usize + 1]).unwrap();
    assert!(read_receipt(&big).unwrap_err().contains("larger"));
    let cap = d.join("cap");
    fs::write(&cap, vec![b'a'; MAX_RECEIPT as usize]).unwrap();
    assert_eq!(read_receipt(&cap).unwrap().len() as u64, MAX_RECEIPT);
    // A symlink is not followed.
    #[cfg(unix)]
    {
        let link = d.join("link");
        std::os::unix::fs::symlink(&cap, &link).unwrap();
        assert!(read_receipt(&link).unwrap_err().contains("regular file"));
    }
    // Writing: creates the directory, replaces the file, leaves no temporary behind.
    let out = d.join("new/dir/r.txt");
    write_receipt(&out, "one\n").unwrap();
    write_receipt(&out, "two\n").unwrap();
    assert_eq!(fs::read_to_string(&out).unwrap(), "two\n");
    assert_eq!(fs::read_dir(out.parent().unwrap()).unwrap().count(), 1);
    // A parent that is a file, and a target that is a directory.
    assert!(write_receipt(&out.join("under-a-file"), "x").is_err());
    let target_dir = d.join("target");
    fs::create_dir_all(target_dir.join("inner")).unwrap();
    assert!(write_receipt(&target_dir, "x").is_err());
    assert_eq!(
        fs::read_dir(&d)
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .contains("tmp-")
            })
            .count(),
        0,
        "no temporary file is left behind"
    );
    assert!(write_receipt(&PathBuf::from("../x"), "x").is_err());
    // Temporary names already taken (a stale file from a killed run with this pid) are skipped,
    // never overwritten or removed; when every name is taken the error names the target.
    let taken = d.join("taken.txt");
    for attempt in 0..TEMP_ATTEMPTS - 1 {
        fs::write(temp_name(&taken, attempt), "mine").unwrap();
    }
    write_receipt(&taken, "x").unwrap();
    assert_eq!(fs::read_to_string(&taken).unwrap(), "x");
    for attempt in 0..TEMP_ATTEMPTS - 1 {
        assert_eq!(
            fs::read_to_string(temp_name(&taken, attempt)).unwrap(),
            "mine"
        );
    }
    fs::write(temp_name(&taken, TEMP_ATTEMPTS - 1), "mine").unwrap();
    let e = write_receipt(&taken, "y").unwrap_err();
    assert!(
        e.contains("taken.txt") && e.contains("names are taken"),
        "{e}"
    );
    assert_eq!(fs::read_to_string(&taken).unwrap(), "x");
    // A file name too long for the temporary name (the target itself fits): not "taken", an error.
    let long_target = d.join("t".repeat(250));
    let e = write_receipt(&long_target, "x").unwrap_err();
    assert!(e.contains("cannot create the temporary file"), "{e}");
    // Errors name the path, escaped and short.
    let e = read_receipt(&d.join("odd\nname")).unwrap_err();
    assert!(e.contains("odd\\nname") && !e.contains('\n'), "{e}");
    let long = d.join("n".repeat(200));
    assert!(read_receipt(&long).unwrap_err().len() < 400);
    let _ = fs::remove_dir_all(&d);
}

// ---------------------------------------------------------- command line --

#[test]
fn the_command_line_parses() {
    let default = PathBuf::from(DEFAULT_RECEIPT);
    assert_eq!(parse(&args(&["gen"])), Some(Cmd::Gen(default.clone())));
    assert_eq!(parse(&args(&["check"])), Some(Cmd::Check(default)));
    assert_eq!(
        parse(&args(&["check", "--receipt", "x.txt"])),
        Some(Cmd::Check(PathBuf::from("x.txt")))
    );
    for bad in [
        vec![],
        vec!["verify"],
        vec!["gen", "x"],
        vec!["gen", "--receipt"],
        vec!["gen", "--other", "x"],
        vec!["gen", "--receipt", "a", "b"],
    ] {
        assert_eq!(parse(&args(&bad)), None, "{bad:?}");
    }
}

/// The success lines escape the receipt path as the error lines do. On Unix the
/// name carries a newline, an ESC sequence and a bidi override; Windows forbids
/// control characters in file names, so there it carries a bidi override and a
/// zero-width space (both invisible, both escaped by `escape_debug`).
#[test]
fn the_success_lines_escape_the_receipt_path() {
    let d = scratch("cli-odd");
    // (file name, characters that must not reach stdout raw, the escaped form).
    let mut cases: Vec<(&str, &[char], &str)> = vec![(
        "odd\u{202e}name\u{200b}.txt",
        &['\u{202e}', '\u{200b}'],
        "odd\\u{202e}name\\u{200b}",
    )];
    if !cfg!(windows) {
        cases.push((
            "odd\nname\u{1b}[31m\u{202e}.txt",
            &['\n', '\u{1b}', '\u{202e}'],
            "odd\\nname\\u{1b}[31m\\u{202e}",
        ));
    }
    for (name, raw, escaped) in cases {
        let path = d.join(name);
        let (code, out, err) = run(&Cmd::Gen(path.clone()));
        assert_eq!((code, err.len()), (0, 0), "{err:?}");
        let (code2, out2, _) = run(&Cmd::Check(path.clone()));
        assert_eq!(code2, 0);
        for line in [out.last().unwrap(), out2.last().unwrap()] {
            assert!(line.contains(escaped), "{line:?}");
            assert!(!line.contains(raw), "{line:?}");
        }
    }
}

#[test]
fn gen_then_check_through_the_command_line_layer() {
    let d = scratch("cli");
    let path = d.join("blocks.txt");
    let (code, out, err) = run(&Cmd::Gen(path.clone()));
    assert_eq!((code, err.len()), (0, 0), "{err:?}");
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        COMMITTED,
        "gen writes the committed text"
    );
    assert!(out
        .iter()
        .any(|l| l.starts_with("gate/ingot4/alu/miter rung checked")));
    assert!(out
        .iter()
        .any(|l| l.starts_with("gate/ingot4/alu/exhaustive rung exhaustive domain full")));
    assert!(out.last().unwrap().starts_with("wrote "));
    let (code, out, _) = run(&Cmd::Check(path.clone()));
    assert_eq!(code, 0);
    assert!(out.last().unwrap().ends_with("is current"));
    // A stale receipt: exit 1 and the finding on stderr.
    fs::write(&path, COMMITTED.replacen("vars 397", "vars 398", 1)).unwrap();
    let (code, out, err) = run(&Cmd::Check(path.clone()));
    assert_eq!((code, out.len()), (1, 0));
    assert!(err[0].starts_with("HW09:"), "{err:?}");
    // A non-UTF-8 file, a missing file, a path with `..`: exit 2 or 1, never a panic.
    fs::write(&path, [0xFF, 0xFE, 0x00]).unwrap();
    assert_eq!(run(&Cmd::Check(path.clone())).0, 1);
    assert_eq!(run(&Cmd::Check(d.join("missing"))).0, 2);
    assert_eq!(run(&Cmd::Check(PathBuf::from("../x"))).0, 2);
    assert_eq!(run(&Cmd::Gen(PathBuf::from("../x"))).0, 2);
    // gen cannot write: exit 2.
    let blocker = d.join("file");
    fs::write(&blocker, "x").unwrap();
    assert_eq!(run(&Cmd::Gen(blocker.join("r.txt"))).0, 2);
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn a_sabotaged_block_is_exit_1_and_writes_nothing() {
    let d = scratch("sabotage");
    let path = d.join("blocks.txt");
    let mut b = blocks();
    let m = hw_proof::mutate::catalogue(&b.decoder, 256)[0].clone();
    b.decoder = hw_proof::mutate::apply(&b.decoder, &m).unwrap();
    let (code, out, err) = run_with(&Cmd::Gen(path.clone()), &b, &Specs::default());
    assert_eq!((code, out.len()), (1, 0));
    assert!(
        err[0].starts_with("HW03:") && err[0].contains("gate/ingot4/decoder"),
        "{err:?}"
    );
    assert!(!path.exists(), "no partial receipt");
    fs::write(&path, COMMITTED).unwrap();
    let (code, _, err) = run_with(&Cmd::Check(path), &b, &Specs::default());
    assert_eq!(code, 1);
    assert!(err[0].starts_with("HW03:"));
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn the_report_names_every_row_and_the_uncommitted_evidence() {
    let g = generate(&blocks(), &Specs::default()).unwrap();
    let lines = report(&g);
    assert_eq!(
        lines.len(),
        61,
        "36 rows (18 of the first eleven claims, 8 resets, 6 invariant rows, 4 rows under the invariant) and an evidence line per claim (25)"
    );
    assert!(lines[2].trim_start().starts_with("conflicts "));
    assert!(lines[2].contains("certificate ") && lines[2].contains("control M-"));
}

#[test]
fn the_binary_checks_the_committed_receipt_and_prints_usage() {
    let exe = env!("CARGO_BIN_EXE_ingot4-proofs");
    let dir = env!("CARGO_MANIFEST_DIR");
    let ok = std::process::Command::new(exe)
        .arg("check")
        .current_dir(dir)
        .output()
        .expect("runs");
    assert_eq!(
        ok.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    assert!(String::from_utf8_lossy(&ok.stdout).contains("is current"));
    let bad = std::process::Command::new(exe).output().expect("runs");
    assert_eq!(bad.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&bad.stderr).starts_with("usage:"));
    let stale = std::process::Command::new(exe)
        .args(["check", "--receipt", "README.md"])
        .current_dir(dir)
        .output()
        .expect("runs");
    assert_eq!(stale.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&stale.stderr).starts_with("HW09:"));
}

fn os(v: &[&str]) -> Vec<Option<String>> {
    v.iter().map(|s| Some(s.to_string())).collect()
}

/// A writer that always fails.
struct Broken;

impl std::io::Write for Broken {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("closed"))
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Err(std::io::Error::other("closed"))
    }
}

#[test]
fn main_with_handles_bad_arguments_and_broken_pipes_without_panicking() {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    assert_eq!(main_with(&os(&["verify"]), &mut out, &mut err), 2);
    assert!(String::from_utf8_lossy(&err).starts_with("usage:"));
    // An argument that is not UTF-8 arrives as `None`: a usage error, not a panic.
    let bad = vec![
        Some("check".to_string()),
        Some("--receipt".to_string()),
        None,
    ];
    let (mut out, mut err) = (Vec::new(), Vec::new());
    assert_eq!(main_with(&bad, &mut out, &mut err), 2);
    assert!(out.is_empty() && String::from_utf8_lossy(&err).starts_with("usage:"));
    // A failed write to standard output is exit 2 (also when the error stream fails too).
    let d = scratch("broken");
    let path = d.join("r.txt");
    fs::write(&path, COMMITTED).unwrap();
    let a = os(&["check", "--receipt", path.to_str().unwrap()]);
    let mut err = Vec::new();
    assert_eq!(main_with(&a, &mut Broken, &mut err), 2);
    assert!(String::from_utf8_lossy(&err).contains("standard output"));
    assert_eq!(main_with(&a, &mut Broken, &mut Broken), 2);
    // A good run through the same entry point.
    let (mut out, mut err) = (Vec::new(), Vec::new());
    assert_eq!(main_with(&a, &mut out, &mut err), 0);
    assert!(String::from_utf8_lossy(&out).contains("is current") && err.is_empty());
    // A flush that fails after every line was written is also exit 2.
    struct FlushFails;
    impl std::io::Write for FlushFails {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Err(std::io::Error::other("closed"))
        }
    }
    assert_eq!(main_with(&a, &mut FlushFails, &mut Vec::new()), 2);
    // A finding keeps exit 1 and writes nothing to standard output.
    fs::write(&path, "stale").unwrap();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    assert_eq!(main_with(&a, &mut out, &mut err), 1);
    assert!(out.is_empty() && String::from_utf8_lossy(&err).starts_with("HW09:"));
    let _ = fs::remove_dir_all(&d);
}

#[cfg(unix)]
#[test]
fn the_binary_survives_a_full_disk_and_a_non_utf8_argument_and_a_bare_file_name() {
    use std::os::unix::ffi::OsStringExt;
    let exe = env!("CARGO_BIN_EXE_ingot4-proofs");
    let dir = env!("CARGO_MANIFEST_DIR");
    // stdout to /dev/full: every write fails with ENOSPC.
    if let Ok(full) = fs::OpenOptions::new().write(true).open("/dev/full") {
        let o = std::process::Command::new(exe)
            .arg("check")
            .current_dir(dir)
            .stdout(full)
            .output()
            .expect("runs");
        assert_eq!(
            o.status.code(),
            Some(2),
            "{}",
            String::from_utf8_lossy(&o.stderr)
        );
    }
    let o = std::process::Command::new(exe)
        .arg(std::ffi::OsString::from_vec(vec![0xFF]))
        .output()
        .expect("runs");
    assert_eq!(o.status.code(), Some(2));
    // gen with a bare file name (no directory part) in a scratch working directory.
    let d = scratch("bare");
    let o = std::process::Command::new(exe)
        .args(["gen", "--receipt", "r.txt"])
        .current_dir(&d)
        .output()
        .expect("runs");
    assert_eq!(
        o.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert_eq!(fs::read_to_string(d.join("r.txt")).unwrap(), COMMITTED);
    let _ = fs::remove_dir_all(&d);
}
