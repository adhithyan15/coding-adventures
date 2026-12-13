//! Hostile input to the whole-CPU receipt and its command line.
//!
//! The receipt is **regenerated**, never trusted: `check` re-solves every claim, re-checks every
//! certificate, re-runs every control and compares text. So a corrupted row, a wrong `mach=`, a
//! wrong `init=` or a refinement that cites an invariant that is not there cannot pass, whatever
//! the file says. These tests tamper the committed bytes in every way the task names and require
//! a refusal, and they run the command line (`gen-cpu`, `check-cpu`) the way the BUILD does.

use hw_proof::labels::forbidden_word_in;
use hw_proof::{compare, Code, Failure};
use ingot4_proofs::cli::{
    main_with, parse, run, run_cpu_built, run_cpu_with, run_with, Cmd, DEFAULT_RECEIPT,
};
use ingot4_proofs::cpu::{
    check_bytes, generate, inv_id, refine_id, reset_id, CpuSpecs, Cpus,
    DEFAULT_RECEIPT as CPU_RECEIPT,
};
use ingot4_proofs::{Blocks, Specs};
use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;

fn cpus() -> &'static (Cpus, CpuSpecs) {
    static C: OnceLock<(Cpus, CpuSpecs)> = OnceLock::new();
    C.get_or_init(|| {
        let c = Cpus::build().unwrap();
        let s = CpuSpecs::new(&c).unwrap();
        (c, s)
    })
}

/// What `gen` prints, generated once.
fn text() -> &'static str {
    static T: OnceLock<String> = OnceLock::new();
    T.get_or_init(|| generate(&cpus().0, &cpus().1).unwrap().text)
}

fn refused(tampered: &str) -> Failure {
    compare(tampered, text()).expect_err("a tampered receipt must be refused")
}

fn line_of(id: &str) -> usize {
    text()
        .lines()
        .position(|l| l.starts_with(&format!("claim {id} ")))
        .unwrap_or_else(|| panic!("no row {id}"))
}

/// The text with line `n` replaced by `f(line)`.
fn edit_line(n: usize, f: impl Fn(&str) -> String) -> String {
    let mut lines: Vec<String> = text().lines().map(str::to_string).collect();
    lines[n] = f(&lines[n]);
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// The text with the value of `key=` on line `n` changed to another value of the same shape.
fn edit_key(n: usize, key: &str) -> String {
    edit_line(n, |l| {
        let at = l.find(key).unwrap_or_else(|| panic!("no {key} in {l}")) + key.len();
        let digit = l.as_bytes()[at] as char;
        let flipped = if digit == '0' { '1' } else { '0' };
        format!("{}{}{}", &l[..at], flipped, &l[at + 1..])
    })
}

// ------------------------------------------------------------------------ the receipt --

#[test]
fn a_corrupted_refine_row_is_refused_whichever_field_is_touched() {
    for w in [8usize, 12] {
        let n = line_of(&refine_id(w));
        let line = text().lines().nth(n).unwrap().to_string();
        let tokens: Vec<&str> = line.split(' ').collect();
        assert!(tokens.len() > 40, "{}", tokens.len());
        // Every space-separated field, one at a time: its last character changed.
        for (i, tok) in tokens.iter().enumerate() {
            let edited = edit_line(n, |l| {
                let mut t: Vec<String> = l.split(' ').map(str::to_string).collect();
                let last = t[i].pop().unwrap();
                t[i].push(if last == 'x' { 'y' } else { 'x' });
                t.join(" ")
            });
            let f = refused(&edited);
            assert_eq!(f.code(), Some(Code::Hw09), "w{w} field {i} ({tok}): {f}");
        }
        // The line deleted, duplicated, truncated.
        let mut lines: Vec<&str> = text().lines().collect();
        let removed = lines.remove(n);
        assert_eq!(
            refused(&format!("{}\n", lines.join("\n"))).code(),
            Some(Code::Hw09)
        );
        lines.insert(n, removed);
        lines.insert(n, removed);
        assert_eq!(
            refused(&format!("{}\n", lines.join("\n"))).code(),
            Some(Code::Hw09)
        );
        assert_eq!(
            refused(&text()[..text().len() - 1]).code(),
            Some(Code::Hw09)
        );
    }
}

#[test]
fn a_wrong_mach_or_a_wrong_init_in_either_row_is_refused() {
    for w in [8usize, 12] {
        for id in [refine_id(w), reset_id(w)] {
            let n = line_of(&id);
            for key in ["mach=", "init=", "abs=", "boundary=", "inv=", "rst="] {
                let f = refused(&edit_key(n, key));
                assert_eq!(f.code(), Some(Code::Hw09), "{id} {key}: {f}");
            }
        }
        // The same digest changed in only one of the two rows: the pair no longer agrees.
        let a = edit_key(line_of(&refine_id(w)), "mach=");
        assert!(compare(&a, text()).is_err());
    }
}

#[test]
fn a_refine_row_that_cites_a_missing_invariant_is_refused() {
    for w in [8usize, 12] {
        let n = line_of(&refine_id(w));
        let inv = inv_id(w);
        // The `inv` field names another claim, and the `cites` list loses a row.
        let renamed = edit_line(n, |l| {
            l.replace(&format!(" inv {inv} "), " inv gate/ingot4/cpu-w8/inv/nope ")
        });
        assert_eq!(refused(&renamed).code(), Some(Code::Hw09));
        let uncited = edit_line(n, |l| l.replace(&format!("{inv}/base,"), ""));
        assert_eq!(refused(&uncited).code(), Some(Code::Hw09));
        let no_cites = edit_line(n, |l| {
            let at = l.find(" cites ").unwrap();
            format!("{} cites -", &l[..at])
        });
        assert_eq!(refused(&no_cites).code(), Some(Code::Hw09));
        // The invariant's own rows removed from the receipt: the text no longer matches.
        let without: String = text()
            .lines()
            .filter(|l| !l.starts_with(&format!("claim {inv}/")))
            .map(|l| format!("{l}\n"))
            .collect();
        assert_eq!(refused(&without).code(), Some(Code::Hw09));
    }
}

#[test]
fn rows_swapped_between_widths_or_reordered_are_refused() {
    let (a, b) = (line_of(&refine_id(8)), line_of(&refine_id(12)));
    let mut lines: Vec<&str> = text().lines().collect();
    lines.swap(a, b);
    assert_eq!(
        refused(&format!("{}\n", lines.join("\n"))).code(),
        Some(Code::Hw09)
    );
    // The header's budget is part of the receipt: a larger one is not this receipt.
    let wide = text().replace(
        "budget reduced conflicts 10000",
        "budget reduced conflicts 50000",
    );
    assert_eq!(refused(&wide).code(), Some(Code::Hw09));
    // No claim line may say more than `checked`.
    assert_eq!(forbidden_word_in(text()), None);
}

#[test]
fn check_regenerates_and_refuses_a_stale_or_non_utf8_receipt() {
    let (c, s) = cpus();
    check_bytes(c, s, text().as_bytes()).expect("the real bytes pass");
    let stale = text().replace(" verdict unsat ", " verdict sat ");
    assert_eq!(
        check_bytes(c, s, stale.as_bytes()).unwrap_err().code(),
        Some(Code::Hw09)
    );
    let bad = [0xFFu8, 0xFE, 0x00];
    let e = check_bytes(c, s, &bad).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw09), "{e}");
    assert!(e.to_string().contains("not UTF-8"));
}

// ----------------------------------------------------------------------- command line --

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ingot4-cpu-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn args(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

fn os(a: &[&str]) -> Vec<Option<String>> {
    a.iter().map(|s| Some(s.to_string())).collect()
}

#[test]
fn the_cpu_verbs_parse_with_their_own_default_receipt() {
    assert_eq!(
        parse(&args(&["gen-cpu"])),
        Some(Cmd::GenCpu(PathBuf::from(CPU_RECEIPT)))
    );
    assert_eq!(
        parse(&args(&["check-cpu"])),
        Some(Cmd::CheckCpu(PathBuf::from(CPU_RECEIPT)))
    );
    assert_eq!(
        parse(&args(&["check-cpu", "--receipt", "x.txt"])),
        Some(Cmd::CheckCpu(PathBuf::from("x.txt")))
    );
    // The block verbs keep theirs.
    assert_eq!(
        parse(&args(&["gen"])),
        Some(Cmd::Gen(PathBuf::from(DEFAULT_RECEIPT)))
    );
    assert_ne!(DEFAULT_RECEIPT, CPU_RECEIPT);
    for bad in [
        vec!["gen-cpu", "x"],
        vec!["check-cpu", "--receipt"],
        vec!["gen-cpu", "--other", "x"],
        vec!["check-cpu", "--receipt", "a", "b"],
        vec!["gen_cpu"],
    ] {
        assert_eq!(parse(&args(&bad)), None, "{bad:?}");
    }
}

#[test]
fn gen_cpu_then_check_cpu_round_trip_and_a_stale_file_is_a_finding() {
    let d = scratch("cli");
    let path = d.join("cpu.txt");
    let (c, s) = cpus();
    let (code, out, err) = run_cpu_with(&Cmd::GenCpu(path.clone()), c, s);
    assert_eq!((code, err.is_empty()), (0, true), "{err:?}");
    assert!(out.iter().any(|l| l.starts_with(&refine_id(8))), "{out:?}");
    assert!(out.last().unwrap().starts_with("wrote "));
    assert_eq!(fs::read_to_string(&path).unwrap(), text());
    let (code, out, _) = run_cpu_with(&Cmd::CheckCpu(path.clone()), c, s);
    assert_eq!(code, 0);
    assert!(out.last().unwrap().ends_with("is current"));
    // The same through `run`, which builds the netlists itself.
    assert_eq!(run(&Cmd::CheckCpu(path.clone())).0, 0);
    // A stale file is exit 1; a missing one, a bad path and a blocked directory are exit 2.
    fs::write(&path, "stale").unwrap();
    assert_eq!(run_cpu_with(&Cmd::CheckCpu(path.clone()), c, s).0, 1);
    assert_eq!(run_cpu_with(&Cmd::CheckCpu(d.join("missing")), c, s).0, 2);
    assert_eq!(
        run_cpu_with(&Cmd::CheckCpu(PathBuf::from("../x")), c, s).0,
        2
    );
    assert_eq!(run_cpu_with(&Cmd::GenCpu(PathBuf::from("../x")), c, s).0, 2);
    let blocker = d.join("blocker");
    fs::write(&blocker, "x").unwrap();
    assert_eq!(run_cpu_with(&Cmd::GenCpu(blocker.join("r.txt")), c, s).0, 2);
    // The wrong family of command is a usage error, not a panic.
    let (code, _, err) = run_cpu_with(&Cmd::Gen(path.clone()), c, s);
    assert_eq!(code, 2);
    assert!(err[0].contains("run_with"), "{err:?}");
    let blocks = Blocks::build().unwrap();
    let (code, _, err) = run_with(&Cmd::GenCpu(path.clone()), &blocks, &Specs::default());
    assert_eq!(code, 2);
    assert!(err[0].contains("run_cpu_with"), "{err:?}");
    // A specification that does not hold: `gen-cpu` finds it (exit 1) and writes nothing.
    let mut bad = CpuSpecs::new(c).unwrap();
    bad.w8.machine = bad.w8.machine.with_defect(ingot4_isa::Defect::CmaNoop);
    let target = d.join("never.txt");
    let (code, _, err) = run_cpu_with(&Cmd::GenCpu(target.clone()), c, &bad);
    assert_eq!(code, 1, "{err:?}");
    assert!(!target.exists());
    // ... and `check-cpu` of the good receipt against it is a finding too.
    assert_eq!(run_cpu_with(&Cmd::CheckCpu(path.clone()), c, &bad).0, 1);
    // The Ok arm of `run_cpu_built` is `run_cpu_with` (the file is stale at this point: exit 1).
    let (code, _, _) = run_cpu_built(
        &Cmd::CheckCpu(path.clone()),
        Ok((c.clone(), CpuSpecs::new(c).unwrap())),
    );
    assert_eq!(code, 1);
    // Netlists that failed to build are exit 2 with the reason.
    let (code, _, err) = run_cpu_built(&Cmd::CheckCpu(d.join("x")), Err("no netlist".into()));
    assert_eq!(code, 2);
    assert!(err[0].contains("cannot build the CPU netlists: no netlist"));
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn main_with_runs_check_cpu_and_prints_usage_for_the_new_verbs() {
    let d = scratch("main");
    let path = d.join("cpu.txt");
    fs::write(&path, text()).unwrap();
    let a = os(&["check-cpu", "--receipt", path.to_str().unwrap()]);
    let (mut out, mut err) = (Vec::new(), Vec::new());
    assert_eq!(main_with(&a, &mut out, &mut err), 0);
    assert!(String::from_utf8_lossy(&out).contains("is current") && err.is_empty());
    let (mut out, mut err) = (Vec::new(), Vec::new());
    assert_eq!(main_with(&os(&["check-cpu", "x"]), &mut out, &mut err), 2);
    let usage = String::from_utf8_lossy(&err).to_string();
    assert!(
        usage.starts_with("usage:") && usage.contains("check-cpu"),
        "{usage}"
    );
    fs::write(&path, "stale").unwrap();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    assert_eq!(main_with(&a, &mut out, &mut err), 1);
    assert!(out.is_empty() && String::from_utf8_lossy(&err).starts_with("HW09:"));
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn the_committed_cpu_receipt_is_the_one_check_cpu_reads() {
    // The BUILD runs `check-cpu` in the program directory against receipts/cpu.txt.
    let committed = fs::read_to_string(env!("CARGO_MANIFEST_DIR").to_string() + "/" + CPU_RECEIPT)
        .expect("the committed receipt exists");
    assert_eq!(committed, text());
}

/// A receipt path is attacker-controlled text (`--receipt`): a newline or an escape sequence in
/// it must not reach the report raw, where it could forge a report line or drive the terminal.
/// The success lines (`wrote ...`, `... is current`) escape it the way the error lines do.
#[test]
fn a_receipt_path_with_control_characters_is_escaped_in_the_report() {
    let d = scratch("ctl");
    let path = d.join("r\nconflicts 0 OK\x1b[2J.txt");
    let (c, s) = cpus();
    let raw = |out: &[String]| out.iter().any(|l| l.chars().any(char::is_control));
    let (code, out, err) = run_cpu_with(&Cmd::GenCpu(path.clone()), c, s);
    if cfg!(windows) {
        // Windows refuses control characters in a file name, so `gen-cpu` cannot write the
        // file. The refusal names the path too, and it must be escaped in the same way.
        assert_eq!((code, out.is_empty()), (2, true), "{out:?} {err:?}");
        assert!(
            !raw(&err),
            "a control character reached the report: {err:?}"
        );
        assert!(
            err.iter()
                .any(|l| l.contains("\\nconflicts 0 OK\\u{1b}[2J")),
            "{err:?}"
        );
        let _ = fs::remove_dir_all(&d);
        return;
    }
    assert_eq!((code, err.is_empty()), (0, true), "{err:?}");
    assert!(
        !raw(&out),
        "a control character reached the gen report: {out:?}"
    );
    assert!(out.last().unwrap().contains("\\n"), "{out:?}");
    let (code, out, _) = run_cpu_with(&Cmd::CheckCpu(path.clone()), c, s);
    assert_eq!(code, 0);
    assert!(
        !raw(&out),
        "a control character reached the check report: {out:?}"
    );
    let _ = fs::remove_dir_all(&d);
}
