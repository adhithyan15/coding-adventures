//! G3 integration for the program: gen then check, on the committed corpus, on
//! a fresh scratch directory, and through the real binary.

mod common;
use common::{committed, data_dir, sources_only};
use ingot4_golden::pipeline::{compile, run_both, verify_final};
use ingot4_golden::{check, expect_json, find, generate, DirStore, Kind, Store, CORPUS};
use std::process::Command;

#[test]
fn gen_is_idempotent_against_the_committed_files() {
    // Regenerating from the inputs alone reproduces every committed generated file
    // byte for byte (the Nib `.hex` inputs are untouched, U1.hex and the 9 expect.json files
    // are produced).
    let mut m = sources_only();
    let written = generate(&mut m).unwrap();
    assert_eq!(written.len(), 10);
    let reference = committed();
    for (name, bytes) in &m.files {
        assert_eq!(bytes, &reference.files[name], "{name}");
    }
    assert_eq!(check(&m).unwrap().len(), 9);
}

/// The Nib `.hex` files are inputs: `gen` must neither list nor write any of them.
#[test]
fn gen_writes_no_nib_hex_file() {
    let mut m = sources_only();
    let before: Vec<(String, Vec<u8>)> = m
        .files
        .iter()
        .filter(|(k, _)| k.ends_with(".hex"))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let written = generate(&mut m).unwrap();
    for g in CORPUS.iter().filter(|g| g.kind == Kind::Nib) {
        let hex = format!("{}.hex", g.name);
        assert!(!written.contains(&hex), "{hex} listed as written");
        assert_eq!(m.files[&hex], committed().files[&hex], "{hex} changed");
    }
    assert!(
        written.contains(&"U1.hex".to_string()),
        "U1.hex is generated"
    );
    for (k, v) in before {
        assert_eq!(m.files[&k], v, "{k}");
    }
}

/// `check` still catches a tampered Nib `.hex`: here the image is changed to a canonical but
/// different program, so only the expect.json comparison / table can notice.
#[test]
fn check_fails_when_a_committed_nib_hex_is_tampered() {
    let mut m = committed();
    let hex = String::from_utf8(m.files["G1.hex"].clone()).unwrap();
    let mut image = intel_4004_packager::decode_hex(&hex).unwrap().binary;
    image[3] ^= 1; // LDM 5 -> LDM 4 (valid, canonical, wrong program)
    let tampered = intel_4004_packager::encode_hex(&image, 0).unwrap();
    m.write("G1.hex", tampered.as_bytes()).unwrap();
    assert!(check(&m).is_err());
    // and a damaged (non-canonical) one fails too
    m.write("G1.hex", hex.to_lowercase().as_bytes()).unwrap();
    assert!(matches!(
        check(&m),
        Err(ingot4_golden::GoldenError::Drift { .. })
    ));
}

#[test]
fn every_program_agrees_on_both_oracles_and_matches_the_recorded_pf46_expectation() {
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

// ---- the hex images, read straight from the spec -------------------------------------

/// The spec file, located from `CARGO_MANIFEST_DIR` (`<repo>/code/programs/rust/ingot4-golden`;
/// the third ancestor is `<repo>/code`), without a `..` component.
fn pf46_text() -> Result<String, String> {
    const CAP: u64 = 4 * 1024 * 1024;
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let code = manifest
        .ancestors()
        .nth(3)
        .ok_or("manifest directory has no third ancestor")?;
    let path = code.join("specs/PF46-ingot-4-cpu.md");
    let file = std::fs::File::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut text = String::new();
    std::io::Read::read_to_string(&mut std::io::Read::take(file, CAP + 1), &mut text)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if text.len() as u64 > CAP {
        return Err(format!("{} is larger than {CAP} bytes", path.display()));
    }
    Ok(text)
}

/// The "Hex images" paragraph of section 10.3: from the words `Hex images` to the next
/// blank line.  `get`/`find` only, so a missing or reshaped paragraph is an `Err`.
fn hex_paragraph(spec: &str) -> Result<&str, String> {
    let start = spec
        .find("Hex images")
        .ok_or("PF46 has no `Hex images` paragraph")?;
    let rest = spec.get(start..).ok_or("bad paragraph start")?;
    let end = rest.find("\n\n").unwrap_or(rest.len());
    rest.get(..end)
        .ok_or_else(|| "bad paragraph end".to_string())
}

/// The backticked text that follows the label `label` (whitespace allowed between them).
fn image_after<'a>(paragraph: &'a str, label: &str) -> Result<&'a str, String> {
    for (at, _) in paragraph.match_indices(label) {
        let after = paragraph.get(at + label.len()..).unwrap_or("");
        let Some(code) = after.trim_start().strip_prefix('`') else {
            continue; // e.g. the `G5` inside `G5e`
        };
        let (image, _) = code
            .split_once('`')
            .ok_or_else(|| format!("{label}: unterminated backtick"))?;
        if image.len() < 2
            || image.len() > 2 * 4096
            || image.len() % 2 != 0
            || !image.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(format!("{label}: not a hex image: {image:?}"));
        }
        return Ok(image);
    }
    Err(format!("PF46 gives no hex image for {label}"))
}

/// The two numbers in "byte N is `HH`" (the G5e sentence): `(N, HH)`.
fn g5e_claim(paragraph: &str) -> Result<(usize, u8), String> {
    let at = paragraph
        .find("byte ")
        .ok_or("PF46 has no `byte N is` sentence for G5e")?;
    let rest = paragraph.get(at + 5..).unwrap_or("");
    let (n, tail) = rest.split_once(" is `").ok_or("G5e sentence is reshaped")?;
    let value = tail.split('`').next().unwrap_or("");
    let n: usize = n.trim().parse().map_err(|_| format!("byte number {n:?}"))?;
    let value = u8::from_str_radix(value, 16).map_err(|_| format!("byte value {value:?}"))?;
    Ok((n, value))
}

fn flat_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn compiled_hex(name: &str) -> String {
    let g = find(name).unwrap();
    let ext = g.kind.extension();
    let src = String::from_utf8(committed().files[&format!("{name}.{ext}")].clone()).unwrap();
    flat_hex(&compile(g, &src).unwrap().bytes)
}

/// PF46 section 10.3 prints each image as a flat hex string.  Read those strings from
/// the spec itself (not a copy in this file) and require that the committed image's bytes, and
/// the committed `.expect.json`, equal them.  A parse failure fails the test with a
/// message saying what could not be found.
#[test]
fn the_pf46_10_3_hex_images_match_the_generated_corpus() {
    let spec = pf46_text().unwrap_or_else(|e| panic!("cannot read PF46: {e}"));
    let para = hex_paragraph(&spec).unwrap_or_else(|e| panic!("PF46 section 10.3: {e}"));
    let m = committed();
    for name in ["G1", "G2", "G3", "G4", "G5", "G6", "G7"] {
        let image = image_after(para, name)
            .unwrap_or_else(|e| panic!("PF46 section 10.3: {e}"))
            .to_ascii_lowercase();
        assert_eq!(compiled_hex(name), image, "{name}: committed hex vs PF46");
        let json = String::from_utf8(m.files[&format!("{name}.expect.json")].clone()).unwrap();
        assert!(
            json.contains(&format!("\"image\": \"{image}\"")),
            "{name}: committed expect.json vs PF46"
        );
    }
    // G5e: "differs from G5 only in the literal ... is `D4`".  Exactly one byte differs
    // and the new value is the one PF46 states.
    let g5 = image_after(para, "G5").unwrap().to_ascii_lowercase();
    let g5e = compiled_hex("G5e");
    assert_eq!(g5.len(), g5e.len());
    let differing: Vec<usize> = (0..g5.len() / 2)
        .filter(|i| g5.get(2 * i..2 * i + 2) != g5e.get(2 * i..2 * i + 2))
        .collect();
    assert_eq!(differing.len(), 1, "G5e must differ from G5 in one byte");
    let (claimed_byte, claimed_value) = g5e_claim(para).unwrap_or_else(|e| panic!("PF46: {e}"));
    let at = differing[0];
    let actual = u8::from_str_radix(g5e.get(2 * at..2 * at + 2).unwrap(), 16).unwrap();
    assert_eq!(actual, claimed_value, "G5e's new byte vs PF46's `D4`");
    // The changed byte is the 4th (the `LDM 4` that loads `a`); byte 8, the
    // comparison literal, stays `D3`.  PF46 must say exactly that.
    assert_eq!(at + 1, 4, "the changed byte is the 4th (1-based)");
    assert_eq!(
        claimed_byte,
        at + 1,
        "PF46 says byte {claimed_byte}; the fixtures differ at byte {}",
        at + 1
    );
}

/// The spec parser fails with a message, never a panic, on a reshaped paragraph.
#[test]
fn the_spec_parser_reports_reshaped_paragraphs_as_errors() {
    assert!(hex_paragraph("no such heading").is_err());
    let p = "Hex images: G1 `zz`; G2 `abc`; G3 `` G4 `5003";
    for label in ["G1", "G2", "G3", "G4", "G9"] {
        assert!(image_after(p, label).is_err(), "{label}");
    }
    assert_eq!(image_after("G1 `0a0B`", "G1").unwrap(), "0a0B");
    assert!(g5e_claim("nothing").is_err());
    assert!(g5e_claim("byte x is `D4`").is_err());
    assert!(g5e_claim("byte 8 is `QQ`").is_err());
    assert!(g5e_claim("byte 8 `D4`").is_err());
    assert_eq!(g5e_claim("byte 8 is `D4`.").unwrap(), (8, 0xD4));
}

#[test]
fn expect_json_is_deterministic_and_well_formed() {
    let g = find("G3").unwrap();
    let src = String::from_utf8(committed().files["G3.hex"].clone()).unwrap();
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
    let src = String::from_utf8(committed().files["G1.hex"].clone()).unwrap();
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
    let mut not_halted = run.clone();
    not_halted.final_state.halted = false;
    assert!(verify_final(g, c.bytes.len(), &not_halted).is_err());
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
        .contains("wrote G1.expect.json"));
    let chk = bin().args(["check", "--dir", d]).output().unwrap();
    assert!(chk.status.success());
    // `gen` wrote the generated files and left the Nib inputs alone.
    assert!(dir.join("G1.expect.json").is_file());
    // Tamper with a generated file, and check fails with a non-zero status and a message.
    std::fs::write(dir.join("U1.hex"), b":00000001FF\n").unwrap();
    let chk = bin().args(["check", "--dir", d]).output().unwrap();
    assert!(!chk.status.success());
    assert!(String::from_utf8_lossy(&chk.stderr).contains("U1.hex"));
    // Tamper with a Nib input (a different canonical image), and check fails too.
    let g1 = std::fs::read(dir.join("G1.hex")).unwrap();
    std::fs::write(
        dir.join("U1.hex"),
        std::fs::read(data_dir().join("U1.hex")).unwrap(),
    )
    .unwrap();
    std::fs::write(dir.join("G2.hex"), g1).unwrap();
    let chk = bin().args(["check", "--dir", d]).output().unwrap();
    assert!(!chk.status.success());
    assert!(String::from_utf8_lossy(&chk.stderr).contains("G2"));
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
        vec!["check".into(), "--bogus".into(), "x".into()],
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
