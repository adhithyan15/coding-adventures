//! Shared test harness: seeded RNG, 64-lane combinational and sequential
//! checkers that compare the HNL simulator against integer reference models.
#![allow(dead_code)]

use gate_netlist_format::Netlist;
use hardware_vm::hnl::HnlSimulator64;

/// Which representation of a block a test builds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Inline,
    Module,
}

pub const FORMS: [Form; 2] = [Form::Inline, Form::Module];

/// xorshift64*: tiny deterministic generator (seed supplied by the test).
pub struct Rng(pub u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

pub fn mask(w: u32) -> u64 {
    if w >= 64 {
        u64::MAX
    } else {
        (1u64 << w) - 1
    }
}

/// Assert `nl` validates cleanly, and so does its flattened form.
pub fn assert_valid(nl: &Netlist) {
    let r = nl.validate();
    assert!(r.ok(), "validate errors: {:?}", r.errors);
    let flat = nl.flatten().expect("flatten");
    let r = flat.validate();
    assert!(r.ok(), "flat validate errors: {:?}", r.errors);
    assert_eq!(flat.modules.len(), 1);
}

pub fn cell_count(nl: &Netlist) -> usize {
    nl.flatten().unwrap().stats().total_cells
}

/// How input vectors are produced.
#[derive(Clone, Copy)]
pub enum Vectors {
    /// Every combination of the input bits (total width must be <= 20).
    Exhaustive,
    /// `n` seeded random vectors.
    Random(usize, u64),
}

/// Check a combinational netlist against `model` for the given vectors.
/// `ins`/`outs` are `(port, width)`; `model` maps input values to output values.
pub fn comb_check(
    nl: &Netlist,
    ins: &[(&str, u32)],
    outs: &[(&str, u32)],
    vectors: Vectors,
    model: &dyn Fn(&[u64]) -> Vec<u64>,
) {
    let mut sim = HnlSimulator64::new(nl).expect("simulator");
    let total: u32 = ins.iter().map(|x| x.1).sum();
    let n = match vectors {
        Vectors::Exhaustive => {
            assert!(total <= 20);
            1usize << total
        }
        Vectors::Random(n, _) => n,
    };
    let mut rng = Rng::new(match vectors {
        Vectors::Random(_, s) => s,
        _ => 0,
    });
    let mut start = 0;
    while start < n {
        let k = (n - start).min(64);
        let mut vecs: Vec<Vec<u64>> = Vec::with_capacity(k);
        for l in 0..k {
            let idx = (start + l) as u64;
            let mut v = Vec::new();
            let mut sh = 0;
            for &(_, w) in ins {
                v.push(match vectors {
                    Vectors::Exhaustive => (idx >> sh) & mask(w),
                    Vectors::Random(..) => rng.next() & mask(w),
                });
                sh += w;
            }
            vecs.push(v);
        }
        for (i, &(name, w)) in ins.iter().enumerate() {
            let lanes: Vec<u64> = (0..w)
                .map(|bit| (0..k).fold(0u64, |acc, l| acc | (((vecs[l][i] >> bit) & 1) << l)))
                .collect();
            sim.set_input_lanes(name, &lanes).unwrap();
        }
        for (l, v) in vecs.iter().enumerate() {
            let want = model(v);
            for (j, &(name, _)) in outs.iter().enumerate() {
                let got = sim.read_lane(name, l).unwrap();
                assert_eq!(got, want[j], "output {name} for inputs {v:?}");
            }
        }
        start += k;
    }
}

/// A per-lane reference model of a sequential block.
pub trait Model {
    /// Outputs given the current inputs (handles async reset first).
    fn outputs(&mut self, ins: &[u64]) -> Vec<u64>;
    /// Advance by one rising clock edge with the same inputs.
    fn clock(&mut self, ins: &[u64]);
}

/// Stimulus description for one input port.
pub struct SeqIn {
    pub name: &'static str,
    pub width: u32,
    /// Probability of a 1 bit is `2^-sparse` (0 = uniform).
    pub sparse: u32,
}

pub fn si(name: &'static str, width: u32, sparse: u32) -> SeqIn {
    SeqIn {
        name,
        width,
        sparse,
    }
}

/// Run `cycles` clock cycles of 64 independent random sequences on `nl`,
/// comparing every output after the inputs settle and before each edge.
pub fn seq_check<M: Model>(
    nl: &Netlist,
    ins: &[SeqIn],
    outs: &[&str],
    cycles: usize,
    seed: u64,
    mk: &dyn Fn() -> M,
) {
    let mut sim = HnlSimulator64::new(nl).expect("simulator");
    let mut models: Vec<M> = (0..64).map(|_| mk()).collect();
    let mut rng = Rng::new(seed);
    for cyc in 0..cycles {
        let mut vals = vec![vec![0u64; ins.len()]; 64];
        for (i, inp) in ins.iter().enumerate() {
            let lanes: Vec<u64> = (0..inp.width)
                .map(|_| (0..=inp.sparse).fold(u64::MAX, |a, _| a & rng.next()))
                .collect();
            for (bit, lane) in lanes.iter().enumerate() {
                for (l, v) in vals.iter_mut().enumerate() {
                    v[i] |= ((lane >> l) & 1) << bit;
                }
            }
            sim.set_input_lanes(inp.name, &lanes).unwrap();
        }
        for (l, m) in models.iter_mut().enumerate() {
            let want = m.outputs(&vals[l]);
            for (j, name) in outs.iter().enumerate() {
                let got = sim.read_lane(name, l).unwrap();
                assert_eq!(
                    got, want[j],
                    "cycle {cyc} lane {l} output {name} inputs {:?}",
                    vals[l]
                );
            }
        }
        sim.tick("clk").unwrap();
        for (l, m) in models.iter_mut().enumerate() {
            m.clock(&vals[l]);
        }
    }
}

/// Drive two netlists with identical random lane stimulus for `cycles` cycles
/// (ticking `clk` when `clocked`) and require identical outputs in every lane.
/// Used to show that hierarchical, inline and flattened forms are equivalent.
pub fn equiv_check(
    a: &Netlist,
    b: &Netlist,
    ins: &[(&str, u32)],
    outs: &[&str],
    clocked: bool,
    cycles: usize,
    seed: u64,
) {
    let mut sa = HnlSimulator64::new(a).expect("sim a");
    let mut sb = HnlSimulator64::new(b).expect("sim b");
    let mut rng = Rng::new(seed);
    for cyc in 0..cycles {
        for &(name, w) in ins {
            let lanes: Vec<u64> = (0..w).map(|_| rng.next()).collect();
            sa.set_input_lanes(name, &lanes).unwrap();
            sb.set_input_lanes(name, &lanes).unwrap();
        }
        for o in outs {
            assert_eq!(
                sa.read_lanes(o).unwrap(),
                sb.read_lanes(o).unwrap(),
                "cycle {cyc} output {o}"
            );
        }
        if clocked {
            sa.tick("clk").unwrap();
            sb.tick("clk").unwrap();
        }
    }
}
