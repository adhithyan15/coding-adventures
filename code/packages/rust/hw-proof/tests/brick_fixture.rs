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
    out.extend(extras(counter, chip, adder));
    out
}

/// A corpus entry as `survivors.txt` spells it: one line, the newlines of a receipt escaped.
fn entry(kind: &str, line: &str) -> String {
    format!("{kind}\t{}", line.replace('\n', "\\n"))
}

fn accepts(kind: &str, line: &str) -> bool {
    match kind {
        "claim" => ClaimLine::parse(line).is_ok(),
        "cite" => CiteLine::parse(line).is_ok(),
        "receipt" => parse_receipt(line).is_ok(),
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
        .map(|(k, l)| format!("{}\n", entry(k, &l)))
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
        let entry = entry(kind, &line);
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
