//! G3 integration for the program: gen then check, on the committed corpus, on
//! a fresh scratch directory, and through the real binary.

mod common;
use common::{committed, data_dir, sources_only};
use ingot4_golden::pipeline::{compile, run_both, verify_final};
use ingot4_golden::{check, expect_json, find, generate, DirStore, Store, CORPUS};
use std::process::Command;

#[test]
fn gen_is_idempotent_against_the_committed_files() {
    // Regenerating from the sources alone reproduces every committed generated file
    // byte for byte.
    let mut m = sources_only();
    let written = generate(&mut m).unwrap();
    assert_eq!(written.len(), 18);
    let reference = committed();
    for (name, bytes) in &m.files {
        assert_eq!(bytes, &reference.files[name], "{name}");
    }
    assert_eq!(check(&m).unwrap().len(), 9);
}

#[test]
fn every_program_agrees_on_both_oracles_and_matches_pf46() {
    for g in &CORPUS {
        let src = String::from_utf8(
            committed().files[&format!("{}.{}", g.name, g.kind.extension())].clone(),
        )
        .unwrap();
        let c = compile(g, &src).unwrap();
        let run = run_both(g.name, &c.bytes).unwrap();
        verify_final(g, c.bytes.len(), &run).unwrap();
    }
}

#[test]
fn the_pf46_flat_hex_images_are_reproduced() {
    let expected = [
        ("G1", "500301d5b2d7b3f1a283b4c0"),
        (
            "G2",
            "500301d0b2d1b3f1a283b4f1a384b5f1a485b6f1a586b7f1a687b8f1a788b9c0",
        ),
        ("G3", "500b01d1b1f1a281b1c0c0d5b25003a1b2c0"),
        ("G4", "5003012264221bc0"),
        ("G5", "500301d3b2d0b3d3b5f1a295f4f2f7b4a41417d9b34019d1b3c0"),
        (
            "G6",
            "502201d0b3d0b4d4b5f1a495f3f7b6a6141ef1a382b3d1b1f1a481b44009a3b1c0c0d3b25003a1b2c0",
        ),
        (
            "G7",
            "500301d0b2d1b3d0b4d7b5f1a495f3f7b6a61424f1a283b6a3b2a6b3d1b1f1a481b4400bc0",
        ),
    ];
    let m = committed();
    for (name, flat) in expected {
        let json = String::from_utf8(m.files[&format!("{name}.expect.json")].clone()).unwrap();
        assert!(json.contains(&format!("\"image\": \"{flat}\"")), "{name}");
    }
    // G5e differs from G5 only in byte 8 (D3 -> D4).
    let g5e = String::from_utf8(m.files["G5e.expect.json"].clone()).unwrap();
    assert!(g5e.contains("500301d4b2d0b3d3b5"));
}

#[test]
fn expect_json_is_deterministic_and_well_formed() {
    let g = find("G3").unwrap();
    let src = String::from_utf8(committed().files["G3.nib"].clone()).unwrap();
    let c = compile(g, &src).unwrap();
    let run = run_both("G3", &c.bytes).unwrap();
    let a = expect_json(g, &c.bytes, &run);
    assert_eq!(a, expect_json(g, &c.bytes, &run));
    assert!(a.starts_with("{\n  \"name\": \"G3\""));
    assert!(a.ends_with("}\n"));
}

#[test]
fn verify_final_rejects_each_kind_of_mismatch() {
    let g = find("G1").unwrap();
    let src = String::from_utf8(committed().files["G1.nib"].clone()).unwrap();
    let c = compile(g, &src).unwrap();
    let run = run_both("G1", &c.bytes).unwrap();
    assert!(verify_final(g, c.bytes.len() + 1, &run).is_err());
    let mut wrong_steps = run.clone();
    wrong_steps.steps += 1;
    assert!(verify_final(g, c.bytes.len(), &wrong_steps).is_err());
    let mut wrong_acc = run.clone();
    wrong_acc.final_state.acc = 1;
    assert!(verify_final(g, c.bytes.len(), &wrong_acc).is_err());
    let mut wrong_cy = run.clone();
    wrong_cy.final_state.carry = true;
    assert!(verify_final(g, c.bytes.len(), &wrong_cy).is_err());
    let mut wrong_reg = run;
    wrong_reg.final_state.regs[9] = 1;
    assert!(verify_final(g, c.bytes.len(), &wrong_reg).is_err());
}

#[test]
fn run_both_rejects_an_empty_image() {
    assert!(run_both("E", &[]).is_err());
}

#[test]
fn compile_rejects_a_source_whose_image_is_empty() {
    let g = find("U1").unwrap();
    assert!(compile(g, "; nothing\n").is_err());
}

// ---- the real binary on a scratch directory ----------------------------------------

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_ingot4-golden"))
}

#[test]
fn binary_check_passes_on_the_committed_corpus() {
    let out = bin().arg("check").output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("ok G6"));
    assert_eq!(text.lines().count(), 9);
}

#[test]
fn binary_gen_then_check_in_a_scratch_directory() {
    let dir = std::env::temp_dir().join(format!("ingot4-golden-bin-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut store = DirStore::new(dir.clone()).unwrap();
    for (name, bytes) in sources_only().files {
        store.write(&name, &bytes).unwrap();
    }
    let d = dir.to_str().unwrap();
    let gen = bin().args(["gen", "--dir", d]).output().unwrap();
    assert!(
        gen.status.success(),
        "{}",
        String::from_utf8_lossy(&gen.stderr)
    );
    assert!(String::from_utf8(gen.stdout)
        .unwrap()
        .contains("wrote G1.hex"));
    let chk = bin().args(["check", "--dir", d]).output().unwrap();
    assert!(chk.status.success());
    // Tamper, and check fails with a non-zero status and a message.
    std::fs::write(dir.join("G2.hex"), b":00000001FF\n").unwrap();
    let chk = bin().args(["check", "--dir", d]).output().unwrap();
    assert!(!chk.status.success());
    assert!(String::from_utf8_lossy(&chk.stderr).contains("G2.hex"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn binary_refuses_bad_usage_and_hostile_directories() {
    let base = data_dir();
    let cases: Vec<Vec<String>> = vec![
        vec![],
        vec!["bogus".into()],
        vec!["check".into(), "extra".into()],
        vec!["check".into(), "--dir".into()],
        vec![
            "check".into(),
            "--dir".into(),
            format!("{}/..", base.display()),
        ],
        vec!["gen".into(), "--dir".into(), "../../../etc".into()],
        vec!["gen".into(), "--dir".into(), "/nonexistent-dir-xyz".into()],
    ];
    for args in cases {
        let out = bin().args(&args).output().unwrap();
        assert!(!out.status.success(), "{args:?}");
        assert!(
            String::from_utf8_lossy(&out.stderr).starts_with("error:"),
            "{args:?}"
        );
        assert!(out.stdout.is_empty(), "{args:?}: nothing printed to stdout");
    }
}
