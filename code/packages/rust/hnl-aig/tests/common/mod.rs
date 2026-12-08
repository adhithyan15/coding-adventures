//! Shared helpers for the integration tests: a seeded PRNG (no `rand`
//! crate), a generator of valid random designs, the 64-lane differential
//! harness against `hnl_flat::Machine` and against `hardware-vm`'s
//! `HnlSimulator64`, and volume counters.
#![allow(dead_code)]

use gate_netlist_format::Netlist;
use hardware_vm::hnl::HnlSimulator64;
use hnl_aig::{import, CutAig};
use hnl_flat::{
    Cell, CellKind, FlatNetlist, Flop, FlopKind, InputPort, Machine, OutputPort, Symbol,
};

// ------------------------------------------------------------------ PRNG --

/// SplitMix64: tiny, fixed, and the same stream on every machine.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed)
    }
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Uniform in `0..n` (`n > 0`), by modulo: the bias is irrelevant here.
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    pub fn pick<T: Copy>(&mut self, xs: &[T]) -> T {
        xs[self.below(xs.len() as u64) as usize]
    }
    /// A word whose bits are each 1 with probability `p8 / 8`.
    pub fn word(&mut self, p8: u8) -> u64 {
        if p8 == 4 {
            return self.next();
        }
        let mut w = 0u64;
        for l in 0..64 {
            if self.below(8) < u64::from(p8) {
                w |= 1 << l;
            }
        }
        w
    }
}

// ---------------------------------------------------------------- volume --

thread_local! {
    // (designs, cycles, lane-cycles) compared by the current test thread.
    static VOLUME: std::cell::Cell<(u64, u64, u64)> = const { std::cell::Cell::new((0, 0, 0)) };
}

fn count(designs: u64, cycles: u64, lanes: u64) {
    VOLUME.with(|v| {
        let (d, c, l) = v.get();
        v.set((d + designs, c + cycles, l + cycles * lanes));
    });
}

/// Print one line: designs, cycles and lane-cycles compared by this test.
pub fn report(test: &str) {
    let (d, c, l) = VOLUME.with(|v| v.get());
    println!("VOLUME {test}: {d} designs, {c} design-cycles, {l} lane-cycles");
}

// ------------------------------------------------------ random designs ---

#[derive(Clone, Copy)]
pub struct Cfg {
    pub max_in_ports: u64,
    pub max_width: u64,
    pub max_flops: u64,
    pub max_cells: u64,
    /// Keep the R and S cones of each flop on a single input port (needed
    /// when the HNL simulator, which writes ports one at a time, is a vote).
    pub single_port_controls: bool,
}

impl Cfg {
    pub const SMALL: Cfg = Cfg {
        max_in_ports: 4,
        max_width: 4,
        max_flops: 8,
        max_cells: 30,
        single_port_controls: false,
    };
    pub const SAFE: Cfg = Cfg {
        single_port_controls: true,
        ..Cfg::SMALL
    };
}

/// A random valid design: every flop kind, every cell kind, forward `D`
/// reads, constants and inputs read directly, R/S built from cells over
/// inputs, the clock sometimes one bit of a wide port that also carries data.
pub fn random_flat(rng: &mut Rng, cfg: Cfg) -> FlatNetlist {
    let n_in = 1 + rng.below(cfg.max_in_ports) as usize;
    let inputs: Vec<InputPort> = (0..n_in)
        .map(|k| InputPort {
            name: format!("in{k}"),
            width: 1 + rng.below(cfg.max_width) as u32,
        })
        .collect();
    let ib: u32 = inputs.iter().map(|p| p.width).sum();
    let f = rng.below(cfg.max_flops + 1) as u32;
    let c = rng.below(cfg.max_cells + 1) as u32;
    let (q0, c0) = (2 + ib, 2 + ib + f);
    let t = c0 + c;
    let clock = if f > 0 {
        Some(2 + rng.below(u64::from(ib)) as u32)
    } else {
        None
    };
    // Which input port owns each input id (a bit mask of ports).
    let mut port_of = Vec::new();
    for (k, p) in inputs.iter().enumerate() {
        for _ in 0..p.width {
            port_of.push(k as u32);
        }
    }
    // `mask[id]`: Some(set of input ports the id depends on) if the id is
    // state-independent, None otherwise.
    let mut mask: Vec<Option<u64>> = vec![Some(0); t as usize];
    for id in 2..q0 {
        mask[id as usize] = Some(1 << port_of[(id - 2) as usize]);
    }
    for id in q0..c0 {
        mask[id as usize] = None;
    }
    let mut readable: Vec<u32> = (0..c0).filter(|&id| Some(id) != clock).collect();
    let mut cells = Vec::new();
    for j in 0..c {
        let kind = rng.pick(&CellKind::ALL);
        let ins: Vec<u32> = (0..kind.arity()).map(|_| rng.pick(&readable)).collect();
        let m = ins
            .iter()
            .try_fold(0u64, |acc, &id| mask[id as usize].map(|x| acc | x));
        mask[(c0 + j) as usize] = m;
        readable.push(c0 + j);
        cells.push(Cell { kind, ins });
    }
    let any_id: Vec<u32> = (0..t).filter(|&id| Some(id) != clock).collect();
    let mut flops = Vec::new();
    for _ in 0..f {
        let kind = rng.pick(&FlopKind::ALL);
        let port = rng.below(n_in as u64) as u32;
        let ok: Vec<u32> = (0..t)
            .filter(|&id| {
                Some(id) != clock
                    && match mask[id as usize] {
                        None => false,
                        Some(m) => !cfg.single_port_controls || m & !(1u64 << port) == 0,
                    }
            })
            .collect();
        flops.push(Flop {
            kind,
            d: rng.pick(&any_id),
            clk: clock.unwrap(),
            r: kind.has_r().then(|| rng.pick(&ok)),
            s: kind.has_s().then(|| rng.pick(&ok)),
        });
    }
    let n_out = 1 + rng.below(3) as usize;
    let outputs: Vec<OutputPort> = (0..n_out)
        .map(|k| OutputPort {
            name: format!("out{k}"),
            bits: (0..1 + rng.below(4)).map(|_| rng.pick(&any_id)).collect(),
        })
        .collect();
    // A symbol on about half of the flops: name s<id>, bit 0.
    let symbols: Vec<Symbol> = (q0..c0)
        .filter(|_| rng.below(2) == 0)
        .map(|id| Symbol {
            id,
            name: format!("s{id}"),
            bit: 0,
        })
        .collect();
    let net = FlatNetlist {
        top: "rnd".to_string(),
        inputs,
        outputs,
        flops,
        cells,
        symbols,
    };
    net.validate().expect("the generator makes valid designs");
    net
}

// ------------------------------------------------------------ stimulus ---

/// The probability numerator (out of 8) that each primary input bit is 1:
/// reset-like inputs are asserted rarely, so state is exercised between
/// resets; active-low ones are rarely deasserted.
pub fn probs_by_name(flat: &FlatNetlist, cut: &CutAig) -> Vec<u8> {
    let mut by_id = vec![4u8; flat.id_count() as usize];
    let mut id = 2usize;
    for p in &flat.inputs {
        let n = p.name.as_str();
        let pr = if n.starts_with("nrst") || n.ends_with("_n") {
            7
        } else if n.starts_with("rst") || n.starts_with("reset") {
            1
        } else {
            4
        };
        for _ in 0..p.width {
            by_id[id] = pr;
            id += 1;
        }
    }
    cut.i_ids.iter().map(|&id| by_id[id as usize]).collect()
}

/// Spread over all three classes without regard to names (random designs).
pub fn probs_mixed(cut: &CutAig) -> Vec<u8> {
    (0..cut.i.len()).map(|k| [4u8, 1, 7][k % 3]).collect()
}

/// Initial state words: lane 0 all zero, lane 1 all one, the rest random
/// (so the reset image, the all-zero, the all-one and random states all
/// occur, VER18 4.1).
pub fn start_state(rng: &mut Rng, flops: usize) -> Vec<u64> {
    (0..flops).map(|_| (rng.next() | 2) & !1).collect()
}

fn lane(words: &[u64], l: usize) -> Vec<bool> {
    words.iter().map(|w| w >> l & 1 == 1).collect()
}

// ------------------------------------------------------ vs. Machine -------

/// Compare the cut AIG with `hnl_flat::Machine` on `machine_lanes` of the 64
/// lanes for `cycles` cycles: identical outputs (read during the cycle,
/// before the edge) and identical state after every edge. The AIG evolves
/// its own state (`s' = d`), so any divergence shows up as a state mismatch.
pub fn diff_machine(
    flat: &FlatNetlist,
    cut: &CutAig,
    rng: &mut Rng,
    cycles: usize,
    machine_lanes: usize,
    probs: &[u8],
) {
    let ib = flat.input_bits() as usize;
    let mut sw = start_state(rng, cut.s.len());
    let mut machines: Vec<Machine<'_>> = (0..machine_lanes)
        .map(|_| Machine::new(flat).expect("machine accepts the value"))
        .collect();
    for (l, m) in machines.iter_mut().enumerate() {
        m.set_state(&lane(&sw, l)).expect("one bit per flop");
    }
    for cycle in 0..cycles {
        let iw: Vec<u64> = probs.iter().map(|&p| rng.word(p)).collect();
        let step = cut.step64(&iw, &sw).expect("shapes match");
        for (l, m) in machines.iter_mut().enumerate() {
            // Machine inputs: one entry per input id, the clock's ignored.
            let mut u = vec![false; ib];
            for (k, &id) in cut.i_ids.iter().enumerate() {
                u[id as usize - 2] = iw[k] >> l & 1 == 1;
            }
            let want_o = lane(&step.o, l);
            assert_eq!(
                m.outputs(&u).unwrap(),
                want_o,
                "outputs differ: cycle {cycle}, lane {l}"
            );
            let during = m.step(&u).unwrap();
            assert_eq!(during, want_o, "step outputs: cycle {cycle}, lane {l}");
            assert_eq!(
                m.state(),
                lane(&step.d, l).as_slice(),
                "state differs after the edge: cycle {cycle}, lane {l}"
            );
        }
        sw = step.d;
    }
    count(1, cycles as u64, machine_lanes as u64);
}

// ------------------------------------------------- vs. HnlSimulator64 ----

/// Write every input port (the clock-bearing port last, with its clock bit
/// high if `rise`), the way `hnl_common::apply` does in `hnl-flat`.
fn apply(sim: &mut HnlSimulator64, flat: &FlatNetlist, iw: &[u64], cut: &CutAig, rise: bool) {
    let clock = flat.clock_id();
    let word_of = |id: u32| -> u64 {
        match cut.i_ids.binary_search(&id) {
            Ok(k) => iw[k],
            Err(_) => 0,
        }
    };
    let mut id = 2u32;
    let mut clock_port: Option<(usize, Vec<u64>)> = None;
    for (pi, p) in flat.inputs.iter().enumerate() {
        let mut lanes: Vec<u64> = (0..p.width).map(|b| word_of(id + b)).collect();
        if let Some(c) = clock.filter(|&c| c >= id && c < id + p.width) {
            lanes[(c - id) as usize] = if rise { !0 } else { 0 };
            clock_port = Some((pi, lanes));
        } else {
            sim.set_input_lanes(&p.name, &lanes).expect("set input");
        }
        id += p.width;
    }
    if let Some((pi, lanes)) = clock_port {
        sim.set_input_lanes(&flat.inputs[pi].name, &lanes)
            .expect("set clock port");
    }
}

fn sim_outputs(sim: &HnlSimulator64, flat: &FlatNetlist) -> Vec<u64> {
    flat.outputs
        .iter()
        .flat_map(|p| sim.read_lanes(&p.name).expect("read output"))
        .collect()
}

/// Compare the cut AIG with `hardware-vm`'s HNL simulator on all 64 lanes.
/// `nl` is the HNL source of `flat` (flop order = flattened instance names
/// sorted bytewise, as `from_netlist` and `to_netlist` fix it).
///
/// Compare points (VER18 4.1): outputs during the cycle, before the edge;
/// state after the edge; and the outputs again after the edge, from the new
/// state, which checks `q_eff` against the simulator's settled flops.
pub fn diff_hnl(
    nl: &Netlist,
    flat: &FlatNetlist,
    cut: &CutAig,
    rng: &mut Rng,
    cycles: usize,
    probs: &[u8],
) {
    let mut sim = HnlSimulator64::new(nl).expect("simulator accepts the netlist");
    let mut names: Vec<(usize, String)> = sim
        .flop_names()
        .iter()
        .enumerate()
        .map(|(k, n)| (k, n.to_string()))
        .collect();
    names.sort_by(|a, b| a.1.as_bytes().cmp(b.1.as_bytes()));
    let order: Vec<usize> = names.iter().map(|x| x.0).collect(); // flat k -> sim idx
    assert_eq!(order.len(), cut.s.len(), "flop counts agree");
    let flat_state = |sim: &HnlSimulator64| -> Vec<u64> {
        let st = sim.state();
        order.iter().map(|&k| st[k]).collect()
    };
    // Load an arbitrary state, then read back what the simulator holds: a
    // flop whose R or S is asserted by the current inputs reads back its
    // effective value (VER18 4.1), so the AIG starts from the same state.
    let want = start_state(rng, cut.s.len());
    let mut in_sim_order = vec![0u64; want.len()];
    for (k, &sk) in order.iter().enumerate() {
        in_sim_order[sk] = want[k];
    }
    sim.load_state(&in_sim_order).expect("load_state");
    let mut sw = flat_state(&sim);
    for cycle in 0..cycles {
        let iw: Vec<u64> = probs.iter().map(|&p| rng.word(p)).collect();
        apply(&mut sim, flat, &iw, cut, false);
        let step = cut.step64(&iw, &sw).expect("shapes match");
        assert_eq!(
            sim_outputs(&sim, flat),
            step.o,
            "outputs differ before the edge, cycle {cycle}"
        );
        if flat.clock_id().is_some() {
            apply(&mut sim, flat, &iw, cut, true);
            assert_eq!(
                flat_state(&sim),
                step.d,
                "state differs after the edge, cycle {cycle}"
            );
            let after = cut.step64(&iw, &step.d).expect("shapes match");
            assert_eq!(
                sim_outputs(&sim, flat),
                after.o,
                "outputs differ after the edge, cycle {cycle}"
            );
            apply(&mut sim, flat, &iw, cut, false);
        }
        sw = step.d;
    }
    count(1, cycles as u64, 64);
}

/// Import and require success.
pub fn imp(flat: &FlatNetlist) -> CutAig {
    import(flat).unwrap_or_else(|e| panic!("import refused a valid design: {e}"))
}
