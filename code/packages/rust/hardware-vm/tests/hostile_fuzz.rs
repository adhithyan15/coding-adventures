//! Seeded fuzzing of the HNL simulator: no new dependencies, fully
//! deterministic (splitmix64), no panics allowed.
//!
//! Four strategies, each run `iters()` times (default 300; set
//! `HNL_FUZZ_ITERS=20000` for a long soak):
//!
//! 1. **Random valid designs + random drive** (`fuzz_random_designs_*`):
//!    generate an acyclic random netlist of every supported cell type,
//!    drive it with random (including invalid) calls, and check an
//!    independent reference model of the semantics after every call.
//! 2. **Differential** (`fuzz_64_lane_mode_equals_64_scalar_runs`): the
//!    64-lane simulator must equal 64 scalar simulators driven with the
//!    matching bit of every lane word, signal by signal, after every call.
//! 3. **Struct mutation** (`fuzz_mutated_netlists_*`): take a valid netlist
//!    and corrupt public fields (bit indices, widths, names, cell types,
//!    pins); the simulator must return `Ok` or `Err`, and an `Ok` simulator
//!    must survive random drive.
//! 4. **Text mutation** (`fuzz_mutated_json_*`): corrupt the JSON text,
//!    parse, and push whatever parses through the simulator.
//!
//! Invariants asserted everywhere: no panic; after an `Ok` `set_input` the
//! port reads back the value; an `Err` never leaves the simulator unable to
//! answer `read`.

mod common;

use common::*;
use gate_netlist_format::{Instance, Net, NetSlice, Netlist, Port};
use hardware_vm::hnl::{HnlError, HnlSimulator, HnlSimulator64};
use std::collections::HashMap;

fn iters() -> u64 {
    std::env::var("HNL_FUZZ_ITERS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(300)
}

// ---------------------------------------------------------------------------
// Random valid design generator
// ---------------------------------------------------------------------------

/// Cell types and their input pin names, in the simulator's evaluation order.
const COMB: &[(&str, &[&str])] = &[
    ("BUF", &["A"]),
    ("NOT", &["A"]),
    ("AND2", &["A", "B"]),
    ("AND3", &["A", "B", "C"]),
    ("AND4", &["A", "B", "C", "D"]),
    ("OR2", &["A", "B"]),
    ("OR3", &["A", "B", "C"]),
    ("OR4", &["A", "B", "C", "D"]),
    ("NAND2", &["A", "B"]),
    ("NAND3", &["A", "B", "C"]),
    ("NAND4", &["A", "B", "C", "D"]),
    ("NOR2", &["A", "B"]),
    ("NOR3", &["A", "B", "C"]),
    ("NOR4", &["A", "B", "C", "D"]),
    ("XOR2", &["A", "B"]),
    ("XOR3", &["A", "B", "C"]),
    ("XNOR2", &["A", "B"]),
    ("XNOR3", &["A", "B", "C"]),
    ("MUX2", &["A", "B", "S"]),
    ("CONST_0", &[]),
    ("CONST_1", &[]),
];

/// Reference truth function for a combinational cell: inputs in pin order.
fn model_gate(ty: &str, i: &[bool]) -> bool {
    let all = |v: &[bool]| v.iter().all(|&b| b);
    let any = |v: &[bool]| v.iter().any(|&b| b);
    let parity = |v: &[bool]| v.iter().filter(|&&b| b).count() % 2 == 1;
    match ty {
        "BUF" => i[0],
        "NOT" => !i[0],
        "MUX2" => {
            if i[2] {
                i[1]
            } else {
                i[0]
            }
        }
        "CONST_0" => false,
        "CONST_1" => true,
        t if t.starts_with("AND") => all(i),
        t if t.starts_with("OR") => any(i),
        t if t.starts_with("NAND") => !all(i),
        t if t.starts_with("NOR") => !any(i),
        t if t.starts_with("XOR") => parity(i),
        t if t.starts_with("XNOR") => !parity(i),
        _ => unreachable!("{ty}"),
    }
}

/// A signal bit: (net name, bit).
type Bit = (String, u32);

struct CombSpec {
    ty: &'static str,
    ins: Vec<Bit>,
    out: Bit,
}

struct FlopSpec {
    ty: &'static str,
    d: Bit,
    r: Option<Bit>,
    s: Option<Bit>,
    q: Bit,
}

struct Design {
    nl: Netlist,
    comb: Vec<CombSpec>,
    flops: Vec<FlopSpec>,
    /// input ports other than clk: (name, width)
    inputs: Vec<(String, u32)>,
    /// every readable signal (ports and nets) with its width
    signals: Vec<(String, u32)>,
}

/// Build a random acyclic design.  `async_from_nets` allows R/S pins to be
/// driven by arbitrary internal nets (which can make the async feedback
/// depend on flop state: the simulator must then refuse the design with
/// `Unsupported`, not run it).
fn random_design(rng: &mut Rng, with_flops: bool, async_from_nets: bool) -> Design {
    let n_in = 2 + rng.below(4) as usize;
    let mut inputs: Vec<(String, u32)> = vec![("clk".into(), 1)];
    let mut ports = vec![input("clk", 1)];
    let mut avail: Vec<Bit> = Vec::new();
    let mut plain_inputs: Vec<(String, u32)> = Vec::new();
    for k in 0..n_in {
        let w = if k == 0 { 4 } else { 1 };
        let name = format!("i{k}");
        ports.push(input(&name, w));
        plain_inputs.push((name.clone(), w));
        for b in 0..w {
            avail.push((name.clone(), b));
        }
    }
    inputs.extend(plain_inputs.iter().cloned());
    let mut nets: Vec<Net> = Vec::new();
    let mut signals: Vec<(String, u32)> = inputs.clone();

    // flop Q nets first, so combinational logic can read them
    let n_flops = if with_flops { rng.below(6) as usize } else { 0 };
    let mut flops: Vec<FlopSpec> = Vec::new();
    for f in 0..n_flops {
        let q = format!("q{f}");
        nets.push(Net::new(&q, 1));
        signals.push((q.clone(), 1));
        avail.push((q.clone(), 0));
        let ty = ["DFF", "DFF_R", "DFF_S", "DFF_RS"][rng.below(4) as usize];
        flops.push(FlopSpec {
            ty,
            d: ("".into(), 0),
            r: None,
            s: None,
            q: (q, 0),
        });
    }
    // combinational cells, each reading only earlier signals
    let n_comb = 1 + rng.below(40) as usize;
    let mut comb: Vec<CombSpec> = Vec::new();
    for c in 0..n_comb {
        let (ty, pins) = COMB[rng.below(COMB.len() as u64) as usize];
        let ins: Vec<Bit> = pins
            .iter()
            .map(|_| avail[rng.below(avail.len() as u64) as usize].clone())
            .collect();
        let out_name = format!("w{c}");
        nets.push(Net::new(&out_name, 1));
        signals.push((out_name.clone(), 1));
        let out = (out_name, 0);
        avail.push(out.clone());
        comb.push(CombSpec { ty, ins, out });
    }
    // flop D / R / S: D from anything (a flop breaks the cycle); R and S
    // from input bits (or, if allowed, any signal)
    let input_bits: Vec<Bit> = avail
        .iter()
        .filter(|b| b.0.starts_with('i'))
        .cloned()
        .collect();
    for f in &mut flops {
        f.d = avail[rng.below(avail.len() as u64) as usize].clone();
        let pick = |rng: &mut Rng| -> Bit {
            if async_from_nets && rng.chance(1, 2) {
                avail[rng.below(avail.len() as u64) as usize].clone()
            } else {
                input_bits[rng.below(input_bits.len() as u64) as usize].clone()
            }
        };
        if f.ty.ends_with("_R") || f.ty.ends_with("_RS") {
            f.r = Some(pick(rng));
        }
        if f.ty.ends_with("_S") || f.ty.ends_with("_RS") {
            f.s = Some(pick(rng));
        }
    }

    // instances, shuffled so listing order is not dependency order
    let mut insts: Vec<Instance> = Vec::new();
    for (c, spec) in comb.iter().enumerate() {
        let pins = COMB.iter().find(|(t, _)| *t == spec.ty).unwrap().1;
        let mut i = Instance::new(format!("c{c}"), spec.ty);
        for (p, b) in pins.iter().zip(&spec.ins) {
            i = i.connect(*p, NetSlice::single(&b.0, b.1));
        }
        i = i.connect("Y", NetSlice::single(&spec.out.0, 0));
        insts.push(i);
    }
    for (k, f) in flops.iter().enumerate() {
        let mut i = Instance::new(format!("f{k}"), f.ty)
            .connect("D", NetSlice::single(&f.d.0, f.d.1))
            .connect("CLK", NetSlice::single("clk", 0))
            .connect("Q", NetSlice::single(&f.q.0, 0));
        if let Some(r) = &f.r {
            i = i.connect("R", NetSlice::single(&r.0, r.1));
        }
        if let Some(s) = &f.s {
            i = i.connect("S", NetSlice::single(&s.0, s.1));
        }
        insts.push(i);
    }
    for i in (1..insts.len()).rev() {
        let j = rng.below(i as u64 + 1) as usize;
        insts.swap(i, j);
    }
    let nl = netlist(module("rnd", ports, nets, insts));
    Design {
        nl,
        comb,
        flops,
        inputs: plain_inputs,
        signals,
    }
}

/// Independent reference: evaluates the design from scratch the slow way.
struct Model<'a> {
    d: &'a Design,
    inp: HashMap<Bit, bool>,
    q: Vec<bool>,
    clk: bool,
}

impl<'a> Model<'a> {
    fn new(d: &'a Design) -> Self {
        let mut m = Model {
            d,
            inp: HashMap::new(),
            q: vec![false; d.flops.len()],
            clk: false,
        };
        m.async_settle();
        m
    }

    /// All net values given inputs and current Q.
    fn eval(&self) -> HashMap<Bit, bool> {
        let mut v: HashMap<Bit, bool> = self.inp.clone();
        for (f, &q) in self.d.flops.iter().zip(&self.q) {
            v.insert(f.q.clone(), q);
        }
        for c in &self.d.comb {
            let ins: Vec<bool> = c.ins.iter().map(|b| *v.get(b).unwrap_or(&false)).collect();
            v.insert(c.out.clone(), model_gate(c.ty, &ins));
        }
        v
    }

    /// Apply R (beats S) to the flops until nothing changes (bounded).
    fn async_settle(&mut self) {
        for _ in 0..(4 * self.d.flops.len() + 16) {
            let v = self.eval();
            let mut changed = false;
            for (k, f) in self.d.flops.iter().enumerate() {
                let r = f.r.as_ref().is_some_and(|b| *v.get(b).unwrap_or(&false));
                let s = f.s.as_ref().is_some_and(|b| *v.get(b).unwrap_or(&false));
                let nq = (self.q[k] || s) && !r;
                if nq != self.q[k] {
                    self.q[k] = nq;
                    changed = true;
                }
            }
            if !changed {
                return;
            }
        }
    }

    /// Set an input port to `value` (bit i of value -> port bit i).
    fn set(&mut self, port: &str, width: u32, value: u64) {
        let rising = port == "clk" && value == 1 && !self.clk;
        if rising {
            let v = self.eval();
            let sampled: Vec<bool> = self
                .d
                .flops
                .iter()
                .map(|f| *v.get(&f.d).unwrap_or(&false))
                .collect();
            self.q = sampled;
        }
        if port == "clk" {
            self.clk = value == 1;
        }
        for b in 0..width {
            self.inp
                .insert((port.to_string(), b), (value >> b) & 1 == 1);
        }
        // `rising` replaced every Q with D; flops not on the clock do not
        // exist here (all flops share clk), so that is exact.
        self.async_settle();
    }

    fn read(&self, name: &str, width: u32) -> u64 {
        let v = self.eval();
        (0..width).fold(0u64, |acc, b| {
            acc | (u64::from(*v.get(&(name.to_string(), b)).unwrap_or(&false)) << b)
        })
    }
}

#[test]
fn fuzz_random_designs_match_an_independent_reference_model() {
    let mut rng = Rng(0x5EED_0001);
    for it in 0..iters() {
        let d = random_design(&mut rng, true, false);
        let mut sim = HnlSimulator::new(&d.nl).unwrap_or_else(|e| panic!("iter {it}: {e}"));
        let mut model = Model::new(&d);
        for step in 0..40 {
            // random legal drive
            let which = rng.below(d.inputs.len() as u64 + 1) as usize;
            let (name, width) = if which == 0 {
                ("clk".to_string(), 1)
            } else {
                d.inputs[which - 1].clone()
            };
            let value = rng.next() & ((1u64 << width) - 1);
            sim.set_input(&name, value).unwrap();
            model.set(&name, width, value);
            assert_eq!(sim.read(&name).unwrap(), value, "iter {it} step {step}");
            for (sig, w) in &d.signals {
                assert_eq!(
                    sim.read(sig).unwrap(),
                    model.read(sig, *w),
                    "iter {it} step {step} signal {sig} design {:?}",
                    d.nl.to_json().unwrap()
                );
            }
        }
        // a full tick must equal low/high/low on the model
        for _ in 0..3 {
            sim.tick("clk").unwrap();
            for v in [0, 1, 0] {
                model.set("clk", 1, v);
            }
            for (sig, w) in &d.signals {
                assert_eq!(
                    sim.read(sig).unwrap(),
                    model.read(sig, *w),
                    "iter {it} tick {sig}"
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Differential: 64-lane mode == 64 scalar runs
// ---------------------------------------------------------------------------

#[test]
fn fuzz_64_lane_mode_equals_64_scalar_runs() {
    let mut rng = Rng(0x5EED_0064);
    let runs = (iters() / 10).max(20);
    for it in 0..runs {
        let d = random_design(&mut rng, true, it % 4 == 0);
        // Designs whose R/S happen to read flop state are (correctly) refused.
        let mut wide = match HnlSimulator64::new(&d.nl) {
            Ok(w) => w,
            Err(HnlError::Unsupported(_)) => continue,
            Err(e) => panic!("iter {it}: {e}"),
        };
        let mut scalars: Vec<HnlSimulator> =
            (0..64).map(|_| HnlSimulator::new(&d.nl).unwrap()).collect();
        let check = |wide: &HnlSimulator64, scalars: &[HnlSimulator], what: &str| {
            for (sig, _) in &d.signals {
                let lanes = wide.read_lanes(sig).unwrap();
                for (k, s) in scalars.iter().enumerate() {
                    let sb = s.read_lanes(sig).unwrap();
                    for (bit, &word) in lanes.iter().enumerate() {
                        assert_eq!(
                            (word >> k) & 1 == 1,
                            sb[bit],
                            "iter {it} {what}: lane {k} signal {sig}[{bit}]"
                        );
                    }
                }
            }
            for (k, s) in scalars.iter().enumerate() {
                let w: Vec<bool> = wide.state().iter().map(|&x| (x >> k) & 1 == 1).collect();
                assert_eq!(w, s.state(), "iter {it} {what}: lane {k} state");
            }
        };
        for step in 0..30 {
            let which = rng.below(d.inputs.len() as u64 + 3) as usize;
            let diverged_ok;
            match which {
                // load a random state, per-lane different
                x if x == d.inputs.len() + 2 && wide.flop_count() > 0 => {
                    let st: Vec<u64> = (0..wide.flop_count()).map(|_| rng.next()).collect();
                    let r64 = wide.load_state(&st);
                    let mut all_ok = true;
                    for (k, s) in scalars.iter_mut().enumerate() {
                        let sv: Vec<bool> = st.iter().map(|&w| (w >> k) & 1 == 1).collect();
                        all_ok &= s.load_state(&sv).is_ok();
                    }
                    diverged_ok = r64.is_ok() == all_ok;
                    if r64.is_err() {
                        break;
                    }
                }
                x => {
                    let (name, width) = if x == 0 || x > d.inputs.len() {
                        ("clk".to_string(), 1)
                    } else {
                        d.inputs[x - 1].clone()
                    };
                    let words: Vec<u64> = (0..width).map(|_| rng.next()).collect();
                    let r64 = wide.set_input_lanes(&name, &words);
                    let mut all_ok = true;
                    for (k, s) in scalars.iter_mut().enumerate() {
                        let bits: Vec<bool> = words.iter().map(|&w| (w >> k) & 1 == 1).collect();
                        all_ok &= s.set_input_lanes(&name, &bits).is_ok();
                    }
                    diverged_ok = r64.is_ok() == all_ok;
                    if r64.is_err() {
                        assert!(diverged_ok, "iter {it} step {step}: Ok/Err disagree");
                        break;
                    }
                }
            }
            assert!(
                diverged_ok,
                "iter {it} step {step}: wide and scalars disagree on Ok/Err"
            );
            check(&wide, &scalars, &format!("step {step}"));
        }
    }
}

#[test]
fn fuzz_splat_inputs_make_all_lanes_identical() {
    // `set_input` (a plain integer) drives every lane the same way, so a
    // 64-lane run driven only through it must have 64 identical lanes.
    let mut rng = Rng(0x5EED_5917);
    for _ in 0..(iters() / 5).max(10) {
        let d = random_design(&mut rng, true, false);
        let mut wide = HnlSimulator64::new(&d.nl).unwrap();
        for _ in 0..25 {
            let (name, width) = d.inputs[rng.below(d.inputs.len() as u64) as usize].clone();
            wide.set_input(&name, rng.next() & ((1u64 << width) - 1))
                .unwrap();
            if rng.chance(1, 3) {
                wide.tick("clk").unwrap();
            }
            for (sig, _) in &d.signals {
                for word in wide.read_lanes(sig).unwrap() {
                    assert!(word == 0 || word == u64::MAX, "{sig}: {word:#x}");
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Hostile drive of arbitrary simulators
// ---------------------------------------------------------------------------

const EVIL_VALUES: &[u64] = &[
    0,
    1,
    2,
    3,
    15,
    16,
    255,
    1 << 31,
    1 << 32,
    1 << 63,
    u64::MAX - 1,
    u64::MAX,
];
const EVIL_LANES: &[usize] = &[0, 1, 63, 64, 65, 1 << 32, usize::MAX - 1, usize::MAX];

/// Drive `sim` with `steps` random calls, valid and invalid; nothing may
/// panic, and successful input writes must read back.
fn hammer(sim: &mut HnlSimulator, rng: &mut Rng, names: &[String], steps: usize) {
    for _ in 0..steps {
        let name = if rng.chance(1, 5) {
            ["", "nope", "a\nb", "../x", "q ", "\u{202e}"][rng.below(6) as usize].to_string()
        } else {
            names[rng.below(names.len() as u64) as usize].clone()
        };
        let v = if rng.chance(1, 2) {
            EVIL_VALUES[rng.below(EVIL_VALUES.len() as u64) as usize]
        } else {
            rng.next()
        };
        match rng.below(10) {
            0..=2 => {
                if sim.set_input(&name, v).is_ok() {
                    assert_eq!(sim.read(&name).unwrap(), v, "readback of {name:?}");
                }
            }
            3 => {
                let _ = sim.tick(&name);
            }
            4 => {
                let _ = sim.read(&name);
                let _ = sim.read_lanes(&name);
                let _ = sim.read_lane(
                    &name,
                    EVIL_LANES[rng.below(EVIL_LANES.len() as u64) as usize],
                );
            }
            5 => {
                let n = if rng.chance(1, 2) {
                    sim.flop_count()
                } else {
                    rng.below(8) as usize
                };
                let st: Vec<bool> = (0..n).map(|_| rng.next() & 1 == 1).collect();
                let _ = sim.load_state(&st);
            }
            6 => {
                let fnames: Vec<String> = sim.flop_names().iter().map(|s| s.to_string()).collect();
                let pick = if !fnames.is_empty() && rng.chance(2, 3) {
                    fnames[rng.below(fnames.len() as u64) as usize].clone()
                } else {
                    name.clone()
                };
                let _ = sim.load_state_named(&[(pick.as_str(), rng.next() & 1 == 1)]);
            }
            7 => {
                let n = rng.below(70) as usize;
                let lanes: Vec<bool> = (0..n).map(|_| rng.next() & 1 == 1).collect();
                let _ = sim.set_input_lanes(&name, &lanes);
            }
            8 => {
                let _ = (sim.state(), sim.flop_names(), sim.cell_count());
            }
            _ => {
                let copy = sim.clone();
                let _ = copy.state();
            }
        }
    }
}

fn all_names(nl: &Netlist) -> Vec<String> {
    let m = &nl.modules[&nl.top];
    let mut v: Vec<String> = m.ports.iter().map(|p| p.name.clone()).collect();
    v.extend(m.nets.iter().map(|n| n.name.clone()));
    if v.is_empty() {
        v.push("x".into());
    }
    v
}

#[test]
fn fuzz_hostile_drive_of_random_designs_never_panics() {
    let mut rng = Rng(0x5EED_D21E);
    for _ in 0..iters() {
        let d = random_design(&mut rng, true, true);
        let names = all_names(&d.nl);
        match HnlSimulator::new(&d.nl) {
            Ok(mut sim) => hammer(&mut sim, &mut rng, &names, 60),
            Err(HnlError::Unsupported(_)) => {} // state-dependent R/S
            Err(e) => panic!("random valid design rejected: {e}"),
        }
    }
}

// ---------------------------------------------------------------------------
// Struct-level and text-level mutation
// ---------------------------------------------------------------------------

const TOKENS: &[&str] = &[
    "0",
    "1",
    "2",
    "3",
    "64",
    "65",
    "65535",
    "65536",
    "4294967295",
    "18446744073709551615",
    "-1",
    "1.5",
    "null",
    "true",
    "\"\"",
    "\"a\"",
    "\"clk\"",
    "\"q\"",
    "\"DFF\"",
    "\"DLATCH\"",
    "\"TBUF\"",
    "\"AND2\"",
    "\"inout\"",
    "\"input\"",
    "\"output\"",
    "[]",
    "{}",
    "\"\\u202e\"",
];

fn mutate_struct(nl: &mut Netlist, rng: &mut Rng) {
    let Some(m) = nl.modules.get_mut(&nl.top.clone()) else {
        return;
    };
    for _ in 0..1 + rng.below(3) {
        match rng.below(12) {
            0 if !m.instances.is_empty() => {
                let i = rng.below(m.instances.len() as u64) as usize;
                if let Some((_, c)) = m.instances[i].connections.iter_mut().next() {
                    c.bits = vec![[0u32, 1, 2, 7, 65_535, u32::MAX][rng.below(6) as usize]];
                }
            }
            1 if !m.instances.is_empty() => {
                let i = rng.below(m.instances.len() as u64) as usize;
                m.instances[i].cell_type =
                    ["DFF", "DLATCH", "TBUF", "AND2", "BUF", "MUX2", "WAT", ""]
                        [rng.below(8) as usize]
                        .to_string();
            }
            2 if !m.instances.is_empty() => {
                let i = rng.below(m.instances.len() as u64) as usize;
                let key = m.instances[i].connections.keys().next().cloned();
                if let Some(k) = key {
                    m.instances[i].connections.remove(&k);
                }
            }
            3 if !m.nets.is_empty() => {
                let i = rng.below(m.nets.len() as u64) as usize;
                m.nets[i].width = [0u32, 1, 2, 64, 65, 65_536, u32::MAX][rng.below(7) as usize];
            }
            4 if !m.ports.is_empty() => {
                let i = rng.below(m.ports.len() as u64) as usize;
                m.ports[i].width = [0u32, 1, 2, 64, 65, 65_536, u32::MAX][rng.below(7) as usize];
            }
            5 if !m.ports.is_empty() => {
                let i = rng.below(m.ports.len() as u64) as usize;
                m.ports[i].direction = match rng.below(3) {
                    0 => gate_netlist_format::Direction::Input,
                    1 => gate_netlist_format::Direction::Output,
                    _ => gate_netlist_format::Direction::Inout,
                };
            }
            6 if !m.instances.is_empty() => {
                let i = rng.below(m.instances.len() as u64) as usize;
                let dup = m.instances[i].clone();
                m.instances.push(dup);
            }
            7 if !m.instances.is_empty() => {
                let i = rng.below(m.instances.len() as u64) as usize;
                m.instances.remove(i);
            }
            8 if !m.instances.is_empty() => {
                let i = rng.below(m.instances.len() as u64) as usize;
                let j = rng.below(m.instances.len() as u64) as usize;
                // rewire a connection of i to a net used by j (loops, multi drivers)
                let src = m.instances[j].connections.values().next().cloned();
                if let (Some(src), Some(k)) =
                    (src, m.instances[i].connections.keys().next().cloned())
                {
                    m.instances[i].connections.insert(k, src);
                }
            }
            9 => m
                .ports
                .push(Port::new("clk", gate_netlist_format::Direction::Input, 1)),
            10 => m.nets.push(Net::new("clk", 1)),
            _ if !m.instances.is_empty() => {
                let i = rng.below(m.instances.len() as u64) as usize;
                m.instances[i].name =
                    ["", "clk", "q", "a\nb", "x"][rng.below(5) as usize].to_string();
            }
            _ => {}
        }
    }
}

#[test]
fn fuzz_mutated_netlists_are_ok_or_err_and_ok_ones_survive_drive() {
    let mut rng = Rng(0x5EED_0A11);
    let mut ok = 0u32;
    let mut err = 0u32;
    for _ in 0..iters() * 2 {
        let mut nl = if rng.chance(1, 2) {
            counter()
        } else {
            random_design(&mut rng, true, true).nl
        };
        mutate_struct(&mut nl, &mut rng);
        let names = all_names(&nl);
        match HnlSimulator::new(&nl) {
            Ok(mut sim) => {
                ok += 1;
                hammer(&mut sim, &mut rng, &names, 25);
            }
            Err(e) => {
                err += 1;
                let _ = e.to_string(); // formatting a hostile error must not panic
                let _ = format!("{e:?}");
            }
        }
        // the 64-lane engine must agree on accept/reject
        assert_eq!(
            HnlSimulator64::new(&nl).is_ok(),
            HnlSimulator::new(&nl).is_ok()
        );
    }
    assert!(
        ok > 0 && err > 0,
        "mutation corpus should hit both outcomes ({ok} ok, {err} err)"
    );
}

fn mutate_text(s: &str, rng: &mut Rng) -> String {
    let mut out = s.to_string();
    for _ in 0..1 + rng.below(4) {
        if out.is_empty() {
            break;
        }
        // work on char boundaries
        let chars: Vec<char> = out.chars().collect();
        let i = rng.below(chars.len() as u64) as usize;
        let j = (i + 1 + rng.below(8) as usize).min(chars.len());
        let (head, mid, tail): (String, String, String) = (
            chars[..i].iter().collect(),
            chars[i..j].iter().collect(),
            chars[j..].iter().collect(),
        );
        out = match rng.below(5) {
            0 => format!(
                "{head}{}{tail}",
                TOKENS[rng.below(TOKENS.len() as u64) as usize]
            ),
            1 => format!("{head}{tail}"),
            2 => format!("{head}{mid}{mid}{tail}"),
            3 => format!("{head}{tail}{mid}"),
            _ => format!(
                "{head}{}{tail}",
                ["{", "}", "[", "]", ",", ":", "\"", "\\", "\n"][rng.below(9) as usize]
            ),
        };
    }
    out
}

#[test]
fn fuzz_mutated_json_is_ok_or_err_and_ok_ones_survive_drive() {
    let mut rng = Rng(0x5EED_75E7);
    let bases: Vec<String> = vec![
        counter().to_json().unwrap(),
        random_design(&mut Rng(7), true, false)
            .nl
            .to_json()
            .unwrap(),
        random_design(&mut Rng(8), true, false)
            .nl
            .to_json()
            .unwrap(),
    ];
    let (mut parsed, mut built) = (0u32, 0u32);
    for _ in 0..iters() * 3 {
        let base = &bases[rng.below(bases.len() as u64) as usize];
        let doc = mutate_text(base, &mut rng);
        let Ok(nl) = Netlist::from_json(&doc) else {
            continue;
        };
        parsed += 1;
        let names = all_names_safe(&nl);
        if let Ok(mut sim) = HnlSimulator::new(&nl) {
            built += 1;
            hammer(&mut sim, &mut rng, &names, 20);
        }
    }
    assert!(parsed > 0, "the corpus should sometimes still parse");
    let _ = built;
}

/// Like `all_names` but tolerant of a mutated document with a missing top.
fn all_names_safe(nl: &Netlist) -> Vec<String> {
    match nl.modules.get(&nl.top) {
        Some(_) => all_names(nl),
        None => vec!["x".into()],
    }
}
