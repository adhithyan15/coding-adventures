//! The physical-boundary receipt (`receipts/boundary.txt`, A5 #22228): the committed receipt is
//! current, covers exactly the netlists the proof receipts cite, and the checker refuses
//! sabotaged copies of the **real** Ingot-4 netlists.

use hnl_flat::{Cell, CellKind, FlatNetlist};
use ingot4_proofs::blocks::Blocks;
use ingot4_proofs::boundary::{self, cited_netlists, coverage, generate, netlists};
use ingot4_proofs::cli::{main_with, parse, run, run_boundary, Cmd};
use ingot4_proofs::cpu::Cpus;
use ingot4_proofs::evidence::RECEIPTS;
use std::fs;
use std::path::PathBuf;

const BOUNDARY: &str = include_str!("../receipts/boundary.txt");
const BLOCKS: &str = include_str!("../receipts/blocks.txt");
const CPU: &str = include_str!("../receipts/cpu.txt");

fn built() -> (Blocks, Cpus) {
    (Blocks::build().unwrap(), Cpus::build().unwrap())
}

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ingot4-boundary-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn args(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

#[test]
fn the_committed_receipt_is_what_the_checker_writes_and_covers_every_cited_netlist() {
    let (b, c) = built();
    let nets = netlists(&b, &c);
    assert_eq!(nets.len(), 15);
    let text = generate(&nets).unwrap();
    assert_eq!(text, BOUNDARY, "run `ingot4-proofs gen-boundary`");
    let cited = cited_netlists(&[BLOCKS, CPU]);
    assert_eq!(cited.len(), 15);
    coverage(&text, &cited).unwrap();
    // Two rows per netlist, one per structural claim.
    assert_eq!(text.matches("\nclaim ").count(), 30);
    assert!(text.contains("method structural rung checked"));
    // Honest about what it is not: no stronger word, and the vacuous netlists say so.
    assert!(!text.contains("exhaustive"));
    assert_eq!(text.matches("vacuous yes").count(), 2 * 5);
}

#[test]
fn every_flop_of_every_sequential_netlist_is_reset_asynchronously_from_rst() {
    // The receipt's `async-pins` equals its `flops` on every sequential netlist: no flop is
    // un-reset, and none is reset from anything but `rst` (the checker would have refused it).
    for line in BOUNDARY.lines().filter(|l| l.contains("async-controls")) {
        let f: Vec<&str> = line.split(' ').collect();
        let get = |k: &str| f[f.iter().position(|w| *w == k).unwrap() + 1];
        if get("vacuous") == "no" {
            assert_eq!(get("flops"), get("async-pins"), "{line}");
        }
    }
}

/// The sabotages of the issue, applied to a real netlist: each must be refused.
fn sabotages(net: &FlatNetlist) -> Vec<(&'static str, FlatNetlist)> {
    let port = |n: &str| {
        let mut id = 2u32;
        for p in &net.inputs {
            if p.name == n {
                return id;
            }
            id += p.width;
        }
        panic!("no port {n}");
    };
    let (clk, rst) = (port("clk"), port("rst"));
    let q0 = net.first_flop_id() as u32;
    let c0 = net.first_cell_id() as u32;
    let mut out = Vec::new();

    // A gated clock: flop 0's CLK is AND(clk, rst), a new cell after the others.
    let mut n = net.clone();
    n.cells.push(Cell {
        kind: CellKind::And2,
        ins: vec![clk, rst],
    });
    n.flops[0].clk = c0 + net.cells.len() as u32;
    out.push(("a gated clock", n));

    // A second clock input: a new input port is a new id, so every later id shifts by one.
    // Rather than renumber, reuse an existing input as the second clock.
    let other = net
        .inputs
        .iter()
        .find(|p| p.name != "clk" && p.name != "rst" && p.width == 1)
        .map(|p| port(&p.name));
    if let Some(o) = other {
        let mut n = net.clone();
        n.flops[1.min(net.flops.len() - 1)].clk = o;
        out.push(("a second clock input", n));
    } else {
        let mut n = net.clone();
        n.flops[net.flops.len() - 1].clk = rst;
        out.push(("a second clock input (rst used as a clock)", n));
    }

    // A flop clocked from another flop's Q.
    let mut n = net.clone();
    n.flops[net.flops.len() - 1].clk = q0;
    out.push(("a flop clocked from another flop's Q", n));

    // An async reset driven from a flop (flop 0's Q drives flop 1's R).
    let mut n = net.clone();
    n.flops[1].r = Some(q0);
    out.push(("an async reset driven from a flop", n));

    // An async reset driven from a data input (or from the clock, when there is none).
    let mut n = net.clone();
    n.flops[0].r = Some(other.unwrap_or(clk));
    out.push(("an async reset driven from a data input", n));
    out
}

#[test]
fn every_sabotage_of_every_real_sequential_netlist_is_refused() {
    let (b, c) = built();
    let mut tried = 0;
    for (label, net) in netlists(&b, &c) {
        if net.flops.len() < 2 {
            continue;
        }
        for (what, bad) in sabotages(net) {
            let r = generate(&[(label, &bad)]);
            assert!(r.is_err(), "{label}: {what} was accepted");
            let msg = r.unwrap_err();
            assert!(
                msg.starts_with(&format!("{label}: the netlist is refused")),
                "{msg}"
            );
            tried += 1;
        }
    }
    // Ten sequential netlists, five sabotages each.
    assert_eq!(tried, 50);
}

#[test]
fn a_cited_netlist_without_a_row_and_a_row_without_a_citation_are_both_refused() {
    let (b, c) = built();
    let nets = netlists(&b, &c);
    let cited = cited_netlists(&[BLOCKS, CPU]);
    // Drop the ALU's two rows: the ALU is cited by a proof and has no boundary row.
    let fewer: String = BOUNDARY
        .lines()
        .filter(|l| !l.contains("/boundary/alu/"))
        .map(|l| format!("{l}\n"))
        .collect();
    let e = coverage(&fewer, &cited).unwrap_err();
    assert!(e.contains("has no boundary row"), "{e}");
    // Only the blocks receipt cited: the CPU rows then check netlists no proof cites.
    let e = coverage(BOUNDARY, &cited_netlists(&[BLOCKS])).unwrap_err();
    assert!(e.contains("which no proof receipt cites"), "{e}");
    // generate_covering is both at once.
    assert!(boundary::generate_covering(&nets, &[BLOCKS, CPU]).is_ok());
    assert!(boundary::generate_covering(&nets, &[BLOCKS]).is_err());
    assert!(boundary::generate_covering(&nets[..3], &[BLOCKS, CPU]).is_err());
    // Text that is not a receipt cites nothing.
    assert!(cited_netlists(&["nonsense\nclaim x\nclaim y netlist"]).is_empty());
}

#[test]
fn the_boundary_verbs_parse() {
    for (verb, want) in [("gen-boundary", false), ("check-boundary", true)] {
        let Some(cmd) = parse(&args(&[verb])) else {
            panic!("{verb} did not parse")
        };
        let path = PathBuf::from(boundary::DEFAULT_RECEIPT);
        assert_eq!(
            cmd,
            if want {
                Cmd::CheckBoundary(path)
            } else {
                Cmd::GenBoundary(path)
            }
        );
    }
    assert_eq!(
        parse(&args(&["check-boundary", "--receipt", "x"])),
        Some(Cmd::CheckBoundary(PathBuf::from("x")))
    );
    assert_eq!(parse(&args(&["check-boundary", "--manifest", "x"])), None);
}

#[test]
fn the_committed_receipt_is_current_through_the_real_entry_point() {
    let (code, out, err) = run(&Cmd::CheckBoundary(PathBuf::from(
        boundary::DEFAULT_RECEIPT,
    )));
    assert_eq!((code, err.is_empty()), (0, true), "{err:?}");
    assert_eq!(
        out,
        vec![format!(
            "{} is current (30 claim rows)",
            boundary::DEFAULT_RECEIPT
        )]
    );
    let mut o = Vec::new();
    let mut e = Vec::new();
    let a: Vec<Option<String>> = vec![Some("check-boundary".to_string())];
    assert_eq!(main_with(&a, &mut o, &mut e), 0);
}

#[test]
fn gen_then_check_round_trip_and_the_failure_exits() {
    let (b, c) = built();
    let nets = netlists(&b, &c);
    let proofs: Vec<PathBuf> = RECEIPTS.iter().map(PathBuf::from).collect();
    let d = scratch("cli");
    let path = d.join("b.txt");
    let (code, out, err) = run_boundary(&Cmd::GenBoundary(path.clone()), &nets, &proofs);
    assert_eq!((code, err.is_empty()), (0, true), "{err:?}");
    assert!(out[0].starts_with("wrote ") && out[0].ends_with("(30 claim rows)"));
    assert_eq!(fs::read_to_string(&path).unwrap(), BOUNDARY);
    assert_eq!(
        run_boundary(&Cmd::CheckBoundary(path.clone()), &nets, &proofs).0,
        0
    );

    // A stale receipt is a finding (exit 1) and says which verb to run.
    fs::write(&path, BOUNDARY.replacen("rung checked", "rung tested", 1)).unwrap();
    let (code, _, err) = run_boundary(&Cmd::CheckBoundary(path.clone()), &nets, &proofs);
    assert_eq!(code, 1);
    assert!(
        err[0].contains("boundary receipt is stale") && err[0].contains("gen-boundary"),
        "{err:?}"
    );

    // A netlist that is refused is a finding, and nothing is written.
    let mut bad = b.clone();
    bad.pc8.flops[0].clk = 0;
    let bad_nets = netlists(&bad, &c);
    let fresh = d.join("never.txt");
    let (code, _, err) = run_boundary(&Cmd::GenBoundary(fresh.clone()), &bad_nets, &proofs);
    assert_eq!(code, 1);
    assert!(
        err[0].contains("pc-w8") && err[0].contains("not the clock input"),
        "{err:?}"
    );
    assert!(!fresh.exists());

    // Exit 2: a missing or non-UTF-8 receipt on either side, a `..` path, a proof command.
    assert_eq!(
        run_boundary(&Cmd::CheckBoundary(d.join("missing")), &nets, &proofs).0,
        2
    );
    fs::write(&path, [0xff, 0xfe]).unwrap();
    assert_eq!(
        run_boundary(&Cmd::CheckBoundary(path.clone()), &nets, &proofs).0,
        2
    );
    assert_eq!(
        run_boundary(&Cmd::CheckBoundary(PathBuf::from("../x")), &nets, &proofs).0,
        2
    );
    let missing_proofs = [d.join("no-such-proof")];
    assert_eq!(
        run_boundary(&Cmd::GenBoundary(path.clone()), &nets, &missing_proofs).0,
        2
    );
    fs::write(&missing_proofs[0], [0xff]).unwrap();
    assert_eq!(
        run_boundary(&Cmd::GenBoundary(path.clone()), &nets, &missing_proofs).0,
        2
    );
    assert_eq!(run_boundary(&Cmd::Gen(path.clone()), &nets, &proofs).0, 2);
    // The block runner refuses a boundary command, and the unwritable target is exit 2.
    let blocks_run = ingot4_proofs::cli::run_with(
        &Cmd::GenBoundary(path.clone()),
        &b,
        &ingot4_proofs::Specs::default(),
    );
    assert_eq!(blocks_run.0, 2);
    assert_eq!(
        run_boundary(&Cmd::GenBoundary(d.clone()), &nets, &proofs).0,
        2
    );
    let _ = fs::remove_dir_all(&d);
}
