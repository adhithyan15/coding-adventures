//! End-to-end tests of `gen`, `record` and `check` without any external tool: ABC's logs are
//! written by the test from the committed receipt, in the shape ABC prints.

use bit_blaster::aig::{Aig, Edge};
use ingot4_abc_votes::aiger::{export, export_checked, parse, verify};
use ingot4_abc_votes::cli::{check, check_text, default_receipt, gen, run};
use ingot4_abc_votes::plan::{
    accept_model, control_of, decide_within, find_control, miter_votes, Kind, Ours,
};
use ingot4_abc_votes::receipt::{self, Abc};
use std::fs;
use std::path::PathBuf;

const COMMITTED: &str = include_str!("../receipts/abc-votes.txt");

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn err_of<T: std::fmt::Debug>(r: Result<T, ingot4_abc_votes::Failed>) -> String {
    r.unwrap_err().0
}

// ---------------------------------------------------------------- the committed receipt

#[test]
fn the_committed_receipt_is_current_and_every_vote_agrees() {
    let lines = check(&default_receipt()).unwrap_or_else(|e| panic!("{e}"));
    assert!(lines[0].starts_with("56 votes agree"), "{lines:?}");
    let (tool, rows) = receipt::parse(COMMITTED).unwrap();
    assert!(tool.starts_with("UC Berkeley, ABC "));
    assert_eq!(rows.len(), 56);
    assert!(receipt::disagreements(&rows).is_empty());
    // 28 obligations, each a miter (unsat) and a control (sat), all three verdicts alike.
    for r in &rows {
        let want = if r.kind == Kind::Miter {
            Abc::Unsat
        } else {
            Abc::Sat
        };
        assert_eq!((r.abc.iprove, r.abc.dsat), (want, want), "{}", r.id);
        assert_eq!(
            r.ours,
            if want == Abc::Sat {
                Ours::Sat
            } else {
                Ours::Unsat
            }
        );
    }
    assert_eq!(receipt::render(&tool, &rows), COMMITTED);
}

#[test]
fn a_flipped_abc_verdict_is_a_disagreement_and_fails_check() {
    // Flip ABC's iprove on the first miter row, then dsat on the second row (a control).
    let flipped = COMMITTED.replacen("ours unsat iprove unsat", "ours unsat iprove sat", 1);
    let e = err_of(check_text(&flipped));
    assert!(
        e.contains("DISAGREEMENT") && e.contains("iprove says sat"),
        "{e}"
    );
    let flipped = COMMITTED.replacen("iprove sat dsat sat", "iprove sat dsat unsat", 1);
    let e = err_of(check_text(&flipped));
    assert!(
        e.contains("DISAGREEMENT") && e.contains("dsat says unsat"),
        "{e}"
    );
    // Our own verdict wrong for the kind: a miter that is satisfiable is no vote.
    let e = err_of(check_text(&COMMITTED.replacen(
        "ours unsat iprove unsat dsat unsat",
        "ours sat iprove sat dsat sat",
        1,
    )));
    assert!(e.contains("must be unsat"), "{e}");
}

#[test]
fn a_stale_or_damaged_receipt_fails_check() {
    // One digit of an AIGER hash, of a CNF hash, a count.
    let line = COMMITTED.lines().nth(3).unwrap();
    for (from, to) in [
        ("aiger 6", "aiger 7"),
        ("inputs 13", "inputs 14"),
        ("ands 384", "ands 385"),
    ] {
        let damaged = COMMITTED.replacen(line, &line.replacen(from, to, 1), 1);
        let e = err_of(check_text(&damaged));
        assert!(e.contains("not the one ABC voted on"), "{from}: {e}");
    }
    let damaged = COMMITTED.replacen("cnf 6", "cnf 7", 1);
    let e = err_of(check_text(&damaged));
    assert!(
        e.contains("not the one the block receipt was solved on"),
        "{e}"
    );
    // Rows removed, reordered, added, trailing bytes, a changed tool line.
    let lines: Vec<&str> = COMMITTED.lines().collect();
    let mut cut = lines.clone();
    cut.drain(5..7);
    let cut = format!("{}\n", cut.join("\n")).replacen("rows 56", "rows 54", 1);
    assert!(check_text(&cut).is_err());
    let mut swapped = lines.clone();
    swapped.swap(3, 4);
    assert!(check_text(&(swapped.join("\n") + "\n")).is_err());
    assert!(check_text(&format!("{COMMITTED}extra\n")).is_err());
    let more = COMMITTED.replacen("rows 56", "rows 57", 1);
    assert!(check_text(&more).is_err());
    // A tool line that changes is byte-checked (the text is regenerated from the receipt's
    // own tool line, so this must pass: the byte check is on everything else).
    let retool = COMMITTED.replacen("ABC 1.01", "ABC 1.02", 1);
    assert!(check_text(&retool).is_ok());
    // A trailing space is not what `render` writes.
    let spaced = COMMITTED.replacen("dsat unsat\n", "dsat unsat \n", 1);
    assert!(check_text(&spaced).is_err());
    // A control whose mutant no longer exists.
    let gone = COMMITTED.replacen("control c0/kind-or4", "control c999999/kind-or4", 1);
    assert!(err_of(check_text(&gone)).contains("first sabotage"));
    // A miter row not followed by a control row.
    let first_control = lines.iter().position(|l| l.contains(" control ")).unwrap();
    let mut no_control = lines.clone();
    no_control.remove(first_control);
    let no_control = format!("{}\n", no_control.join("\n")).replacen("rows 56", "rows 55", 1);
    assert!(err_of(check_text(&no_control)).contains("no control row"));
}

#[test]
fn the_receipt_reader_is_strict() {
    for bad in [
        "",
        "wrong\n",
        "ingot4-abc-votes 1\n",
        "ingot4-abc-votes 1\nwrong\n",
        "ingot4-abc-votes 1\ntool x\n",
        "ingot4-abc-votes 1\ntool x\nrows x\n",
        "ingot4-abc-votes 1\ntool x\nrows 99999\n",
        "ingot4-abc-votes 1\ntool x\nrows 1\n",
        "ingot4-abc-votes 1\ntool x\nrows 0\n",
        "ingot4-abc-votes 1\ntool x\nrows 0\nend\nmore\n",
        "ingot4-abc-votes 1\ntool x\nrows 1\nrow a miter\nend\n",
        "ingot4-abc-votes 1\ntool x\nrows 1\nnonsense\nend\n",
    ] {
        assert!(receipt::parse(bad).is_err(), "{bad:?}");
    }
    let row = COMMITTED.lines().nth(3).unwrap();
    let with =
        |r: String| format!("ingot4-abc-votes 1\ntool UC Berkeley, ABC 1\nrows 1\n{r}\nend\n");
    assert!(receipt::parse(&with(row.to_string())).is_ok());
    for damaged in [
        row.replacen("aiger", "aigr", 1),
        row.replacen("66d86b22", "66D86B22", 1),
        row.replacen("inputs 13", "inputs x", 1),
        row.replacen("ours unsat", "ours maybe", 1),
        row.replacen("iprove unsat", "iprove maybe", 1),
        row.replace(" dsat unsat", ""),
    ] {
        assert!(receipt::parse(&with(damaged.clone())).is_err(), "{damaged}");
    }
    // A control row names its mutant.
    let control = COMMITTED.lines().nth(4).unwrap();
    assert!(receipt::parse(&with(control.to_string())).is_ok());
    assert!(receipt::parse(&with(control.replacen(" c0/kind-or4", "", 1))).is_err());
}

#[test]
fn abc_logs_and_banners_are_read_strictly() {
    assert_eq!(
        receipt::parse_log("junk\nUNSATISFIABLE  Time =  0.01 sec\n"),
        Ok(Abc::Unsat)
    );
    assert_eq!(
        receipt::parse_log("SATISFIABLE (output = 0) Time = 0.01 sec\n"),
        Ok(Abc::Sat)
    );
    assert!(receipt::parse_log("").is_err());
    assert!(receipt::parse_log("Error: Empty network.\n").is_err());
    assert!(receipt::parse_log("SATISFIABLE\nUNSATISFIABLE\n").is_err());
    assert!(
        receipt::parse_tool("ABC command line: \"version\".\n\nUC Berkeley, ABC 1.01 (x)\n")
            .is_ok()
    );
    assert!(receipt::parse_tool("nothing\n").is_err());
    assert!(receipt::parse_tool(&format!("UC Berkeley, ABC {}\n", "x".repeat(200))).is_err());
    assert!(receipt::parse_tool("UC Berkeley, ABC 1\u{e9}\n").is_err());
}

// ---------------------------------------------------------------- gen and record

/// ABC's output for a verdict on `file`, in the shape it prints (with its echo of the command).
fn abc_text(v: Abc, engine: &str, file: &str) -> String {
    let echo = format!("ABC command line: \"read_aiger /work/dir/{file}; strash; {engine}\".");
    let tail = match (engine, v) {
        ("iprove", Abc::Sat) => "SATISFIABLE (output = 0) Time =     0.01 sec",
        (_, Abc::Sat) => "SATISFIABLE    Time =     0.01 sec",
        (_, Abc::Unsat) => "UNSATISFIABLE  Time =     0.01 sec",
    };
    format!("{echo}\n\n{tail}\n")
}

/// A work directory as `votes.sh` leaves it, for the verdicts of the committed receipt, except
/// that `mutate` may change a verdict on the way.
fn fake_work(name: &str, mutate: impl Fn(&str, &str, Abc) -> Abc) -> PathBuf {
    let work = scratch(name);
    let names = gen(&work).unwrap();
    let (_, rows) = receipt::parse(COMMITTED).unwrap();
    assert_eq!(names.len(), rows.len());
    fs::write(
        work.join("abc-version.txt"),
        "ABC command line: \"version\".\n\nUC Berkeley, ABC 1.01 (compiled Apr  1 2024 04:53:45)\n",
    )
    .unwrap();
    for (n, r) in names.iter().zip(&rows) {
        for (engine, v) in [("iprove", r.abc.iprove), ("dsat", r.abc.dsat)] {
            fs::write(
                work.join(format!("{n}.{engine}.log")),
                abc_text(mutate(n, engine, v), engine, n),
            )
            .unwrap();
        }
    }
    work
}

#[test]
fn gen_writes_the_files_and_record_reproduces_the_committed_receipt() {
    let work = fake_work("record-ok", |_, _, v| v);
    // gen: every file is the exact bytes whose hash the receipt holds.
    let (_, rows) = receipt::parse(COMMITTED).unwrap();
    let list = fs::read_to_string(work.join("files.txt")).unwrap();
    assert_eq!(list.lines().count(), 56);
    for (n, r) in list.lines().zip(&rows) {
        let bytes = fs::read(work.join(n)).unwrap();
        assert_eq!(coding_adventures_sha256::sha256_hex(&bytes), r.aiger, "{n}");
        assert!(bytes.starts_with(b"aig "), "binary AIGER");
    }
    let out = work.join("receipt.txt");
    let args: Vec<String> = [
        "record",
        "--work",
        work.to_str().unwrap(),
        "--receipt",
        out.to_str().unwrap(),
    ]
    .map(String::from)
    .into();
    let lines = run(&args).unwrap();
    assert_eq!(lines.len(), 56);
    assert!(
        lines[0].contains("miter: ours unsat, ABC iprove unsat, dsat unsat"),
        "{}",
        lines[0]
    );
    assert!(lines[1].contains("control: ours sat"), "{}", lines[1]);
    assert_eq!(
        fs::read_to_string(&out).unwrap(),
        COMMITTED,
        "record writes the committed bytes"
    );
    // And check reads it back.
    assert!(check(&out).is_ok());
}

#[test]
fn record_refuses_a_disagreement_a_stale_file_and_a_missing_log() {
    // ABC says SAT on a miter our solver refutes: nothing is written.
    let work = fake_work("record-disagree", |n, e, v| {
        if n == "gate__ingot4__alu__miter.aig" && e == "dsat" {
            Abc::Sat
        } else {
            v
        }
    });
    let out = work.join("receipt.txt");
    let args = |w: &PathBuf| -> Vec<String> {
        [
            "record",
            "--work",
            w.to_str().unwrap(),
            "--receipt",
            out.to_str().unwrap(),
        ]
        .map(String::from)
        .into()
    };
    let e = err_of(run(&args(&work)));
    assert!(
        e.contains("DISAGREEMENT, nothing written") && e.contains("alu/miter"),
        "{e}"
    );
    assert!(!out.exists());

    // ABC says UNSAT on a control: also a disagreement.
    let work = fake_work("record-control", |n, _, v| {
        if n.ends_with(".control.aig") && n.contains("__acc-cy__miter") {
            Abc::Unsat
        } else {
            v
        }
    });
    assert!(err_of(run(&args(&work))).contains("DISAGREEMENT"));

    // A file edited after gen is not the file this repository generates.
    let work = fake_work("record-stale", |_, _, v| v);
    let target = work.join("gate__ingot4__alu__miter.aig");
    let mut bytes = fs::read(&target).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    fs::write(&target, bytes).unwrap();
    assert!(err_of(run(&args(&work))).contains("not the file generated now"));

    // A missing log, a log with no verdict, a missing version file.
    let work = fake_work("record-nolog", |_, _, v| v);
    fs::remove_file(work.join("gate__ingot4__alu__miter.aig.dsat.log")).unwrap();
    assert!(err_of(run(&args(&work))).contains("reading"));
    let work = fake_work("record-garbage", |_, _, v| v);
    fs::write(
        work.join("gate__ingot4__alu__miter.aig.iprove.log"),
        "ABC command line: \"read_aiger /w/gate__ingot4__alu__miter.aig; strash; iprove\".\n\nError: Empty network.\n",
    )
    .unwrap();
    assert!(err_of(run(&args(&work))).contains("no verdict"));
    // A log that echoes another file's name, or the other engine, is not this file's log.
    let work = fake_work("record-echo", |_, _, v| v);
    let log = work.join("gate__ingot4__alu__miter.aig.dsat.log");
    let text = fs::read_to_string(&log).unwrap();
    fs::write(&log, text.replace("alu__miter.aig;", "decoder__miter.aig;")).unwrap();
    let e = err_of(run(&args(&work)));
    assert!(e.contains("does not echo"), "{e}");
    fs::write(&log, text.replace("strash; dsat", "strash; iprove")).unwrap();
    assert!(err_of(run(&args(&work))).contains("does not echo"));
    fs::write(&log, "SATISFIABLE\n").unwrap();
    assert!(err_of(run(&args(&work))).contains("does not echo"));
    let work = fake_work("record-nover", |_, _, v| v);
    fs::remove_file(work.join("abc-version.txt")).unwrap();
    assert!(err_of(run(&args(&work))).contains("reading"));
}

#[test]
fn the_command_line_is_strict() {
    for bad in [
        vec![],
        vec!["nonsense"],
        vec!["gen"],
        vec!["gen", "--out"],
        vec!["gen", "--wrong", "x"],
        vec!["record"],
        vec!["check", "--work", "x"],
    ] {
        let args: Vec<String> = bad.iter().map(|s| s.to_string()).collect();
        assert!(run(&args).unwrap_err().0.starts_with("usage:"), "{bad:?}");
    }
    let out = scratch("gen-cli");
    let args: Vec<String> = ["gen", "--out", out.to_str().unwrap()]
        .map(String::from)
        .into();
    assert_eq!(run(&args).unwrap(), vec!["wrote 56 files".to_string()]);
    let args: Vec<String> = ["check", "--receipt", "/nonexistent/receipt.txt"]
        .map(String::from)
        .into();
    assert!(err_of(run(&args)).contains("reading"));
    assert!(check(&default_receipt()).is_ok());
    assert_eq!(format!("{}", ingot4_abc_votes::Failed("x".into())), "x");
    let f: ingot4_abc_votes::Failed = "y".to_string().into();
    assert_eq!(f.0, "y");
}

// ---------------------------------------------------------------- the AIGER exporter

#[test]
fn a_small_circuit_exports_to_the_bytes_the_format_says() {
    // out = (a & !b): inputs a=var 1, b=var 2, gate var 3 = lit 6 = 2 & 5 (!b = lit 5).
    let mut g = Aig::new();
    let (a, b) = (g.input(), g.input());
    let f = g.and(a, !b);
    let bytes = export(&g, &[f]);
    // rhs0 = 5 (!b), rhs1 = 2 (a): deltas (6 - 5, 5 - 2) = (1, 3).
    assert_eq!(bytes, b"aig 3 2 0 1 1\n6\n\x01\x03");
    let back = parse(&bytes).unwrap();
    assert_eq!(back.inputs, 2);
    assert_eq!(back.gates, vec![(5, 2)]);
    // 4 input rows in 4 lanes: a = 0b1100, b = 0b1010.
    assert_eq!(back.simulate(&[0b1100, 0b1010]) & 0b1111, 0b0100);
}

#[test]
fn constants_inputs_and_inverted_outputs_export() {
    let mut g = Aig::new();
    let (a, b) = (g.input(), g.input());
    let n = g.and(a, b);
    // No roots: the output is TRUE (literal 1), no gate.
    assert_eq!(export(&g, &[]), b"aig 2 2 0 1 0\n1\n");
    // The constant false root, an input root, an inverted gate root, two roots.
    assert_eq!(export(&g, &[Edge::FALSE]), b"aig 2 2 0 1 0\n0\n");
    assert_eq!(export(&g, &[a]), b"aig 2 2 0 1 0\n2\n");
    assert_eq!(export(&g, &[!n]), b"aig 3 2 0 1 1\n7\n\x02\x02");
    for roots in [
        vec![],
        vec![Edge::FALSE],
        vec![Edge::TRUE],
        vec![a],
        vec![!a],
        vec![!n],
        vec![n, !a],
        vec![a, b, !n],
    ] {
        let (bytes, _) = export_checked(&g, &roots).unwrap();
        assert_eq!(parse(&bytes).unwrap().inputs, 2);
    }
}

#[test]
fn a_gate_delta_over_127_uses_more_than_one_byte() {
    // A chain of 300 gates: the last gate's delta to its first operand fits one byte, but the
    // second operand (an early input) is 300 variables back, which needs two.
    let mut g = Aig::new();
    let first = g.input();
    let mut ins = vec![first];
    let mut acc = first;
    for _ in 0..300 {
        let x = g.input();
        ins.push(x);
        acc = g.and(acc, x);
    }
    let (bytes, gates) = export_checked(&g, &[acc]).unwrap();
    assert_eq!(gates, 300);
    assert!(
        bytes.iter().any(|&b| b & 0x80 != 0),
        "a multi-byte integer is present"
    );
    assert_eq!(parse(&bytes).unwrap().gates.len(), 300);
}

#[test]
fn the_aiger_reader_refuses_everything_that_is_not_the_subset() {
    let good = b"aig 3 2 0 1 1\n6\n\x01\x03".to_vec();
    assert!(parse(&good).is_ok());
    let mut bad: Vec<Vec<u8>> = vec![
        b"".to_vec(),
        b"aig 3 2 0 1 1".to_vec(),                  // no newline
        b"aag 3 2 0 1 1\n6\n\x01\x03".to_vec(),     // ASCII format
        b"aig 3 2 0 1\n6\n\x01\x03".to_vec(),       // five fields
        b"aig 3 2 1 1 1\n6\n\x01\x03".to_vec(),     // a latch
        b"aig 3 2 0 2 1\n6\n\x01\x03".to_vec(),     // two outputs
        b"aig 4 2 0 1 1\n6\n\x01\x03".to_vec(),     // M != I + A
        b"aig 3 2 0 1 1\n6".to_vec(),               // no output newline
        b"aig 3 2 0 1 1\nx\n\x01\x03".to_vec(),     // output not a number
        b"aig 3 2 0 1 1\n6\n\x01".to_vec(),         // cut off
        b"aig 3 2 0 1 1\n6\n\x01\x03\x00".to_vec(), // trailing byte
        b"aig 3 2 0 1 1\n9\n\x01\x03".to_vec(),     // output out of range
        b"aig 3 2 0 1 1\n6\n\x00\x03".to_vec(),     // a gate reads itself
        b"aig 3 2 0 1 1\n6\n\x09\x03".to_vec(),     // reads a literal below zero
        b"aig 3 2 0 1 1\n6\n\x01\x09".to_vec(),     // operands out of order
        b"aig 3 2 0 1 1\n6\n\xff\xff\xff\xff\xff\xff".to_vec(), // varint too long
        b"aig 3 2 0 1 1\n6\n\xff\xff\xff\xff\x7f\x03".to_vec(), // does not fit 32 bits
        b"aig 3 2 0 1 1\n6\n\x80".to_vec(),         // unterminated varint
        b"aig x 2 0 1 1\n6\n\x01\x03".to_vec(),
        b"aig 3 2 0 1 1\xff\n6\n\x01\x03".to_vec(), // header not text? (ok ascii check below)
    ];
    bad.push(vec![b'a', b'i', b'g', b' ', 0xff, b'\n']);
    bad.push(b"aig 3 2 0 1 1\n\xff\n\x01\x03".to_vec());
    for b in bad {
        assert!(parse(&b).is_err(), "{:?}", String::from_utf8_lossy(&b));
    }
}

#[test]
fn the_round_trip_guard_compares_functions_not_bytes() {
    // The guard compares the decoded circuit with the AIG on sampled vectors. Check it with a
    // file that decodes but computes another function: swap the inversion of one operand.
    let mut g = Aig::new();
    let (a, b) = (g.input(), g.input());
    let f = g.and(a, !b);
    let (bytes, _) = export_checked(&g, &[f]).unwrap();
    let mut other = Aig::new();
    let (a2, b2) = (other.input(), other.input());
    let h = other.and(a2, b2);
    let (wrong, _) = export_checked(&other, &[h]).unwrap();
    assert_ne!(bytes, wrong);
    // The decoded wrong circuit differs from `f` on the lanes where b = 1.
    let w = parse(&wrong).unwrap();
    assert_ne!(
        w.simulate(&[0b1100, 0b1010]) & 0xf,
        parse(&bytes).unwrap().simulate(&[0b1100, 0b1010]) & 0xf
    );
}

// ---------------------------------------------------------------- the binary

#[test]
fn the_binary_checks_the_committed_receipt_and_refuses_bad_usage() {
    let bin = env!("CARGO_BIN_EXE_ingot4-abc-votes");
    let ok = std::process::Command::new(bin)
        .arg("check")
        .output()
        .unwrap();
    assert!(ok.status.success());
    assert!(String::from_utf8_lossy(&ok.stdout).starts_with("56 votes agree"));
    let bad = std::process::Command::new(bin)
        .arg("nonsense")
        .output()
        .unwrap();
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("usage:"));
}

// ---------------------------------------------------------------- the paths a damaged receipt takes

#[test]
fn every_way_a_receipt_can_be_stale_has_its_own_refusal() {
    // A miter row whose id is not a row of the committed block receipt.
    let renamed = COMMITTED.replacen(
        "gate/ingot4/alu/miter miter",
        "gate/ingot4/alu/other miter",
        1,
    );
    assert!(err_of(check_text(&renamed)).contains("no row of that id"));
    // A control row whose CNF digest moved (miter rows are tied to the block receipt, a control
    // is only compared with what this repository computes now).
    let control = COMMITTED.lines().nth(4).unwrap();
    let cnf_at = control.find(" cnf ").unwrap() + 5;
    let mut moved = control.to_string();
    moved.replace_range(
        cnf_at..cnf_at + 1,
        if &control[cnf_at..cnf_at + 1] == "0" {
            "1"
        } else {
            "0"
        },
    );
    let e = err_of(check_text(&COMMITTED.replacen(control, &moved, 1)));
    assert!(e.contains("in-repository CNF or verdict changed"), "{e}");
    // Two rows too many (the last two, repeated): the counts differ.
    let lines: Vec<&str> = COMMITTED.lines().collect();
    let n = lines.len();
    let extra = format!(
        "{}\n{}\n{}\nend\n",
        lines[..n - 1].join("\n").replacen("rows 56", "rows 58", 1),
        lines[n - 3],
        lines[n - 2]
    );
    let e = err_of(check_text(&extra));
    assert!(e.contains("58 rows") || e.contains("no control row"), "{e}");
    // The same rows with CRLF line ends parse alike but are not the bytes this program writes.
    let e = err_of(check_text(&COMMITTED.replace('\n', "\r\n")));
    assert!(e.contains("byte for byte"), "{e}");
}

#[test]
fn the_plan_refuses_what_it_cannot_decide() {
    let blocks = ingot4_proofs::Blocks::build().unwrap();
    let specs = ingot4_proofs::Specs::default();
    let all = ingot4_proofs::jobs(&blocks, &specs);
    let miters = miter_votes(&blocks, &specs).unwrap();
    assert_eq!(miters.len(), 28);
    let jcn = miters.iter().find(|m| m.id.contains("jcn")).unwrap();
    // A control is a mutant of an existing job, for an obligation that job has.
    assert!(control_of(&all, jcn.job, &jcn.id, "c0/kind-or2")
        .unwrap()
        .is_some());
    assert!(
        control_of(&all, 9999, &jcn.id, "c0/kind-or2")
            .unwrap()
            .is_none(),
        "no such job"
    );
    assert!(
        control_of(&all, jcn.job, &jcn.id, "c99999/none")
            .unwrap()
            .is_none(),
        "no such mutant"
    );
    assert!(control_of(
        &all,
        jcn.job,
        "gate/ingot4/jcn-condition/other",
        "c0/kind-or2"
    )
    .unwrap()
    .is_none());
    // The reset-network sabotage is a control for a reset-image obligation.
    let base = miters
        .iter()
        .find(|m| m.id.ends_with("stack-ptr-w3/base"))
        .unwrap();
    assert!(control_of(&all, base.job, &base.id, "reset-network")
        .unwrap()
        .is_some());
    // No mutant makes a row that does not exist satisfiable.
    let e = err_of(find_control(
        &all,
        jcn.job,
        "gate/ingot4/jcn-condition/other",
    ));
    assert!(e.contains("none of the first"), "{e}");
    assert!(err_of(find_control(&all, 9999, "x")).contains("no job"));
    // Our own verdicts: a model that does not satisfy its CNF is refused, an exhausted budget
    // is no verdict.
    let mut g = Aig::new();
    let a = g.input();
    let (cnf, ours) = decide_within(&g, &[a], 10).unwrap();
    assert_eq!(ours, Ours::Sat);
    assert!(accept_model(&cnf, &[true]).is_ok());
    assert!(err_of(accept_model(&cnf, &[false])).contains("does not satisfy"));
    let (_, ours) = decide_within(&g, &[a, !a], 10).unwrap();
    assert_eq!(ours, Ours::Unsat);
    let big = ingot4_proofs::Blocks::build().unwrap();
    let regs = ingot4_proofs::jobs(&big, &specs);
    let ob =
        hw_proof::obligation_aigs(&regs[9].claim, regs[9].net, &ingot4_proofs::limits()).unwrap();
    assert!(err_of(decide_within(&ob[0].aig, &ob[0].roots, 0)).contains("no verdict"));
}

#[test]
fn the_export_guard_refuses_a_file_for_another_circuit() {
    let mut g = Aig::new();
    let (a, b) = (g.input(), g.input());
    let f = g.and(a, !b);
    let h = g.and(a, b);
    let bytes = export(&g, &[f]);
    assert_eq!(verify(&g, &[f], &bytes), Ok(1));
    assert!(verify(&g, &[h], &bytes)
        .unwrap_err()
        .contains("not written as"));
    let mut three = Aig::new();
    let (x, _, _) = (three.input(), three.input(), three.input());
    assert!(verify(&three, &[x], &bytes)
        .unwrap_err()
        .contains("number of inputs"));
    assert!(verify(&g, &[f], b"junk").is_err());
    // A variable-length integer with more than five continuation bytes.
    assert!(parse(b"aig 3 2 0 1 1\n6\n\x80\x80\x80\x80\x80\x80")
        .unwrap_err()
        .contains("too long"));
}

// ---------------------------------------------------------------- review round 2

/// The exact bytes of `aiger` with gate `k` replaced by `(r0, r1)`.
fn with_gate(aiger: &ingot4_abc_votes::aiger::Aiger, k: usize, g: (u32, u32)) -> Vec<u8> {
    let mut edited = aiger.clone();
    edited.gates[k] = g;
    edited.encode()
}

#[test]
fn an_internal_export_slip_that_keeps_a_miter_output_at_zero_is_refused() {
    // The real miter of the decoder: its output is 0 on every input, by design, so a guard that
    // compares only the output compares 0 with 0.
    let blocks = ingot4_proofs::Blocks::build().unwrap();
    let specs = ingot4_proofs::Specs::default();
    let all = ingot4_proofs::jobs(&blocks, &specs);
    let ob = hw_proof::obligation_aigs(&all[1].claim, all[1].net, &ingot4_proofs::limits())
        .unwrap()
        .remove(0);
    let (bytes, gates) = export_checked(&ob.aig, &ob.roots).unwrap();
    assert!(gates > 10);
    let good = parse(&bytes).unwrap();
    let words: Vec<u64> = (0..good.inputs as u64)
        .map(|j| 0x9E37_79B9_7F4A_7C15u64.wrapping_mul(j + 1))
        .collect();
    assert_eq!(good.simulate(&words), 0, "a miter is 0 on every lane");

    // Complement one operand of one internal gate; keep only the slips that leave the output at
    // 0 on those lanes (so the old output-only comparison accepts them) and that are still a
    // legal file. Every such slip must be refused.
    let mut planted = 0;
    for k in 0..gates - 1 {
        let (r0, r1) = good.gates[k];
        for cand in [(r0 ^ 1, r1), (r0, r1 ^ 1)] {
            if cand.0 < cand.1 || cand.0 == cand.1 {
                continue;
            }
            let slipped = with_gate(&good, k, cand);
            let back = parse(&slipped).unwrap();
            if back.simulate(&words) != 0 {
                continue;
            }
            planted += 1;
            let e = verify(&ob.aig, &ob.roots, &slipped).unwrap_err();
            assert!(e.contains("not written as"), "gate {k}: {e}");
        }
    }
    assert!(
        planted > 20,
        "only {planted} output-preserving slips planted"
    );
    // The unslipped bytes are still accepted, and re-encoding the decoded file is the identity.
    assert_eq!(good.encode(), bytes);
    assert_eq!(verify(&ob.aig, &ob.roots, &bytes), Ok(gates));
}

#[test]
fn a_file_with_the_right_structure_but_a_wrong_node_meaning_is_refused() {
    // Same gate pairs, different input numbering: structure is compared first, so build the
    // circuit whose structure matches but whose inputs are permuted by exporting another AIG.
    let mut g = Aig::new();
    let (a, b, c) = (g.input(), g.input(), g.input());
    let x = g.and(a, !b);
    let y = g.and(x, c);
    let mut h = Aig::new();
    let (a2, b2, c2) = (h.input(), h.input(), h.input());
    let x2 = h.and(a2, b2);
    let y2 = h.and(x2, !c2);
    let (wrong, _) = export_checked(&h, &[y2]).unwrap();
    assert!(verify(&g, &[y], &wrong).is_err());
}

#[test]
fn the_aiger_reader_refuses_hostile_headers() {
    for header in [
        // capacity overflow
        "aig 2305843009213693952 0 0 1 2305843009213693952\n0\n",
        // M = I + A overflows
        "aig 0 18446744073709551615 0 1 1\n0\n",
        // more gates than bytes
        "aig 100000 0 0 1 100000\n0\n",
        // literals past 32 bits
        "aig 4294967296 0 0 1 4294967296\n0\n",
        // a sign is not a digit
        "aig +3 2 0 1 1\n6\n\x01\x03",
        "aig 3 +2 0 1 1\n6\n\x01\x03",
        "aig 3 2 0 1 +1\n6\n\x01\x03",
        "aig 3 2 0 1 1\n+6\n\x01\x03",
        "aig  3 2 0 1 1\n6\n\x01\x03",
        "aig 3 2 0 1 1\n\n\x01\x03",
    ] {
        assert!(parse(header.as_bytes()).is_err(), "{header:?}");
    }
    assert!(parse(b"aig 3 2 0 1 1\n6\n\x01\x03").is_ok());
}

#[test]
fn the_tool_line_of_a_receipt_must_be_an_abc_banner() {
    for tool in [
        "no tool was ever run",
        "",
        "UC Berkeley, ABC",
        "uc berkeley, abc 1.01",
    ] {
        let line = COMMITTED.lines().nth(1).unwrap();
        let forged = COMMITTED.replacen(line, &format!("tool {tool}"), 1);
        let e = err_of(check_text(&forged));
        assert!(e.contains("not an ABC banner"), "{tool:?}: {e}");
    }
    let tabbed = COMMITTED.replacen("ABC 1.01", "ABC 1.01\tx", 1);
    assert!(check_text(&tabbed).is_err());
    let line = COMMITTED.lines().nth(1).unwrap();
    let long = COMMITTED.replacen(line, &format!("{line} {}", "x".repeat(200)), 1);
    assert!(check_text(&long).is_err());
    // The success line says what was checked.
    let ok = check_text(COMMITTED).unwrap().remove(0);
    assert!(ok.contains("the committed receipt records"), "{ok}");
}

#[test]
fn a_control_that_is_not_the_first_sabotage_is_refused() {
    // The reset-network edit also makes a miter row SAT, but it is not the first sabotage the
    // search finds for a miter row.
    let row = COMMITTED
        .lines()
        .find(|l| l.contains("/alu/miter control "))
        .unwrap();
    let swapped = row.replacen("control c0/kind-or4", "control reset-network", 1);
    assert_ne!(row, swapped);
    let e = err_of(check_text(&COMMITTED.replacen(row, &swapped, 1)));
    assert!(e.contains("not the first sabotage"), "{e}");
    // Neither is a later flip-flop-free mutant of the same kind.
    let later = row.replacen("c0/kind-or4", "c0/kind-or3", 1);
    let e = err_of(check_text(&COMMITTED.replacen(row, &later, 1)));
    assert!(e.contains("not the first sabotage"), "{e}");
}

#[test]
fn try_decide_reports_an_exhausted_budget_as_no_verdict_not_an_error() {
    let blocks = ingot4_proofs::Blocks::build().unwrap();
    let specs = ingot4_proofs::Specs::default();
    let regs = ingot4_proofs::jobs(&blocks, &specs);
    let ob =
        hw_proof::obligation_aigs(&regs[9].claim, regs[9].net, &ingot4_proofs::limits()).unwrap();
    assert!(
        ingot4_abc_votes::plan::try_decide(&ob[0].aig, &ob[0].roots, 0)
            .unwrap()
            .is_none()
    );
}
