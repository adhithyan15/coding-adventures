//! Seeded property test: random, hostile sequences of builder and library
//! calls (bad names, absurd sizes, signals from other builders, abandoned and
//! interleaved builders) must never panic, and when they do succeed the
//! result must flatten.  Seeds are explicit so a failure reproduces.

use hnl_bricks_comb::*;
use hnl_bricks_mem::*;
use hnl_builder::{Bus, Limits, NetlistBuilder, Sig};

struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

const NAMES: &[&str] = &[
    "a", "b", "clk", "rst", "x_1", "y", "", "bad name", "../x", "a\0", "\x1b[0m", "💥", "1x",
    "ok_name",
];
const SIZES: &[usize] = &[
    0,
    1,
    2,
    3,
    4,
    5,
    8,
    16,
    33,
    64,
    65,
    1 << 16,
    (1 << 16) + 1,
    u32::MAX as usize,
    usize::MAX,
];
const KINDS: &[&str] = &[
    "AND2", "OR3", "NOT", "MUX2", "DFF", "DFF_R", "CONST_1", "BUF", "NOPE", "TBUF", "DLATCH",
];

fn limits() -> Limits {
    Limits {
        max_width: 64,
        max_cells: 4_000,
        max_nets: 4_000,
        max_modules: 16,
        max_module_depth: 4,
        max_name_len: 16,
        ..Limits::DEFAULT
    }
}

struct World {
    hostile: bool,
    rng: Rng,
    sigs: Vec<Sig>,
    buses: Vec<Bus>,
}

impl World {
    fn sig(&mut self) -> Sig {
        if self.sigs.is_empty() {
            return Sig::default_placeholder();
        }
        let i = self.rng.below(self.sigs.len());
        self.sigs[i]
    }
    fn bus(&mut self) -> Bus {
        if self.buses.is_empty() || self.rng.below(6) == 0 {
            return (0..self.rng.below(5)).map(|_| self.sig()).collect();
        }
        let i = self.rng.below(self.buses.len());
        self.buses[i].clone()
    }
    fn name(&mut self) -> &'static str {
        if self.hostile {
            NAMES[self.rng.below(NAMES.len())]
        } else {
            ["a", "b", "clk", "rst", "x_1", "y", "ok_name", "blk"][self.rng.below(8)]
        }
    }
    fn size(&mut self) -> usize {
        if self.hostile {
            SIZES[self.rng.below(SIZES.len())]
        } else {
            [1, 2, 3, 4, 5, 8, 16][self.rng.below(7)]
        }
    }
    fn small(&mut self) -> usize {
        self.rng.below(9)
    }
}

trait Ph {
    fn default_placeholder() -> Sig;
}
impl Ph for Sig {
    fn default_placeholder() -> Sig {
        NetlistBuilder::new("p").placeholder()
    }
}

fn step(b: &mut NetlistBuilder, w: &mut World, depth: usize) {
    match w.rng.below(26) {
        0 => {
            let (n, s) = (w.name(), w.size());
            let bus = b.input(n, s);
            w.sigs.extend(bus.iter().copied());
            w.buses.push(bus);
        }
        1 => {
            let (n, s) = (w.name(), w.size());
            b.output(n, s);
        }
        2 => {
            let (n, bus) = (w.name(), w.bus());
            b.drive_output(n, &bus);
        }
        3 => {
            let (n, bus) = (w.name(), w.bus());
            b.output_bus(n, &bus);
        }
        4 => {
            let n = w.name();
            let s = b.wire(n);
            w.sigs.push(s);
        }
        5 => {
            let (n, s) = (w.name(), w.size());
            let bus = b.wires(n, s);
            w.sigs.extend(bus.iter().copied());
            w.buses.push(bus);
        }
        6 => {
            let kind = KINDS[w.rng.below(KINDS.len())];
            let k = w.small().min(4);
            let ins: Vec<Sig> = (0..k).map(|_| w.sig()).collect();
            let s = b.cell(kind, &ins);
            w.sigs.push(s);
        }
        7 => {
            let (x, y) = (w.sig(), w.sig());
            let s = b.and(x, y);
            let t = b.xor(s, y);
            w.sigs.push(t);
        }
        8 => {
            let xs: Vec<Sig> = (0..w.small()).map(|_| w.sig()).collect();
            let s = b.and_n(&xs);
            let t = b.nor_n(&xs);
            let u = b.xnor_n(&xs);
            w.sigs.extend([s, t, u]);
        }
        9 => {
            let (x, y, s) = (w.bus(), w.bus(), w.sig());
            let m = b.mux_bus(&x, &y, s);
            w.buses.push(m);
        }
        10 => {
            let (v, s) = (w.rng.next(), w.size());
            let bus = b.konst_bus(v, s);
            w.buses.push(bus);
        }
        11 => {
            let (d, c, r, q) = (w.sig(), w.sig(), w.sig(), w.sig());
            b.dff_r_into(d, c, r, q);
            let _ = b.dff(d, c);
        }
        12 => {
            let (d, e, c, r) = (w.bus(), w.sig(), w.sig(), w.sig());
            let q = b.reg_we(&d, e, c, r);
            w.buses.push(q);
        }
        13 => {
            let (x, y, c) = (w.bus(), w.bus(), w.sig());
            let (s, co) = ripple_adder(b, &x, &y, c);
            w.buses.push(s);
            w.sigs.push(co);
            let _ = subtractor(b, &x, &y, c);
            let _ = equal(b, &x, &y);
            let _ = incrementer(b, &x, c);
            let _ = decrementer(b, &x, c);
            let _ = is_zero(b, &x);
            let _ = equals_const(b, &x, w.rng.next());
        }
        14 => {
            let n = w.small();
            let ins: Vec<Bus> = (0..n).map(|_| w.bus()).collect();
            let sel = w.bus();
            let y = mux_tree(b, &ins, &sel);
            w.buses.push(y);
        }
        15 => {
            let (sel, en) = (w.bus(), w.sig());
            let o = decoder(b, &sel, Some(en));
            w.sigs.extend(o);
            let n = w.size();
            let sel = w.bus();
            let _ = decoder_n(b, &sel, None, n);
        }
        16 => {
            let cfg = RegFileCfg {
                regs: w.size(),
                width: w.small(),
                read_ports: w.small(),
                write_ports: w.small(),
            };
            let _ = regfile_module(b, cfg);
            let (c, r) = (w.sig(), w.sig());
            let writes: Vec<WritePort> = (0..w.small().min(3))
                .map(|_| WritePort {
                    we: w.sig(),
                    addr: w.bus(),
                    data: w.bus(),
                })
                .collect();
            let reads: Vec<Bus> = (0..w.small().min(3)).map(|_| w.bus()).collect();
            let outs = regfile(b, cfg, c, r, &writes, &reads);
            w.buses.extend(outs);
        }
        17 => {
            let cfg = StackCfg {
                depth: w.size().min(70),
                width: w.small(),
            };
            let (p, q, c, r, d) = (w.sig(), w.sig(), w.sig(), w.sig(), w.bus());
            let o = stack(b, cfg, p, q, &d, c, r);
            w.buses.push(o.top);
            w.buses.push(o.ptr);
            let _ = stack_module(
                b,
                StackCfg {
                    depth: w.size(),
                    width: w.size(),
                },
            );
        }
        18 => {
            let (lv, l, e, c, r) = (w.bus(), w.sig(), w.sig(), w.sig(), w.sig());
            let (q, co) = up_counter(b, &lv, l, e, c, r);
            w.buses.push(q);
            w.sigs.push(co);
            let _ = up_counter_module(b, w.size());
        }
        19 => {
            let _ = ripple_adder_module(b, w.size());
            let _ = mux_tree_module(b, w.size(), w.size());
            let _ = decoder_module(b, w.size());
            let _ = register_module(b, w.size());
            let _ = equal_module(b, w.size());
        }
        20 if depth < 6 => {
            let n = w.name();
            let seed = w.rng.next();
            b.define_module(n, |m| {
                let mut w2 = World {
                    hostile: w.hostile,
                    rng: Rng::new(seed),
                    sigs: Vec::new(),
                    buses: Vec::new(),
                };
                for _ in 0..12 {
                    step(m, &mut w2, depth + 1);
                }
            });
        }
        21 => {
            let (n, m) = (w.name(), w.name());
            let conns: Vec<(&str, Bus)> =
                (0..w.rng.below(4)).map(|_| (w.name(), w.bus())).collect();
            let refs: Vec<(&str, &Bus)> = conns.iter().map(|(n, b)| (*n, b)).collect();
            let o = b.instance(n, m, &refs);
            let _ = b.out_bus(&o, w.name());
            let _ = b.out_sig(&o, w.name());
        }
        22 => {
            // a real module, then instances of it (some wrong)
            b.define_module("blk", |m| {
                let x = m.input("x", 2);
                m.output_bus("y", &x);
            });
            let bus = w.bus();
            let o = b.instance("ublk", "blk", &[("x", &bus)]);
            if let Some(y) = o.get("y") {
                w.buses.push(y.clone());
            }
        }
        23 => {
            let (c, r, e) = (w.sig(), w.sig(), w.bus());
            b.dff_r_bus_into(&e, c, r, &w.bus());
            b.reg_we_into(&e, c, r, c, &w.bus());
        }
        24 => {
            let (x, y) = (w.bus(), w.bus());
            let _ = (
                b.and_bus(&x, &y),
                b.or_bus(&x, &y),
                b.xor_bus(&x, &y),
                b.not_bus(&x),
            );
        }
        _ => {
            b.fail(hnl_builder::BuildError::BadParameter("fuzz".into()));
        }
    }
}

#[test]
fn random_call_sequences_never_panic() {
    run(true, 400, 20, 20);
}

#[test]
fn random_mostly_valid_call_sequences_never_panic() {
    // Valid names and small sizes: the sequences get deep into the real
    // code paths (mismatched widths and foreign signals still occur).
    run(false, 600, 5, 5);
}

fn run(hostile: bool, seeds: u64, min_ok: usize, min_err: usize) {
    let mut ok = 0;
    let mut err = 0;
    for seed in 0..seeds {
        let mut b = NetlistBuilder::with_limits(NAMES[(seed % 5) as usize], limits());
        let mut w = World {
            hostile,
            rng: Rng::new(seed),
            sigs: Vec::new(),
            buses: Vec::new(),
        };
        // Seed a few valid ports so that later steps have material.
        let a = b.input("pa", 4);
        w.sigs.extend(a.iter().copied());
        w.buses.push(a);
        let steps = 5 + w.rng.below(40);
        for _ in 0..steps {
            // 1 in 25: abandon the builder partway through.
            if w.rng.below(25) == 0 {
                break;
            }
            // Never inject the 'fail' step on every run: keep ~half successful.
            if seed % 2 == 0 && w.rng.below(26) == 25 {
                continue;
            }
            step(&mut b, &mut w, 0);
        }
        match b.finish() {
            Ok(nl) => {
                ok += 1;
                assert!(
                    nl.flatten().is_ok(),
                    "seed {seed}: built netlist must flatten"
                );
                let _ = nl.validate();
                let json = nl.to_json().unwrap();
                assert!(gate_netlist_format::Netlist::from_json(&json).is_ok());
            }
            Err(e) => {
                err += 1;
                assert!(e.to_string().len() < 600);
            }
        }
    }
    assert!(
        ok >= min_ok,
        "too few successful builds ({ok}) for the test to mean anything"
    );
    assert!(err >= min_err, "too few failing builds ({err})");
    eprintln!("fuzz hostile={hostile}: {ok} built, {err} rejected");
}

#[test]
fn interleaved_builders_with_swapped_signals_never_panic() {
    for seed in 0..100u64 {
        let mut rng = Rng::new(seed);
        let mut a = NetlistBuilder::with_limits("a", limits());
        let mut b = NetlistBuilder::with_limits("b", limits());
        let ba = a.input("x", 8);
        let bb = b.wires("w", 12);
        for _ in 0..30 {
            // Gates in builder `a` fed with builder `b`'s signals and back.
            let (i, j) = (rng.below(12), rng.below(8));
            let s = a.and(bb[i], ba[j]);
            let t = b.or(s, bb[rng.below(12)]);
            let _ = a.mux(t, s, ba[rng.below(8)]);
            if rng.below(7) == 0 {
                a.output_bus("o", &vec![t]);
            }
        }
        let _ = a.finish();
        let _ = b.finish();
    }
}

#[test]
fn abandoned_midway_builders_drop_cleanly() {
    for n in 0..50 {
        let mut b = NetlistBuilder::new("t");
        let a = b.input("a", 8);
        let q = b.wires("q", 8);
        b.define_module("m", |m| {
            m.input("x", 3);
        });
        for _ in 0..n {
            let _ = b.not_bus(&a);
        }
        let _ = q;
        drop(b); // never finished: no leak/panic, no Drop side effects
    }
}
