//! The package: the committed files are what `gen` writes, drift is caught, and the fixed
//! text says only what it should.

use std::fs;
use std::path::PathBuf;

use ingotg1_tt_package::provenance::{hashes, sha256_hex, Stamp};
use ingotg1_tt_package::{check, default_out, files, gen, package, wrapper, Failed};

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ingotg1-tt-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    d
}

fn text(files: &[(String, Vec<u8>)], name: &str) -> String {
    let (_, b) = files.iter().find(|(n, _)| n == name).expect(name);
    String::from_utf8(b.clone()).unwrap()
}

#[test]
fn the_committed_package_is_what_gen_writes() {
    assert_eq!(check(&default_out()).unwrap().len(), 21);
}

#[test]
fn drift_missing_and_stray_files_are_all_reported() {
    let d = scratch("drift");
    gen(&d, &Stamp::default()).unwrap();
    check(&d).unwrap();
    fs::write(d.join("info.yaml"), "x").unwrap();
    fs::remove_file(d.join("LICENSE")).unwrap();
    fs::write(d.join("docs/extra.md"), "x").unwrap();
    fs::create_dir_all(d.join("test/sim_build")).unwrap();
    fs::write(d.join("test/sim_build/sim.vvp"), "x").unwrap();
    fs::write(d.join("test/results.xml"), "x").unwrap();
    let e = check(&d).unwrap_err();
    for want in [
        "info.yaml: differs",
        "LICENSE: missing",
        "docs/extra.md: not a file",
    ] {
        assert!(e.0.contains(want), "{}", e.0);
    }
    assert!(!e.0.contains("sim.vvp") && !e.0.contains("results.xml"));
    assert!(format!("{e:?}").contains("rerun"));
    fs::remove_dir_all(&d).unwrap();
    assert!(check(&d).unwrap_err().0.contains("package directory"));
    assert_eq!(Failed::from("a".to_string()).0, "a");
}

#[cfg(unix)]
#[test]
fn nothing_is_written_or_read_through_a_symlink() {
    use std::os::unix::fs::symlink;
    let d = scratch("link");
    let elsewhere = scratch("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    fs::create_dir_all(&d).unwrap();
    symlink(&elsewhere, d.join("src")).unwrap();
    assert!(gen(&d, &Stamp::default())
        .unwrap_err()
        .0
        .contains("symlink"));
    assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
    assert!(check(&d).unwrap_err().0.contains("symlink"));
    fs::remove_dir_all(&d).unwrap();
    fs::create_dir_all(&d).unwrap();
    let target = elsewhere.join("victim");
    fs::write(&target, "keep").unwrap();
    symlink(&target, d.join("info.yaml")).unwrap();
    assert!(gen(&d, &Stamp::default())
        .unwrap_err()
        .0
        .contains("symlink"));
    assert_eq!(fs::read_to_string(&target).unwrap(), "keep");
    fs::remove_dir_all(&d).unwrap();
    symlink(&elsewhere, &d).unwrap();
    assert!(gen(&d, &Stamp::default())
        .unwrap_err()
        .0
        .contains("symlink"));
    fs::remove_file(&d).unwrap();
    fs::remove_dir_all(&elsewhere).unwrap();
}

#[test]
fn provenance_is_stamped_at_sync_and_checked_both_ways() {
    let d = scratch("prov");
    let commit = "0123456789abcdef0123456789abcdef01234567";
    let stamp = Stamp::new(commit, "main").unwrap();
    gen(&d, &stamp).unwrap();
    check(&d).unwrap();
    let p = fs::read_to_string(d.join("PROVENANCE")).unwrap();
    assert!(p.contains(&format!("source_commit={commit}\n")));
    assert_eq!(Stamp::read(&p), stamp);
    fs::write(d.join("PROVENANCE"), p.replace("generator=", "generator=x")).unwrap();
    assert!(check(&d).unwrap_err().0.contains("PROVENANCE: differs"));
    fs::write(d.join("PROVENANCE"), p.replace(commit, "HEAD")).unwrap();
    assert!(check(&d).unwrap_err().0.contains("PROVENANCE: differs"));
    fs::remove_dir_all(&d).unwrap();
    assert_eq!(Stamp::read(""), Stamp::default());
    assert!(Stamp::new("abc", "main").is_err());
    assert!(Stamp::new(&commit.to_uppercase(), "main").is_err());
    for bad in ["", "dev", "Main", "claude/x-1", "refs/heads/main"] {
        assert!(Stamp::new(commit, bad).is_err(), "{bad}");
    }
}

#[test]
fn the_hash_list_covers_every_generated_file_but_the_provenance_pair() {
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    let all = package(&Stamp::default()).unwrap();
    let list = text(&all, "PROVENANCE.sha256");
    assert_eq!(list.lines().count(), all.len() - 2);
    assert!(!list.contains("  PROVENANCE"));
    assert_eq!(list, hashes(&all[..all.len() - 2]));
}

#[test]
fn the_core_is_the_netlist_writers_output_under_the_neutral_name() {
    let core = wrapper::core_verilog().unwrap();
    let nl = ingotg1_netlist::build_top(4, 8).unwrap();
    let net = hnl_flat::from_netlist(&nl).unwrap();
    let plain = hnl_verilog::write_verilog(&net).unwrap();
    // Apart from the header (which names the netlist's hash) only the module name differs.
    let body = |v: &str| v[v.find("module ").unwrap()..].to_string();
    assert_eq!(
        body(&core),
        body(&plain).replace("tt_um_ingot_g1", wrapper::CORE_MODULE)
    );
}

#[test]
fn every_allowed_warning_names_a_net_of_the_core() {
    let core = wrapper::core_verilog().unwrap();
    let names: Vec<&str> = files::VERILATOR_ALLOWED
        .lines()
        .filter_map(|l| l.strip_prefix("UNUSEDSIGNAL src/ingot_g1_core.v '"))
        .map(|l| l.trim_end_matches('\''))
        .collect();
    assert_eq!(names.len(), 16);
    for n in names {
        // Internal nets and vector bits are written as escaped identifiers.
        let found = core.contains(&format!("\\{n} ")) || core.contains(&format!(" {n},"));
        assert!(found, "{n}");
    }
}

#[test]
fn the_text_names_the_owner_only_where_agreed_and_claims_nothing_more() {
    let all = package(&Stamp::default()).unwrap();
    let info = text(&all, "info.yaml");
    assert!(info.contains("top_module: \"tt_um_adhithyan15_ingot_g1\""));
    assert!(info.contains("author: \"Adhithya Rajasekaran\""));
    assert!(info.contains("discord: \"\""));
    assert!(info.contains("clock_hz: 25175000"));
    for dir in ["ui", "uo", "uio"] {
        for i in 0..8 {
            assert!(info.contains(&format!("  {dir}[{i}]: \"")), "{dir}[{i}]");
        }
    }
    assert!(text(&all, "LICENSE").contains("Copyright (c) 2026 Adhithya Rajasekaran"));
    for (name, bytes) in &all {
        let t = String::from_utf8(bytes.clone()).unwrap();
        assert!(t.is_ascii(), "{name}");
        assert!(!t.contains("proved"), "{name}");
        assert!(!t.contains('\r'), "{name}");
        assert!(!t.contains("ingot4"), "{name}");
        let people = t.matches("Adhithya Rajasekaran").count();
        let want = usize::from(name == "info.yaml" || name == "LICENSE");
        assert_eq!(people, want, "{name}");
    }
    assert!(files::makefile().contains("\n\tiverilog"));
}

/// A tag can be moved; a commit id cannot.  Every action of every generated
/// workflow is named by its full commit id, with the version as a comment.
#[test]
fn every_action_is_pinned_to_a_full_commit_id() {
    let mut seen = 0;
    for (name, bytes) in package(&Stamp::default()).unwrap() {
        if !name.starts_with(".github/") {
            continue;
        }
        for line in String::from_utf8(bytes).unwrap().lines() {
            let Some((_, action)) = line.split_once("uses: ") else {
                continue;
            };
            let (_, at) = action.split_once('@').unwrap();
            let (commit, version) = at.split_once(" # v").expect(line);
            assert_eq!(commit.len(), 40, "{name}: {line}");
            assert!(commit.bytes().all(|b| b.is_ascii_hexdigit()), "{line}");
            assert!(!version.is_empty(), "{line}");
            seen += 1;
        }
    }
    assert!(seen >= 5, "{seen}");
}

#[test]
fn check_refuses_an_oversize_file_and_a_directory_under_a_generated_name() {
    use ingotg1_tt_package::safe_fs::MAX_FILE_BYTES;
    let out = scratch("oversize");
    gen(&out, &Stamp::default()).unwrap();
    for name in ["info.yaml", "PROVENANCE"] {
        fs::File::create(out.join(name))
            .unwrap()
            .set_len(MAX_FILE_BYTES + 1)
            .unwrap();
    }
    fs::remove_file(out.join("LICENSE")).unwrap();
    fs::create_dir(out.join("LICENSE")).unwrap();
    let e = check(&out).unwrap_err().0;
    assert!(e.contains("info.yaml: cannot read: larger than"), "{e}");
    assert!(e.contains("PROVENANCE: cannot read: larger than"), "{e}");
    assert!(
        e.contains("LICENSE: cannot read: not a regular file"),
        "{e}"
    );
    fs::remove_dir_all(&out).unwrap();
}

#[test]
fn gen_reports_what_it_cannot_create_or_write() {
    let out = scratch("cannot_create");
    fs::create_dir_all(&out).unwrap();
    fs::write(out.join("test"), "a file where a directory belongs").unwrap();
    let e = gen(&out, &Stamp::default()).unwrap_err().0;
    assert!(e.contains("cannot create"), "{e}");
    let out = scratch("cannot_write");
    fs::create_dir_all(out.join("info.yaml")).unwrap();
    let e = gen(&out, &Stamp::default()).unwrap_err().0;
    assert!(e.contains("cannot write info.yaml"), "{e}");
}
