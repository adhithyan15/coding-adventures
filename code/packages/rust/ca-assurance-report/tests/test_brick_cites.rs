//! Bricks in the report (ING05 2.4 and 2.5, K1b): a chip manifest that cites brick claims.
//!
//! The fixture under `tests/fixtures/brick_cite/` was written by `hw-proof` (its test
//! `brick_fixture` regenerates it byte for byte): two brick receipts (a 4-bit adder, a mod-3
//! counter), a chip receipt `demo` with two `brick-cite` lines, and the chip's manifest. This
//! file reads it with **this crate's own parser** and checks that
//!
//! * the report shows both labels, `pinned` and `re-run`;
//! * the manifest-chip rule admits a receipt of chip token `brick` only when a `brick-cite`
//!   reaches it, and only the rows the citation relies on;
//! * every refusal of ING05 2.5 (a missing required obligation, a `claim-sha` mismatch, a
//!   malformed line) is an `HwError`, never a panic;
//! * the two parsers agree: every word of `brick-claim`, `brick-cite` and the row trailer damaged
//!   in the same ways `hw-proof` damages them is refused here too, except exactly the lines
//!   listed in `survivors.txt`.

use coding_adventures_ca_assurance_report::catalogue::CatalogueSet;
use coding_adventures_ca_assurance_report::hardware::{
    check_hw_claims, check_hw_claims_at, parse_proposal, HwError, PROPOSAL_PATH,
};
use coding_adventures_ca_assurance_report::hardware_receipts;
use coding_adventures_ca_assurance_report::hardware_receipts::{
    cross_check, echo, manifest_brick_cites, parse_brick_cite, parse_brick_claim, parse_receipt,
    parse_receipt_full, parse_row, CiteLabel,
};
use coding_adventures_ca_assurance_report::json::JsonValue;
use coding_adventures_sha256::sha256_hex;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

const FILES: [&str; 3] = [
    "receipts/chip.txt",
    "receipts/brick-mod3-counter.txt",
    "receipts/brick-ripple-adder.txt",
];

fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/brick_cite")
}
fn fixture(rel: &str) -> String {
    fs::read_to_string(fixture_dir().join(rel)).expect("a committed fixture file")
}
fn real_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../..")
        .canonicalize()
        .expect("the repository root")
}

/// The pinned set as `cross_check` takes it.
fn pinned() -> Vec<(String, String)> {
    FILES.iter().map(|f| (f.to_string(), fixture(f))).collect()
}

/// The manifest with the digest of `file` pointed at `text`, and `text` swapped into `set`.
fn with_receipt(file: &str, text: &str) -> (String, Vec<(String, String)>) {
    let mut set = pinned();
    let mut manifest = fixture("evidence/hw-claims.json");
    for (name, body) in &mut set {
        if name == file {
            manifest = manifest.replace(&sha256_hex(body.as_bytes()), &sha256_hex(text.as_bytes()));
            *body = text.to_string();
        }
    }
    (manifest, set)
}

fn refused(manifest: &str, set: &[(String, String)], needle: &str) {
    let e = cross_check(manifest, set).expect_err(needle);
    assert!(e.0.contains(needle), "wanted {needle:?} in {:?}", e.0);
}

// ----------------------------------------------------------------------- the fixture --

#[test]
fn the_fixture_is_accepted_and_the_report_shows_both_labels() {
    cross_check(&fixture("evidence/hw-claims.json"), &pinned()).expect("cross_check");
    // The full path, with the trust files: a scratch repository with the real catalogue.
    let root = std::env::temp_dir().join(format!("brick-cite-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let dst = root.join("code/assumptions");
    fs::create_dir_all(&dst).unwrap();
    for f in [
        "catalogue-v1.json",
        "evidence-kinds.json",
        "non-claims.json",
    ] {
        fs::copy(real_root().join("code/assumptions").join(f), dst.join(f)).unwrap();
    }
    fs::copy(real_root().join(PROPOSAL_PATH), root.join(PROPOSAL_PATH)).unwrap();
    let pkg = root.join("pkg");
    fs::create_dir_all(pkg.join("evidence")).unwrap();
    fs::create_dir_all(pkg.join("receipts")).unwrap();
    fs::write(
        pkg.join("evidence/hw-claims.json"),
        fixture("evidence/hw-claims.json"),
    )
    .unwrap();
    for f in FILES {
        fs::write(pkg.join(f), fixture(f)).unwrap();
    }
    let report = check_hw_claims_at(&root, &pkg, &pkg.join("evidence/hw-claims.json"), &FILES);
    let _ = fs::remove_dir_all(&root);
    let report = report.expect("the fixture passes the report");
    assert_eq!(report.chip, "demo");
    let text = report.render();
    assert!(
        text.contains(
            "brick-cite mod3-counter v1 params states=3 | label re-run (claimed) | tested | relies 5/5"
        ),
        "{text}"
    );
    assert!(
        text.contains(
            "brick-cite ripple-adder v1 params width=4 | label pinned (claimed) | exhaustive | relies 2/2"
        ),
        "{text}"
    );
    assert!(
        text.contains("brick citations: pinned 1, re-run 1"),
        "{text}"
    );
    let labels: Vec<CiteLabel> = report.brick_cites.iter().map(|b| b.label).collect();
    assert_eq!(labels, [CiteLabel::ReRun, CiteLabel::Pinned]);
    // The adder's citation is ranked by its weakest row: the exhaustive enumeration.
    assert_eq!(report.claims.len(), 1 + 2 + 5);
}

#[test]
fn a_chip_without_citations_prints_exactly_what_it_printed_before() {
    // The Ingot-4 manifest has no `brick_cites`. Its report is rendered here and compared with
    // the committed text, which is what the report printed before bricks existed (the `render`
    // code only adds lines under `if !brick_cites.is_empty()`; `git diff` of the merge base
    // shows no other change to it).
    let root = real_root();
    let set = CatalogueSet::load_from_root(&root).expect("the signed catalogue");
    let proposal = parse_proposal(
        &fs::read_to_string(root.join(PROPOSAL_PATH)).unwrap(),
        &set.catalogue,
    )
    .unwrap();
    let manifest =
        fs::read_to_string(root.join("code/programs/rust/ingot4-proofs/evidence/hw-claims.json"))
            .unwrap();
    let report = check_hw_claims(&manifest, &set.catalogue, &proposal).unwrap();
    assert!(report.brick_cites.is_empty());
    let text = report.render();
    assert!(!text.contains("brick"), "{text}");
    if std::env::var_os("BRICK_WRITE_RENDER_GOLDEN").is_some() {
        fs::write(fixture_dir().join("ingot4-render.txt"), &text).unwrap();
    }
    assert_eq!(text, fixture("ingot4-render.txt"));
    let doc = JsonValue::parse(&manifest).unwrap();
    assert!(manifest_brick_cites(&doc).unwrap().is_empty());
    let doc = JsonValue::parse(&fixture("evidence/hw-claims.json")).unwrap();
    assert_eq!(manifest_brick_cites(&doc).unwrap().len(), 2);
}

#[test]
fn the_plain_reader_refuses_a_receipt_with_brick_lines_rather_than_dropping_them() {
    assert!(parse_receipt(&fixture("receipts/chip.txt")).is_err());
    assert!(parse_receipt(&fixture("receipts/brick-ripple-adder.txt")).is_err());
    let chip = parse_receipt_full(&fixture("receipts/chip.txt")).unwrap();
    assert_eq!(
        (chip.chip.as_str(), chip.rows.len(), chip.cites.len()),
        ("demo", 1, 2)
    );
    let brick = parse_receipt_full(&fixture("receipts/brick-mod3-counter.txt")).unwrap();
    assert_eq!(
        (brick.chip.as_str(), brick.rows.len(), brick.claims.len()),
        ("brick", 5, 1)
    );
    assert!(brick.rows.iter().all(|r| r.brick.is_some()));
}

// ------------------------------------------------------------- the manifest-chip rule --

#[test]
fn the_manifest_chip_rule_admits_a_brick_receipt_only_through_a_citation() {
    let chip = fixture("receipts/chip.txt");
    // A foreign chip is refused as before.
    let other = chip.replace("chip demo", "chip other");
    let (m, set) = with_receipt("receipts/chip.txt", &other);
    refused(&m, &set, "the receipt is for chip");
    let foreign = fixture("receipts/brick-ripple-adder.txt").replace("chip brick", "chip other");
    let (m, set) = with_receipt("receipts/brick-ripple-adder.txt", &foreign);
    refused(&m, &set, "belong to the chip token `brick`");
    // Drop the adder citation: the adder receipt is pinned but nothing reaches it.
    let lines: Vec<&str> = chip.lines().collect();
    let no_adder: String = lines
        .iter()
        .filter(|l| !l.starts_with("brick-cite ripple-adder"))
        .map(|l| format!("{l}\n"))
        .collect();
    let (m, set) = with_receipt("receipts/chip.txt", &no_adder);
    refused(&m, &set, "no brick-cite of the chip reaches it");
    // Drop both: the same, for the counter first.
    let none: String = lines
        .iter()
        .filter(|l| !l.starts_with("brick-cite "))
        .map(|l| format!("{l}\n"))
        .collect();
    let (m, set) = with_receipt("receipts/chip.txt", &none);
    refused(&m, &set, "no brick-cite of the chip reaches it");
    // A citation with no brick receipt pinned: the manifest lists the chip receipt only, so the
    // receipt list matches and the citation alone is what finds no claim.
    let manifest = fixture("evidence/hw-claims.json");
    let only_chip: String = manifest
        .lines()
        .filter(|l| !l.contains("\"file\": \"receipts/brick-"))
        .map(|l| format!("{l}\n"))
        .collect::<String>()
        .replacen("c5\"},\n  ]", "c5\"}\n  ]", 1)
        .replacen("4b0c5\"},\n  ],", "4b0c5\"}\n  ],", 1);
    // (the claims of the brick receipts are still listed; the citation refusal comes first)
    let e = cross_check(&only_chip, &pinned()[..1]).unwrap_err().0;
    assert!(
        e.contains("names a claim no pinned brick receipt holds"),
        "{e}"
    );
}

#[test]
fn a_manifest_must_carry_exactly_the_relied_rows_and_the_cites() {
    let manifest = fixture("evidence/hw-claims.json");
    let set = pinned();
    // The manifest's brick_cites equal the receipts' brick-cite lines.
    let label_swapped = manifest.replace("\"re-run\"", "\"pinned\"");
    cross_check(&label_swapped, &set)
        .expect("a label is the claimant's statement, either is a label");
    let unknown = manifest.replace("\"re-run\"", "\"deep\"");
    assert!(cross_check(&unknown, &set)
        .unwrap_err()
        .0
        .contains("pinned or re-run"));
    let one_cite = {
        let a = manifest.find("    {\"brick\": \"mod3-counter\"").unwrap();
        let b = manifest[a..].find("},\n").unwrap() + a + 3;
        format!("{}{}", &manifest[..a], &manifest[b..])
    };
    refused(
        &one_cite,
        &set,
        "lists 1 brick citations but the receipts hold 2",
    );
    let no_cites = manifest[..manifest.find(",\n  \"brick_cites\"").unwrap()].to_string() + "\n}\n";
    refused(&no_cites, &set, "lists 0 brick citations");
    // One hex digit of the first claim_sha changed: still 64 hex digits, so only the equality
    // with the receipt's brick-cite can refuse it.
    let mark = "\"claim_sha\": \"sha256:";
    let at = manifest.find(mark).unwrap() + mark.len();
    let digit = if manifest[at..].starts_with('0') {
        "1"
    } else {
        "0"
    };
    let other_sha = format!("{}{digit}{}", &manifest[..at], &manifest[at + 1..]);
    refused(&other_sha, &set, "differs from the receipt's brick-cite");
    // A manifest row whose id no longer names a receipt row.
    let rows_dropped = manifest.replacen(
        "\"id\": \"gate/brick/ripple-adder/width4/exhaustive\"",
        "\"id\": \"gate/brick/ripple-adder/width4/exhaustiv\"",
        1,
    );
    assert!(cross_check(&rows_dropped, &set).is_err());
}

// --------------------------------------------------------------------- the refusals --

/// The adder receipt with its `brick-claim` line rewritten by `f` (words of the line).
fn adder_with_claim(f: impl Fn(&mut Vec<String>)) -> String {
    let text = fixture("receipts/brick-ripple-adder.txt");
    let line = text
        .lines()
        .find(|l| l.starts_with("brick-claim "))
        .unwrap();
    let mut w: Vec<String> = line.split(' ').map(str::to_string).collect();
    f(&mut w);
    text.replace(line, &w.join(" "))
}

#[test]
fn a_brick_claim_that_lacks_an_obligation_or_has_a_wrong_digest_is_refused() {
    let file = "receipts/brick-ripple-adder.txt";
    type Edit = Box<dyn Fn(&mut Vec<String>)>;
    let cases: [(&str, Edit); 6] = [
        (
            "claim-sha is",
            Box::new(|w| w[12] = format!("sha256:{}", "0".repeat(64))),
        ),
        (
            "required obligation",
            Box::new(|w| w[10] = w[10].split(',').next_back().unwrap().to_string()),
        ),
        (
            "required obligation",
            Box::new(|w| w[10] = w[10].split(',').next().unwrap().to_string()),
        ),
        (
            "not one of its rows",
            Box::new(|w| w[10] = format!("{},gate/brick/ripple-adder/width4/zzz", w[10])),
        ),
        (
            "another module-as-top",
            Box::new(|w| w[6] = format!("hnlf-sha256:{}", "1".repeat(64))),
        ),
        ("a comb brick has", Box::new(|w| w[8] = "seq".to_string())),
    ];
    for (needle, f) in cases {
        let (m, set) = with_receipt(file, &adder_with_claim(&*f));
        let e = cross_check(&m, &set).expect_err(needle);
        // The kind swap is the one case that reads differently: seq with no reset row.
        let ok = e.0.contains(needle)
            || (needle == "a comb brick has" && e.0.contains("seq brick needs"));
        assert!(ok, "{needle}: {}", e.0);
    }
}

#[test]
fn a_citation_that_disagrees_with_its_claim_is_refused() {
    let chip = fixture("receipts/chip.txt");
    let adder_cite = chip
        .lines()
        .find(|l| l.starts_with("brick-cite ripple-adder"))
        .unwrap();
    let words: Vec<&str> = adder_cite.split(' ').collect();
    let edit = |k: usize, v: &str| {
        let mut w = words.clone();
        w[k] = v;
        let (m, set) = with_receipt("receipts/chip.txt", &chip.replace(adder_cite, &w.join(" ")));
        cross_check(&m, &set).unwrap_err().0
    };
    assert!(edit(10, &format!("sha256:{}", "0".repeat(64))).contains("claim-sha differs"));
    assert!(edit(8, &format!("hnlf-sha256:{}", "2".repeat(64))).contains("module-as-top"));
    // A key no brick receipt holds.
    assert!(edit(2, "v2").contains("names a claim no pinned brick receipt holds"));
    assert!(edit(
        12,
        &format!("{},gate/brick/ripple-adder/width4/zzz", words[12])
    )
    .contains("does not list"));
}

// --------------------------------------------------------- the two parsers agree --

/// The damage `hw-proof`'s `brick_fixture` test applies (kept in step with it by `survivors.txt`).
fn variants(line: &str) -> BTreeSet<String> {
    let words: Vec<&str> = line.split(' ').collect();
    let mut out = BTreeSet::new();
    let long = "0".repeat(70);
    for k in 0..words.len() {
        let upper = words[k].to_uppercase();
        let grown = format!("{}x", words[k]);
        let cut = &words[k][..words[k].len() - 1];
        for g in [
            "Z@",
            "",
            "-",
            "v0",
            "\u{fc}n\u{ef}",
            long.as_str(),
            upper.as_str(),
            grown.as_str(),
            cut,
            // Probes aimed at the value grammars of the 25 row fields.
            "0",
            "1",
            "01",
            "4294967296",
            "restricted:",
            "restricted:a+",
            "restricted:a+b",
            "a:b",
            "a@b",
            "a+b",
            "proved",
            "K=1",
            "K=1,x=",
            "K=01",
            "no",
            "unsat",
            "sat",
            "full",
            "1/2",
            "a,b",
            "hnlf-sha256:0000000000000000000000000000000000000000000000000000000000000000",
            "0000000000000000000000000000000000000000000000000000000000000000",
        ] {
            let mut w = words.clone();
            w[k] = g;
            out.insert(w.join(" "));
        }
        let mut w = words.clone();
        w.remove(k);
        out.insert(w.join(" "));
        let mut w = words.clone();
        w.insert(k, words[k]);
        out.insert(w.join(" "));
        if k + 1 < words.len() {
            let mut w = words.clone();
            w.swap(k, k + 1);
            out.insert(w.join(" "));
        }
    }
    let mut w = words;
    w.push("x");
    out.insert(w.join(" "));
    out.remove(line);
    out
}

/// The committed Ingot-4 receipts (plain chip receipts: refine, reset-second-form, invariant and
/// step-equiv rows, every `collapsed` spelling), read from the repository. Never rewritten.
fn ingot4_receipt(name: &str) -> String {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../programs/rust/ingot4-proofs/receipts");
    std::fs::read_to_string(dir.join(name)).unwrap()
}

/// `n` ids of the brick `prefix`, ascending, joined by commas.
fn id_list(prefix: &str, n: usize) -> String {
    (0..n)
        .map(|i| format!("{prefix}/a{i:03}"))
        .collect::<Vec<_>>()
        .join(",")
}

/// A `bmc` row by hand: the committed reset row of `cpu.txt` with its kind, bound and label
/// changed together (`n` is the bound the label and the `bounded` word say).
fn bmc_row(cpu: &str, n: u32, kind_word: &str) -> String {
    let reset = cpu.lines().find(|l| l.contains(" kind reset ")).unwrap();
    let label = reset
        .split(' ')
        .skip_while(|w| *w != "label")
        .nth(1)
        .unwrap();
    let (head, _) = reset.split_once(" kind reset ").unwrap();
    let label_n = format!(
        "bounded_model_check_to_{n}_clocks_after_reset,_DRAT_certificate_checked_by_drat-check"
    );
    format!(
        "{} kind {kind_word} bounded {n} cites -",
        head.replacen(label, &label_n, 1)
    )
}

/// Edits that land **inside** one word (a params string, an id list, a version, the characters a
/// row never holds), whole rows of every shape of the Ingot-4 receipts, and whole receipts
/// damaged section by section. Both parsers must accept exactly the survivors of these as well.
fn extras(counter: &str, chip: &str, adder: &str) -> Vec<(&'static str, String)> {
    let mut out: Vec<(&'static str, String)> = Vec::new();
    let find = |text: &str, start: &str| -> String {
        text.lines()
            .find(|l| l.starts_with(start))
            .unwrap()
            .to_string()
    };
    let claim = find(counter, "brick-claim ");
    let cite = find(chip, "brick-cite mod3");
    let old = "gate/brick/mod3-counter/states3/";
    // Params: order, duplicates, leading zero, empty value, a digest value, forbidden words. The
    // listed ids are moved to the new slug so the params are the only thing that is wrong.
    let h = "a".repeat(64);
    let params = [
        "states=3;zz=1",
        "zz=1;states=3",
        "states=3;states=4",
        "states=3;states=3",
        "states=03",
        "states=0",
        "states=",
        "=3",
        "states",
        "states=3;",
        ";states=3",
        "states=3;;zz=1",
        "states=proved",
        "states=improved",
        "states=unverified",
        "proved=3",
        "states=certified_correct",
        "states=proof_of_correctness",
        "states=silicon",
        "states=a_b",
        "states=_a",
        "States=3",
        "states=3 ",
    ];
    let digest = [
        format!("states=sha256:{h}"),
        format!("states=sha256:{}", &h[1..]),
        format!("states=SHA256:{h}"),
    ];
    for p in params.iter().map(|p| p.to_string()).chain(digest) {
        let alnum: String = p
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_lowercase();
        let new = format!("gate/brick/mod3-counter/{alnum}/");
        for (kind, line) in [("claim", &claim), ("cite", &cite)] {
            out.push((
                kind,
                line.replacen("params states=3", &format!("params {p}"), 1)
                    .replace(old, &new),
            ));
        }
    }
    // Versions.
    for v in [
        "v01",
        "v4294967296",
        "v4294967295",
        "v0",
        "v+1",
        "V1",
        "1",
        "v",
        "v1.0",
        "v 1",
    ] {
        for (kind, line) in [("claim", &claim), ("cite", &cite)] {
            out.push((
                kind,
                line.replacen(" v1 params", &format!(" {v} params"), 1),
            ));
        }
    }
    // Lists: order, duplicates, 64 and 65 ids, `..`, a 17th segment, empty items.
    let prefix = "gate/brick/mod3-counter/states3";
    let first = claim.split(' ').nth(10).unwrap().to_string();
    let ids: Vec<&str> = first.split(',').collect();
    let rev = ids.iter().rev().cloned().collect::<Vec<_>>().join(",");
    let twice = format!("{},{}", ids[0], ids.join(","));
    let lists = [
        rev,
        twice,
        id_list(prefix, 64),
        id_list(prefix, 65),
        id_list(prefix, 1),
        format!("{prefix}/../reset"),
        format!("{prefix}/./reset"),
        format!("{prefix}//reset"),
        format!("{prefix}/{}reset", "s/".repeat(12)),
        format!("{prefix}/{}reset", "s/".repeat(11)),
        format!("{first},"),
        format!(",{first}"),
        format!("{prefix}/"),
        prefix.to_string(),
        "gate/brick/mod3-counter/states4/reset".to_string(),
        "".to_string(),
        "-".to_string(),
        format!("{prefix}/reset,{prefix}/reset"),
        format!("{prefix}/proved"),
    ];
    for l in &lists {
        let mut w: Vec<String> = claim.split(' ').map(str::to_string).collect();
        w[10] = l.clone();
        out.push(("claim", w.join(" ")));
        let mut w: Vec<String> = cite.split(' ').map(str::to_string).collect();
        w[12] = l.clone();
        out.push(("cite", w.join(" ")));
    }
    // Rows: the characters a row never holds, the contract, the line and the cites caps.
    let row = find(adder, "claim gate/brick/ripple-adder/width4/miter ");
    let contract = format!("contract sha256:{h}");
    out.push(("row", row.replacen("contract -", &contract, 1)));
    out.push((
        "row",
        row.replacen("contract -", &format!("contract sha256:{}", &h[1..]), 1),
    ));
    out.push((
        "row",
        row.replacen(
            "contract -",
            &format!("contract sha256:{}", h.to_uppercase()),
            1,
        ),
    ));
    for c in ["\"", "\\", "\t", "\r", "\u{7f}", "\u{0}", "\u{a0}"] {
        out.push((
            "row",
            row.replacen("module adder", &format!("module ad{c}der"), 1),
        ));
        out.push((
            "row",
            row.replacen("width4/miter", &format!("width4/mi{c}ter"), 1),
        ));
        out.push((
            "row",
            row.replacen("contract -", &format!("contract {c}"), 1),
        ));
    }
    out.push(("row", format!("{row} {}", "x".repeat(8200))));
    out.push(("row", format!("{row}{}", "x".repeat(8200))));
    out.push((
        "row",
        row.replacen(
            "width4/miter",
            &format!("width4/{}miter", "s/".repeat(12)),
            1,
        ),
    ));
    out.push((
        "row",
        row.replacen(
            "width4/miter",
            &format!("width4/{}miter", "s/".repeat(11)),
            1,
        ),
    ));
    out.push(("row", row.replacen("width4/miter", "width4/../miter", 1)));
    out.push(("row", row.replacen("width4/miter", "width4/./miter", 1)));
    out.push(("row", row.replacen("width4/miter", "width4//miter", 1)));
    out.push(("row", row.replacen("width4/miter", "width4/miter/", 1)));
    out.push(("row", row.replacen("gate/brick/", "gate/brik/", 1)));
    // Ingot-4 rows (no brick words) and the shapes a brick receipt never prints.
    let (blocks, cpu) = (ingot4_receipt("blocks.txt"), ingot4_receipt("cpu.txt"));
    let refine = find(&cpu, "claim gate/ingot4/cpu-w8/refine ");
    let (head, _) = refine.split_once(" cites ").unwrap();
    let many = |n: usize| {
        (0..n)
            .map(|i| format!("a{i:03}"))
            .collect::<Vec<_>>()
            .join(",")
    };
    for n in [1, 64, 255, 256, 257, 300] {
        out.push(("row", format!("{head} cites {}", many(n))));
    }
    out.push(("row", format!("{head} cites {},{}", many(2), many(2))));
    out.push(("row", format!("{head} cites ,")));
    for n in [0, 1, 4, 4294967295u32] {
        for kind in ["bmc", "reset", "refine", "step-equiv"] {
            out.push(("row", bmc_row(&cpu, n, kind)));
        }
    }
    let bmc = bmc_row(&cpu, 4, "bmc");
    out.push(("row", bmc.replacen("bounded 4", "bounded 5", 1)));
    out.push(("row", bmc.replacen("bounded 4", "bounded -", 1)));
    out.push(("row", bmc.replacen("bounded 4", "bounded 04", 1)));
    out.push(("row", bmc.replacen("_to_4_", "_to_04_", 1)));
    for (text, needle) in [
        (&cpu, "kind refine"),
        (&cpu, "kind reset-second-form"),
        (&cpu, "kind invariant-base"),
        (&cpu, "collapsed propagation-only"),
        (&cpu, "collapsed no "),
        (&blocks, "collapsed constant-fold"),
        (&blocks, "collapsed - "),
        (&blocks, "method enumerated"),
    ] {
        if let Some(l) = text
            .lines()
            .find(|l| l.starts_with("claim ") && l.contains(needle))
        {
            out.push(("row", l.to_string()));
            for v in [
                "collapsed yes",
                "collapsed No",
                "collapsed constant_fold",
                "collapsed",
            ] {
                if let Some((a, b)) = l.split_once("collapsed ") {
                    let rest = b.split_once(' ').map(|x| x.1).unwrap_or("");
                    out.push(("row", format!("{a}{v} {rest}")));
                }
            }
        }
    }
    // Receipts: the header, the chip line, the budget and enum-bits lines, the ends, the order of
    // the sections, and the chip rules.
    for (name, text) in [("brick", adder), ("brick", counter), ("chip", chip)] {
        let _ = name;
        let lines: Vec<&str> = text.lines().collect();
        let join = |l: &[&str]| format!("{}\n", l.join("\n"));
        out.push(("receipt", text.to_string()));
        for from_to in [
            ("hw-proof 1", "hw-proof 2"),
            ("hw-proof 1", "hw-proof  1"),
            ("hw-proof 1", "HW-PROOF 1"),
            ("hw-proof 1", "hw-proof 1 "),
            ("hw-proof 1", ""),
            ("chip brick", "chip Brick"),
            ("chip brick", "chip proved-chip"),
            ("chip brick", "chip -brick"),
            ("chip brick", "chip "),
            ("chip brick", "chip a b"),
            ("chip brick", "chip brick "),
            ("chip demo", "chip brick"),
            ("chip demo", "chip proved-demo"),
            ("chip demo", "chip improved-demo"),
            ("chip demo", "chip demo_2"),
            ("budget route", "budget fast"),
            ("budget route", "budget reduced"),
            ("conflicts 50000", "conflicts 050000"),
            ("conflicts 50000", "conflicts -"),
            ("check-work 2147483648", "check-work x"),
            ("enum-bits 30", "enum-bits 0"),
            ("enum-bits 30", "enum-bits 030"),
            ("enum-bits 30", "enum-bits"),
        ] {
            if text.contains(from_to.0) {
                out.push(("receipt", text.replacen(from_to.0, from_to.1, 1)));
            }
        }
        out.push(("receipt", text.trim_end().to_string()));
        out.push(("receipt", format!("{text}x\n")));
        out.push(("receipt", format!("{text}\n")));
        out.push(("receipt", text.replace('\n', "\r\n")));
        out.push(("receipt", text.replacen("end\n", "", 1)));
        out.push(("receipt", text.replacen("end\n", "end \n", 1)));
        let mut k = 4;
        while k < lines.len() - 1 {
            let mut v = lines.clone();
            v.insert(k, "");
            out.push(("receipt", join(&v)));
            let mut v = lines.clone();
            v.swap(k, k + 1);
            out.push(("receipt", join(&v)));
            let mut v = lines.clone();
            v.insert(k, lines[k]);
            out.push(("receipt", join(&v)));
            let mut v = lines.clone();
            v.remove(k);
            out.push(("receipt", join(&v)));
            k += 1;
        }
    }
    // The chip rules: a brick line in a chip receipt, a cite in a brick receipt, a tagged row in
    // a chip receipt, an untagged row in a brick receipt.
    let adder_claim = find(adder, "brick-claim ");
    let adder_row = find(adder, "claim gate/brick/ripple-adder/width4/miter ");
    out.push((
        "receipt",
        chip.replacen("brick-cite ", &format!("{adder_claim}\nbrick-cite "), 1),
    ));
    out.push((
        "receipt",
        chip.replacen("brick-cite ", &format!("{adder_row}\nbrick-cite "), 1),
    ));
    out.push((
        "receipt",
        adder.replacen("end\n", &format!("{cite}\nend\n"), 1),
    ));
    let plain = adder_row.rsplit_once(" kind ").unwrap().0.replacen(
        "gate/brick/ripple-adder/width4/miter",
        "gate/x/miter",
        1,
    );
    out.push(("receipt", adder.replacen(&adder_row, &plain, 1)));
    // Rows past the cap, and a receipt of exactly the cap.
    let head: String = adder.lines().take(4).map(|l| format!("{l}\n")).collect();
    for n in [4095, 4096, 4097] {
        out.push((
            "receipt",
            format!("{head}{}end\n", format!("{adder_row}\n").repeat(n)),
        ));
    }
    out
}

#[test]
fn this_parser_refuses_every_damaged_line_but_the_survivors_the_other_one_lists() {
    let counter = fixture("receipts/brick-mod3-counter.txt");
    let chip = fixture("receipts/chip.txt");
    let adder = fixture("receipts/brick-ripple-adder.txt");
    let claim = counter
        .lines()
        .find(|l| l.starts_with("brick-claim "))
        .unwrap();
    let cite = chip.lines().find(|l| l.starts_with("brick-cite ")).unwrap();
    let row = adder.lines().find(|l| l.contains("/miter ")).unwrap();
    let at = row.find(" kind ").unwrap();
    let mut all: Vec<(&str, String)> = Vec::new();
    all.extend(variants(claim).into_iter().map(|v| ("claim", v)));
    all.extend(variants(cite).into_iter().map(|v| ("cite", v)));
    all.extend(
        variants(&row[at + 1..])
            .into_iter()
            .map(|v| ("tail", format!("{} {v}", &row[..at]))),
    );
    // Every word of whole rows: the same five rows `hw-proof/tests/brick_fixture.rs` damages.
    let pick = |text: &str, needle: &str| -> String {
        text.lines()
            .find(|l| l.starts_with("claim ") && l.contains(needle))
            .unwrap()
            .to_string()
    };
    for whole in [
        pick(&adder, "/miter "),
        pick(&counter, "kind reset "),
        pick(&counter, "kind invariant-step "),
        pick(&counter, "kind step-equiv "),
        pick(&chip, "gate/demo/"),
    ] {
        all.extend(variants(&whole).into_iter().map(|v| ("row", v)));
    }
    all.extend(extras(&counter, &chip, &adder));
    let survivors: BTreeSet<String> = fixture("survivors.txt")
        .lines()
        .map(str::to_string)
        .collect();
    let (mut seen, mut refused_count) = (BTreeSet::new(), 0);
    for (kind, line) in all {
        let accepted = match kind {
            "claim" => parse_brick_claim(&line).is_ok(),
            "cite" => parse_brick_cite(&line).is_ok(),
            "receipt" => parse_receipt_full(&line).is_ok(),
            _ => parse_row(&line).is_ok(),
        };
        if accepted {
            seen.insert(format!("{kind}\t{}", line.replace('\n', "\\n")));
        } else {
            refused_count += 1;
        }
    }
    let only_here: Vec<_> = seen.difference(&survivors).collect();
    let only_there: Vec<_> = survivors.difference(&seen).collect();
    assert!(
        only_here.is_empty() && only_there.is_empty(),
        "the two parsers disagree: accepted only here {:?}; accepted only by hw-proof {:?}",
        only_here
            .iter()
            .map(|s| &s[s.len().saturating_sub(120)..])
            .collect::<Vec<_>>(),
        only_there
            .iter()
            .map(|s| &s[s.len().saturating_sub(120)..])
            .collect::<Vec<_>>()
    );
    assert!(refused_count > 400);
}

#[test]
fn byte_level_damage_never_panics() {
    let chip = fixture("receipts/chip.txt");
    let counter = fixture("receipts/brick-mod3-counter.txt");
    for line in [
        counter
            .lines()
            .find(|l| l.starts_with("brick-claim "))
            .unwrap(),
        chip.lines().find(|l| l.starts_with("brick-cite ")).unwrap(),
        counter.lines().find(|l| l.contains("/reset ")).unwrap(),
    ] {
        for cut in 0..line.len() {
            if line.is_char_boundary(cut) {
                let _ = parse_brick_claim(&line[..cut]);
                let _ = parse_brick_cite(&line[..cut]);
                let _ = parse_row(&line[..cut]);
            }
            let mut t = line.to_string();
            t.remove(cut);
            let _ = (parse_brick_claim(&t), parse_brick_cite(&t), parse_row(&t));
        }
        for t in [
            format!("{line} {}", "x".repeat(9000)),
            line.replace(' ', "  "),
            line.to_uppercase(),
        ] {
            assert!(parse_brick_claim(&t).is_err() && parse_brick_cite(&t).is_err());
        }
    }
    // Receipt-level damage: every prefix of the receipt text, every line dropped or doubled.
    let text = counter.clone();
    for cut in 0..text.len() {
        if text.is_char_boundary(cut) {
            assert!(parse_receipt_full(&text[..cut]).is_err(), "prefix {cut}");
        }
    }
    let lines: Vec<&str> = text.lines().collect();
    for k in 0..lines.len() {
        let dropped: String = lines
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != k)
            .map(|(_, l)| format!("{l}\n"))
            .collect();
        let doubled: String = lines
            .iter()
            .enumerate()
            .flat_map(|(i, l)| if i == k { vec![*l, *l] } else { vec![*l] })
            .map(|l| format!("{l}\n"))
            .collect();
        let _ = (parse_receipt_full(&dropped), parse_receipt_full(&doubled));
        assert!(
            parse_receipt_full(&doubled).is_err()
                || lines[k].starts_with("budget")
                || lines[k].starts_with("enum-bits")
        );
    }
    let e: HwError = parse_brick_claim("").unwrap_err();
    assert!(!e.0.is_empty());
}

/// Both committed Ingot-4 receipts are plain chip receipts: this reader must take every row of
/// them (the refine rows of `cpu.txt` print `method sat-drat k 2`).
#[test]
fn this_reader_takes_every_row_of_both_committed_ingot4_receipts() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../programs/rust/ingot4-proofs/receipts");
    for (file, rows) in [("blocks.txt", 36), ("cpu.txt", 12)] {
        let text = std::fs::read_to_string(dir.join(file)).unwrap();
        let r = parse_receipt_full(&text).unwrap_or_else(|e| panic!("{file}: {}", e.0));
        assert_eq!(r.rows.len(), rows, "{file}");
        assert!(r.claims.is_empty() && r.cites.is_empty());
        assert!(r.rows.iter().all(|row| row.brick.is_none()));
    }
}

// ------------------------------------------------ one negative test per refusal (M2) --
//
// Each test forges a receipt or a manifest so that exactly one check can refuse it (the digest
// of a forged claim is recomputed, so `claim-sha` is not the reason), and asserts the message of
// that check. Removing the check makes the test fail: that was confirmed by hand for each.

/// Recompute the `claim-sha` of every `brick-claim` line of `text` from its listed rows, with
/// the same preimage the checker uses, so a forged receipt is wrong in one way only.
fn reclaim(text: &str) -> String {
    let rows: Vec<&str> = text.lines().filter(|l| l.starts_with("claim ")).collect();
    let mut out = String::new();
    for line in text.lines() {
        if line.starts_with("brick-claim ") {
            let mut w: Vec<String> = line.split(' ').map(str::to_string).collect();
            let mut pre = format!("brick-claim-sha 1\nkind {}\n", w[8]);
            for id in w[10].split(',') {
                let row = rows
                    .iter()
                    .find(|r| r.split(' ').nth(1) == Some(id))
                    .unwrap_or_else(|| panic!("{id} is not a row"));
                pre.push_str(row);
                pre.push('\n');
            }
            w[12] = format!("sha256:{}", sha256_hex(pre.as_bytes()));
            out.push_str(&w.join(" "));
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}

/// `text` with the first line containing `needle` rewritten by `f`.
fn edit_line(text: &str, needle: &str, f: impl Fn(&str) -> String) -> String {
    let line = text
        .lines()
        .find(|l| l.contains(needle))
        .unwrap_or_else(|| panic!("no line with {needle}"));
    text.replacen(line, &f(line), 1)
}

fn brick_set(file: &str, text: &str) -> (String, Vec<(String, String)>) {
    with_receipt(file, &reclaim(text))
}

const ADDER_FILE: &str = "receipts/brick-ripple-adder.txt";
const COUNTER_FILE: &str = "receipts/brick-mod3-counter.txt";

#[test]
fn the_unforged_receipts_survive_reclaim_unchanged() {
    for f in [ADDER_FILE, COUNTER_FILE] {
        assert_eq!(reclaim(&fixture(f)), fixture(f), "{f}");
    }
}

#[test]
fn a_manifest_citation_must_equal_the_receipts_brick_cite() {
    let manifest = fixture("evidence/hw-claims.json");
    let set = pinned();
    let adder_sha = "27ecd4a5cfca69481a9a50d4922a208e2705058f49c67a74c8f7eda112a8109b";
    let counter_sha = "5abc3f897f794e4a1631bee9f96cb6ef3488161d084254c495d6de427b72ae14";
    assert!(manifest.contains(adder_sha) && manifest.contains(counter_sha));
    let differs = |m: String| {
        let e = cross_check(&m, &set).unwrap_err().0;
        assert!(e.contains("differs from the receipt's brick-cite"), "{e}");
    };
    // A claim_sha that is well formed but is the other brick's.
    differs(manifest.replacen(
        &format!("\"claim_sha\": \"sha256:{adder_sha}\""),
        &format!("\"claim_sha\": \"sha256:{counter_sha}\""),
        1,
    ));
    // A relies list that is a well-formed subset (the rung is computed from it).
    differs(manifest.replacen(
        "\"relies\": [\"gate/brick/ripple-adder/width4/exhaustive\", \"gate/brick/ripple-adder/width4/miter\"]",
        "\"relies\": [\"gate/brick/ripple-adder/width4/miter\"]",
        1,
    ));
    // Another version of the same brick.
    differs(manifest.replacen(
        "\"brick\": \"ripple-adder\", \"version\": \"v1\"",
        "\"brick\": \"ripple-adder\", \"version\": \"v2\"",
        1,
    ));
}

#[test]
fn a_row_no_brick_claim_covers_is_refused() {
    let text = fixture(ADDER_FILE);
    let extra = edit_line(&text, "/miter ", |l| {
        l.replacen("ripple-adder/width4", "other-adder/width4", 1)
            .replacen("brick ripple-adder", "brick other-adder", 1)
    });
    let row = extra.lines().find(|l| l.contains("other-adder")).unwrap();
    let forged = text.replacen("brick-claim ", &format!("{row}\nbrick-claim "), 1);
    let (m, set) = brick_set(ADDER_FILE, &forged);
    refused(&m, &set, "no brick-claim line covers");
}

#[test]
fn a_comb_claim_whose_miter_is_not_a_block_row_is_refused() {
    let text = fixture(ADDER_FILE);
    let bmc_label =
        "bounded_model_check_to_4_clocks_after_reset,_DRAT_certificate_checked_by_drat-check";
    for kind in ["refine", "bmc", "reset-second-form"] {
        let forged = edit_line(&text, "/miter ", |l| {
            if kind == "bmc" {
                // A whole bmc row: kind, bound and label agree.
                let (head, tail) = l.split_once(" label ").unwrap();
                let (_, tail) = tail.split_once(" kind block bounded - ").unwrap();
                format!("{head} label {bmc_label} kind bmc bounded 4 {tail}")
            } else {
                l.replacen("kind block", &format!("kind {kind}"), 1)
            }
        });
        let (m, set) = brick_set(ADDER_FILE, &forged);
        refused(&m, &set, "a comb brick has a reset, invariant or step row");
    }
}

#[test]
fn a_step_row_must_cite_a_reset_and_every_invariant_base() {
    let text = fixture(COUNTER_FILE);
    let base = "gate/brick/mod3-counter/states3/inv/base";
    let reset = "gate/brick/mod3-counter/states3/reset";
    for drop in [base, reset] {
        let forged = edit_line(&text, "kind step-equiv", |l| {
            let (head, cites) = l.split_once(" cites ").unwrap();
            let (cites, brick) = cites.split_once(" brick ").unwrap();
            let kept: Vec<&str> = cites.split(',').filter(|c| *c != drop).collect();
            format!("{head} cites {} brick {brick}", kept.join(","))
        });
        let (m, set) = brick_set(COUNTER_FILE, &forged);
        refused(
            &m,
            &set,
            "a step row must cite a reset and every invariant base",
        );
    }
}

#[test]
fn invariant_bases_must_equal_invariant_steps() {
    let text = fixture(COUNTER_FILE);
    let step = "gate/brick/mod3-counter/states3/inv/step";
    // Drop the invariant step row (and its listing): its base has no step.
    let mut forged: String = text
        .lines()
        .filter(|l| !l.starts_with(&format!("claim {step} ")))
        .map(|l| format!("{l}\n"))
        .collect();
    forged = edit_line(&forged, "brick-claim ", |l| {
        l.replacen(&format!("{step},"), "", 1)
    });
    // The step row still cites the removed row; take that out as well so only the pairing is wrong.
    forged = edit_line(&forged, "kind step-equiv", |l| {
        l.replacen(&format!("{step},"), "", 1)
    });
    let (m, set) = brick_set(COUNTER_FILE, &forged);
    refused(&m, &set, "an invariant base has no step or the reverse");
    // The same the other way round: the base row is gone and its step stays.
    let base = "gate/brick/mod3-counter/states3/inv/base";
    let mut forged: String = text
        .lines()
        .filter(|l| !l.starts_with(&format!("claim {base} ")))
        .map(|l| format!("{l}\n"))
        .collect();
    forged = edit_line(&forged, "brick-claim ", |l| {
        l.replacen(&format!("{base},"), "", 1)
    });
    forged = edit_line(&forged, "kind step-equiv", |l| {
        l.replacen(&format!("{base},"), "", 1)
    });
    let (m, set) = brick_set(COUNTER_FILE, &forged);
    refused(&m, &set, "an invariant base has no step or the reverse");
}

#[test]
fn the_rows_of_one_claim_must_agree_on_the_contract_digest() {
    let text = fixture(COUNTER_FILE);
    let forged = edit_line(&text, "/inv/base ", |l| {
        l.replacen(
            "contract -",
            &format!("contract sha256:{}", "7".repeat(64)),
            1,
        )
    });
    let (m, set) = brick_set(COUNTER_FILE, &forged);
    refused(&m, &set, "the rows disagree on the contract digest");
}

#[test]
fn the_manifest_of_a_chip_cannot_be_for_the_chip_token_brick() {
    let text = fixture(ADDER_FILE);
    let manifest = format!(
        "{{\"schema\": \"hw-claims-v1\", \"chip\": \"brick\", \"receipts\": [{{\"file\": \"{ADDER_FILE}\", \"sha256\": \"{}\"}}], \"claims\": []}}",
        sha256_hex(text.as_bytes())
    );
    refused(
        &manifest,
        &[(ADDER_FILE.to_string(), text)],
        "cannot itself be for the chip token `brick`",
    );
}

#[test]
fn the_same_brick_key_in_two_pinned_receipts_is_refused() {
    let adder = fixture(ADDER_FILE);
    let twin = "receipts/brick-ripple-adder-copy.txt";
    let mut set = pinned();
    set.push((twin.to_string(), adder.clone()));
    let manifest = fixture("evidence/hw-claims.json").replacen(
        "\n  ],\n  \"claims\"",
        &format!(
            ",\n    {{\"file\": \"{twin}\", \"sha256\": \"{}\"}}\n  ],\n  \"claims\"",
            sha256_hex(adder.as_bytes())
        ),
        1,
    );
    refused(&manifest, &set, "claimed in two pinned brick receipts");
}

#[test]
fn brick_cite_lines_are_strictly_ascending_by_key() {
    let chip = fixture("receipts/chip.txt");
    let cites: Vec<&str> = chip
        .lines()
        .filter(|l| l.starts_with("brick-cite "))
        .collect();
    let swapped = chip.replacen(
        &format!("{}\n{}\n", cites[0], cites[1]),
        &format!("{}\n{}\n", cites[1], cites[0]),
        1,
    );
    assert!(parse_receipt_full(&swapped)
        .unwrap_err()
        .0
        .contains("strictly ascending"));
    let doubled = chip.replacen(cites[0], &format!("{}\n{}", cites[0], cites[0]), 1);
    assert!(parse_receipt_full(&doubled)
        .unwrap_err()
        .0
        .contains("strictly ascending"));
}

#[test]
fn the_header_lines_and_the_chip_token_have_their_grammar() {
    let adder = fixture(ADDER_FILE);
    for (from, to) in [
        ("budget route", "budget fast"),
        ("conflicts 50000", "conflicts 050000"),
        ("check-work 2147483648", "check-work -"),
        ("enum-bits 30", "enum-bits x"),
    ] {
        let e = parse_receipt_full(&adder.replace(from, to)).unwrap_err().0;
        assert!(
            e.contains("budget and enum-bits lines are malformed"),
            "{to}: {e}"
        );
    }
    for chip in ["Brick", "-brick", "a b", "proved-chip", &"a".repeat(65)] {
        let forged = adder.replacen("chip brick", &format!("chip {chip}"), 1);
        let e = parse_receipt_full(&forged).unwrap_err().0;
        assert!(e.contains("plain chip name"), "{chip}: {e}");
    }
}

#[test]
fn a_brick_id_has_at_most_sixteen_non_empty_segments_and_no_dot_segments() {
    let row = fixture(ADDER_FILE)
        .lines()
        .find(|l| l.contains("/miter "))
        .unwrap()
        .to_string();
    assert!(parse_row(&row).is_ok());
    let id = "gate/brick/ripple-adder/width4/miter";
    let seventeen = format!("gate/brick/ripple-adder/width4/{}miter", "s/".repeat(12));
    assert_eq!(seventeen.split('/').count(), 17);
    for bad in [
        seventeen.as_str(),
        "gate/brick/ripple-adder/width4//miter",
        "gate/brick/ripple-adder/width4/./miter",
        "gate/brick/ripple-adder/width4/../miter",
        "gate/brick/ripple-adder/width4/miter/",
    ] {
        let e = parse_row(&row.replacen(id, bad, 1)).unwrap_err().0;
        assert!(e.contains("none empty"), "{bad}: {e}");
    }
    // Sixteen segments is the most.
    let sixteen = format!("gate/brick/ripple-adder/width4/{}miter", "s/".repeat(11));
    assert_eq!(sixteen.split('/').count(), 16);
    assert!(parse_row(&row.replacen(id, &sixteen, 1)).is_ok());
}

#[test]
fn a_chip_receipt_holds_no_brick_family_row() {
    let chip = fixture("receipts/chip.txt");
    let forged = chip.replace("gate/demo/adder/miter", "gate/brick/adder/miter");
    let e = parse_receipt_full(&forged).unwrap_err().0;
    assert!(e.contains("brick id family"), "{e}");
}

#[test]
fn a_citation_must_rely_on_the_rows_its_relied_rows_cite() {
    let chip = fixture("receipts/chip.txt");
    let base = "gate/brick/mod3-counter/states3/inv/base";
    let forged = edit_line(&chip, "brick-cite mod3-counter", |l| {
        l.replacen(&format!("{base},"), "", 1)
    });
    assert_ne!(forged, chip);
    let (m, set) = with_receipt("receipts/chip.txt", &forged);
    refused(&m, &set, "which it does not rely on");
}

// -------------------------------------------- one isolating negative test per refusal (M3) --
//
// Every test below forges one thing and asserts the message of the one check that refuses it.
// Each was proved by deleting that check once and watching the test fail.

/// The row of the adder receipt whose id ends with `tail`.
fn adder_row(tail: &str) -> String {
    fixture(ADDER_FILE)
        .lines()
        .find(|l| l.starts_with("claim ") && l.split(' ').nth(1).is_some_and(|i| i.ends_with(tail)))
        .unwrap()
        .to_string()
}

/// A row without its seven brick words.
fn without_brick_words(row: &str) -> String {
    row.rsplit_once(" brick ").unwrap().0.to_string()
}

/// The adder's `brick-claim` and the chip's adder `brick-cite`, as lines.
fn adder_claim_line() -> String {
    fixture(ADDER_FILE)
        .lines()
        .find(|l| l.starts_with("brick-claim "))
        .unwrap()
        .to_string()
}
fn adder_cite_line() -> String {
    fixture("receipts/chip.txt")
        .lines()
        .find(|l| l.starts_with("brick-cite ripple-adder"))
        .unwrap()
        .to_string()
}

fn err_of<T>(r: Result<T, HwError>) -> String {
    match r {
        Ok(_) => panic!("accepted"),
        Err(e) => e.0,
    }
}

#[test]
fn a_brick_name_with_a_forbidden_word_is_refused() {
    let claim = adder_claim_line();
    assert!(parse_brick_claim(&claim).is_ok());
    for name in ["proved-adder", "adder-verified", "silicon"] {
        let e = err_of(parse_brick_claim(&claim.replacen("ripple-adder", name, 1)));
        assert!(
            e.contains("the name is not lowercase kebab-case"),
            "{name}: {e}"
        );
    }
    // The same word is no harm to its neighbours: `improved` is not `proved`.
    let ok = claim.replacen("ripple-adder", "improved-adder", 1);
    assert!(!err_of(parse_brick_claim(&ok)).contains("kebab"));
}

#[test]
fn params_must_be_sorted_unique_and_free_of_forbidden_words() {
    let mk = |params: &str| {
        let alnum: String = params.chars().filter(char::is_ascii_alphanumeric).collect();
        let slug = if alnum.len() <= 40 {
            alnum
        } else {
            sha256_hex(params.as_bytes())[..12].to_string()
        };
        let prefix = format!("gate/brick/ripple-adder/{slug}");
        format!(
            "brick-claim ripple-adder v1 params {params} module-sha hnlf-sha256:{} kind comb requires {prefix}/miter claim-sha sha256:{}",
            "1".repeat(64),
            "2".repeat(64)
        )
    };
    assert!(parse_brick_claim(&mk("a=1;b=2")).is_ok());
    for bad in [
        "b=2;a=1",
        "a=1;a=2",
        "a=01",
        "a=",
        "A=1",
        "a=1;b=proved",
        "a=verified",
        "proved=1",
        "a=shipped",
        "a=certified_correct",
        "a=proof_of_correctness",
    ] {
        let e = err_of(parse_brick_claim(&mk(bad)));
        assert!(e.contains("the params are not canonical"), "{bad}: {e}");
    }
    // `improved` is not `proved`, `unverified` is not `verified`.
    assert!(parse_brick_claim(&mk("a=improved;b=unverified")).is_ok());
    // A value that is a digest is fine.
    assert!(parse_brick_claim(&mk(&format!("a=sha256:{}", "3".repeat(64)))).is_ok());
    // 512 bytes is the cap: 513 is refused for being long, nothing else.
    let long = |n: usize| format!("a={}", "x".repeat(n - 2));
    assert_eq!(long(512).len(), 512);
    assert!(parse_brick_claim(&mk(&long(512))).is_ok());
    let e = err_of(parse_brick_claim(&mk(&long(513))));
    assert!(e.contains("the params are not canonical"), "{e}");
}

#[test]
fn a_listed_id_with_a_dot_dot_segment_or_outside_the_family_is_refused() {
    let claim = adder_claim_line();
    let miter = "gate/brick/ripple-adder/width4/miter";
    for id in [
        "gate/brick/ripple-adder/width4/../miter",
        "gate/brick/ripple-adder/width4//miter",
        "gate/brick/ripple-adder/width5/miter",
        "gate/brick/ripple-adder/width4/",
    ] {
        let e = err_of(parse_brick_claim(&claim.replace(miter, id)));
        assert!(e.contains("outside the brick's id family"), "{id}: {e}");
    }
}

#[test]
fn a_list_has_at_most_sixty_four_ids_and_is_strictly_ascending() {
    let cite = adder_cite_line();
    let relies = cite.rsplit(' ').next().unwrap();
    let ids = |n: usize| -> String {
        (0..n)
            .map(|i| format!("gate/brick/ripple-adder/width4/a{i:02}"))
            .collect::<Vec<_>>()
            .join(",")
    };
    assert!(parse_brick_cite(&cite.replace(relies, &ids(64))).is_ok());
    let e = err_of(parse_brick_cite(&cite.replace(relies, &ids(65))));
    assert!(e.contains("more than 64 ids"), "{e}");
    // Out of order, and a repeat.
    let a = "gate/brick/ripple-adder/width4/a";
    let b = "gate/brick/ripple-adder/width4/b";
    for list in [format!("{b},{a}"), format!("{a},{a}")] {
        let e = err_of(parse_brick_cite(&cite.replace(relies, &list)));
        assert!(e.contains("ids are strictly ascending"), "{list}: {e}");
    }
    assert!(parse_brick_cite(&cite.replace(relies, &format!("{a},{b}"))).is_ok());
}

#[test]
fn the_block_kind_belongs_to_a_brick_row_with_no_bound_and_no_cites() {
    let row = adder_row("/miter");
    assert!(parse_row(&row).is_ok());
    // Without the seven brick words.
    let e = err_of(parse_row(&without_brick_words(&row)));
    assert!(e.contains("the kind block is for a brick row"), "{e}");
    // With a citation of its own.
    let e = err_of(parse_row(&row.replacen(
        "cites -",
        "cites gate/brick/ripple-adder/width4/exhaustive",
        1,
    )));
    assert!(e.contains("the kind block is for a brick row"), "{e}");
}

#[test]
fn a_row_line_has_a_length_cap_and_a_cites_cap() {
    let row = adder_row("/miter");
    // MAX_LINE is 8192 bytes: the same row padded past it is `too long`, not malformed.
    let e = err_of(parse_row(&format!("{row} {}", "x".repeat(8192))));
    assert!(e.contains("a receipt line is too long"), "{e}");
    // Cites: 256 ids are the most. (A refine row of the committed Ingot-4 receipt.)
    let dir =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../programs/rust/ingot4-proofs/receipts");
    let cpu = fs::read_to_string(dir.join("cpu.txt")).unwrap();
    let refine = cpu.lines().find(|l| l.contains("kind refine")).unwrap();
    let (head, tail) = refine.split_once(" cites ").unwrap();
    assert_eq!(tail.split(',').count(), 3);
    let many = |n: usize| {
        (0..n)
            .map(|i| format!("a{i:03}"))
            .collect::<Vec<_>>()
            .join(",")
    };
    assert!(parse_row(&format!("{head} cites {}", many(256))).is_ok());
    let e = err_of(parse_row(&format!("{head} cites {}", many(257))));
    assert!(e.contains("cites is a list of"), "{e}");
}

#[test]
fn a_receipt_holds_at_most_4096_rows_and_4_mib() {
    let adder = fixture(ADDER_FILE);
    let head: String = adder.lines().take(4).map(|l| format!("{l}\n")).collect();
    let row = adder_row("/miter");
    let rows = |n: usize| format!("{head}{}end\n", format!("{row}\n").repeat(n));
    // 4096 copies pass the count and fall to the duplicate-id check; 4097 stop at the count.
    let e = err_of(parse_receipt_full(&rows(4096)));
    assert!(e.contains("a row id appears twice"), "{e}");
    let e = err_of(parse_receipt_full(&rows(4097)));
    assert!(e.contains("too many rows"), "{e}");
    // The byte cap comes first.
    let e = err_of(parse_receipt_full(&format!(
        "{adder}{}",
        " ".repeat(4 * 1024 * 1024)
    )));
    assert!(e.contains("at most 4 MiB"), "{e}");
}

#[test]
fn a_brick_receipt_cites_nothing_and_every_row_has_the_trailer() {
    let adder = fixture(ADDER_FILE);
    // A brick-cite line in a brick receipt.
    let with_cite = adder.replacen("end\n", &format!("{}\nend\n", adder_cite_line()), 1);
    let e = err_of(parse_receipt_full(&with_cite));
    assert!(e.contains("cites nothing"), "{e}");
    // A row with no trailer (and an id outside the brick family, so only the trailer is wrong).
    let plain = without_brick_words(&adder_row("/exhaustive"))
        .split(" kind ")
        .next()
        .unwrap()
        .replacen(
            "gate/brick/ripple-adder/width4/exhaustive",
            "gate/other/exhaustive",
            1,
        );
    let forged = adder.replacen(&adder_row("/exhaustive"), &plain, 1);
    let e = err_of(parse_receipt_full(&forged));
    assert!(e.contains("the brick trailer on every row"), "{e}");
}

#[test]
fn a_chip_receipt_holds_no_brick_claim_line_and_no_brick_trailer() {
    let chip = fixture("receipts/chip.txt");
    let with_claim = chip.replacen(
        "brick-cite ",
        &format!("{}\nbrick-cite ", adder_claim_line()),
        1,
    );
    let e = err_of(parse_receipt_full(&with_claim));
    assert!(e.contains("belong to the chip token `brick`"), "{e}");
    // A tagged row (with an id of the family, as a brick row has it).
    let with_row = chip.replacen(
        "brick-cite ",
        &format!("{}\nbrick-cite ", adder_row("/miter")),
        1,
    );
    let e = err_of(parse_receipt_full(&with_row));
    assert!(e.contains("belong to the chip token `brick`"), "{e}");
}

#[test]
fn a_comb_miter_must_be_a_sat_drat_row() {
    // The `exhaustive` row (enumerated), renamed `miter`, and the real miter removed.
    let adder = fixture(ADDER_FILE);
    let miter = adder_row("/miter");
    let exhaustive = adder_row("/exhaustive");
    let renamed = exhaustive.replacen("width4/exhaustive", "width4/miter", 1);
    let forged: String = adder
        .lines()
        .filter(|l| *l != miter)
        .map(|l| {
            if l == exhaustive {
                renamed.clone()
            } else if l.starts_with("brick-claim ") {
                l.replace(
                    "gate/brick/ripple-adder/width4/exhaustive,gate/brick/ripple-adder/width4/miter",
                    "gate/brick/ripple-adder/width4/miter",
                )
            } else {
                l.to_string()
            }
        })
        .map(|l| format!("{l}\n"))
        .collect();
    let (m, set) = brick_set(ADDER_FILE, &forged);
    refused(
        &m,
        &set,
        "the required obligation gate/brick/ripple-adder/width4/miter is missing",
    );
}

#[test]
fn a_seq_brick_needs_a_reset_and_a_sat_drat_functional_row() {
    let text = fixture(COUNTER_FILE);
    let reset = "gate/brick/mod3-counter/states3/reset";
    let miter = "gate/brick/mod3-counter/states3/step/miter";
    let exhaustive = "gate/brick/mod3-counter/states3/step/exhaustive";
    let line_of = |id: &str| {
        text.lines()
            .find(|l| l.starts_with(&format!("claim {id} ")))
            .unwrap()
            .to_string()
    };
    let drop_from_claim = |l: &str, id: &str| {
        if l.starts_with("brick-claim ") {
            l.replacen(&format!(",{id}"), "", 1)
                .replacen(&format!("{id},"), "", 1)
        } else {
            l.to_string()
        }
    };
    let wanted = "a seq brick needs a reset row and a step row";
    // No functional row at all: both step rows are gone (and the claim stops listing them).
    let forged: String = text
        .lines()
        .filter(|l| *l != line_of(miter) && *l != line_of(exhaustive))
        .map(|l| {
            format!(
                "{}\n",
                drop_from_claim(&drop_from_claim(l, miter), exhaustive)
            )
        })
        .collect();
    let (m, set) = brick_set(COUNTER_FILE, &forged);
    refused(&m, &set, wanted);
    // The only step row is an enumerated `block` row named `miter`: it is not a SAT row.
    let enumerated = line_of(exhaustive)
        .replacen("step/exhaustive", "step/miter", 1)
        .replacen("kind step-equiv", "kind block", 1);
    let enumerated = {
        let (head, tail) = enumerated.split_once(" cites ").unwrap();
        let (_, brick) = tail.split_once(" brick ").unwrap();
        format!("{head} cites - brick {brick}")
    };
    let forged: String = text
        .lines()
        .filter(|l| *l != line_of(exhaustive))
        .map(|l| {
            let l = if l == line_of(miter) {
                enumerated.clone()
            } else {
                l.to_string()
            };
            format!("{}\n", drop_from_claim(&l, exhaustive))
        })
        .collect();
    let (m, set) = brick_set(COUNTER_FILE, &forged);
    refused(&m, &set, wanted);
    // No reset row: the claim loses it, and the step rows no longer cite it.
    let strip = |l: &str| {
        l.replacen(&format!(",{reset}"), "", 1)
            .replacen(&format!("{reset},"), "", 1)
    };
    let forged: String = text
        .lines()
        .filter(|l| *l != line_of(reset))
        .map(|l| format!("{}\n", strip(l)))
        .collect();
    let (m, set) = brick_set(COUNTER_FILE, &forged);
    refused(&m, &set, wanted);
}

// ------------------------------------------------------ the manifest's brick_cites reader --

fn cites_of(manifest: &str) -> Result<Vec<hardware_receipts::ManifestCite>, HwError> {
    manifest_brick_cites(&JsonValue::parse(manifest).expect("json"))
}

const ADDER_ENTRY_RELIES: &str =
    "\"relies\": [\"gate/brick/ripple-adder/width4/exhaustive\", \"gate/brick/ripple-adder/width4/miter\"]";

#[test]
fn a_brick_cites_entry_has_exactly_its_keys_and_a_string_version() {
    let manifest = fixture("evidence/hw-claims.json");
    assert_eq!(cites_of(&manifest).unwrap().len(), 2);
    let wanted = "an entry needs exactly brick, version";
    let edits: [(&str, &str); 9] = [
        (
            "\"version\": \"v1\", \"params\": \"width=4\"",
            "\"version\": 1, \"params\": \"width=4\"",
        ),
        (
            "\"version\": \"v1\", \"params\": \"width=4\"",
            "\"version\": 1.0, \"params\": \"width=4\"",
        ),
        (
            "\"version\": \"v1\", \"params\": \"width=4\"",
            "\"version\": 1e0, \"params\": \"width=4\"",
        ),
        (
            "\"version\": \"v1\", \"params\": \"width=4\"",
            "\"version\": \"v01\", \"params\": \"width=4\"",
        ),
        (
            "\"version\": \"v1\", \"params\": \"width=4\"",
            "\"version\": \"v0\", \"params\": \"width=4\"",
        ),
        (
            "\"version\": \"v1\", \"params\": \"width=4\"",
            "\"version\": \"v4294967296\", \"params\": \"width=4\"",
        ),
        (
            "\"label\": \"pinned\", \"requires\": 2}",
            "\"label\": \"pinned\", \"requires\": 2, \"note\": 1}",
        ),
        (
            "\"label\": \"pinned\", \"requires\": 2}",
            "\"label\": \"pinned\"}",
        ),
        (
            "\"label\": \"pinned\", \"requires\": 2}",
            "\"label\": \"pinned\", \"requires\": 0}",
        ),
    ];
    for (from, to) in edits {
        assert!(manifest.contains(from), "{from}");
        let e = err_of(cites_of(&manifest.replacen(from, to, 1)));
        assert!(e.contains(wanted), "{to}: {e}");
    }
    // `requires` above 64, and a `requires` below the number of relied ids.
    let e = err_of(cites_of(&manifest.replacen(
        "\"requires\": 2}",
        "\"requires\": 65}",
        1,
    )));
    assert!(e.contains(wanted), "{e}");
    let e = err_of(cites_of(&manifest.replacen(
        "\"requires\": 2}",
        "\"requires\": 1}",
        1,
    )));
    assert!(
        e.contains("requires is at least the number of relied ids"),
        "{e}"
    );
}

#[test]
fn a_relies_element_is_one_id_and_the_array_has_at_most_sixty_four() {
    let manifest = fixture("evidence/hw-claims.json");
    let p = "gate/brick/ripple-adder/width4";
    for list in [
        format!("[\"{p}/exhaustive,{p}/miter\"]"),
        format!("[\"{p}/exhaustive\", 7]"),
        format!("[\"{p}/exhaustive\", null]"),
    ] {
        let e = err_of(cites_of(&manifest.replacen(
            ADDER_ENTRY_RELIES,
            &format!("\"relies\": {list}"),
            1,
        )));
        assert!(
            e.contains("relies is an array of single id strings"),
            "{list}: {e}"
        );
    }
    let e = err_of(cites_of(&manifest.replacen(
        ADDER_ENTRY_RELIES,
        "\"relies\": []",
        1,
    )));
    assert!(e.contains("relies holds 1 to 64 ids"), "{e}");
    let many = |n: usize| {
        let ids: Vec<String> = (0..n).map(|i| format!("\"{p}/a{i:02}\"")).collect();
        format!("\"relies\": [{}]", ids.join(", "))
    };
    let at = |n: usize| {
        manifest.replacen(ADDER_ENTRY_RELIES, &many(n), 1).replacen(
            "\"requires\": 2}",
            "\"requires\": 64}",
            1,
        )
    };
    assert!(cites_of(&at(64)).is_ok());
    let e = err_of(cites_of(&at(65)));
    assert!(e.contains("relies holds 1 to 64 ids"), "{e}");
}

#[test]
fn a_brick_cites_array_has_at_most_4096_entries() {
    let manifest = fixture("evidence/hw-claims.json");
    let entry = manifest
        .lines()
        .find(|l| l.contains("\"brick\": \"ripple-adder\""))
        .unwrap()
        .trim()
        .trim_end_matches(',')
        .to_string();
    let doc = |n: usize| {
        format!(
            "{{\"brick_cites\": [{}]}}",
            vec![entry.as_str(); n].join(",")
        )
    };
    assert_eq!(cites_of(&doc(4096)).unwrap().len(), 4096);
    let e = err_of(cites_of(&doc(4097)));
    assert!(e.contains("too many entries"), "{e}");
}

#[test]
fn a_manifest_entry_with_a_forbidden_word_in_its_params_is_refused() {
    let manifest = fixture("evidence/hw-claims.json");
    // (`improved` is not `proved`: the entry is refused for its ids, not for its params.)
    let e = err_of(cites_of(&manifest.replacen("width=4", "width=improved", 1)));
    assert!(!e.contains("name or params are not canonical"), "{e}");
    let e = err_of(cites_of(&manifest.replacen("width=4", "width=verified", 1)));
    assert!(e.contains("name or params are not canonical"), "{e}");
    let e = err_of(cites_of(&manifest.replacen(
        "\"ripple-adder\"",
        "\"proved-adder\"",
        1,
    )));
    assert!(e.contains("name or params are not canonical"), "{e}");
}

// ----------------------------------------------------------- reliance and the report side --

#[test]
fn a_citation_must_rely_on_at_least_what_its_kind_needs() {
    let chip = fixture("receipts/chip.txt");
    let p = "gate/brick/ripple-adder/width4";
    // comb: the miter row.
    let forged = edit_line(&chip, "brick-cite ripple-adder", |l| {
        l.replace(
            &format!("{p}/exhaustive,{p}/miter"),
            &format!("{p}/exhaustive"),
        )
    });
    assert_ne!(forged, chip);
    let (m, set) = with_receipt("receipts/chip.txt", &forged);
    refused(
        &m,
        &set,
        "relies on less than its comb claim needs at least",
    );
    // seq: the functional step rows (the reset and the invariants alone are not the brick).
    let q = "gate/brick/mod3-counter/states3";
    let forged = edit_line(&chip, "brick-cite mod3-counter", |l| {
        l.replace(&format!(",{q}/step/exhaustive"), "")
            .replace(&format!(",{q}/step/miter"), "")
    });
    assert_ne!(forged, chip);
    let (m, set) = with_receipt("receipts/chip.txt", &forged);
    refused(&m, &set, "relies on less than its seq claim needs at least");
}

#[test]
fn an_invariant_base_pairs_with_the_step_of_the_same_stem_by_exact_id() {
    // `inv/base` with a step of another name is not a pair, even when the counts agree.
    let text = fixture(COUNTER_FILE);
    let q = "gate/brick/mod3-counter/states3";
    let forged = text
        .replace(&format!("{q}/inv/step"), &format!("{q}/inw/step"))
        .lines()
        .map(|l| {
            if l.starts_with("brick-claim ") {
                // Keep the listing ascending: inv/base < inw/step < reset.
                l.to_string()
            } else {
                l.to_string()
            }
        })
        .map(|l| format!("{l}\n"))
        .collect::<String>();
    let (m, set) = brick_set(COUNTER_FILE, &forged);
    refused(&m, &set, "an invariant base has no step or the reverse");
}

#[test]
fn bounded_goes_with_the_kind_bmc_and_its_label() {
    // A chip row of the committed Ingot-4 receipt, made into a bmc row by hand.
    let dir =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../programs/rust/ingot4-proofs/receipts");
    let cpu = fs::read_to_string(dir.join("cpu.txt")).unwrap();
    let reset = cpu.lines().find(|l| l.contains("kind reset ")).unwrap();
    let label = reset
        .split(' ')
        .skip_while(|w| *w != "label")
        .nth(1)
        .unwrap();
    let (head, tail) = reset.split_once(" kind reset ").unwrap();
    assert!(tail.starts_with("bounded - cites -"));
    let bmc_label = |n: u32| {
        format!(
            "bounded_model_check_to_{n}_clocks_after_reset,_DRAT_certificate_checked_by_drat-check"
        )
    };
    let bmc = |bounded: &str, kind: &str, lab: &str| {
        let head = head.replacen(label, lab, 1);
        format!("{head} kind {kind} bounded {bounded} cites -")
    };
    let wanted = "bounded and the bmc label go with the kind bmc, and agree";
    // N = 4 agrees; the same row passes only when label, kind and bound all say so.
    assert!(parse_row(&bmc("4", "bmc", &bmc_label(4))).is_ok());
    // N = 0 is not a bound: the label does not read as a bmc label at all.
    let e = err_of(parse_row(&bmc("0", "bmc", &bmc_label(0))));
    assert!(
        e.contains("the control, witness, diff-start or label is malformed"),
        "{e}"
    );
    assert!(parse_row(&bmc("1", "bmc", &bmc_label(1))).is_ok());
    for row in [
        bmc("5", "bmc", &bmc_label(4)),
        bmc("-", "bmc", &bmc_label(4)),
        bmc("4", "reset", &bmc_label(4)),
        bmc("4", "reset", label),
        bmc("4", "bmc", label),
        // Neither the bound nor the kind differ from the label's word: the label alone is odd.
        bmc("-", "bmc", label),
        bmc("-", "reset", &bmc_label(4)),
    ] {
        let e = err_of(parse_row(&row));
        assert!(e.contains(wanted), "{row}: {e}");
    }
}

// ------------------------------------------------------------ the full path and the caps --

/// The report of `manifest` over the fixture receipts, in a scratch repository with the real
/// trust files (the path `check` takes).
fn run_report(
    manifest: &str,
    tag: &str,
) -> Result<coding_adventures_ca_assurance_report::hardware::HwReport, HwError> {
    let root = std::env::temp_dir().join(format!("brick-cite-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let dst = root.join("code/assumptions");
    fs::create_dir_all(&dst).unwrap();
    for f in [
        "catalogue-v1.json",
        "evidence-kinds.json",
        "non-claims.json",
    ] {
        fs::copy(real_root().join("code/assumptions").join(f), dst.join(f)).unwrap();
    }
    fs::copy(real_root().join(PROPOSAL_PATH), root.join(PROPOSAL_PATH)).unwrap();
    let pkg = root.join("pkg");
    fs::create_dir_all(pkg.join("evidence")).unwrap();
    fs::create_dir_all(pkg.join("receipts")).unwrap();
    fs::write(pkg.join("evidence/hw-claims.json"), manifest).unwrap();
    for f in FILES {
        fs::write(pkg.join(f), fixture(f)).unwrap();
    }
    let r = check_hw_claims_at(&root, &pkg, &pkg.join("evidence/hw-claims.json"), &FILES);
    let _ = fs::remove_dir_all(&root);
    r
}

#[test]
fn a_relied_id_must_be_a_row_of_the_manifest() {
    let manifest = fixture("evidence/hw-claims.json");
    run_report(&manifest, "ok").expect("the fixture passes");
    // The citation relies on one more id of the brick's family than the manifest has as a row.
    let p = "gate/brick/ripple-adder/width4";
    let forged = manifest
        .replacen(
            ADDER_ENTRY_RELIES,
            &format!("\"relies\": [\"{p}/exhaustive\", \"{p}/miter\", \"{p}/zzz\"]"),
            1,
        )
        .replacen("\"requires\": 2}", "\"requires\": 3}", 1);
    let e = err_of(run_report(&forged, "row"));
    assert!(e.contains("which is not a row of the manifest"), "{e}");
}

#[test]
fn at_most_256_receipts_are_pinned_and_a_long_name_is_echoed_short() {
    let names: Vec<String> = (0..257).map(|i| format!("receipts/r{i:03}.txt")).collect();
    let manifest = |n: usize| {
        let files: Vec<String> = names[..n]
            .iter()
            .map(|f| format!("{{\"file\": \"{f}\", \"sha256\": \"{}\"}}", "0".repeat(64)))
            .collect();
        format!(
            "{{\"chip\": \"demo\", \"receipts\": [{}]}}",
            files.join(",")
        )
    };
    let pinned = |n: usize| -> Vec<(String, String)> {
        names[..n]
            .iter()
            .map(|f| (f.clone(), String::new()))
            .collect()
    };
    let e = err_of(cross_check(&manifest(257), &pinned(257)));
    assert!(e.contains("more than 256 pinned receipts"), "{e}");
    // 256 pass the cap and meet the digest of the first (empty) file instead.
    let e = err_of(cross_check(&manifest(256), &pinned(256)));
    assert!(
        e.contains("its SHA-256 is not the one the manifest lists"),
        "{e}"
    );
    // A manifest that lists a hostile, very long name is echoed at 160 characters, with no
    // control character in the message.
    let hostile = format!("receipts/{}\u{1b}[2J.txt", "x".repeat(1000));
    let m = format!(
        "{{\"chip\": \"demo\", \"receipts\": [{{\"file\": \"{}\", \"sha256\": \"{}\"}}]}}",
        hostile.replace('\u{1b}', "\\u001b"),
        "0".repeat(64)
    );
    let e = err_of(cross_check(
        &m,
        &[("receipts/a.txt".to_string(), String::new())],
    ));
    assert!(
        e.contains("the manifest does not choose its receipts"),
        "{e}"
    );
    assert!(e.len() < 600, "{}", e.len());
    assert!(!e.chars().any(char::is_control), "{e:?}");
    assert!(e.contains("..."), "{e}");
}

#[test]
fn echo_cuts_at_160_characters_and_replaces_what_is_not_printable() {
    assert_eq!(echo("plain text"), "plain text");
    assert_eq!(echo("a\nb\u{1b}c\u{e9}"), "a?b?c?");
    let long = "y".repeat(161);
    let e = echo(&long);
    assert_eq!(e.len(), 163);
    assert!(e.ends_with("..."));
    assert_eq!(echo(&"y".repeat(160)), "y".repeat(160));
}

#[test]
fn a_seq_citation_must_rely_on_a_sat_drat_functional_row_and_every_invariant() {
    // A block-shaped sequential brick: two block rows named `miter`, `step/miter` (SAT) and
    // `alt/miter` (enumerated), and no step row, so nothing cites the invariants.
    let q = "gate/brick/mod3-counter/states3";
    let text = fixture(COUNTER_FILE);
    let to_block = |l: &str| {
        let (head, tail) = l.split_once(" cites ").unwrap();
        let (_, brick) = tail.split_once(" brick ").unwrap();
        format!("{head} cites - brick {brick}").replacen("kind step-equiv", "kind block", 1)
    };
    let line_of = |id: &str| {
        text.lines()
            .find(|l| l.starts_with(&format!("claim {id} ")))
            .unwrap()
            .to_string()
    };
    let miter = line_of(&format!("{q}/step/miter"));
    let exh = line_of(&format!("{q}/step/exhaustive"));
    let alt = to_block(&exh).replacen("step/exhaustive", "alt/miter", 1);
    let forged: String = text
        .lines()
        .map(|l| {
            if l == miter {
                to_block(&miter)
            } else if l == exh {
                alt.clone()
            } else if l.starts_with("brick-claim ") {
                let mut w: Vec<String> = l.split(' ').map(str::to_string).collect();
                w[10] = ["alt/miter", "inv/base", "inv/step", "reset", "step/miter"]
                    .iter()
                    .map(|t| format!("{q}/{t}"))
                    .collect::<Vec<_>>()
                    .join(",");
                w.join(" ")
            } else {
                l.to_string()
            }
        })
        .map(|l| format!("{l}\n"))
        .collect();
    let counter = reclaim(&forged);
    let sha = counter
        .lines()
        .find(|l| l.starts_with("brick-claim "))
        .unwrap()
        .rsplit(' ')
        .next()
        .unwrap()
        .to_string();
    let rows = |ids: &[&str]| {
        ids.iter()
            .map(|t| format!("{q}/{t}"))
            .collect::<Vec<_>>()
            .join(",")
    };
    let chip_with = |relies: &str| {
        edit_line(
            &fixture("receipts/chip.txt"),
            "brick-cite mod3-counter",
            |l| {
                let mut w: Vec<String> = l.split(' ').map(str::to_string).collect();
                w[10] = sha.clone();
                w[12] = relies.to_string();
                w.join(" ")
            },
        )
    };
    let run = |relies: &str| {
        let chip = chip_with(relies);
        let (m, mut set) = with_receipt("receipts/chip.txt", &chip);
        let old = fixture(COUNTER_FILE);
        let m = m.replace(&sha256_hex(old.as_bytes()), &sha256_hex(counter.as_bytes()));
        for (name, body) in &mut set {
            if name == COUNTER_FILE {
                *body = counter.clone();
            }
        }
        cross_check(&m, &set).unwrap_err().0
    };
    let less = "relies on less than its seq claim needs at least";
    // The SAT miter relied on, with the reset and one invariant row missing the other.
    let e = run(&rows(&["alt/miter", "inv/base", "reset", "step/miter"]));
    assert!(e.contains(less), "{e}");
    // No reset row relied on.
    let e = run(&rows(&["alt/miter", "inv/base", "inv/step", "step/miter"]));
    assert!(e.contains(less), "{e}");
    // The enumerated `miter` is not a functional step row: relying on it (and the rest) is not enough.
    let e = run(&rows(&["alt/miter", "inv/base", "inv/step", "reset"]));
    assert!(e.contains(less), "{e}");
    // With the SAT miter and every invariant relied on, the minimum is met (the manifest then
    // disagrees with the forged receipt, which is a later and different refusal).
    let e = run(&rows(&[
        "alt/miter",
        "inv/base",
        "inv/step",
        "reset",
        "step/miter",
    ]));
    assert!(!e.contains(less), "{e}");
}

/// A second property of a comb brick's module (`<P>/<property>/miter`) is a required row: a claim
/// line that leaves it out is refused.
#[test]
fn a_comb_claim_must_list_the_rows_of_every_property() {
    let text = fixture(ADDER_FILE);
    let miter = text.lines().find(|l| l.contains("/miter ")).unwrap();
    let second = miter.replacen("width4/miter ", "width4/disjoint/miter ", 1);
    assert_ne!(miter, second);
    let forged = text.replacen(miter, &format!("{miter}\n{second}"), 1);
    let (m, set) = brick_set(ADDER_FILE, &forged);
    refused(&m, &set, "width4/disjoint/miter is not listed");
}

/// The `/miter` row of a further property must be a SAT row, as `<P>/miter` must.  Both receipts
/// below list the row and carry a recomputed `claim-sha`, so they differ only in its method.
/// The check is `cross_check`, the reader that re-derives brick claims.
#[test]
fn a_property_miter_row_must_be_sat_drat() {
    let text = fixture(ADDER_FILE);
    let listed = "width4/disjoint/miter";
    let claim_sha = |receipt: &str| {
        let line = receipt.lines().find(|l| l.starts_with("brick-claim "));
        line.unwrap().split(' ').nth(12).unwrap().to_string()
    };
    // Add a copy of the row holding `needle` under the second property's id and list it on the
    // claim line (`disjoint/...` sorts before `exhaustive`, and the list is strictly
    // ascending).  The chip's citation and the manifest are moved to the new `claim-sha`, so
    // nothing but the row's method can be wrong.
    let check = |needle: &str, from: &str| {
        let row = text.lines().find(|l| l.contains(needle)).unwrap();
        let second = row.replacen(from, &format!("{listed} "), 1);
        assert_ne!(row, second);
        let forged = text.replacen(row, &format!("{row}\n{second}"), 1);
        let forged = reclaim(&forged.replacen(
            "requires ",
            &format!("requires gate/brick/ripple-adder/{listed},"),
            1,
        ));
        let (old, new) = (claim_sha(&text), claim_sha(&forged));
        let (mut manifest, mut set) = with_receipt(ADDER_FILE, &forged);
        for (name, body) in &mut set {
            if name == "receipts/chip.txt" {
                let chip = body.replace(&old, &new);
                manifest =
                    manifest.replace(&sha256_hex(body.as_bytes()), &sha256_hex(chip.as_bytes()));
                *body = chip;
            }
        }
        // The manifest also states how many rows the adder's claim requires: now one more.
        let (before, after) = (
            r#""label": "pinned", "requires": 2"#,
            r#""label": "pinned", "requires": 3"#,
        );
        assert!(manifest.contains(before));
        let manifest = manifest.replace(&old, &new).replace(before, after);
        cross_check(&manifest, &set)
    };
    // The valid form: a copy of the `sat-drat` miter row.
    check("/miter ", "width4/miter ").expect("a sat-drat row");
    // The same id on an enumeration row is refused.
    let e = check("/exhaustive ", "width4/exhaustive ")
        .expect_err("an enumerated miter row")
        .0;
    assert!(
        e.contains(&format!("{listed} is missing")),
        "unexpected refusal: {e}"
    );
}
