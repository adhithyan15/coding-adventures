//! VER18 section 8.8 (#20808), the file layer: the manifest is held to the **receipt files the
//! caller pinned** (never to files it names itself), the trust files come from one explicit root
//! that is strictly above the package, and nothing is read through a link or before it is checked.
//!
//! Every test builds a scratch repository
//!
//! ```text
//!   <scratch>/code/assumptions/*.json        the signed catalogue and the unsigned proposal
//!   <scratch>/pkg/evidence/hw-claims.json    the manifest under test
//!   <scratch>/pkg/receipts/{blocks,cpu}.txt  the receipts it names
//! ```
//!
//! from the real committed files, changes one thing, and asserts the refusal. The reviewer's
//! probes (p01, p02, p16, p17, nested, nested2, ...) are among them; a probe that edits the
//! manifest consistently and leaves the receipts alone is exactly what the receipt cross-check
//! exists to refuse.

use coding_adventures_ca_assurance_report::hardware::{
    check_hw_claims_at, HwError, HwReport, PROPOSAL_PATH,
};
// `read_regular` is called directly only by the unix link tests (`mod links`); importing it
// for every platform is an unused import on Windows, where clippy denies warnings.
#[cfg(unix)]
use coding_adventures_ca_assurance_report::hardware::read_regular;
use coding_adventures_ca_assurance_report::hardware_receipts::{
    cross_check, parse_receipt, parse_row, plain_number, receipt_name_ok,
};
use coding_adventures_sha256::sha256_hex;
use std::fs;
use std::path::{Path, PathBuf};

const PKG: &str = "code/programs/rust/ingot4-proofs";
const RESTRICTED: &str = "gate/ingot4/model/stack-d3-w3-under-inv/exhaustive";
const FULL: &str = "gate/ingot4/alu/exhaustive";
const SAT: &str = "gate/ingot4/alu/miter";
/// The receipt set the chip client's BUILD pins: the files `check` and `check-cpu` regenerate.
const PINNED: [&str; 2] = ["receipts/blocks.txt", "receipts/cpu.txt"];

fn real_root() -> PathBuf {
    // code/packages/rust/ca-assurance-report is four levels below the repository root.
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../..")
        .canonicalize()
        .expect("the repository root")
}
fn real_text(rel: &str) -> String {
    fs::read_to_string(real_root().join(PKG).join(rel)).expect("a committed file")
}

/// A scratch directory removed on drop.
struct Scratch(PathBuf);
impl Scratch {
    fn new(name: &str) -> Scratch {
        // A counter as well as the pid: tests run on parallel threads of one process, and two of
        // them used to share a scratch name (`link-manifest`, `link-proposal`), which made the
        // suite fail now and then.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("hw-files-{}-{n}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }
    fn root(&self) -> &Path {
        &self.0
    }
    fn pkg(&self) -> PathBuf {
        self.0.join("pkg")
    }
    fn manifest(&self) -> PathBuf {
        self.pkg().join("evidence/hw-claims.json")
    }
    fn check(&self) -> Result<HwReport, HwError> {
        check_hw_claims_at(self.root(), &self.pkg(), &self.manifest(), &PINNED)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The inputs of one scratch repository, editable before it is written.
struct Inputs {
    manifest: String,
    blocks: String,
    cpu: String,
}
fn inputs() -> Inputs {
    Inputs {
        manifest: real_text("evidence/hw-claims.json"),
        blocks: real_text("receipts/blocks.txt"),
        cpu: real_text("receipts/cpu.txt"),
    }
}
/// Write the repository for `i`; the manifest keeps whatever receipt digests it carries.
fn build(name: &str, i: &Inputs) -> Scratch {
    let s = Scratch::new(name);
    let dst = s.root().join("code/assumptions");
    fs::create_dir_all(&dst).unwrap();
    for f in [
        "catalogue-v1.json",
        "evidence-kinds.json",
        "non-claims.json",
    ] {
        fs::copy(real_root().join("code/assumptions").join(f), dst.join(f)).unwrap();
    }
    fs::copy(
        real_root().join(PROPOSAL_PATH),
        s.root().join(PROPOSAL_PATH),
    )
    .unwrap();
    fs::create_dir_all(s.pkg().join("evidence")).unwrap();
    fs::create_dir_all(s.pkg().join("receipts")).unwrap();
    fs::write(s.manifest(), &i.manifest).unwrap();
    fs::write(s.pkg().join("receipts/blocks.txt"), &i.blocks).unwrap();
    fs::write(s.pkg().join("receipts/cpu.txt"), &i.cpu).unwrap();
    s
}
/// Re-point the manifest's digest of `file` at `body`.
fn rebind(manifest: &str, file: &str, old: &str, body: &str) -> String {
    let _ = file;
    manifest.replace(&sha256_hex(old.as_bytes()), &sha256_hex(body.as_bytes()))
}

fn set_field(text: &str, id: &str, key: &str, value: &str) -> String {
    let at = text.find(&format!("\"id\": \"{id}\"")).expect("row");
    let k = at + text[at..].find(&format!("\"{key}\": ")).expect("field");
    let start = k + key.len() + 4;
    let end = start + text[start..].find('\n').unwrap();
    let end = if text[..end].ends_with(',') {
        end - 1
    } else {
        end
    };
    format!("{}{value}{}", &text[..start], &text[end..])
}

#[track_caller]
fn refused(s: &Scratch, needle: &str) {
    match s.check() {
        Ok(_) => panic!("accepted; wanted a refusal mentioning {needle:?}"),
        Err(e) => assert!(
            e.0.contains(needle),
            "refused for {:?}, wanted {needle:?}",
            e.0
        ),
    }
}

// ---------------------------------------------------------------------------
// The untouched files
// ---------------------------------------------------------------------------

#[test]
fn the_committed_manifest_and_receipts_pass_in_a_scratch_repository() {
    let s = build("ok", &inputs());
    let report = s.check().expect("accepted");
    assert_eq!(report.claims.len(), 48);
    // The two receipts hold exactly the 48 rows the manifest lists.
    let i = inputs();
    let rows = |t: &str| parse_receipt(t).unwrap().1.len();
    assert_eq!(rows(&i.blocks) + rows(&i.cpu), 48);
}

// ---------------------------------------------------------------------------
// H1: the manifest is held to its receipts
// ---------------------------------------------------------------------------

#[test]
fn probe_p01_a_restricted_enumeration_claimed_as_full_is_refused() {
    let mut i = inputs();
    let m = set_field(&i.manifest, RESTRICTED, "domain", "\"full\"");
    let m = set_field(
        &m,
        RESTRICTED,
        "exhaustive",
        "{\"cases\": 98304, \"status\": \"pass\", \"domain\": \"full\"}",
    );
    i.manifest = set_field(&m, RESTRICTED, "rung", "\"exhaustive\"");
    refused(
        &build("p01", &i),
        "domain is \"full\" in the manifest but \"restricted:",
    );
}

#[test]
fn probe_p02_an_enumeration_claimed_as_a_sat_row_with_an_invented_digest_is_refused() {
    let mut i = inputs();
    let m = set_field(&i.manifest, RESTRICTED, "method", "\"sat-drat\"");
    let m = set_field(&m, RESTRICTED, "domain", "\"-\"");
    let m = set_field(&m, RESTRICTED, "exhaustive", "null");
    let m = set_field(&m, RESTRICTED, "proof", &format!("{{\"label\": \"checked\", \"certificate\": \"cnf:sha256:{}\", \"certificate_kind\": \"miter\"}}", "ab".repeat(32)));
    let m = set_field(&m, RESTRICTED, "assumptions", "[\"gate.model.is-netlist\", \"gate.primitives.correct\", \"gate.reset.async-controls-state-independent\", \"gate.sequential.ideal-dff\", \"gate.single-clock-domain\", \"tcb.bitblast.encoding-correct\", \"tcb.drat.checker-correct\", \"tcb.hnl.from-netlist-correct\", \"tcb.hw-proof.control-faithful\"]");
    i.manifest = set_field(&m, RESTRICTED, "rung", "\"checked\"");
    refused(
        &build("p02", &i),
        "method is \"sat-drat\" in the manifest but \"enumerated\" in the receipt",
    );
}

#[test]
fn probe_p16_a_manifest_that_lists_no_receipts_is_refused() {
    let mut i = inputs();
    let a = i.manifest.find("\"receipts\": [").unwrap();
    let b = i.manifest.find("\"claims\"").unwrap();
    i.manifest = format!(
        "{}\"receipts\": [],\n  {}",
        &i.manifest[..a],
        &i.manifest[b..]
    );
    refused(&build("p16", &i), "lists no receipt files");
}

#[test]
fn probe_p17_a_full_enumeration_with_a_wrong_case_count_is_refused() {
    let mut i = inputs();
    i.manifest = set_field(
        &i.manifest,
        FULL,
        "exhaustive",
        "{\"cases\": 1, \"status\": \"pass\", \"domain\": \"full\"}",
    );
    refused(&build("p17", &i), "exhaustive.cases");
}

#[test]
fn a_receipt_that_changed_no_longer_matches_its_listed_digest() {
    let mut i = inputs();
    i.blocks = i.blocks.replacen("budget route", "budget  route", 1);
    refused(&build("sha", &i), "SHA-256");
}

#[test]
fn a_receipt_edited_with_its_digest_updated_still_disagrees_with_the_manifest_rows() {
    // The attacker edits the receipt and re-points the manifest's digest: the rows are checked
    // against the new receipt text, so the old row values show as a difference.
    let i = inputs();
    let mut edited = i.blocks.clone();
    let old = edited.clone();
    let line = edited
        .lines()
        .find(|l| l.starts_with(&format!("claim {RESTRICTED} ")))
        .unwrap()
        .to_string();
    let changed = line.replace("domain restricted:", "domain restricted:x");
    edited = edited.replace(&line, &changed);
    let manifest = rebind(&i.manifest, "receipts/blocks.txt", &old, &edited);
    let s = build(
        "rebind",
        &Inputs {
            manifest,
            blocks: edited,
            cpu: i.cpu,
        },
    );
    refused(&s, "domain is \"restricted:");
}

#[test]
fn every_receipt_row_appears_exactly_once_in_order_and_names_its_own_file() {
    let i = inputs();
    // A row dropped from the manifest.
    let at = i
        .manifest
        .find("    {\n      \"id\": \"gate/ingot4/alu/exhaustive\"")
        .unwrap();
    let end = at + i.manifest[at..].find("    },\n").unwrap() + "    },\n".len();
    let dropped = format!("{}{}", &i.manifest[..at], &i.manifest[end..]);
    refused(
        &build(
            "dropped",
            &Inputs {
                manifest: dropped,
                ..inputs()
            },
        ),
        "47 rows but the receipts have 48",
    );
    // A row listed twice in place of another.
    let dup = i.manifest.replace(
        "\"id\": \"gate/ingot4/alu/exhaustive\"",
        "\"id\": \"gate/ingot4/alu/miter\"",
    );
    assert!(build(
        "dup",
        &Inputs {
            manifest: dup,
            ..inputs()
        }
    )
    .check()
    .is_err());
    // A row that names the wrong receipt file.
    let m = set_field(&i.manifest, SAT, "receipt", "\"receipts/cpu.txt\"");
    refused(
        &build(
            "wrongfile",
            &Inputs {
                manifest: m,
                ..inputs()
            },
        ),
        "receipt is \"receipts/cpu.txt\" in the manifest but \"receipts/blocks.txt\"",
    );
    // Receipts listed in the other order than their rows.
    let swapped = {
        let a = i
            .manifest
            .find("    {\"file\": \"receipts/blocks.txt\"")
            .unwrap();
        let b = i
            .manifest
            .find("    {\"file\": \"receipts/cpu.txt\"")
            .unwrap();
        let c = i.manifest.find("  ],\n  \"claims\"").unwrap();
        let (l1, l2) = (&i.manifest[a..b], &i.manifest[b..c]);
        let (l1, l2) = (l1.trim_end().trim_end_matches(','), l2.trim_end());
        format!(
            "{}    {l2},\n    {l1}\n{}",
            &i.manifest[..a],
            &i.manifest[c..]
        )
        .replace("    {    {", "    {")
    };
    assert!(build(
        "order",
        &Inputs {
            manifest: swapped,
            ..inputs()
        }
    )
    .check()
    .is_err());
}

#[test]
fn each_field_of_a_row_must_equal_the_receipt_line() {
    let i = inputs();
    let edits: [(&str, &str, &str, &str); 6] = [
        (SAT, "symbol", "\"ingot4_decoder\"", "symbol"),
        (SAT, "kind", "\"reset\"", "kind"),
        (SAT, "proof", "{\"label\": \"checked\", \"certificate\": \"cnf:sha256:0000000000000000000000000000000000000000000000000000000000000000\", \"certificate_kind\": \"miter\"}", "certificate"),
        ("gate/ingot4/pc-w8/reset", "proof", "{\"label\": \"checked\", \"certificate\": \"cnf:sha256:cf4363e802bbff8088232599518ad408bd576e61a5dcf55e0995961efca80568\", \"certificate_kind\": \"miter\"}", "certificate_kind"),
        (FULL, "exhaustive", "{\"cases\": 8191, \"status\": \"pass\", \"domain\": \"full\"}", "cases"),
        (RESTRICTED, "cites", "[\"gate/ingot4/model/inv/stack-ptr-w3/base\", \"gate/ingot4/model/inv/stack-ptr-w3/step\"]", "cites"),
    ];
    for (id, key, value, needle) in edits {
        let s = build(
            "field",
            &Inputs {
                manifest: set_field(&i.manifest, id, key, value),
                ..inputs()
            },
        );
        let e = s.check().expect_err(needle);
        assert!(!e.0.is_empty(), "{needle}");
    }
    // The certificate digest edit is refused specifically by the receipt cross-check.
    let m = set_field(&i.manifest, SAT, "proof", "{\"label\": \"checked\", \"certificate\": \"cnf:sha256:0000000000000000000000000000000000000000000000000000000000000000\", \"certificate_kind\": \"miter\"}");
    refused(
        &build(
            "cert",
            &Inputs {
                manifest: m,
                ..inputs()
            },
        ),
        "proof.certificate is",
    );
}

#[test]
fn the_receipt_reader_is_strict_and_bounded() {
    let i = inputs();
    let ok = |t: &str| parse_receipt(t).is_ok();
    assert!(ok(&i.blocks));
    assert!(!ok(i.blocks.trim_end()), "no final newline");
    assert!(!ok(&format!("{}extra\n", i.blocks)), "text after end");
    assert!(!ok(&i.blocks.replacen("hw-proof 1", "hw-proof 2", 1)));
    assert!(!ok(&i.blocks.replacen("chip ingot4", "chip", 1)));
    assert!(!ok(&i.blocks.replacen("budget ", "bud ", 1)));
    assert!(
        !ok("hw-proof 1\nchip x\nbudget\nenum-bits 1\nend\n"),
        "no rows is fine only with 5 lines"
    );
    let line = i
        .blocks
        .lines()
        .find(|l| l.starts_with("claim "))
        .unwrap()
        .to_string();
    assert!(parse_row(&line).is_ok());
    for (what, bad) in [
        ("an extra word", format!("{line} extra")),
        (
            "a double space",
            line.replacen(" netlist ", "  netlist ", 1),
        ),
        ("a quote", line.replacen("module ", "module \"", 1)),
        ("a backslash", line.replacen("module ", "module \\", 1)),
        ("a tab", line.replacen("method ", "method\t", 1)),
        ("a renamed field", line.replacen(" vars ", " vras ", 1)),
        (
            "an unknown method",
            line.replacen("method sat-drat", "method magic", 1),
        ),
        (
            "a verdict that does not fit",
            line.replacen("verdict unsat", "verdict enumerated-equal", 1),
        ),
        ("a short digest", line.replacen("cnf 6e8c", "cnf 6e", 1)),
        ("a long line", format!("{line} {}", "x".repeat(9000))),
        ("not a claim", line.replacen("claim ", "claims ", 1)),
        ("nothing", String::new()),
    ] {
        assert!(parse_row(&bad).is_err(), "{what} was accepted");
    }
    let enum_line = i
        .blocks
        .lines()
        .find(|l| l.starts_with(&format!("claim {FULL} ")))
        .unwrap();
    for (what, bad) in [
        ("zero cases", enum_line.replacen("cases 8192", "cases 0", 1)),
        (
            "a non-number",
            enum_line.replacen("cases 8192", "cases many", 1),
        ),
        (
            "a bad domain",
            enum_line.replacen("domain full", "domain total", 1),
        ),
        (
            "an enumeration with a digest",
            enum_line.replacen(" cnf - ", &format!(" cnf {} ", "ab".repeat(32)), 1),
        ),
    ] {
        assert!(parse_row(&bad).is_err(), "{what} was accepted");
    }
    // Too many rows.
    let many = format!(
        "hw-proof 1\nchip c\nbudget b\nenum-bits 1\n{}end\n",
        format!("{line}\n").repeat(4097)
    );
    assert!(parse_receipt(&many).is_err());
}

#[test]
fn receipt_names_are_plain_relative_and_unique() {
    for ok in ["receipts/blocks.txt", "a.txt", "a/b/c_d-e.f"] {
        assert!(receipt_name_ok(ok), "{ok}");
    }
    for bad in [
        "",
        "/etc/passwd",
        "../x",
        "a/../b",
        "a//b",
        "./a",
        "a/.",
        "a b",
        "a\\b",
        &"x".repeat(257),
    ] {
        assert!(!receipt_name_ok(bad), "{bad:?}");
    }
    // Through the whole check: a listed name that climbs out of the package.
    let mut i = inputs();
    i.manifest = i.manifest.replacen(
        "\"file\": \"receipts/blocks.txt\"",
        "\"file\": \"../outside.txt\"",
        1,
    );
    // The manifest's list is only compared with the pinned one; the name is never opened.
    refused(
        &build("climb", &i),
        "the manifest does not choose its receipts",
    );
    // A *pinned* name that climbs out is refused before anything is read.
    let s = build("climb-pinned", &inputs());
    for pinned in [
        &["../outside.txt"][..],
        &["/etc/passwd"],
        &["receipts/blocks.txt", "receipts/blocks.txt"],
        &[""],
        &[],
    ] {
        let e = check_hw_claims_at(s.root(), &s.pkg(), &s.manifest(), pinned).unwrap_err();
        assert!(e.0.contains("pinned"), "{pinned:?}: {e}");
    }
    // The same file listed twice.
    let i = inputs();
    let m = i.manifest.replacen(
        "\"file\": \"receipts/cpu.txt\"",
        "\"file\": \"receipts/blocks.txt\"",
        1,
    );
    let s = build(
        "twice",
        &Inputs {
            manifest: m,
            ..inputs()
        },
    );
    assert!(s.check().is_err());
}

#[test]
fn the_cross_check_needs_every_listed_file_and_the_right_chip() {
    let i = inputs();
    let both = vec![
        ("receipts/blocks.txt".to_string(), i.blocks.clone()),
        ("receipts/cpu.txt".to_string(), i.cpu.clone()),
    ];
    cross_check(&i.manifest, &both).expect("the real pair agrees");
    let e = cross_check(&i.manifest, &both[..1]).unwrap_err();
    assert!(
        e.0.contains("the manifest does not choose its receipts"),
        "{e}"
    );
    let other = i
        .manifest
        .replacen("\"chip\": \"ingot4\"", "\"chip\": \"other\"", 1);
    let e = cross_check(&other, &both).unwrap_err();
    assert!(e.0.contains("for chip"), "{e}");
    assert!(cross_check("{", &both).is_err());
}

// ---------------------------------------------------------------------------
// M3: one trust root
// ---------------------------------------------------------------------------

#[test]
fn nested_and_nested2_a_catalogue_or_proposal_below_the_package_is_refused() {
    // Probe `nested`: the package carries its own code/assumptions with a catalogue and proposal.
    let s = build("nested", &inputs());
    let dir = s.pkg().join("code/assumptions");
    fs::create_dir_all(&dir).unwrap();
    for f in [
        "catalogue-v1.json",
        "evidence-kinds.json",
        "non-claims.json",
        "ingot4-ids.proposed.json",
    ] {
        let src = if f.starts_with("ingot4") {
            real_root().join(PROPOSAL_PATH)
        } else {
            real_root().join("code/assumptions").join(f)
        };
        fs::copy(src, dir.join(f)).unwrap();
    }
    refused(&s, "sits below the manifest's package");
    // Probe `nested2`: the copy sits next to the manifest instead.
    let s2 = build("nested2", &inputs());
    let dir = s2.pkg().join("evidence/code/assumptions");
    fs::create_dir_all(&dir).unwrap();
    fs::copy(
        real_root().join("code/assumptions/catalogue-v1.json"),
        dir.join("catalogue-v1.json"),
    )
    .unwrap();
    refused(&s2, "sits below the manifest's package");
    // Even an empty assumptions directory is a shadow.
    let s3 = build("nested3", &inputs());
    fs::create_dir_all(s3.pkg().join("code/assumptions")).unwrap();
    refused(&s3, "sits below the manifest's package");
}

#[test]
fn a_manifest_outside_its_package_or_a_package_outside_the_root_is_refused() {
    let s = build("outside", &inputs());
    let other = Scratch::new("outside-other");
    fs::create_dir_all(other.root().join("evidence")).unwrap();
    // Package outside the root.
    let e = check_hw_claims_at(s.root(), other.root(), &s.manifest(), &PINNED).unwrap_err();
    assert!(e.0.contains("must lie inside"), "{e}");
    // Manifest outside the package.
    fs::write(other.root().join("evidence/m.json"), inputs().manifest).unwrap();
    let e = check_hw_claims_at(
        s.root(),
        &s.pkg(),
        &other.root().join("evidence/m.json"),
        &PINNED,
    )
    .unwrap_err();
    assert!(e.0.contains("must lie inside"), "{e}");
    // A root that does not exist.
    assert!(check_hw_claims_at(&s.root().join("nope"), &s.pkg(), &s.manifest(), &PINNED).is_err());
}

// ---------------------------------------------------------------------------
// L2: no symlinks, no special files, a size cap
// ---------------------------------------------------------------------------

#[cfg(unix)]
mod links {
    use super::*;
    use std::os::unix::fs::symlink;

    /// Replace `path` by a symlink to a copy of its own bytes.
    fn link_in_place(path: &Path) {
        let moved = path.with_extension("target");
        fs::rename(path, &moved).unwrap();
        symlink(&moved, path).unwrap();
    }

    #[test]
    fn a_symlinked_manifest_receipt_catalogue_or_proposal_is_refused() {
        for (name, rel) in [
            ("manifest", "pkg/evidence/hw-claims.json"),
            ("receipt", "pkg/receipts/blocks.txt"),
            ("catalogue", "code/assumptions/catalogue-v1.json"),
            ("kinds", "code/assumptions/evidence-kinds.json"),
            ("nonclaims", "code/assumptions/non-claims.json"),
            ("proposal", PROPOSAL_PATH),
        ] {
            let s = build(&format!("link-{name}"), &inputs());
            s.check().expect("accepted before the swap");
            link_in_place(&s.root().join(rel));
            // The manifest is canonicalised first, so a linked manifest resolves to its target
            // and lands outside `evidence/`; either way it is not accepted.
            assert!(s.check().is_err(), "{name} as a symlink was accepted");
        }
    }

    #[test]
    fn a_manifest_symlink_is_refused_by_name_and_a_linked_receipt_directory_is_refused() {
        let s = build("link-manifest", &inputs());
        link_in_place(&s.manifest());
        refused(&s, "not a regular file");
        let s = build("link-dir", &inputs());
        let outside = Scratch::new("link-dir-target");
        fs::rename(s.pkg().join("receipts"), outside.root().join("receipts")).unwrap();
        symlink(outside.root().join("receipts"), s.pkg().join("receipts")).unwrap();
        refused(&s, "does not resolve inside the package");
    }

    #[test]
    fn the_trust_directory_must_be_a_regular_directory() {
        let s = build("link-assumptions-directory", &inputs());
        let assumptions = s.root().join("code/assumptions");
        let relocated = s.root().join("other-assumptions");
        fs::rename(&assumptions, &relocated).unwrap();
        symlink(&relocated, &assumptions).unwrap();
        refused(&s, "is not a regular directory");
    }

    #[test]
    fn a_receipt_symlink_is_refused_by_name() {
        let s = build("link-named", &inputs());
        link_in_place(&s.pkg().join("receipts/cpu.txt"));
        refused(&s, "not a regular file");
        let s = build("link-proposal", &inputs());
        link_in_place(&s.root().join(PROPOSAL_PATH));
        refused(&s, "is not a regular file");
    }

    #[test]
    fn a_fifo_or_a_directory_is_refused_without_blocking() {
        let s = build("fifo", &inputs());
        let path = s.pkg().join("receipts/blocks.txt");
        fs::remove_file(&path).unwrap();
        let made = std::process::Command::new("mkfifo")
            .arg(&path)
            .status()
            .map(|c| c.success())
            .unwrap_or(false);
        if made {
            refused(&s, "not a regular file");
        }
        let s = build("dir", &inputs());
        let path = s.pkg().join("receipts/blocks.txt");
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        refused(&s, "not a regular file");
        // Direct use of the reader.
        assert!(read_regular(s.root(), 10).is_err());
    }
}

#[test]
fn an_oversized_receipt_and_a_non_utf8_receipt_are_refused() {
    let s = build("big", &inputs());
    fs::write(
        s.pkg().join("receipts/blocks.txt"),
        vec![b' '; (4 << 20) + 1],
    )
    .unwrap();
    refused(&s, "larger than");
    let s = build("utf8", &inputs());
    fs::write(s.pkg().join("receipts/blocks.txt"), [0xff, 0xfe]).unwrap();
    refused(&s, "is not UTF-8");
    let s = build("missing", &inputs());
    fs::remove_file(s.pkg().join("receipts/cpu.txt")).unwrap();
    assert!(s.check().is_err());
    // A manifest that is itself too large, not UTF-8, or absent.
    let s = build("bigm", &inputs());
    fs::write(s.manifest(), vec![b' '; (1 << 20) + 1]).unwrap();
    refused(&s, "larger than");
    fs::write(s.manifest(), [0xff]).unwrap();
    refused(&s, "is not UTF-8");
    fs::remove_file(s.manifest()).unwrap();
    assert!(s.check().is_err());
    // A root without the proposal.
    let s = build("noprop", &inputs());
    fs::remove_file(s.root().join(PROPOSAL_PATH)).unwrap();
    assert!(s.check().is_err());
}

// ---------------------------------------------------------------------------
// The row-by-row re-derivation, one disagreement at a time (cross_check)
// ---------------------------------------------------------------------------

fn both(i: &Inputs) -> Vec<(String, String)> {
    vec![
        ("receipts/blocks.txt".to_string(), i.blocks.clone()),
        ("receipts/cpu.txt".to_string(), i.cpu.clone()),
    ]
}

#[track_caller]
fn cross_refused(manifest: &str, receipts: &[(String, String)], needle: &str) {
    let e = cross_check(manifest, receipts).expect_err(needle);
    assert!(
        e.0.contains(needle),
        "refused for {:?}, wanted {needle:?}",
        e.0
    );
}

#[test]
fn each_kind_of_row_disagreement_has_its_own_refusal() {
    let i = inputs();
    let r = both(&i);
    cross_check(&i.manifest, &r).expect("the real pair agrees");
    let cert = |label: &str| {
        format!(
            "{{\"label\": \"{label}\", \"certificate\": \"cnf:sha256:6e8cd751592e25ef1e70e783b7d63ec3b6fab763aac74ff9c910e3a870c0fa30\", \"certificate_kind\": \"miter\"}}"
        )
    };
    // The citation list is the receipt's.
    cross_refused(
        &set_field(&i.manifest, RESTRICTED, "cites", "[]"),
        &r,
        "cites is",
    );
    // An enumeration carries no proof block; a SAT row carries no enumeration.
    cross_refused(
        &set_field(&i.manifest, FULL, "proof", &cert("checked")),
        &r,
        "an enumeration has no proof block",
    );
    cross_refused(
        &set_field(
            &i.manifest,
            SAT,
            "exhaustive",
            "{\"cases\": 1, \"status\": \"pass\", \"domain\": \"full\"}",
        ),
        &r,
        "a SAT row has no enumeration",
    );
    // A restricted enumeration states no `domain` in its exhaustive block.
    cross_refused(
        &set_field(
            &i.manifest,
            RESTRICTED,
            "exhaustive",
            "{\"cases\": 98304, \"status\": \"pass\", \"domain\": \"full\"}",
        ),
        &r,
        "exhaustive.domain",
    );
    // The proof label is the receipt's bound.
    cross_refused(
        &set_field(&i.manifest, SAT, "proof", &cert("bounded(3)")),
        &r,
        "proof.label",
    );
    // An induction row whose receipt line has no depth is refused, not guessed.
    let inv = "gate/ingot4/inv/stack-ptr-w8/base";
    let line = i
        .blocks
        .lines()
        .find(|l| l.starts_with(&format!("claim {inv} ")))
        .unwrap()
        .to_string();
    assert!(line.contains(" k 1 "), "{line}");
    let edited = i.blocks.replace(&line, &line.replacen(" k 1 ", " k - ", 1));
    let manifest = rebind(&i.manifest, "receipts/blocks.txt", &i.blocks, &edited);
    let mut r2 = both(&i);
    r2[0].1 = edited;
    cross_refused(&manifest, &r2, "an induction row needs k >= 1");
    // A receipt listed twice.
    let twice = i.manifest.replacen(
        "{\"file\": \"receipts/cpu.txt\"",
        "{\"file\": \"receipts/blocks.txt\"",
        1,
    );
    cross_refused(&twice, &r, "the manifest does not choose its receipts");
    // A pinned set that names a file twice, or nothing, is refused as well.
    let mut r3 = both(&i);
    r3[1].0 = "receipts/blocks.txt".to_string();
    cross_refused(&i.manifest, &r3, "plain, unique relative names");
    cross_refused(&i.manifest, &[], "plain, unique relative names");
}

#[test]
fn a_receipt_needs_its_header_and_its_budget_lines() {
    for (what, text) in [
        (
            "no newline",
            "hw-proof 1\nchip c\nbudget b\nenum-bits 1\nend",
        ),
        ("too few lines", "hw-proof 1\nchip c\nbudget b\nend\n"),
        (
            "no enum-bits",
            "hw-proof 1\nchip c\nbudget b\nnotbits 1\nend\n",
        ),
        (
            "no budget",
            "hw-proof 1\nchip c\nbudgets b\nenum-bits 1\nend\n",
        ),
        (
            "bad chip token",
            "hw-proof 1\nchip a\"b\nbudget b\nenum-bits 1\nend\n",
        ),
    ] {
        assert!(parse_receipt(text).is_err(), "{what} was accepted");
    }
    assert!(parse_receipt(
        "hw-proof 1\nchip c\nbudget route conflicts 1 check-work 1\nenum-bits 1\nend\n"
    )
    .is_ok());
    // The header lines have a grammar of their own, like the rows.
    assert!(parse_receipt("hw-proof 1\nchip c\nbudget b\nenum-bits 1\nend\n").is_err());
}

// ---------------------------------------------------------------------------
// Second review round: the receipt set is pinned by the caller (H-1), the trust root is explicit
// and strictly above the package (M-1), a trust file is checked before it is opened (L-1), and a
// number has one spelling (L-2). Each probe of that round is a test here, through the library
// entry point and through the command line (the BUILD line's flags).
// ---------------------------------------------------------------------------

/// Run the built reader in `cwd`. Returns its exit code, standard output and standard error;
/// the exit code is `None` if it had to be killed after 30 s (a hang is a failure, not a wait).
fn cli(cwd: &Path, args: &[&str]) -> (Option<i32>, String, String) {
    use std::io::Read as _;
    use std::process::{Command, Stdio};
    let mut child = Command::new(env!("CARGO_BIN_EXE_ca-assurance-report-rs"))
        .current_dir(cwd)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the reader binary starts");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let code = loop {
        match child.try_wait().expect("wait") {
            Some(status) => break status.code(),
            None if std::time::Instant::now() > deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return (None, String::new(), "killed: the reader hung".to_string());
            }
            None => std::thread::sleep(std::time::Duration::from_millis(20)),
        }
    };
    // The output is a few kilobytes at most (48 rows), well inside a pipe buffer.
    let (mut out, mut err) = (String::new(), String::new());
    child
        .stdout
        .take()
        .unwrap()
        .read_to_string(&mut out)
        .unwrap();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut err)
        .unwrap();
    (code, out, err)
}

/// The reader as the chip client's BUILD runs it: from the package directory, with the trust
/// root, the package and the pinned receipts all explicit.
fn cli_build_line(s: &Scratch, manifest: &str) -> (Option<i32>, String, String) {
    cli(
        &s.pkg(),
        &[
            "--check-hw-claims",
            manifest,
            "--repo-root",
            "..",
            "--package-dir",
            ".",
            "--receipts",
            "receipts/blocks.txt,receipts/cpu.txt",
        ],
    )
}

/// Probe n02's files: a sibling receipt `receipts/blocks-v2.txt` in which the restricted row
/// says `domain full`, and a manifest that lists it (with its digest) in place of
/// `receipts/blocks.txt`, points every blocks row at it and raises that row to `exhaustive`.
/// The two real receipts are untouched, so `check` and `check-cpu` stay green.
fn sibling_receipt_attack(name: &str) -> Scratch {
    let i = inputs();
    let line = i
        .blocks
        .lines()
        .find(|l| l.starts_with(&format!("claim {RESTRICTED} ")))
        .unwrap();
    let a = line.find(" domain restricted:").unwrap();
    let b = a + line[a..].find(" cases ").unwrap();
    let raised = format!("{} domain full{}", &line[..a], &line[b..]);
    let v2 = i.blocks.replace(line, &raised);
    let m = rebind(&i.manifest, "receipts/blocks.txt", &i.blocks, &v2)
        .replace("\"receipts/blocks.txt\"", "\"receipts/blocks-v2.txt\"");
    let m = set_field(&m, RESTRICTED, "domain", "\"full\"");
    let m = set_field(
        &m,
        RESTRICTED,
        "exhaustive",
        "{\"cases\": 98304, \"status\": \"pass\", \"domain\": \"full\"}",
    );
    let m = set_field(&m, RESTRICTED, "rung", "\"exhaustive\"");
    let s = build(
        name,
        &Inputs {
            manifest: m,
            ..inputs()
        },
    );
    fs::write(s.pkg().join("receipts/blocks-v2.txt"), v2).unwrap();
    s
}

#[test]
fn probe_n02_a_manifest_that_points_at_a_sibling_receipt_is_refused() {
    let s = sibling_receipt_attack("n02");
    // The attack is internally consistent: were the manifest allowed to choose its receipts (here:
    // were the sibling file the pinned one) the row would be accepted as `exhaustive`. So the
    // refusal below is the pin and nothing else.
    let chosen = check_hw_claims_at(
        s.root(),
        &s.pkg(),
        &s.manifest(),
        &["receipts/blocks-v2.txt", "receipts/cpu.txt"],
    )
    .expect("consistent with the sibling file");
    let row = chosen.claims.iter().find(|c| c.id == RESTRICTED).unwrap();
    assert_eq!(row.rung.to_string(), "exhaustive");
    // With the receipts the BUILD pins, the manifest is refused: it does not choose.
    refused(&s, "the manifest does not choose its receipts");
    let (code, out, err) = cli_build_line(&s, "evidence/hw-claims.json");
    assert_eq!(code, Some(1), "{err}");
    assert!(out.is_empty(), "no row is printed for a refused manifest");
    assert!(err.contains("HARDWARE CLAIMS CHECK FAILED"), "{err}");
    assert!(err.contains("receipts/blocks-v2.txt"), "{err}");
}

#[test]
fn probe_n05_a_manifest_that_drops_a_receipt_and_its_rows_is_refused() {
    // The cpu receipt leaves the list and its 12 rows leave the claims; nothing left is wrong.
    let i = inputs();
    let entry = i
        .manifest
        .find(",\n    {\"file\": \"receipts/cpu.txt\"")
        .unwrap();
    let entry_end = entry + 2 + i.manifest[entry + 2..].find('\n').unwrap();
    let first = i
        .manifest
        .find("\"receipt\": \"receipts/cpu.txt\"")
        .unwrap();
    let row = i.manifest[..first].rfind(",\n    {\n").unwrap();
    let tail = i.manifest.rfind("\n  ]\n}").unwrap();
    let m = format!(
        "{}{}{}",
        &i.manifest[..entry],
        &i.manifest[entry_end..row],
        &i.manifest[tail..]
    );
    assert!(!m.contains("receipts/cpu.txt"));
    let s = build(
        "n05",
        &Inputs {
            manifest: m,
            ..inputs()
        },
    );
    // Consistent on its own: with only that one file pinned it reads as 36 good rows.
    let alone = check_hw_claims_at(s.root(), &s.pkg(), &s.manifest(), &["receipts/blocks.txt"])
        .expect("consistent with one receipt");
    assert_eq!(alone.claims.len(), 36);
    // Against the pinned pair it is refused: every pinned receipt must be listed.
    refused(&s, "the manifest does not choose its receipts");
    let (code, _, err) = cli_build_line(&s, "evidence/hw-claims.json");
    assert_eq!(code, Some(1), "{err}");
    assert!(err.contains("the pinned receipt set is"), "{err}");
}

#[test]
fn every_row_of_every_pinned_receipt_must_appear() {
    // The list is kept whole and only the rows of the second receipt are dropped.
    let i = inputs();
    let first = i
        .manifest
        .find("\"receipt\": \"receipts/cpu.txt\"")
        .unwrap();
    let row = i.manifest[..first].rfind(",\n    {\n").unwrap();
    let tail = i.manifest.rfind("\n  ]\n}").unwrap();
    let m = format!("{}{}", &i.manifest[..row], &i.manifest[tail..]);
    let s = build(
        "rows-dropped",
        &Inputs {
            manifest: m,
            ..inputs()
        },
    );
    refused(&s, "36 rows but the receipts have 48");
}

#[test]
fn the_build_line_accepts_the_committed_manifest() {
    let s = build("cli-ok", &inputs());
    let (code, out, err) = cli_build_line(&s, "evidence/hw-claims.json");
    assert_eq!(code, Some(0), "{err}");
    assert!(
        out.starts_with("hardware claims of chip ingot4: 48 rows\n"),
        "{out}"
    );
    assert!(
        out.contains("\nrungs: tested 1, exhaustive 7, checked 40\n"),
        "{out}"
    );
}

#[test]
fn the_command_line_takes_no_default_for_the_root_the_package_or_the_receipts() {
    let s = build("cli-flags", &inputs());
    let all = [
        "--check-hw-claims",
        "evidence/hw-claims.json",
        "--repo-root",
        "..",
        "--package-dir",
        ".",
        "--receipts",
        "receipts/blocks.txt,receipts/cpu.txt",
    ];
    assert_eq!(cli(&s.pkg(), &all).0, Some(0));
    // Leave out one flag (with its value) at a time: a usage error, exit 2, nothing printed.
    for skip in [2, 4, 6] {
        let args: Vec<&str> = all
            .iter()
            .enumerate()
            .filter(|(k, _)| *k != skip && *k != skip + 1)
            .map(|(_, a)| *a)
            .collect();
        let (code, out, err) = cli(&s.pkg(), &args);
        assert_eq!(code, Some(2), "without {}: {err}", all[skip]);
        assert!(out.is_empty(), "{out}");
        assert!(err.contains("requires --repo-root"), "{err}");
    }
    // An empty or malformed pinned list is a refusal (exit 1), not a silent "no receipts".
    for receipts in [
        "",
        ",",
        "receipts/blocks.txt,",
        "../x",
        "receipts/blocks.txt",
    ] {
        let mut args = all.to_vec();
        args[7] = receipts;
        let (code, out, err) = cli(&s.pkg(), &args);
        assert_eq!(code, Some(1), "--receipts {receipts:?}: {err}");
        assert!(out.is_empty(), "{out}");
    }
    // --receipts belongs to this mode only.
    let (code, _, err) = cli(&s.pkg(), &["--receipts", "receipts/blocks.txt"]);
    assert_eq!(code, Some(2), "{err}");
    assert!(
        err.contains("only meaningful with --check-hw-claims"),
        "{err}"
    );
}

/// Probe pkg-n06's files: a package that ships its own `code/assumptions` (catalogue, kinds,
/// non-claims and a proposal), next to a good manifest and good receipts. `planted` is the
/// package; the real trust files are in the scratch root above it.
fn package_with_its_own_catalogue(name: &str) -> Scratch {
    let s = build(name, &inputs());
    let dir = s.pkg().join("code/assumptions");
    fs::create_dir_all(&dir).unwrap();
    for f in [
        "catalogue-v1.json",
        "evidence-kinds.json",
        "non-claims.json",
        "ingot4-ids.proposed.json",
    ] {
        fs::copy(s.root().join("code/assumptions").join(f), dir.join(f)).unwrap();
    }
    s
}

#[test]
fn probe_n06_a_package_cannot_be_its_own_trust_root() {
    let s = package_with_its_own_catalogue("n06");
    let receipts = "receipts/blocks.txt,receipts/cpu.txt";
    let manifest = "evidence/hw-claims.json";
    // As the reviewer ran it, from inside the package: no flags, then --package-dir alone. The
    // reader used to find the planted catalogue above its working directory (the package itself)
    // and print the rows. Now there is no default root: a usage error.
    for args in [
        &["--check-hw-claims", manifest][..],
        &["--check-hw-claims", manifest, "--package-dir", "."],
        &[
            "--check-hw-claims",
            manifest,
            "--package-dir",
            ".",
            "--receipts",
            receipts,
        ],
    ] {
        let (code, out, err) = cli(&s.pkg(), args);
        assert_eq!(code, Some(2), "{args:?}: {err}");
        assert!(out.is_empty(), "{args:?} printed rows: {out}");
    }
    // Naming the package as the root is refused outright.
    let (code, out, err) = cli(
        &s.pkg(),
        &[
            "--check-hw-claims",
            manifest,
            "--repo-root",
            ".",
            "--package-dir",
            ".",
            "--receipts",
            receipts,
        ],
    );
    assert_eq!(code, Some(1), "{err}");
    assert!(out.is_empty(), "{out}");
    assert!(err.contains("are the same directory"), "{err}");
    let e = check_hw_claims_at(&s.pkg(), &s.pkg(), &s.manifest(), &PINNED).unwrap_err();
    assert!(e.0.contains("are the same directory"), "{e}");
    // With the real root, the planted copy in the package itself is a shadow: refused.
    refused(&s, "sits below the manifest's package");
    let (code, _, err) = cli_build_line(&s, manifest);
    assert_eq!(code, Some(1), "{err}");
    assert!(err.contains("sits below the manifest's package"), "{err}");
    // A root *inside* the package (the manifest's own directory given a catalogue) is no better:
    // the package must lie inside the root, not the other way round.
    let inner = s.pkg().join("evidence");
    let e = check_hw_claims_at(&inner, &s.pkg(), &s.manifest(), &PINNED).unwrap_err();
    assert!(e.0.contains("must lie inside"), "{e}");
}

#[cfg(unix)]
mod trust_files_are_checked_before_they_are_opened {
    use super::*;
    use std::os::unix::fs::symlink;

    fn mkfifo(path: &Path) -> bool {
        std::process::Command::new("mkfifo")
            .arg(path)
            .status()
            .map(|c| c.success())
            .unwrap_or(false)
    }

    /// The reviewer's `ev3` probe, for each of the four trust files and in both shapes: the file
    /// is a FIFO, or a symlink to a FIFO. Opening either for reading blocks until a writer
    /// appears, so a reader that opens before it checks hangs (the old code read the three
    /// catalogue files first and looked at them afterwards). It runs as a child process with a
    /// deadline, so a regression is a failed assertion and not a stuck test run.
    #[test]
    fn a_fifo_or_a_link_to_a_fifo_in_place_of_a_trust_file_is_refused_without_blocking() {
        for (k, rel) in [
            "code/assumptions/catalogue-v1.json",
            "code/assumptions/evidence-kinds.json",
            "code/assumptions/non-claims.json",
            PROPOSAL_PATH,
        ]
        .into_iter()
        .enumerate()
        {
            for linked in [false, true] {
                let s = build(&format!("trust-fifo-{k}-{linked}"), &inputs());
                let path = s.root().join(rel);
                fs::remove_file(&path).unwrap();
                let fifo = if linked {
                    s.root().join("the-fifo")
                } else {
                    path.clone()
                };
                if !mkfifo(&fifo) {
                    return; // no mkfifo on this host: nothing to test
                }
                if linked {
                    symlink(&fifo, &path).unwrap();
                }
                let started = std::time::Instant::now();
                let (code, out, err) = cli_build_line(&s, "evidence/hw-claims.json");
                assert_eq!(code, Some(1), "{rel} (linked: {linked}): {err}");
                assert!(out.is_empty(), "{out}");
                assert!(err.contains("is not a regular file"), "{rel}: {err}");
                assert!(
                    started.elapsed() < std::time::Duration::from_secs(20),
                    "{rel} was waited on"
                );
            }
        }
    }

    #[test]
    fn a_trust_file_that_is_a_directory_or_too_large_is_refused() {
        let s = build("trust-dir", &inputs());
        let path = s.root().join("code/assumptions/non-claims.json");
        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        refused(&s, "is not a regular file");
        let s = build("trust-big", &inputs());
        fs::write(
            s.root().join("code/assumptions/evidence-kinds.json"),
            vec![b' '; 256 * 1024 + 1],
        )
        .unwrap();
        refused(&s, "larger than");
        // A catalogue that reads but does not parse is still a refusal with a reason.
        let s = build("trust-bad", &inputs());
        fs::write(s.root().join("code/assumptions/catalogue-v1.json"), "{").unwrap();
        assert!(s.check().is_err());
    }
}

// --- L-2: one spelling of a number -------------------------------------------------------------

#[test]
fn a_number_has_one_spelling() {
    for (text, value) in [("0", 0), ("5", 5), ("10", 10), ("4096", 4096)] {
        assert_eq!(plain_number(text), Some(value), "{text}");
    }
    assert_eq!(plain_number("18446744073709551615"), Some(u64::MAX));
    for text in [
        "",
        "+5",
        "-5",
        "007",
        "01",
        "00",
        "5_",
        "1e3",
        "0x10",
        " 5",
        "5 ",
        "٥",
        "18446744073709551616",
    ] {
        assert_eq!(plain_number(text), None, "{text:?} was read as a number");
    }
}

#[test]
fn a_receipt_line_with_a_signed_or_zero_padded_number_is_refused() {
    let i = inputs();
    let find = |text: &str, id: &str| -> String {
        text.lines()
            .find(|l| l.starts_with(&format!("claim {id} ")))
            .unwrap()
            .to_string()
    };
    // cases, on an enumeration row.
    let enumerated = find(&i.blocks, FULL);
    assert!(enumerated.contains(" cases 8192 "));
    assert!(parse_row(&enumerated).is_ok());
    for bad in ["+8192", "08192", "008192", "8192.0", "-8192"] {
        let line = enumerated.replacen(" cases 8192 ", &format!(" cases {bad} "), 1);
        let e = parse_row(&line).expect_err(bad);
        assert!(e.0.contains("cases must be a plain number"), "{bad}: {e}");
    }
    // k, on an induction row.
    let induction = find(&i.blocks, "gate/ingot4/inv/stack-ptr-w8/base");
    assert!(induction.contains(" k 1 "));
    assert_eq!(parse_row(&induction).unwrap().k, Some(1));
    for bad in ["+1", "01", "001"] {
        let line = induction.replacen(" k 1 ", &format!(" k {bad} "), 1);
        let e = parse_row(&line).expect_err(bad);
        assert!(e.0.contains("k must be a plain number"), "{bad}: {e}");
    }
    // bounded, in the trailer.
    assert!(induction.contains(" bounded - "));
    // `bounded` goes with the kind `bmc` and its label, so the row is made a whole bmc row.
    let with = |n: &str| {
        let (head, tail) = induction.split_once(" label ").unwrap();
        let (_, tail) = tail.split_once(" kind invariant-base bounded - ").unwrap();
        format!(
            "{head} label bounded_model_check_to_{n}_clocks_after_reset,_DRAT_certificate_checked_by_drat-check kind bmc bounded {n} {tail}"
        )
    };
    assert_eq!(parse_row(&with("3")).unwrap().bounded, Some(3));
    // A bound on a row that is not a bmc row is refused.
    let plain = induction.replacen(" bounded - ", " bounded 3 ", 1);
    assert!(parse_row(&plain)
        .unwrap_err()
        .0
        .contains("bounded and the bmc label go with the kind bmc"));
    for bad in ["+3", "03", "3 "] {
        assert!(
            parse_row(&with(bad)).is_err(),
            "bounded {bad:?} was accepted"
        );
    }
    // A value past u32 is refused; it used to be read as "absent", which turned an out-of-range
    // bound into no bound at all.
    assert_eq!(
        parse_row(&with("4294967295")).unwrap().bounded,
        Some(u32::MAX)
    );
    let e = parse_row(&with("3").replacen(" bounded 3 ", " bounded 4294967296 ", 1)).unwrap_err();
    assert!(e.0.contains("bounded is too large"), "{e}");
    let e = parse_row(&induction.replacen(" k 1 ", " k 4294967296 ", 1)).unwrap_err();
    assert!(e.0.contains("k is too large"), "{e}");
}

#[test]
fn a_receipt_with_a_zero_padded_count_is_refused_even_when_the_value_and_digest_agree() {
    // The differential the review found: `cases 08192` and `cases 8192` are the same value to
    // `u64::parse`, so a receipt the emitter refuses was accepted here once its digest was
    // re-pointed. Both readers must refuse the same text.
    for (name, bad) in [("pad", "08192"), ("plus", "+8192")] {
        let i = inputs();
        let line = i
            .blocks
            .lines()
            .find(|l| l.starts_with(&format!("claim {FULL} ")))
            .unwrap()
            .to_string();
        let edited = i.blocks.replace(
            &line,
            &line.replacen(" cases 8192 ", &format!(" cases {bad} "), 1),
        );
        assert_ne!(edited, i.blocks);
        let manifest = rebind(&i.manifest, "receipts/blocks.txt", &i.blocks, &edited);
        let s = build(
            &format!("num-{name}"),
            &Inputs {
                manifest,
                blocks: edited,
                cpu: i.cpu,
            },
        );
        refused(&s, "cases must be a plain number");
        let (code, _, err) = cli_build_line(&s, "evidence/hw-claims.json");
        assert_eq!(code, Some(1), "{err}");
        assert!(err.contains("cases must be a plain number"), "{err}");
    }
}
