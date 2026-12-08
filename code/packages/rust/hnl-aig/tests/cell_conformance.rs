//! VER18 section 4.3: cell conformance. The full truth table of every
//! accepted cell type is enumerated through E1 (a one-cell netlist on the
//! HNL simulator) and E2 (`hnl-aig` plus `Aig::simulate`), and each is
//! compared with the table of section 3.3, written out below *independently*
//! of `CellKind::eval` and of `src/cells.rs`.
//!
//! This test fixes our *reading* of each cell. It does not discharge
//! `gate.primitives.correct` (VER13 section 3.7), which is about the
//! primitives themselves implementing Boolean functions and is discharged
//! only by the exhaustive truth tables of the `logic-gates` crate.

mod common;
use common::*;
use hardware_vm::hnl::HnlSimulator64;
use hnl_aig::import;
use hnl_flat::{to_netlist, Cell, CellKind, FlatNetlist, InputPort, OutputPort};

/// Section 3.3, as a function of the cell name and its pins `A B C D`.
fn table(name: &str, v: &[bool]) -> bool {
    let ones = v.iter().filter(|&&b| b).count();
    match name {
        "BUF" => v[0],
        "NOT" => !v[0],
        "AND2" | "AND3" | "AND4" => ones == v.len(),
        "OR2" | "OR3" | "OR4" => ones > 0,
        "NAND2" | "NAND3" | "NAND4" => ones != v.len(),
        "NOR2" | "NOR3" | "NOR4" => ones == 0,
        "XOR2" | "XOR3" => ones % 2 == 1,
        "XNOR2" | "XNOR3" => ones % 2 == 0,
        // Y = S ? B : A (pins A B S).
        "MUX2" => {
            if v[2] {
                v[1]
            } else {
                v[0]
            }
        }
        other => panic!("not an accepted cell: {other}"),
    }
}

/// One input port `x` of `arity` bits, one cell reading its bits in pin
/// order, one output `y`. No flops, so no clock.
fn one_cell(kind: CellKind) -> FlatNetlist {
    let n = kind.arity() as u32;
    FlatNetlist {
        top: "one".into(),
        inputs: vec![InputPort {
            name: "x".into(),
            width: n,
        }],
        outputs: vec![OutputPort {
            name: "y".into(),
            bits: vec![2 + n],
        }],
        flops: vec![],
        cells: vec![Cell {
            kind,
            ins: (0..n).map(|k| 2 + k).collect(),
        }],
        symbols: vec![],
    }
}

/// Lane `r` of input bit `k` is bit `k` of row `r`.
fn rows(arity: usize) -> Vec<u64> {
    (0..arity)
        .map(|k| (0..1u64 << arity).fold(0u64, |w, r| w | ((r >> k & 1) << r)))
        .collect()
}

#[test]
fn every_cell_kind_matches_the_table_through_e2_and_e1() {
    for kind in CellKind::ALL {
        let flat = one_cell(kind);
        let n = kind.arity();
        let cut = import(&flat).unwrap();
        let words = rows(n);
        let got = cut.step64(&words, &[]).unwrap().o[0];

        // E1: the same one-cell design on the HNL simulator, 64 lanes.
        let nl = to_netlist(&flat).unwrap();
        let mut sim = HnlSimulator64::new(&nl).unwrap();
        sim.set_input_lanes("x", &words).unwrap();
        let e1 = sim.read_lanes("y").unwrap()[0];

        for r in 0..1u64 << n {
            let v: Vec<bool> = (0..n).map(|k| r >> k & 1 == 1).collect();
            let want = table(kind.name(), &v);
            assert_eq!(got >> r & 1 == 1, want, "{} row {r:#b} (E2)", kind.name());
            assert_eq!(e1 >> r & 1 == 1, want, "{} row {r:#b} (E1)", kind.name());
            // and the reference model's own function agrees with the table
            assert_eq!(
                kind.eval(&v),
                Some(want),
                "{} row {r:#b} (eval)",
                kind.name()
            );
        }
    }
    println!(
        "cell conformance: 19 cell kinds, every row, E1 and E2 against spec 3.3; \
         gate.primitives.correct is NOT discharged here (logic-gates truth tables do that)"
    );
}

/// The pin order of MUX2 is the one most often transposed: pin it with the
/// single row of spec 3.3, and with a second operand assignment.
#[test]
fn mux2_operand_order_is_pinned() {
    let flat = one_cell(CellKind::Mux2);
    let cut = import(&flat).unwrap();
    let eval = |a: bool, b: bool, s: bool| -> bool {
        let w = |x: bool| if x { !0u64 } else { 0 };
        cut.step64(&[w(a), w(b), w(s)], &[]).unwrap().o[0] & 1 == 1
    };
    // (A=0, B=1, S=0) -> 0 ; (A=0, B=1, S=1) -> 1
    assert!(!eval(false, true, false));
    assert!(eval(false, true, true));
    // and the mirror image
    assert!(eval(true, false, false));
    assert!(!eval(true, false, true));
}

/// Cells compose: every kind wired to the outputs of the previous one, over
/// random inputs, against the table applied cell by cell.
#[test]
fn chains_of_cells_match_the_table() {
    let mut rng = Rng::new(7);
    for round in 0..200 {
        let ib = 6u32;
        let mut cells = Vec::new();
        let mut vals: Vec<Vec<bool>> = Vec::new(); // per id (for lane 0 of 64 rows)
        let _ = &mut vals;
        for j in 0..12u32 {
            let kind = rng.pick(&CellKind::ALL);
            let own = 2 + ib + j;
            let ins = (0..kind.arity())
                .map(|_| rng.below(u64::from(own)) as u32)
                .collect();
            cells.push(Cell { kind, ins });
        }
        let flat = FlatNetlist {
            top: "chain".into(),
            inputs: vec![InputPort {
                name: "x".into(),
                width: ib,
            }],
            outputs: vec![OutputPort {
                name: "y".into(),
                bits: (0..12).map(|j| 2 + ib + j).collect(),
            }],
            flops: vec![],
            cells,
            symbols: vec![],
        };
        let cut = import(&flat).unwrap();
        // 64 rows of the 6 input bits: lane r is the value r.
        let words = rows(ib as usize);
        let out = cut.step64(&words, &[]).unwrap().o;
        for r in 0..64u64 {
            let mut val = vec![false, true];
            val.extend((0..ib).map(|k| r >> k & 1 == 1));
            for c in &flat.cells {
                let v: Vec<bool> = c.ins.iter().map(|&i| val[i as usize]).collect();
                val.push(table(c.kind.name(), &v));
            }
            for j in 0..12usize {
                assert_eq!(
                    out[j] >> r & 1 == 1,
                    val[(2 + ib) as usize + j],
                    "round {round} row {r} cell {j}"
                );
            }
        }
    }
}
