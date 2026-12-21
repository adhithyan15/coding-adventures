//! `check-flatten` (assumption `tcb.hnl.from-netlist-correct`): every flat netlist the receipts
//! cite is the flattening of its hierarchical source, and the receipts cite nothing else.
//!
//! The positive tests run on the real netlists and the committed receipts.  The sabotage tests
//! edit one cited netlist the way a faulty converter would, and require the command to refuse
//! **and to name the netlist**; the binding tests edit a receipt line.

use ingot4_proofs::cli::{main_with, parse, run, run_flatten, Cmd};
use ingot4_proofs::evidence::RECEIPTS;
use ingot4_proofs::flatcheck::{bind, check_items, citations, items, report, Item, DERIVED_SUFFIX};
use std::fs;
use std::path::PathBuf;

const BLOCKS: &str = include_str!("../receipts/blocks.txt");
const CPU: &str = include_str!("../receipts/cpu.txt");

fn receipts() -> Vec<PathBuf> {
    RECEIPTS.iter().map(PathBuf::from).collect()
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
    assert_eq!(items.len(), 13, "eleven blocks and two CPU tops");
    let rows = check_items(&items).unwrap();
    assert_eq!(rows.len(), 13);
    // The cpu top is the big one: hundreds of cells, over a hundred flops.
    let top = rows.iter().find(|r| r.module == "ingot4_top_w8").unwrap();
    assert!(top.verified.cells > 600 && top.verified.flops > 100);
}

#[test]
fn the_committed_receipts_cite_only_checked_netlists() {
    let rows = check_items(&items().unwrap()).unwrap();
    let mut cited = citations(BLOCKS).unwrap();
    cited.extend(citations(CPU).unwrap());
    let b = bind(&rows, &cited).unwrap();
    assert_eq!(b.bound + b.derived, cited.len());
    // Only the two dbg cuts are outside the check, and each is cited by `netlist` and `module-sha`
    // on each of its two rows at most.
    assert!(b.derived > 0 && b.derived <= 8, "{b:?}");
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
    assert_eq!(lines.len(), 14);
    assert!(lines[13].starts_with("check-flatten: 13 netlists"));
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
        .source
        .clone();
    items
        .iter_mut()
        .find(|i| i.label == "blocks/alu")
        .unwrap()
        .source = decoder;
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
    let (code, _, err) = run_flatten(items(), &[dir.join("b.txt"), dir.join("c.txt")]);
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
fn a_derived_netlist_is_reported_and_an_unknown_one_named_dbg_cut_is_not_a_loophole() {
    let rows = check_items(&items().unwrap()).unwrap();
    let cited = vec![(
        format!("hnlf-sha256:{}", "1".repeat(64)),
        "ingot4_top_w8_dbg_cut".to_string(),
    )];
    let b = bind(&rows, &cited).unwrap();
    assert_eq!((b.bound, b.derived), (0, 1));
    // A non-derived module name is never excused.
    let cited = vec![(
        format!("hnlf-sha256:{}", "1".repeat(64)),
        "ingot4_alu_dbg".to_string(),
    )];
    assert!(bind(&rows, &cited).is_err());
}

#[test]
fn malformed_receipt_lines_are_refused() {
    assert!(citations("claim x netlist hnlf-sha256:aa method y\n")
        .unwrap_err()
        .contains("no module"));
    assert!(citations("claim x module m method y\n")
        .unwrap_err()
        .contains("no netlist"));
    assert!(
        citations("claim x netlist abc module m module-sha hnlf-sha256:aa\n")
            .unwrap_err()
            .contains("not an hnlf-sha256 identity")
    );
    assert!(citations("claim x netlist hnlf-sha256:aa module m\n")
        .unwrap_err()
        .contains("no module-sha"));
    // Lines that are not claims are skipped.
    assert!(citations("hw-proof 1\nchip ingot4\n").unwrap().is_empty());
    let dir = scratch("malformed");
    fs::write(dir.join("a.txt"), "claim x module m method y\n").unwrap();
    let (code, _, err) = run_flatten(items(), &[dir.join("a.txt")]);
    assert_eq!(code, 1);
    assert!(err[0].contains("no netlist"), "{err:?}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn unreadable_inputs_are_exit_2() {
    let (code, _, err) = run_flatten(Err("boom".to_string()), &receipts());
    assert_eq!(code, 2);
    assert!(err[0].contains("cannot build the netlists: boom"));
    let (code, _, err) = run_flatten(items(), &[PathBuf::from("no-such-receipt.txt")]);
    assert_eq!(code, 2, "{err:?}");
    let dir = scratch("utf8");
    fs::write(dir.join("a.txt"), [0xff, 0xfe]).unwrap();
    let (code, _, err) = run_flatten(items(), &[dir.join("a.txt")]);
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
            "cpu/w12"
        ]
    );
    for it in &items {
        assert_eq!(it.source.top, it.flat.top, "{}", it.label);
    }
}
