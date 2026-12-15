//! The committed brick fixture (ING05 K1b): two brick receipts, a chip receipt that cites them,
//! and the chip's evidence manifest, written by `gen` and the brick module, and read by **both**
//! parsers: this crate's and `ca-assurance-report`'s independent one.
//!
//! The files live in `ca-assurance-report/tests/fixtures/brick_cite/` because the report reads
//! them with no dependency on this crate. This test regenerates every file and compares it byte
//! for byte with the committed one (set `HW_PROOF_WRITE_BRICK_FIXTURE=1` to rewrite them), so
//! the fixture cannot go stale, and checks them with this crate's reader and verifier. The
//! report's own test (`test_brick_cites.rs`) reads the same files with its parser.
//!
//! `survivors.txt` is the agreement oracle. [`variants`] damages a line at every word (hostile
//! text, deletion, duplication, a swap, an extra word); almost every variant must be refused. The
//! few that remain valid lines (a list cut at a comma, a digest-sized change that is still a
//! digest) are listed in `survivors.txt`, and **both** parsers must accept exactly those.
#![allow(clippy::unwrap_used)]

mod common;
use common::*;
use hw_proof::brick::{
    derive_claim, parse_receipt, parse_row_line, verify_chip_cites, with_lines, BrickTag, CiteLine,
    ClaimLine,
};
use hw_proof::{BrickKind, Claim, Job, Limits};
use std::collections::BTreeSet;
use std::path::PathBuf;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../ca-assurance-report/tests/fixtures/brick_cite")
}

const ADDER: &str = "gate/brick/ripple-adder/width4";
const COUNTER: &str = "gate/brick/mod3-counter/states3";

struct Fixture {
    adder: String,
    counter: String,
    chip: String,
    manifest: String,
    survivors: String,
}

fn adder_text() -> String {
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let tag = BrickTag::new("ripple-adder", 1, "width=4", None).unwrap();
    let claim = Claim::comb(ADDER, "adder spec v1", &spec)
        .with_native(adder_native(4))
        .with_brick(tag);
    let jobs = [Job { claim, net: &net }];
    hw_proof::gen("brick", &Limits::default(), &jobs)
        .unwrap()
        .text
}

fn counter_text() -> String {
    let net = counter_spare(false);
    let (rst, not3, spec) = (RstInput, NotThree, CounterSpec);
    let tag = || BrickTag::new("mod3-counter", 1, "states=3", None).unwrap();
    let reset = Claim::reset(
        &format!("{COUNTER}/reset"),
        "reset spec",
        &rst,
        &[false, false],
    )
    .with_brick(tag());
    let inv: Claim = Claim::invariant(&format!("{COUNTER}/inv"), "inv spec", &rst)
        .with_predicate(&not3)
        .into();
    let step = Claim::step(&format!("{COUNTER}/step"), "counter spec", &spec)
        .with_inv(
            &format!("{COUNTER}/inv"),
            &format!("{COUNTER}/reset"),
            &not3,
        )
        .with_rst(&rst)
        .with_brick(tag());
    let jobs = [
        Job {
            claim: reset,
            net: &net,
        },
        Job {
            claim: inv.with_brick(tag()),
            net: &net,
        },
        Job {
            claim: step,
            net: &net,
        },
    ];
    hw_proof::gen("brick", &Limits::default(), &jobs)
        .unwrap()
        .text
}

/// The words of `line` damaged one at a time.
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

/// The rows damaged word by word: one of each shape the three receipts hold.
fn whole_rows(counter: &str, chip: &str, adder: &str) -> Vec<String> {
    let pick = |text: &str, needle: &str| -> String {
        text.lines()
            .find(|l| l.starts_with("claim ") && l.contains(needle))
            .unwrap()
            .to_string()
    };
    vec![
        pick(adder, "/miter "),
        pick(counter, "kind reset "),
        pick(counter, "kind invariant-step "),
        pick(counter, "kind step-equiv "),
        pick(chip, "gate/demo/"),
    ]
}

/// What the corpus damages: (kind tag, the line, how to ask this crate's parser).
fn corpus(counter: &str, chip: &str, adder: &str) -> Vec<(&'static str, String)> {
    let claim = counter
        .lines()
        .find(|l| l.starts_with("brick-claim "))
        .unwrap();
    let cite = chip.lines().find(|l| l.starts_with("brick-cite ")).unwrap();
    // The trailer words, after the label, of one brick row; the damaged row is the same row
    // with only that tail changed, so the 25 fields before it cannot be the reason for a refusal.
    let row = adder.lines().find(|l| l.contains("/miter ")).unwrap();
    let at = row.find(" kind ").unwrap();
    let mut out = Vec::new();
    for v in variants(claim) {
        out.push(("claim", v));
    }
    for v in variants(cite) {
        out.push(("cite", v));
    }
    for v in variants(&row[at + 1..]) {
        out.push(("tail", format!("{} {v}", &row[..at])));
    }
    // Every word of whole rows: a brick block row, and the reset, invariant and step rows of
    // the sequential brick (with its cites), and a plain row of the chip receipt.
    for whole in whole_rows(counter, chip, adder) {
        for v in variants(&whole) {
            out.push(("row", v));
        }
    }
    out
}

fn accepts(kind: &str, line: &str) -> bool {
    match kind {
        "claim" => ClaimLine::parse(line).is_ok(),
        "cite" => CiteLine::parse(line).is_ok(),
        _ => parse_row_line(line).is_ok(),
    }
}

fn build() -> Fixture {
    let (adder_t, counter_t) = (adder_text(), counter_text());
    let ca = derive_claim(
        &parse_receipt(&adder_t).unwrap().rows,
        "ripple-adder",
        1,
        "width=4",
        BrickKind::Comb,
    )
    .unwrap();
    let cc = derive_claim(
        &parse_receipt(&counter_t).unwrap().rows,
        "mod3-counter",
        1,
        "states=3",
        BrickKind::Seq,
    )
    .unwrap();
    let adder_full = with_lines(&adder_t, &[ca.render().unwrap()]).unwrap();
    let counter_full = with_lines(&counter_t, &[cc.render().unwrap()]).unwrap();
    // The chip's own receipt: one plain claim on the adder module, and two citations.
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let job = Job {
        claim: Claim::comb("gate/demo/adder", "demo adder spec", &spec),
        net: &net,
    };
    let chip_t = hw_proof::gen("demo", &Limits::default(), &[job])
        .unwrap()
        .text;
    let cite = |c: &ClaimLine, module: &str| CiteLine {
        name: c.name.clone(),
        version: c.version,
        params: c.params.clone(),
        module: module.into(),
        module_sha: c.module_sha.clone(),
        claim_sha: c.claim_sha.clone(),
        relies: c.requires.clone(),
    };
    let cites = [cite(&cc, "mod3_counter"), cite(&ca, "adder")];
    let chip = with_lines(
        &chip_t,
        &cites
            .iter()
            .map(|c| c.render().unwrap())
            .collect::<Vec<_>>(),
    )
    .unwrap();
    let survivors: Vec<String> = corpus(&counter_full, &chip, &adder_full)
        .into_iter()
        .filter(|(k, l)| accepts(k, l))
        .map(|(k, l)| format!("{k}\t{l}\n"))
        .collect();
    let manifest = manifest(&chip, &counter_full, &adder_full);
    Fixture {
        adder: adder_full,
        counter: counter_full,
        chip,
        manifest,
        survivors: survivors.concat(),
    }
}

/// The evidence manifest of the chip `demo`: its own rows and the rows its citations rely on.
fn manifest(chip: &str, counter: &str, adder: &str) -> String {
    let sha = |t: &str| coding_adventures_sha256::sha256_hex(t.as_bytes());
    let files = [
        ("receipts/chip.txt", chip),
        ("receipts/brick-mod3-counter.txt", counter),
        ("receipts/brick-ripple-adder.txt", adder),
    ];
    let mut rows = Vec::new();
    for (file, text) in files {
        for line in text.lines().filter(|l| l.starts_with("claim ")) {
            let w: Vec<&str> = line.split(' ').collect();
            let f = |n: &str| w[w.iter().position(|x| x == &n).unwrap() + 1];
            let kind = if w.contains(&"kind") {
                f("kind")
            } else {
                "block"
            };
            let cites: Vec<&str> = if w.contains(&"cites") && f("cites") != "-" {
                f("cites").split(',').collect()
            } else {
                vec![]
            };
            let method = match (f("method"), f("k")) {
                ("induction", k) => format!("induction({k})"),
                (m, _) => m.to_string(),
            };
            let mut ids = vec!["gate.model.is-netlist", "gate.primitives.correct"];
            if f("method") != "enumerated" {
                ids.extend([
                    "tcb.bitblast.encoding-correct",
                    "tcb.drat.checker-correct",
                    "tcb.hnl.from-netlist-correct",
                    "tcb.hw-proof.control-faithful",
                ]);
            }
            ids.extend([
                "gate.reset.async-controls-state-independent",
                "gate.sequential.ideal-dff",
                "gate.single-clock-domain",
            ]);
            if kind == "reset" {
                ids.push("gate.reset.single-clock");
            }
            ids.sort_unstable();
            let q = |v: &[&str]| {
                v.iter()
                    .map(|x| format!("\"{x}\""))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let (rung, exhaustive, proof) = if f("method") == "enumerated" {
                // A restricted enumeration (a step claim under an invariant) is `tested`, and
                // its exhaustive block says no domain at all (VER18 2.4).
                let full = f("domain") == "full";
                let domain = if full { ", \"domain\": \"full\"" } else { "" };
                (
                    if full { "exhaustive" } else { "tested" },
                    format!(
                        "{{\"cases\": {}, \"status\": \"pass\"{domain}}}",
                        f("cases")
                    ),
                    "null".to_string(),
                )
            } else {
                let kind = if f("collapsed") == "no" {
                    "miter"
                } else {
                    "trivial-miter"
                };
                (
                    "checked",
                    "null".to_string(),
                    format!("{{\"label\": \"checked\", \"certificate\": \"cnf:sha256:{}\", \"certificate_kind\": \"{kind}\"}}", f("cnf")),
                )
            };
            let mut sorted = cites.clone();
            sorted.sort_unstable();
            rows.push(format!(
                "    {{\"id\": \"{id}\", \"symbol\": \"{module}\", \"receipt\": \"{file}\", \"kind\": \"{kind}\", \"method\": \"{method}\", \"domain\": \"{domain}\", \"rung\": \"{rung}\", \"cites\": [{cites}], \"assumptions\": [{ids}], \"exhaustive\": {exhaustive}, \"proof\": {proof}, \"evidence\": [\"{id}\"]}}",
                id = w[1],
                module = f("module"),
                domain = f("domain"),
                cites = q(&sorted),
                ids = q(&ids),
            ));
        }
    }
    // Which rows of the brick receipts the manifest keeps: those the citations rely on, which
    // here are every row of both claims.
    let cite_json = |name: &str, version: u32, params: &str, text: &str, label: &str| {
        let line = text
            .lines()
            .find(|l| l.starts_with("brick-claim "))
            .unwrap();
        let c = ClaimLine::parse(line).unwrap();
        let relies = c
            .requires
            .iter()
            .map(|r| format!("\"{r}\""))
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "    {{\"brick\": \"{name}\", \"version\": \"v{version}\", \"params\": \"{params}\", \"claim_sha\": \"sha256:{}\", \"relies\": [{relies}], \"label\": \"{label}\", \"requires\": {}}}",
            c.claim_sha,
            c.requires.len()
        )
    };
    let receipts = files
        .iter()
        .map(|(f, t)| format!("    {{\"file\": \"{f}\", \"sha256\": \"{}\"}}", sha(t)))
        .collect::<Vec<_>>()
        .join(",\n");
    format!(
        "{{\n  \"schema\": \"hw-claims-v1\",\n  \"chip\": \"demo\",\n  \"receipts\": [\n{receipts}\n  ],\n  \"claims\": [\n{}\n  ],\n  \"brick_cites\": [\n{},\n{}\n  ]\n}}\n",
        rows.join(",\n"),
        cite_json("mod3-counter", 1, "states=3", counter, "re-run"),
        cite_json("ripple-adder", 1, "width=4", adder, "pinned"),
    )
}

fn read(name: &str) -> String {
    std::fs::read_to_string(dir().join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

#[test]
fn the_committed_fixture_is_what_gen_writes() {
    let fx = build();
    let files = [
        ("receipts/brick-ripple-adder.txt", &fx.adder),
        ("receipts/brick-mod3-counter.txt", &fx.counter),
        ("receipts/chip.txt", &fx.chip),
        ("evidence/hw-claims.json", &fx.manifest),
        ("survivors.txt", &fx.survivors),
    ];
    if std::env::var_os("HW_PROOF_WRITE_BRICK_FIXTURE").is_some() {
        for (name, text) in files {
            let p = dir().join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
    }
    for (name, text) in files {
        assert_eq!(&read(name), text, "{name} is stale: HW_PROOF_WRITE_BRICK_FIXTURE=1 cargo test -p hw-proof --test brick_fixture");
    }
}

#[test]
fn this_crates_reader_accepts_the_fixture_and_verifies_the_citations() {
    let chip = parse_receipt(&read("receipts/chip.txt")).unwrap();
    let bricks = [
        parse_receipt(&read("receipts/brick-mod3-counter.txt")).unwrap(),
        parse_receipt(&read("receipts/brick-ripple-adder.txt")).unwrap(),
    ];
    assert_eq!(chip.cites.len(), 2);
    verify_chip_cites(&chip, &bricks).unwrap();
}

#[test]
fn every_damaged_line_is_refused_but_the_listed_survivors() {
    let (adder, counter, chip) = (
        read("receipts/brick-ripple-adder.txt"),
        read("receipts/brick-mod3-counter.txt"),
        read("receipts/chip.txt"),
    );
    let survivors: BTreeSet<String> = read("survivors.txt").lines().map(str::to_string).collect();
    let mut seen = BTreeSet::new();
    let mut refused = 0;
    for (kind, line) in corpus(&counter, &chip, &adder) {
        let entry = format!("{kind}\t{line}");
        if accepts(kind, &line) {
            assert!(survivors.contains(&entry), "an unlisted survivor: {entry}");
            seen.insert(entry);
        } else {
            refused += 1;
        }
    }
    assert_eq!(seen, survivors);
    assert!(refused > 400, "{refused}");
}
