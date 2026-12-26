//! `check-flatten` (assumption `tcb.hnl.from-netlist-correct`): every flat netlist the receipts
//! cite is the flattening of its hierarchical source, and the receipts cite nothing else.
//!
//! The positive tests run on the real netlists and the committed receipts.  The sabotage tests
//! edit one cited netlist the way a faulty converter would, and require the command to refuse
//! **and to name the netlist**; the binding tests edit a receipt line.

use gate_netlist_format::Netlist;
use ingot4_proofs::cli::{main_with, parse, run, run_flatten, Cmd};
use ingot4_proofs::flatcheck::{
    bind, check_items, citations, items, report, Item, Origin, ReceiptKind, DERIVED_SUFFIX,
    RECEIPTS,
};
use std::fs;
use std::path::PathBuf;

const BOUNDARY: &str = include_str!("../receipts/boundary.txt");
const BLOCKS: &str = include_str!("../receipts/blocks.txt");
const CPU: &str = include_str!("../receipts/cpu.txt");
const CPU_FRAME: &str = include_str!("../receipts/cpu-frame.txt");
const MUTATION: &str = include_str!("../receipts/mutation.txt");
const MUTATION_SAMPLE: &str = include_str!("../receipts/mutation-sample.txt");

fn receipts() -> Vec<(PathBuf, ReceiptKind)> {
    RECEIPTS
        .iter()
        .map(|&(p, k)| (PathBuf::from(p), k))
        .collect()
}

/// A path the caller treats as a proof or mutation receipt.
fn standard(p: PathBuf) -> (PathBuf, ReceiptKind) {
    (p, ReceiptKind::Standard)
}

/// [`citations`] of a text the caller expects to be a proof or mutation receipt.
fn cite(text: &str) -> Result<Vec<(String, String)>, String> {
    citations(text, ReceiptKind::Standard)
}

fn source_of(it: &Item) -> &Netlist {
    match &it.origin {
        Origin::Flattened(n) => n,
        Origin::DbgCutOf(p) => panic!("{} is derived from {p}, it has no source", it.label),
    }
}

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ingot4-flatten-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn every_cited_netlist_is_the_flattening_of_its_source() {
    let items = items().unwrap();
    assert_eq!(items.len(), 15, "eleven blocks, two CPU tops, two dbg cuts");
    let rows = check_items(&items).unwrap();
    assert_eq!(rows.len(), 15);
    assert_eq!(rows.iter().filter(|r| r.matched.is_some()).count(), 13);
    // The cpu top is the big one: hundreds of cells, over a hundred flops.
    let top = rows.iter().find(|r| r.module == "ingot4_top_w8").unwrap();
    let v = top.matched.unwrap();
    assert!(v.cells > 600 && v.flops > 100);
    // Only the two CPU tops have any hierarchy at all, and it is one level deep.
    for r in &rows {
        if let Some(v) = r.matched {
            let nests = r.label.starts_with("cpu/");
            assert_eq!(v.nested > 0, nests, "{}: {v:?}", r.label);
            assert_eq!(v.depth, usize::from(nests), "{}: {v:?}", r.label);
        }
    }
    // The dbg cuts are recomputed from the checked tops, under their own names.
    let dbg = rows.iter().find(|r| r.label == "cpu/w8/dbg").unwrap();
    assert_eq!(dbg.derived_from.as_deref(), Some("cpu/w8"));
    assert!(dbg.module.ends_with(DERIVED_SUFFIX) && dbg.matched.is_none());
}

#[test]
fn the_committed_receipts_cite_only_checked_netlists() {
    let rows = check_items(&items().unwrap()).unwrap();
    let mut cited = Vec::new();
    let texts = [BLOCKS, CPU, CPU_FRAME, MUTATION, MUTATION_SAMPLE, BOUNDARY];
    for (text, (_, kind)) in texts.into_iter().zip(RECEIPTS) {
        let c = citations(text, kind).unwrap();
        assert!(!c.is_empty());
        cited.extend(c);
    }
    let b = bind(&rows, &cited).unwrap();
    assert_eq!(b.bound + b.derived, cited.len());
    // Only the two dbg cuts are outside the check.  The count is pinned exactly, so that a new
    // citation of an unchecked (derived) netlist has to be looked at (#22657, A5 #22658).
    assert_eq!(b.derived, 8, "{b:?}");
    for (_, module) in &cited {
        if module.ends_with(DERIVED_SUFFIX) {
            assert!(module.starts_with("ingot4_top_w"), "{module}");
        }
    }
    // Every checked block and top is cited by some receipt: the check is not about a netlist
    // nothing relies on.
    for r in &rows {
        assert!(
            cited.iter().any(|(id, _)| *id == r.identity),
            "{} ({}) is checked but no receipt cites it",
            r.label,
            r.identity
        );
    }
    let lines = report(&rows, &b);
    assert_eq!(lines.len(), 16);
    assert!(lines[15].starts_with("check-flatten: 13 netlists"));
    assert!(
        lines[15].contains("only 2 of them have any hierarchy"),
        "{}",
        lines[15]
    );
    assert!(
        lines[11].contains("below a module instance (depth 1)"),
        "{}",
        lines[11]
    );
    assert!(
        lines[0].contains("0 primitives below a module instance (depth 0)"),
        "{}",
        lines[0]
    );
    assert!(
        lines[13].contains("recomputed as dbg_cut of the checked cpu/w8"),
        "{}",
        lines[13]
    );
}

#[test]
fn every_committed_receipt_is_read_by_the_command() {
    let mut on_disk: Vec<String> = fs::read_dir("receipts")
        .unwrap()
        .map(|e| format!("receipts/{}", e.unwrap().file_name().to_string_lossy()))
        .collect();
    on_disk.sort();
    let mut listed: Vec<String> = RECEIPTS.iter().map(|(p, _)| p.to_string()).collect();
    listed.sort();
    assert_eq!(on_disk, listed);
    // Exactly one of them gets the boundary rules.
    let boundary: Vec<&str> = RECEIPTS
        .iter()
        .filter(|(_, k)| *k == ReceiptKind::Boundary)
        .map(|(p, _)| *p)
        .collect();
    assert_eq!(boundary, ["receipts/boundary.txt"]);
}

#[test]
fn a_mutation_line_is_a_citation_and_no_other_line_may_cite() {
    let c = cite("mutation t module m netlist hnlf-sha256:aa cells 1\n").unwrap();
    assert_eq!(c, [("hnlf-sha256:aa".to_string(), "m".to_string())]);
    let rows = check_items(&items().unwrap()).unwrap();
    let e = bind(&rows, &c).unwrap_err();
    assert!(e.contains("no netlist that passed"), "{e}");
    let e = cite("mutation t module m cells 1\n").unwrap_err();
    assert!(e.contains("with no netlist"), "{e}");
    let e = cite("kill t netlist hnlf-sha256:aa\n").unwrap_err();
    assert!(e.contains("neither a claim nor a mutation"), "{e}");
}

#[test]
fn the_command_passes_on_the_real_inputs() {
    let (code, out, err) = run(&Cmd::CheckFlatten);
    assert_eq!(code, 0, "{err:?}");
    assert!(out.last().unwrap().contains("13 netlists"));
    let mut o = Vec::new();
    let mut e = Vec::new();
    assert_eq!(
        main_with(&["check-flatten".to_string()].map(Some), &mut o, &mut e),
        0
    );
    assert!(String::from_utf8(o)
        .unwrap()
        .contains("flatten-check cpu/w8"));
}

#[test]
fn the_verb_takes_no_arguments() {
    assert_eq!(
        parse(&["check-flatten".to_string()]),
        Some(Cmd::CheckFlatten)
    );
    assert_eq!(parse(&["check-flatten".to_string(), "x".to_string()]), None);
    let mut o = Vec::new();
    let mut e = Vec::new();
    let a = ["check-flatten".to_string(), "x".to_string()].map(Some);
    assert_eq!(main_with(&a, &mut o, &mut e), 2);
}

#[test]
fn a_dropped_cell_in_a_cited_netlist_is_refused_by_name() {
    let mut items = items().unwrap();
    let it = items.iter_mut().find(|i| i.label == "blocks/alu").unwrap();
    it.flat.cells.remove(10);
    let (code, _, err) = run_flatten(Ok(items), &receipts());
    assert_eq!(code, 1);
    assert!(
        err[0].starts_with("blocks/alu: not the flattening of its source: cell missing"),
        "{err:?}"
    );
}

#[test]
fn an_extra_cell_a_swapped_pin_and_a_renamed_path_are_each_refused() {
    type Edit = fn(&mut Item);
    let cases: [(&str, &str, Edit); 3] = [
        ("cpu/w8", "extra cell", |it| {
            let c = it.flat.cells[0].clone();
            it.flat.cells.push(c);
        }),
        ("cpu/w12", "swapped port binding", |it| {
            let j = it
                .flat
                .cells
                .iter()
                .position(|c| c.ins.len() == 2 && c.ins[0] != c.ins[1])
                .unwrap();
            it.flat.cells[j].ins.swap(0, 1);
        }),
        ("blocks/regs", "symbol of flop id", |it| {
            it.flat.symbols[3].name.push('x');
        }),
    ];
    for (label, needle, edit) in cases {
        let mut items = items().unwrap();
        edit(items.iter_mut().find(|i| i.label == label).unwrap());
        let (code, _, err) = run_flatten(Ok(items), &receipts());
        assert_eq!(code, 1, "{label}");
        assert!(
            err[0].starts_with(&format!("{label}: ")) && err[0].contains(needle),
            "{label}: {err:?}"
        );
    }
}

#[test]
fn a_crossed_net_in_a_cited_netlist_is_refused() {
    let mut items = items().unwrap();
    let it = items.iter_mut().find(|i| i.label == "blocks/pc12").unwrap();
    let flop = it.flat.flops.len() - 1;
    it.flat.flops[flop].d = 2;
    let (code, _, err) = run_flatten(Ok(items), &receipts());
    assert_eq!(code, 1);
    assert!(
        err[0].contains("crossed net") || err[0].contains("swapped"),
        "{err:?}"
    );
}

#[test]
fn a_netlist_held_against_the_wrong_source_is_refused() {
    // The flat file of the ALU against the hierarchical source of the decoder.
    let mut items = items().unwrap();
    let decoder = items
        .iter()
        .find(|i| i.label == "blocks/decoder")
        .unwrap()
        .origin
        .clone();
    items
        .iter_mut()
        .find(|i| i.label == "blocks/alu")
        .unwrap()
        .origin = decoder;
    let (code, _, err) = run_flatten(Ok(items), &receipts());
    assert_eq!(code, 1);
    assert!(err[0].starts_with("blocks/alu: "), "{err:?}");
}

#[test]
fn a_receipt_citing_an_unchecked_netlist_is_refused() {
    let dir = scratch("unchecked");
    // A real line with the identity of the ALU replaced by another digest.
    let id = BLOCKS.lines().find(|l| l.contains("ingot4_alu")).unwrap();
    let digest = id.split_whitespace().nth(3).unwrap().to_string();
    let forged = BLOCKS.replace(&digest, &format!("hnlf-sha256:{}", "0".repeat(64)));
    fs::write(dir.join("b.txt"), forged).unwrap();
    fs::write(dir.join("c.txt"), CPU).unwrap();
    let (code, _, err) = run_flatten(
        items(),
        &[dir.join("b.txt"), dir.join("c.txt")].map(standard),
    );
    assert_eq!(code, 1);
    assert!(
        err[0].contains("identity of no netlist that passed the flattening check"),
        "{err:?}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_receipt_citing_a_checked_identity_under_another_module_is_refused() {
    let rows = check_items(&items().unwrap()).unwrap();
    let alu = rows.iter().find(|r| r.module == "ingot4_alu").unwrap();
    let cited = vec![(alu.identity.clone(), "ingot4_decoder".to_string())];
    let e = bind(&rows, &cited).unwrap_err();
    assert!(e.contains("checked netlist of module ingot4_alu"), "{e}");
}

#[test]
fn only_the_recomputed_dbg_cuts_are_derived_and_a_name_excuses_nothing() {
    let rows = check_items(&items().unwrap()).unwrap();
    let dbg = rows.iter().find(|r| r.label == "cpu/w8/dbg").unwrap();
    // The real identity under its real module name: derived.
    let cited = vec![(dbg.identity.clone(), dbg.module.clone())];
    let b = bind(&rows, &cited).unwrap();
    assert_eq!((b.bound, b.derived), (0, 1));
    // Another identity under the same `*_dbg_cut` name: refused, with the reason.
    let cited = vec![(
        format!("hnlf-sha256:{}", "1".repeat(64)),
        "ingot4_top_w8_dbg_cut".to_string(),
    )];
    let e = bind(&rows, &cited).unwrap_err();
    assert!(e.contains("which is the identity of no netlist"), "{e}");
    assert!(e.contains("excuses nothing"), "{e}");
    // The identity of the w8 cut under the w12 name: refused.
    let cited = vec![(dbg.identity.clone(), "ingot4_top_w12_dbg_cut".to_string())];
    assert!(bind(&rows, &cited).is_err());
    // A non-derived module name is never excused either.
    let cited = vec![(
        format!("hnlf-sha256:{}", "1".repeat(64)),
        "ingot4_alu_dbg".to_string(),
    )];
    let e = bind(&rows, &cited).unwrap_err();
    assert!(!e.contains("excuses nothing"), "{e}");
}

#[test]
fn a_derived_netlist_that_is_not_the_dbg_cut_of_its_top_is_refused() {
    let mut items = items().unwrap();
    let it = items.iter_mut().find(|i| i.label == "cpu/w8/dbg").unwrap();
    it.flat.cells.pop();
    let (code, _, err) = run_flatten(Ok(items), &receipts());
    assert_eq!(code, 1);
    assert!(
        err[0].contains("cpu/w8/dbg: not the dbg_cut of the checked netlist cpu/w8"),
        "{err:?}"
    );

    // A derived item that names a parent which is not a checked item.
    let mut items = items_without_w8();
    items.retain(|i| i.label != "cpu/w8");
    let (code, _, err) = run_flatten(Ok(items), &receipts());
    assert_eq!(code, 1);
    assert!(err[0].contains("which is not a checked item"), "{err:?}");
}

fn items_without_w8() -> Vec<Item> {
    items().unwrap()
}

#[test]
fn a_boundary_receipt_citation_is_bound_like_any_other() {
    // Its claim lines carry `netlist` and no `module-sha`: allowed under its header only.
    let boundary = |text: &str| citations(text, ReceiptKind::Boundary);
    assert_eq!(boundary(BOUNDARY).unwrap().len(), 30);
    let line = "claim x netlist hnlf-sha256:aa module m\n";
    assert!(cite(line).unwrap_err().contains("no module-sha"));
    // Expected to be the boundary receipt, but without its header: no relaxation either.
    assert!(boundary(line).unwrap_err().contains("no module-sha"));
    let c = boundary(&format!("hw-boundary 1\n{line}")).unwrap();
    assert_eq!(c, [("hnlf-sha256:aa".to_string(), "m".to_string())]);
    // A `module-sha` there is read too, not skipped.
    let both = "hw-boundary 1\nclaim x netlist hnlf-sha256:aa module m module-sha hnlf-sha256:bb\n";
    assert_eq!(boundary(both).unwrap().len(), 2);
    // A boundary row on a netlist that did not pass the check is refused by the command.
    let dir = scratch("boundary");
    let digest = BOUNDARY
        .lines()
        .find(|l| l.contains("module ingot4_alu "))
        .and_then(|l| l.split_whitespace().nth(3))
        .unwrap();
    let forged = BOUNDARY.replace(digest, &format!("hnlf-sha256:{}", "0".repeat(64)));
    fs::write(dir.join("b.txt"), forged).unwrap();
    let (code, _, err) = run_flatten(items(), &[(dir.join("b.txt"), ReceiptKind::Boundary)]);
    assert_eq!(code, 1);
    assert!(err[0].contains("identity of no netlist"), "{err:?}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_key_that_appears_twice_on_a_claim_line_is_refused() {
    for line in [
        "claim x module m module n netlist hnlf-sha256:aa module-sha hnlf-sha256:bb\n",
        "claim x module m netlist hnlf-sha256:aa netlist hnlf-sha256:cc module-sha hnlf-sha256:bb\n",
        "claim x module m netlist hnlf-sha256:aa module-sha hnlf-sha256:bb module-sha hnlf-sha256:cc\n",
    ] {
        let e = cite(line).unwrap_err();
        assert!(e.contains("appears more than once"), "{e}");
    }
    // A key with nothing after it.
    let e = cite("claim x module m netlist hnlf-sha256:aa module-sha\n").unwrap_err();
    assert!(e.contains("has no value"), "{e}");
}

#[test]
fn malformed_receipt_lines_are_refused() {
    assert!(cite("claim x netlist hnlf-sha256:aa method y\n")
        .unwrap_err()
        .contains("no module"));
    assert!(cite("claim x module m method y\n")
        .unwrap_err()
        .contains("no netlist"));
    assert!(
        cite("claim x netlist abc module m module-sha hnlf-sha256:aa\n")
            .unwrap_err()
            .contains("not an hnlf-sha256 identity")
    );
    assert!(cite("claim x netlist hnlf-sha256:aa module m\n")
        .unwrap_err()
        .contains("no module-sha"));
    // Lines that are not claims are skipped.
    assert!(cite("hw-proof 1\nchip ingot4\n").unwrap().is_empty());
    let dir = scratch("malformed");
    fs::write(dir.join("a.txt"), "claim x module m method y\n").unwrap();
    let (code, _, err) = run_flatten(items(), &[standard(dir.join("a.txt"))]);
    assert_eq!(code, 1);
    assert!(err[0].contains("no netlist"), "{err:?}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn unreadable_inputs_are_exit_2() {
    let (code, _, err) = run_flatten(Err("boom".to_string()), &receipts());
    assert_eq!(code, 2);
    assert!(err[0].contains("cannot build the netlists: boom"));
    let (code, _, err) = run_flatten(items(), &[standard("no-such-receipt.txt".into())]);
    assert_eq!(code, 2, "{err:?}");
    let dir = scratch("utf8");
    fs::write(dir.join("a.txt"), [0xff, 0xfe]).unwrap();
    let (code, _, err) = run_flatten(items(), &[standard(dir.join("a.txt"))]);
    assert_eq!(code, 2);
    assert!(err[0].contains("not UTF-8"), "{err:?}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_blocks_and_the_sources_pair_up_in_order() {
    let items = items().unwrap();
    let labels: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
    assert_eq!(
        labels,
        [
            "blocks/alu",
            "blocks/decoder",
            "blocks/jcn",
            "blocks/pc8",
            "blocks/pc12",
            "blocks/acc",
            "blocks/stack8",
            "blocks/stack12",
            "blocks/stack3",
            "blocks/regs",
            "blocks/regs4x1",
            "cpu/w8",
            "cpu/w12",
            "cpu/w8/dbg",
            "cpu/w12/dbg"
        ]
    );
    for it in items
        .iter()
        .filter(|i| matches!(i.origin, Origin::Flattened(_)))
    {
        assert_eq!(source_of(it).top, it.flat.top, "{}", it.label);
    }
}

#[test]
fn every_checked_netlist_has_a_yosys_vote_record_and_the_records_vote_on_nothing_else() {
    // The Yosys vote (`../hnl-flat-votes`) builds its thirteen cited netlists with its own
    // constructors.  This test reads its committed records and ties their identities to the ones
    // this program checks and the receipts cite, so that neither side can drift alone (the twin
    // test in `hnl-flat-votes/tests/votes.rs` reads this program's receipts).  The records of the
    // two designs that are not cited (`reference`, `wide`) are the only ones allowed to differ.
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../hnl-flat-votes/results");
    let mut voted: Vec<(String, String)> = Vec::new();
    for e in fs::read_dir(&dir).unwrap() {
        let path = e.unwrap().path();
        if path.extension().and_then(|x| x.to_str()) != Some("json") {
            continue;
        }
        let text = fs::read_to_string(&path).unwrap();
        let id = text
            .lines()
            .find_map(|l| l.trim().strip_prefix("\"hnlf_sha256\": \""))
            .and_then(|r| r.strip_suffix("\","))
            .unwrap_or_else(|| panic!("{} has no hnlf_sha256", path.display()))
            .to_string();
        voted.push((path.file_stem().unwrap().to_string_lossy().to_string(), id));
    }
    assert_eq!(voted.len(), 15);
    let rows = check_items(&items().unwrap()).unwrap();
    for r in rows.iter().filter(|r| r.matched.is_some()) {
        let hex = r.identity.trim_start_matches("hnlf-sha256:");
        assert!(
            voted.iter().any(|(_, id)| id == hex),
            "{} ({}) is checked here but the Yosys vote has no record for it",
            r.label,
            r.identity
        );
    }
    for (name, id) in &voted {
        if name == "reference" || name == "wide" {
            continue;
        }
        assert!(
            rows.iter()
                .any(|r| r.identity.trim_start_matches("hnlf-sha256:") == id),
            "the Yosys vote record {name} ({id}) is on a netlist the proofs do not cite"
        );
    }
}

/// The key errors of #22657, one claim-line and one mutation-line case at a time.  A refusal
/// names the line kind and the key.
#[test]
fn an_identity_under_a_key_that_is_not_allowed_is_refused_for_each_line_kind() {
    const A: &str = "claim x module m netlist hnlf-sha256:aa module-sha hnlf-sha256:aa";
    const M: &str = "mutation t module m netlist hnlf-sha256:aa";
    assert_eq!(cite(A).unwrap().len(), 2);
    assert_eq!(cite(M).unwrap().len(), 1);
    // (line, the line kind, the key named in the refusal)
    let cases = [
        // A misspelled key, beside the good ones and in place of one.
        (
            format!("{A} module-sha: hnlf-sha256:bb"),
            "claim",
            "module-sha:",
        ),
        (
            "claim x module m netlist hnlf-sha256:aa module-sha: hnlf-sha256:bb".into(),
            "claim",
            "module-sha:",
        ),
        (
            format!("{M} netlist: hnlf-sha256:bb"),
            "mutation",
            "netlist:",
        ),
        // A key nobody has heard of; `module-sha` is not a key of a mutation line.
        (format!("{A} brick hnlf-sha256:bb"), "claim", "brick"),
        (format!("{M} brick hnlf-sha256:bb"), "mutation", "brick"),
        (
            format!("{M} module-sha hnlf-sha256:bb"),
            "mutation",
            "module-sha",
        ),
        // An extra identity after a value: its "key" is the identity before it.
        (format!("{A} hnlf-sha256:bb"), "claim", "hnlf-sha256:aa"),
        (format!("{M} hnlf-sha256:bb"), "mutation", "hnlf-sha256:aa"),
        // No space between key and value.
        (format!("{A} netlist=hnlf-sha256:bb"), "claim", "netlist="),
        (
            format!("{M} netlist=hnlf-sha256:bb"),
            "mutation",
            "netlist=",
        ),
        // As the module name, and straight after the line's first word.
        ("claim hnlf-sha256:aa".into(), "claim", "claim"),
        (
            "mutation t module hnlf-sha256:aa".into(),
            "mutation",
            "module",
        ),
    ];
    for (line, kind, key) in cases {
        // Both under the ordinary rules and under the relaxed boundary ones.
        for e in [
            cite(&line).unwrap_err(),
            citations(&format!("hw-boundary 1\n{line}"), ReceiptKind::Boundary).unwrap_err(),
        ] {
            let needle = format!("a {kind} line has a netlist identity under the key `{key}`");
            assert!(e.contains(&needle), "{line}: {e}");
        }
    }
    // The key is receipt text: it is escaped and cut short in the message.
    let long = format!("{M} \u{1b}{} hnlf-sha256:bb", "k".repeat(500));
    let e = cite(&long).unwrap_err();
    assert!(!e.contains('\u{1b}') && e.len() < 250, "{e}");
}

/// Two identities in one word sit under a good key; only the count of #22657 sees the second.
#[test]
fn an_extra_identity_glued_onto_a_good_value_is_refused_by_count() {
    for (line, kind) in [
        (
            "claim x module m netlist hnlf-sha256:aahnlf-sha256:bb module-sha hnlf-sha256:aa",
            "claim",
        ),
        (
            "claim x module m netlist hnlf-sha256:aa module-sha hnlf-sha256:aa,hnlf-sha256:bb",
            "claim",
        ),
        (
            "mutation t module m netlist hnlf-sha256:aa,hnlf-sha256:bb",
            "mutation",
        ),
    ] {
        let e = cite(line).unwrap_err();
        assert!(
            e.contains(&format!("a {kind} line writes")) && e.contains("netlist identities but"),
            "{line}: {e}"
        );
    }
}

/// A receipt the caller does not expect to be the boundary receipt gets no relaxation by
/// writing the boundary header itself (#22657), through the parser and through the command.
#[test]
fn only_the_boundary_receipt_may_omit_module_sha() {
    let relaxed = "hw-boundary 1\nclaim x netlist hnlf-sha256:aa module m\n";
    assert!(cite(relaxed).unwrap_err().contains("no module-sha"));
    assert_eq!(citations(relaxed, ReceiptKind::Boundary).unwrap().len(), 1);
    // The committed boundary receipt, with its real identities, under each kind.
    let dir = scratch("relaxed");
    let path = dir.join("a.txt");
    fs::write(&path, BOUNDARY).unwrap();
    let (code, _, err) = run_flatten(items(), &[standard(path.clone())]);
    assert_eq!(code, 1);
    assert!(err[0].contains("no module-sha"), "{err:?}");
    let (code, _, err) = run_flatten(items(), &[(path, ReceiptKind::Boundary)]);
    assert_eq!(code, 0, "{err:?}");
    let _ = fs::remove_dir_all(&dir);
}
