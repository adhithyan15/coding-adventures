//! A structured fuzzer (seeded in-test PRNG, no `rand` crate). Two kinds of
//! input, both aimed at the importer's re-checks:
//!
//! 1. **Mutants**: a valid random design with one to three structural
//!    mutations (an id moved to a boundary value, a pin dropped, a kind
//!    swapped, a clock changed, a width zeroed, a flop removed, ...).
//! 2. **Garbage**: a value drawn with no regard for validity at all, ids
//!    anywhere in `u32`.
//!
//! The contract checked for every input:
//!
//! * the importer never panics;
//! * it refuses *exactly* the values the HNLF validator refuses, **ignoring
//!   symbols** (the two are independent implementations of the same rules, so
//!   any disagreement is a bug in one of them). The cut does not read symbols
//!   at all: they are resolved by `StateSymbols`, which is fuzzed separately
//!   below against the validator's symbol rules;
//! * whatever it accepts passes the differential check against
//!   `hnl_flat::Machine` on all 64 lanes.

mod common;
use common::*;
use hnl_aig::{import, ImportError, ImportLimits, StateSymbols};
use hnl_flat::{Cell, CellKind, FlatNetlist, Flop, FlopKind, InputPort, OutputPort};

fn boundary_id(rng: &mut Rng, t: u32, own: u32) -> u32 {
    match rng.below(10) {
        0 => 0,
        1 => 1,
        2 => t,
        3 => t.saturating_add(1),
        4 => u32::MAX,
        5 => own,
        6 => own.wrapping_sub(1),
        7 => own.wrapping_add(1),
        _ => rng.below(u64::from(t) + 3) as u32,
    }
}

fn mutate(rng: &mut Rng, n: &mut FlatNetlist) {
    let t = n.id_count() as u32;
    let c0 = n.first_cell_id() as u32;
    match rng.below(14) {
        0 | 1 if !n.cells.is_empty() => {
            let j = rng.below(n.cells.len() as u64) as usize;
            let own = c0 + j as u32;
            if !n.cells[j].ins.is_empty() {
                let k = rng.below(n.cells[j].ins.len() as u64) as usize;
                n.cells[j].ins[k] = boundary_id(rng, t, own);
            }
        }
        2 if !n.flops.is_empty() => {
            let k = rng.below(n.flops.len() as u64) as usize;
            n.flops[k].d = boundary_id(rng, t, t);
        }
        3 if !n.flops.is_empty() => {
            let k = rng.below(n.flops.len() as u64) as usize;
            let id = boundary_id(rng, t, t);
            if n.flops[k].r.is_some() {
                n.flops[k].r = Some(id);
            } else if n.flops[k].s.is_some() {
                n.flops[k].s = Some(id);
            }
        }
        4 if !n.flops.is_empty() => {
            let k = rng.below(n.flops.len() as u64) as usize;
            n.flops[k].clk = boundary_id(rng, t, t);
        }
        5 if !n.cells.is_empty() => {
            let j = rng.below(n.cells.len() as u64) as usize;
            n.cells[j].kind = rng.pick(&CellKind::ALL);
        }
        6 if !n.cells.is_empty() => {
            let j = rng.below(n.cells.len() as u64) as usize;
            if rng.below(2) == 0 {
                n.cells[j].ins.pop();
            } else {
                n.cells[j].ins.push(boundary_id(rng, t, t));
            }
        }
        7 if !n.flops.is_empty() => {
            let k = rng.below(n.flops.len() as u64) as usize;
            n.flops[k].kind = rng.pick(&FlopKind::ALL);
        }
        8 => {
            let p = rng.below(n.inputs.len() as u64) as usize;
            n.inputs[p].width = rng.pick(&[0u32, 1, 2, 3, u32::MAX]);
        }
        9 => {
            let p = rng.below(n.outputs.len() as u64) as usize;
            let b = rng.below(n.outputs[p].bits.len() as u64) as usize;
            n.outputs[p].bits[b] = boundary_id(rng, t, t);
        }
        10 if n.inputs.len() + n.outputs.len() > 1 => {
            // two ports with one name
            let name = n.inputs[0].name.clone();
            n.outputs[0].name = name;
        }
        11 if !n.flops.is_empty() => {
            let k = rng.below(n.flops.len() as u64) as usize;
            n.flops.remove(k);
        }
        12 => {
            let kind = rng.pick(&CellKind::ALL);
            let ins = (0..kind.arity()).map(|_| boundary_id(rng, t, t)).collect();
            n.cells.push(Cell { kind, ins });
        }
        13 if n.cells.len() >= 2 => {
            let a = rng.below(n.cells.len() as u64) as usize;
            let b = rng.below(n.cells.len() as u64) as usize;
            n.cells.swap(a, b);
        }
        _ => {
            n.outputs[0].bits.push(boundary_id(rng, t, t));
        }
    }
}

/// `StateSymbols` never panics, and on a value the validator accepts it
/// accepts, and resolves every flop symbol to its flop index and refuses every
/// cell symbol as not-state.
fn symbols_agree(n: &FlatNetlist) {
    let t = StateSymbols::new(n, &ImportLimits::CEILING);
    if n.validate().is_ok() {
        let t = t.expect("the validator accepted the symbols");
        let (q0, c0) = (n.first_flop_id() as u32, n.first_cell_id() as u32);
        for s in &n.symbols {
            match t.get(&s.name, s.bit) {
                Ok(k) => assert_eq!(k as u32, s.id - q0),
                Err(e) => {
                    assert!(s.id >= c0, "{e}");
                    assert_eq!(e, ImportError::SymbolNotState { id: s.id });
                }
            }
        }
    }
}

/// The contract, for one value.
fn check(n: &FlatNetlist, rng: &mut Rng) -> bool {
    symbols_agree(n);
    // Symbols are outside the cut: compare on a copy without them.
    let mut bare = n.clone();
    bare.symbols.clear();
    let valid = bare.validate().is_ok();
    match import(n) {
        Ok(cut) => {
            assert!(valid, "importer accepted what the validator refuses: {n:?}");
            let probs = probs_mixed(&cut);
            diff_machine(&bare, &cut, rng, 12, 64, &probs);
            true
        }
        Err(e) => {
            assert!(!valid, "importer refused a valid design ({e}): {n:?}");
            let m = e.to_string();
            assert!(m.is_ascii() && !m.contains('\n'));
            false
        }
    }
}

#[test]
fn mutants_never_panic_and_agree_with_the_validator() {
    let mut rng = Rng::new(0xF022_0001);
    let (mut ok, mut refused) = (0u32, 0u32);
    for round in 0..4000 {
        let mut n = random_flat(&mut rng, Cfg::SMALL);
        for _ in 0..1 + rng.below(3) {
            mutate(&mut rng, &mut n);
        }
        if check(&n, &mut rng) {
            ok += 1;
        } else {
            refused += 1;
        }
        let _ = round;
    }
    println!("mutants: {ok} accepted and compared, {refused} refused");
    assert!(ok > 200 && refused > 200, "both outcomes must be exercised");
    report("fuzz mutants");
}

/// Values with no structure at all: counts and ids anywhere in `u32`.
#[test]
fn garbage_values_never_panic() {
    let mut rng = Rng::new(0xF022_0002);
    let mut ok = 0u32;
    for _ in 0..3000 {
        let wild = |rng: &mut Rng| -> u32 {
            match rng.below(4) {
                0 => rng.below(8) as u32,
                1 => rng.below(40) as u32,
                2 => rng.next() as u32,
                _ => u32::MAX - rng.below(3) as u32,
            }
        };
        let n = FlatNetlist {
            top: "garbage".into(),
            inputs: (0..rng.below(4))
                .map(|k| InputPort {
                    name: format!("i{k}"),
                    width: (rng.below(5)) as u32,
                })
                .collect(),
            outputs: (0..rng.below(4))
                .map(|k| OutputPort {
                    name: format!("o{k}"),
                    bits: (0..rng.below(4)).map(|_| wild(&mut rng)).collect(),
                })
                .collect(),
            flops: (0..rng.below(5))
                .map(|_| {
                    let kind = rng.pick(&FlopKind::ALL);
                    Flop {
                        kind,
                        d: wild(&mut rng),
                        clk: wild(&mut rng),
                        r: if rng.below(8) > 0 {
                            kind.has_r().then(|| wild(&mut rng))
                        } else {
                            Some(0)
                        },
                        s: kind.has_s().then(|| wild(&mut rng)),
                    }
                })
                .collect(),
            cells: (0..rng.below(8))
                .map(|_| {
                    let kind = rng.pick(&CellKind::ALL);
                    let arity = kind.arity() + usize::from(rng.below(8) == 0);
                    Cell {
                        kind,
                        ins: (0..arity).map(|_| wild(&mut rng)).collect(),
                    }
                })
                .collect(),
            symbols: vec![],
        };
        if check(&n, &mut rng) {
            ok += 1;
        }
    }
    println!("garbage: {ok} of 3000 were valid by chance");
}

/// Mutate only the symbols of a valid design: `StateSymbols` accepts exactly
/// when the validator (an independent implementation of HNLF 1.7) does.
#[test]
fn symbol_mutants_agree_with_the_validator() {
    let mut rng = Rng::new(0xF022_0003);
    let (mut ok, mut refused) = (0u32, 0u32);
    for _ in 0..3000 {
        let mut n = random_flat(&mut rng, Cfg::SMALL);
        let t = n.id_count() as u32;
        for _ in 0..1 + rng.below(3) {
            let id = rng.below(u64::from(t) + 2) as u32;
            let names = ["a", "b", "", "9x", "a b", "x.y$", "_"];
            let sym = hnl_flat::Symbol {
                id,
                name: if rng.below(8) == 0 {
                    "n".repeat(257)
                } else {
                    rng.pick(&names).to_string()
                },
                bit: rng.pick(&[0u32, 1, 4095, 4096, u32::MAX]),
            };
            let at = rng.below(n.symbols.len() as u64 + 1) as usize;
            if rng.below(3) == 0 && !n.symbols.is_empty() {
                let last = n.symbols.len() - 1;
                n.symbols[at.min(last)] = sym;
            } else {
                n.symbols.insert(at, sym);
            }
        }
        let valid = n.validate().is_ok();
        let t = StateSymbols::new(&n, &ImportLimits::CEILING);
        assert_eq!(t.is_ok(), valid, "{:?}", n.symbols);
        if valid {
            ok += 1;
        } else {
            refused += 1;
        }
        // the cut never cares
        import(&n).unwrap();
    }
    println!("symbol mutants: {ok} valid, {refused} refused");
    assert!(ok > 50 && refused > 500);
}
