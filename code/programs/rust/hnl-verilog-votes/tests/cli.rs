//! End-to-end tests of the four commands, in a scratch directory under the
//! build's own target directory (no external tool is needed).

use std::fs;
use std::path::PathBuf;

use hnl_verilog_votes::cli::default_results;
use hnl_verilog_votes::record::Record;
use hnl_verilog_votes::{check, gen, list, record_results};

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// The committed records match the writer now: this is what CI runs.
#[test]
fn the_committed_records_are_current() {
    let lines = check(&default_results()).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(lines.len(), list().unwrap().len());
}

#[test]
fn gen_writes_every_file_the_script_needs() {
    let out = scratch("gen");
    let names = gen(&out).unwrap();
    assert_eq!(names, list().unwrap());
    let entries = fs::read_to_string(out.join("entries.txt")).unwrap();
    assert_eq!(entries.lines().count(), names.len());
    for n in &names {
        for suffix in ["v", "gold.v", "tb.v", "vars"] {
            assert!(out.join(format!("{n}.{suffix}")).is_file(), "{n}.{suffix}");
        }
    }
    assert!(out.join("tz_s1.xedge.tb.v").is_file());
    assert!(out.join("all_cells.mut_mux_swap.v").is_file());
    let v = fs::read_to_string(out.join("all_cells.v")).unwrap();
    assert!(v.starts_with("// hnl-verilog 1\n// source hnlf-sha256:"));
}

/// Build a work directory the way `votes.sh` would, with every vote passing.
fn fake_work(name: &str) -> PathBuf {
    let work = scratch(name);
    gen(&work).unwrap();
    fs::write(
        work.join("tools.txt"),
        format!(
            "yosys\ty 1\niverilog\ti 1\nverilator\tv 1\nsky130_liberty_sha256\t{}\n",
            hnl_verilog_votes::record::SKY130_LIBERTY_SHA256
        ),
    )
    .unwrap();
    for n in list().unwrap() {
        let rec = Record::parse(
            &fs::read_to_string(default_results().join(format!("{n}.json"))).unwrap(),
        )
        .unwrap();
        let mut text = String::new();
        for v in rec.votes {
            text.push_str(&format!("{}\t{}\t{}\n", v.id, v.outcome, v.detail));
        }
        fs::write(work.join(format!("{n}.results")), text).unwrap();
    }
    work
}

#[test]
fn record_then_check_round_trips_and_detects_staleness() {
    let work = fake_work("record_ok");
    let results = scratch("record_ok_results");
    let lines = record_results(&work, &results).unwrap();
    assert_eq!(lines.len(), list().unwrap().len());
    assert!(check(&results).is_ok());

    // A tampered hash is caught.
    let f = results.join("all_cells.json");
    let text = fs::read_to_string(&f).unwrap();
    let sha = text
        .lines()
        .find(|l| l.contains("\"verilog_sha256\""))
        .unwrap();
    fs::write(&f, text.replace(sha, "  \"verilog_sha256\": \"00\",")).unwrap();
    let err = check(&results).unwrap_err();
    assert!(err.0.contains("verilog_sha256"), "{err:?}");

    // A missing record and a stray file are caught.
    fs::remove_file(results.join("glitch.json")).unwrap();
    fs::write(results.join("stray.txt"), "x").unwrap();
    let err = check(&results).unwrap_err();
    assert!(err.0.contains("glitch"), "{err:?}");
    assert!(err.0.contains("stray file"), "{err:?}");
}

#[test]
fn record_refuses_a_failed_vote_and_a_stale_work_directory() {
    let work = fake_work("record_bad");
    let results = scratch("record_bad_results");
    // A failing vote is written, then reported.
    let f = work.join("all_cells.results");
    let text = fs::read_to_string(&f).unwrap();
    fs::write(&f, text.replacen("\tpass\t", "\tfail\t", 1)).unwrap();
    let err = record_results(&work, &results).unwrap_err();
    assert!(err.0.contains("all_cells"), "{err:?}");
    assert!(err.0.contains("\"fail\""), "{err:?}");

    // A work directory whose Verilog is not what the writer produces now.
    fs::write(f, text).unwrap();
    fs::write(work.join("all_cells.v"), "// stale\n").unwrap();
    let err = record_results(&work, &results).unwrap_err();
    assert!(
        err.0.contains("not what the writer produces now"),
        "{err:?}"
    );
}

#[test]
fn record_reports_missing_and_malformed_inputs() {
    let results = scratch("record_in_results");
    let empty = scratch("record_empty");
    assert!(record_results(&empty, &results)
        .unwrap_err()
        .0
        .contains("tools.txt"));
    let work = fake_work("record_malformed");
    fs::write(work.join("all_cells.results"), "no tabs here\n").unwrap();
    assert!(record_results(&work, &results)
        .unwrap_err()
        .0
        .contains("bad line"));
    fs::remove_file(work.join("all_cells.results")).unwrap();
    assert!(record_results(&work, &results)
        .unwrap_err()
        .0
        .contains("cannot read"));
}

#[test]
fn check_reports_an_unreadable_results_directory() {
    let missing = scratch("nothing").join("absent");
    let err = check(&missing).unwrap_err();
    assert!(err.0.contains("cannot"), "{err:?}");
}

#[test]
fn gen_into_a_file_path_fails_cleanly() {
    let dir = scratch("gen_bad");
    let file = dir.join("occupied");
    fs::write(&file, "x").unwrap();
    assert!(gen(&file).unwrap_err().0.contains("cannot create"));
}

#[cfg(unix)]
#[test]
fn gen_refuses_a_symlinked_output_directory() {
    let dir = scratch("gen_link");
    let real = dir.join("real");
    fs::create_dir_all(&real).unwrap();
    let link = dir.join("link");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    assert!(gen(&link).unwrap_err().0.contains("symlink"));
}
