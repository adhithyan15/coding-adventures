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
use coding_adventures_ca_assurance_report::hardware_receipts::{
    cross_check, manifest_brick_cites, parse_brick_cite, parse_brick_claim, parse_receipt,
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
    let manifest = fs::read_to_string(
        root.join("code/programs/rust/ingot4-proofs/evidence/hw-claims.json"),
    )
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
    assert!(e.contains("names a claim no pinned brick receipt holds"), "{e}");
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
    let digit = if manifest[at..].starts_with('0') { "1" } else { "0" };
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
    let survivors: BTreeSet<String> = fixture("survivors.txt")
        .lines()
        .map(str::to_string)
        .collect();
    let (mut seen, mut refused_count) = (BTreeSet::new(), 0);
    for (kind, line) in all {
        let accepted = match kind {
            "claim" => parse_brick_claim(&line).is_ok(),
            "cite" => parse_brick_cite(&line).is_ok(),
            _ => parse_row(&line).is_ok(),
        };
        if accepted {
            seen.insert(format!("{kind}\t{line}"));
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
        assert!(e.contains("budget and enum-bits lines are malformed"), "{to}: {e}");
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
