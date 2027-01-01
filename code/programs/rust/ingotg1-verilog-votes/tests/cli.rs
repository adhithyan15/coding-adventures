//! End-to-end tests of the four commands, in a scratch directory under the build's own target
//! directory (no external tool is needed).

use std::fs;
use std::path::PathBuf;

use ingotg1_verilog_votes::record::Record;
use ingotg1_verilog_votes::{
    check, default_allowed, default_results, gen, list, record_results, run, Failed,
};

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// The committed records and allowed lists match the writer now: this is what CI runs.
#[test]
fn the_committed_records_are_current() {
    let lines = check(&default_results(), &default_allowed()).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(lines.len(), list().unwrap().len());
    assert_eq!(list().unwrap(), ["g1", "g1_2l"]);
}

#[test]
fn gen_writes_every_file_the_script_needs() {
    let out = scratch("gen");
    let names = gen(&out).unwrap();
    assert_eq!(names, list().unwrap());
    for n in &names {
        let v = fs::read_to_string(out.join(n).join("tt_um_ingot_g1.v")).unwrap();
        assert!(v.starts_with("// hnl-verilog 1\n// source hnlf-sha256:"));
        assert!(out.join(format!("{n}.allowed.txt")).is_file());
        let vars = fs::read_to_string(out.join(format!("{n}.vars"))).unwrap();
        assert!(
            vars.contains("FLOPS=") && vars.contains("MATCH_MIN=") && vars.contains("WARNINGS=")
        );
    }
    assert_eq!(
        fs::read_to_string(out.join("entries.txt")).unwrap(),
        "g1\ng1_2l\n"
    );
    // The committed allowed lists are exactly what gen writes.
    for n in &names {
        assert_eq!(
            fs::read_to_string(out.join(format!("{n}.allowed.txt"))).unwrap(),
            fs::read_to_string(default_allowed().join(format!("{n}.txt"))).unwrap()
        );
    }
}

/// Build a work directory the way `votes.sh` would, with every vote passing: the votes come
/// from the committed records (their `buf_survival` loses the census prefix `record` adds).
fn fake_work(name: &str) -> PathBuf {
    let work = scratch(name);
    gen(&work).unwrap();
    fs::write(work.join("tools.txt"), "yosys\ty 1\nverilator\tv 1\n").unwrap();
    for n in list().unwrap() {
        let rec = Record::parse(
            &fs::read_to_string(default_results().join(format!("{n}.json"))).unwrap(),
        )
        .unwrap();
        let mut text = String::new();
        for v in rec.votes {
            let detail = if v.id == "buf_survival" {
                v.detail
                    .split_once(" buf_cells_proc=")
                    .map_or(v.detail.clone(), |(_, r)| format!("buf_cells_proc={r}"))
            } else {
                v.detail
            };
            text.push_str(&format!("{}\t{}\t{}\n", v.id, v.outcome, detail));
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
    // The tool versions differ in the fake; everything else is the committed record's bytes.
    for n in list().unwrap() {
        let mine = fs::read_to_string(results.join(format!("{n}.json"))).unwrap();
        let theirs = fs::read_to_string(default_results().join(format!("{n}.json"))).unwrap();
        let strip = |t: &str| {
            t.lines()
                .filter(|l| !l.contains("\"yosys\": \"") && !l.contains("\"verilator\": \""))
                .collect::<Vec<_>>()
                .join("\n")
        };
        assert_eq!(strip(&mine), strip(&theirs));
    }
    assert!(check(&results, &default_allowed()).is_ok());

    // A tampered hash is caught.
    let f = results.join("g1.json");
    let text = fs::read_to_string(&f).unwrap();
    let sha = text
        .lines()
        .find(|l| l.contains("\"verilog_sha256\""))
        .unwrap();
    fs::write(&f, text.replace(sha, "  \"verilog_sha256\": \"00\",")).unwrap();
    let err = check(&results, &default_allowed()).unwrap_err();
    assert!(err.0.contains("verilog_sha256"), "{err:?}");

    // A changed figure is caught: Yosys flops disagreeing with HNL.
    fs::write(&f, text.replace("flops=229", "flops=228")).unwrap();
    let err = check(&results, &default_allowed()).unwrap_err();
    assert!(err.0.contains("flops is 228, expected 229"), "{err:?}");

    // A missing record and a stray file are caught.
    fs::remove_file(results.join("g1_2l.json")).unwrap();
    fs::write(results.join("stray.txt"), "x").unwrap();
    let err = check(&results, &default_allowed()).unwrap_err();
    assert!(err.0.contains("g1_2l"), "{err:?}");
    assert!(err.0.contains("stray file"), "{err:?}");
}

#[test]
fn check_catches_a_stale_or_stray_allowed_list() {
    let allowed = scratch("allowed");
    for n in list().unwrap() {
        fs::copy(
            default_allowed().join(format!("{n}.txt")),
            allowed.join(format!("{n}.txt")),
        )
        .unwrap();
    }
    assert!(check(&default_results(), &allowed).is_ok());
    fs::write(
        allowed.join("g1.txt"),
        "UNUSEDSIGNAL tt_um_ingot_g1.v 'ena'\n",
    )
    .unwrap();
    let err = check(&default_results(), &allowed).unwrap_err();
    assert!(err.0.contains("allowed/g1.txt"), "{err:?}");
    fs::remove_file(allowed.join("g1_2l.txt")).unwrap();
    fs::write(allowed.join("extra.txt"), "x").unwrap();
    let err = check(&default_results(), &allowed).unwrap_err();
    assert!(err.0.contains("g1_2l"), "{err:?}");
    assert!(err.0.contains("stray file"), "{err:?}");
}

#[test]
fn record_refuses_a_failed_vote_and_a_stale_work_directory() {
    let work = fake_work("record_bad");
    let results = scratch("record_bad_results");
    // A failing vote is written, then reported.
    let f = work.join("g1.results");
    let text = fs::read_to_string(&f).unwrap();
    fs::write(&f, text.replacen("\tpass\t", "\tfail\t", 1)).unwrap();
    let err = record_results(&work, &results).unwrap_err();
    assert!(err.0.contains("not pass"), "{err:?}");

    // A work directory whose Verilog is not what the writer produces now.
    fs::write(&f, &text).unwrap();
    fs::write(work.join("g1").join("tt_um_ingot_g1.v"), "// stale\n").unwrap();
    let err = record_results(&work, &results).unwrap_err();
    assert!(
        err.0.contains("not what the writer produces now"),
        "{err:?}"
    );

    // ... or an allowed list that is not what the netlist derives.
    let work = fake_work("record_bad_allowed");
    fs::write(work.join("g1.allowed.txt"), "stale\n").unwrap();
    let err = record_results(&work, &results).unwrap_err();
    assert!(err.0.contains("not what the netlist derives"), "{err:?}");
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
    fs::write(work.join("g1.results"), "no tabs here\n").unwrap();
    assert!(record_results(&work, &results)
        .unwrap_err()
        .0
        .contains("bad line"));
    fs::remove_file(work.join("g1.results")).unwrap();
    assert!(record_results(&work, &results)
        .unwrap_err()
        .0
        .contains("cannot read"));
    // A work directory with tools but no Verilog at all.
    let bare = scratch("record_bare");
    fs::write(bare.join("tools.txt"), "yosys\ty\n").unwrap();
    assert!(record_results(&bare, &results)
        .unwrap_err()
        .0
        .contains("cannot read"));
}

#[test]
fn check_reports_an_unreadable_directory() {
    let missing = scratch("nothing").join("absent");
    let err = check(&missing, &default_allowed()).unwrap_err();
    assert!(err.0.contains("cannot"), "{err:?}");
    let err = check(&default_results(), &missing).unwrap_err();
    assert!(err.0.contains("cannot"), "{err:?}");
}

#[test]
fn gen_into_a_file_path_fails_cleanly() {
    let dir = scratch("gen_bad");
    let file = dir.join("occupied");
    fs::write(&file, "x").unwrap();
    assert!(gen(&file).unwrap_err().0.contains("cannot create"));
    // The output directory exists but a design's subdirectory cannot be made.
    let out = scratch("gen_bad2");
    fs::write(out.join("g1"), "x").unwrap();
    assert!(gen(&out).unwrap_err().0.contains("cannot create g1"));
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

#[test]
fn failed_converts_from_a_string() {
    let f: Failed = "boom".to_string().into();
    assert_eq!(format!("{f:?}"), "boom");
}

fn args(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

#[test]
fn the_command_line_dispatches_and_refuses_misuse() {
    assert_eq!(run(&args(&["list"])).unwrap(), ["g1", "g1_2l"]);
    assert_eq!(run(&args(&["check"])).unwrap().len(), 2);
    let out = scratch("run_gen");
    let o = out.to_str().unwrap();
    assert_eq!(
        run(&args(&["gen", "--out", o])).unwrap(),
        ["wrote 2 designs"]
    );
    // record on that directory fails (no tools.txt), with the file named
    let err = run(&args(&["record", "--work", o, "--results", o])).unwrap_err();
    assert!(err.0.contains("tools.txt"), "{err:?}");
    for bad in [
        vec![],
        vec!["nope"],
        vec!["gen"],
        vec!["gen", "--out"],
        vec!["gen", "--bogus", "x"],
        vec!["record"],
        vec!["check", "--work", "x"],
    ] {
        let err = run(&args(&bad)).unwrap_err();
        assert!(err.0.starts_with("usage:"), "{bad:?}: {err:?}");
    }
}

#[cfg(unix)]
#[test]
fn votes_sh_refuses_a_work_directory_others_can_write() {
    use std::os::unix::fs::PermissionsExt;
    let d = scratch("perm");
    let w = d.join("w");
    fs::create_dir(&w).unwrap();
    for mode in [0o770, 0o707, 0o777] {
        fs::set_permissions(&w, fs::Permissions::from_mode(mode)).unwrap();
        let out = std::process::Command::new("sh")
            .arg("votes.sh")
            .arg(&w)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2), "mode {mode:o}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("refusing"));
    }
    // It never uses the non-portable `find` permission test (which fails open where `find` lacks
    // it), and it writes its records only next to itself, by an explicit path.
    let script = fs::read_to_string("votes.sh").unwrap();
    let code: String = script
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!code.contains("find ") && !code.contains("-maxdepth") && !code.contains("-perm"));
    assert!(script.contains("--results \"$HERE/results\""));
}

#[cfg(unix)]
#[test]
fn votes_sh_private_dir_refuses_an_acl_mark_and_unparsable_listings() {
    let script = fs::read_to_string("votes.sh").unwrap();
    let a = script.find("private_dir() (").unwrap();
    let b = script[a..].find("\n)\n").unwrap() + a + 3;
    let func = &script[a..b];
    let uid = String::from_utf8(
        std::process::Command::new("id")
            .arg("-u")
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let uid = uid.trim();
    // `ls` is replaced by a function that prints a chosen listing.
    let run = |listing: &str| -> bool {
        let prog = format!("{func}\nls() {{ printf '%s\\n' '{listing}'; }}\nprivate_dir /x");
        std::process::Command::new("sh")
            .args(["-c", &prog])
            .status()
            .unwrap()
            .success()
    };
    let tail = format!("2 {uid} 0 4096 Jan 1 00:00 x");
    assert!(run(&format!("drwx------ {tail}")));
    assert!(run(&format!("drwx------. {tail}")));
    assert!(!run(&format!("drwx------+ {tail}")), "a POSIX ACL mark");
    assert!(!run(&format!("drwx-w---- {tail}")), "group write");
    assert!(!run(&format!("drwx----w- {tail}")), "other write");
    assert!(!run(&format!(
        "drwx------ 2 {} 0 4096 Jan 1 00:00 x",
        uid.parse::<u64>().unwrap() + 1
    )));
    assert!(!run("garbage"));
    assert!(!run(""));
    // A glob in the listing is not expanded.
    assert!(!run("drwx------ 2 * 0 4096 Jan 1 00:00 x"));
    assert!(script.contains("set -f"));
}

#[test]
fn votes_sh_resets_the_generic_comb_count_for_every_design() {
    let script = fs::read_to_string("votes.sh").unwrap();
    let f = script.find("vote_design() {").unwrap();
    let head = &script[f..f + 400];
    assert!(
        head.contains("gcomb=0"),
        "gcomb is reset at the top of vote_design"
    );
}
