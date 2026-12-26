//! # The corpus (spec section 11, item 4)
//!
//! "A corpus beyond the Ingot-4 tops": the tops use only `DFF_R` on a bare
//! input, so a vote on them alone would say nothing about `DFF_S`, `DFF_RS`,
//! tied-off pins, pins driven by cells, or any of the 19 cell kinds.
//!
//! | Entry | What it is for |
//! |---|---|
//! | `ingot4_top_w8`, `ingot4_top_w12` | the two committed Ingot-4 tops |
//! | `all_cells` | every one of the 19 cell kinds, 6 inputs, all 64 vectors |
//! | `all_flops` | every flop kind; pins on inputs, on `BUF`/`NOT` chains, tied to 0 and 1 |
//! | `rand_1` .. `rand_8` | seeded random netlists with hostile names (keywords, `.`, `$`, case twins) |
//! | `dir_dff_r`, `dir_dff_s`, `dir_dff_rs`, `dir_vec_clk` | the directed asynchronous sequences of spec section 7 |
//! | `glitch` | the hazard example of spec section 2.2 |
//! | `tz_*` | time zero (spec section 2.3): tied pins, no poke |
//! | `reset_sync_s3` | the registered `reset-sync` brick (ING05 B9): `rst_in` pulses with no clock edge, releases between edges and a reset during a release |
//! | `cbus4_mon_b4_d4` | the registered `cbus4` monitor brick (ING05 B-cbus): 600 random events over the whole bus, after a reset |
//! | `timer_w8_p4_c1_r1` | the registered `timer` brick (ING05 B6): reload mode, a match, a counter write, a wrap, a flag clear and a reset between edges |
//! | `clock_enable_div_w16` | the registered `clock-enable-div` brick (ING05 B6): a held divisor, a divisor lowered below the count, `div = 0` and a reset between edges |
//! | `rom_image_a8_d8_async_*` | the registered `rom-image` brick (ING05 B2): its **gold model is a Verilog `case` table written from the image**, not from the netlist, so the equivalence vote compares the gates with the image |
//!
//! Every entry's module name equals its entry name, so the file is
//! `<name>.v` and Verilator's `DECLFILENAME` style check is satisfied
//! without a waiver.

use hnl_bricks_bus::{cbus4_monitor_module, Cbus4Cfg};
use hnl_bricks_io::{
    clock_enable_div_module, reset_sync_module, timer_module, ClockEnableDivCfg, ResetSyncCfg,
    TimerCfg,
};
use hnl_bricks_mem::{rom_image_module, RomImageCfg, RomRead};
use hnl_builder::NetlistBuilder;
use hnl_flat::{read, CellKind, FlatNetlist, FlopKind, Limits};

use crate::builder::NetBuilder;
use crate::rng::Rng;
use crate::trace::{random_events, Event};

/// One design of the corpus and how it is to be driven.
pub struct Entry {
    /// File stem and module name.
    pub name: String,
    /// One line for the README and the record.
    pub role: &'static str,
    /// The design.
    pub net: FlatNetlist,
    /// The stimulus; empty means "no event simulation" (never the case today).
    pub events: Vec<Event>,
    /// Poke every flop to 0 at time zero (see `tb`).
    pub poke: bool,
    /// A time-zero design: also run under Verilator with and without
    /// `--x-initial-edge`.
    pub time_zero: bool,
    /// The hazard example: the writer's Verilog is expected to *disagree* with
    /// the reference in an event simulation.
    pub expect_disagree: bool,
    /// A gold model that does not come from the netlist (the `rom-image` entry: a `case` table
    /// written from the image).  `None`: the gold model is built from the `hnl-aig` cut.
    pub gold: Option<String>,
}

fn entry(name: &str, role: &'static str, net: FlatNetlist, events: Vec<Event>) -> Entry {
    Entry {
        name: name.to_string(),
        role,
        net,
        events,
        poke: true,
        time_zero: false,
        expect_disagree: false,
        gold: None,
    }
}

fn set(port: usize, bit: u32, value: bool) -> Event {
    Event::Set { port, bit, value }
}

/// The whole corpus, in a fixed order.
pub fn corpus() -> Result<Vec<Entry>, String> {
    let mut v = Vec::new();
    for width in [8usize, 12] {
        v.push(ingot4_top(width)?);
    }
    v.push(all_cells()?);
    v.push(all_flops()?);
    for seed in 1..=8u64 {
        v.push(random_entry(seed)?);
    }
    v.push(dir_dff_r()?);
    v.push(dir_dff_s()?);
    v.push(dir_dff_rs()?);
    v.push(dir_vec_clk()?);
    v.push(glitch()?);
    for (name, kind, r, s) in [
        ("tz_r1", FlopKind::DffR, Some(1), None),
        ("tz_s1", FlopKind::DffS, None, Some(1)),
        ("tz_r1_s1", FlopKind::DffRs, Some(1), Some(1)),
        ("tz_r0_s1", FlopKind::DffRs, Some(0), Some(1)),
        ("tz_r0", FlopKind::DffR, Some(0), None),
    ] {
        v.push(time_zero(name, kind, r, s)?);
    }
    v.push(rom_image()?);
    v.push(reset_sync()?);
    v.push(cbus4_monitor()?);
    v.push(timer()?);
    v.push(clock_enable_div()?);
    Ok(v)
}

// -------------------------------------------------------------- rom_image ---

/// The image of the real registered `rom-image` set (`brick-proofs/src/bricks/rom_image.rs`):
/// 240 words of a test pattern, addresses 240 to 255 unprogrammed.  A copy, and it cannot drift
/// unseen: the module name carries the image's digest, and `brick-proofs` compares this entry's
/// record with the module digest of its claim.
fn rom_words() -> Vec<u64> {
    (0..240u64)
        .map(|a| ((a * a + 7 * a + 0x3E) ^ (a >> 4)) & 0xFF)
        .collect()
}

/// The image as a Verilog `case` table.  Nothing here looks at the netlist.
fn case_table(name: &str, words: &[u64]) -> String {
    let mut v = format!(
        "// Gold model written from the ROM image: a case table.\nmodule {name} (\\addr , \\data );\n  input [7:0] \\addr ;\n  output [7:0] \\data ;\n  reg [7:0] \\data ;\n  always @* begin\n    case (\\addr )\n"
    );
    for (a, w) in words.iter().enumerate() {
        v.push_str(&format!("      8'h{a:02x}: \\data = 8'h{w:02x};\n"));
    }
    v.push_str("      default: \\data = 8'h00;\n    endcase\n  end\nendmodule\n");
    v
}

fn rom_image() -> Result<Entry, String> {
    let words = rom_words();
    let cfg = RomImageCfg {
        addr_w: 8,
        data_w: 8,
        image: words.clone(),
        read: RomRead::Async,
    };
    let mut b = NetlistBuilder::new("brick_unused_root");
    let name = rom_image_module(&mut b, &cfg);
    let mut nl = b.finish().map_err(|e| format!("rom_image: {e:?}"))?;
    nl.top = name.clone();
    let net = hnl_flat::from_netlist(&nl).map_err(|e| format!("from_netlist: {e}"))?;
    // Every address, one bit changing at a time (a Gray-code walk).
    let mut events = vec![set(0, 0, false)];
    let mut prev = 0u32;
    for n in 1..256u32 {
        let g = n ^ (n >> 1);
        events.push(set(0, (g ^ prev).trailing_zeros(), g & (g ^ prev) != 0));
        prev = g;
    }
    let gold = case_table(&name, &words);
    let mut e = entry(
        &name,
        "the registered rom-image brick; gold is a case table written from the image",
        net,
        events,
    );
    e.gold = Some(gold);
    Ok(e)
}

// ------------------------------------------------------------- reset_sync ---

/// The real registered `reset-sync` set (`brick-proofs/src/bricks/reset_sync.rs`).  The events
/// are the part its synchronous claims cannot show: `rst_in` moving with no clock edge.
fn reset_sync() -> Result<Entry, String> {
    let cfg = ResetSyncCfg { stages: 3 };
    let mut b = NetlistBuilder::new("brick_unused_root");
    let name = reset_sync_module(&mut b, &cfg);
    let mut nl = b.finish().map_err(|e| format!("reset_sync: {e:?}"))?;
    nl.top = name.clone();
    let net = hnl_flat::from_netlist(&nl).map_err(|e| format!("from_netlist: {e}"))?;
    let rst = |v| set(1, 0, v);
    let edges = |n| std::iter::repeat_with(|| Event::Clock).take(n);
    let mut events = Vec::new();
    // release from power-up, then a pulse with no clock: asserted at once, released on edges
    events.extend(edges(4));
    events.extend([rst(true), rst(false)]);
    events.extend(edges(4));
    // held across edges, then released between them
    events.push(rst(true));
    events.extend(edges(2));
    events.push(rst(false));
    events.extend(edges(1));
    // a reset in the middle of a release starts the release again
    events.extend([rst(true), rst(false)]);
    events.extend(edges(4));
    Ok(entry(
        &name,
        "the registered reset-sync brick; assert between edges, release on edges",
        net,
        events,
    ))
}

// ----------------------------------------------------------------- cbus4 ---

/// The real registered `cbus4` monitor set.  Ports: `clk` 0, `rst` 1, then the bus.  A reset,
/// random bus traffic (the flags fill up), a reset with no clock edge, and more traffic.
fn cbus4_monitor() -> Result<Entry, String> {
    let net = brick_top(|b| cbus4_monitor_module(b, &Cbus4Cfg::REAL))?;
    let mut events = vec![set(1, 0, true), set(1, 0, false)];
    let mut rng = Rng::new(0x1760_0CB4);
    events.extend(random_events(&net, &mut rng, 300));
    events.extend([set(1, 0, true), set(1, 0, false)]);
    events.extend(random_events(&net, &mut rng, 300));
    Ok(entry(
        &net.top.clone(),
        "the registered cbus4 monitor brick; random bus traffic and resets",
        net,
        events,
    ))
}

// ----------------------------------------------------- timer and divider ---

/// The events that put `value` on the `width`-bit input port `port`, one bit at a time.
fn word(port: usize, width: u32, value: u64) -> impl Iterator<Item = Event> {
    (0..width).map(move |bit| set(port, bit, (value >> bit) & 1 == 1))
}

/// A brick's module-as-top, from the builder's module function.
fn brick_top(build: impl FnOnce(&mut NetlistBuilder) -> String) -> Result<FlatNetlist, String> {
    let mut b = NetlistBuilder::new("brick_unused_root");
    let name = build(&mut b);
    let mut nl = b.finish().map_err(|e| format!("{name}: {e:?}"))?;
    nl.top = name;
    hnl_flat::from_netlist(&nl).map_err(|e| format!("from_netlist: {e}"))
}

/// The real registered `timer` set.  Ports, in order: `clk` 0, `rst` 1, `en` 2, `wr_ctl` 3,
/// `ctl_d` 4, `wr_cnt` 5, `wdata` 6, `cmp` 7, `clear_flag` 8.
fn timer() -> Result<Entry, String> {
    let cfg = TimerCfg {
        cnt_w: 8,
        pre_w: 4,
        compare: true,
        reload: true,
    };
    let net = brick_top(|b| timer_module(b, &cfg))?;
    let clocks = |n| std::iter::repeat_with(|| Event::Clock).take(n);
    let mut events = vec![set(1, 0, true), set(1, 0, false)];
    // enable, reload mode, compare at 2
    events.extend(word(4, 2, 3));
    events.extend([set(3, 0, true), Event::Clock, set(3, 0, false)]);
    events.extend(word(7, 8, 2));
    events.push(set(2, 0, true));
    // counts 0, 1, 2, then back to 0 with the flag up (16 clocks a count)
    events.extend(clocks(52));
    events.extend([set(8, 0, true), Event::Clock, set(8, 0, false)]);
    // write near the top, with no compare in the way, and let it wrap
    events.extend(word(7, 8, 200));
    events.extend(word(6, 8, 254));
    events.extend([set(5, 0, true), Event::Clock, set(5, 0, false)]);
    events.extend(clocks(34));
    // paused, then a reset with no clock edge
    events.push(set(2, 0, false));
    events.extend(clocks(3));
    events.extend([set(1, 0, true), set(1, 0, false)]);
    events.extend(clocks(2));
    Ok(entry(
        &net.top.clone(),
        "the registered timer brick; reload, match, write, wrap, clear and reset",
        net,
        events,
    ))
}

/// The real registered `clock-enable-div` set.  Ports: `clk` 0, `rst` 1, `div` 2.
fn clock_enable_div() -> Result<Entry, String> {
    let cfg = ClockEnableDivCfg { div_w: 16 };
    let net = brick_top(|b| clock_enable_div_module(b, &cfg))?;
    let clocks = |n| std::iter::repeat_with(|| Event::Clock).take(n);
    let mut events = vec![set(1, 0, true), set(1, 0, false)];
    events.extend(clocks(2));
    events.extend(word(2, 16, 5));
    events.extend(clocks(13));
    // lowered below the running count: a pulse at once
    events.extend(word(2, 16, 2));
    events.extend(clocks(5));
    events.extend(word(2, 16, 0));
    events.extend(clocks(3));
    events.extend(word(2, 16, 9));
    events.extend(clocks(4));
    events.extend([set(1, 0, true), set(1, 0, false)]);
    events.extend(clocks(10));
    Ok(entry(
        &net.top.clone(),
        "the registered clock-enable-div brick; held, lowered and zero divisors, reset",
        net,
        events,
    ))
}

// ---------------------------------------------------------------- Ingot-4 ---

fn ingot4_top(width: usize) -> Result<Entry, String> {
    let name = format!("ingot4_top_w{width}");
    let nl = ingot4_netlist::build_top(width).map_err(|e| format!("build_top: {e:?}"))?;
    let net = hnl_flat::from_netlist(&nl).map_err(|e| format!("from_netlist: {e}"))?;
    if net.top != name {
        return Err(format!("unexpected top name {}", net.top));
    }
    // Ports: clk, rst, rom_data, test.  A reset sequence first (the tops have
    // an asynchronous reset on a bare input), then random stimulus.
    let rst = net
        .inputs
        .iter()
        .position(|p| p.name == "rst")
        .ok_or("no rst port")?;
    let mut events = vec![
        Event::Clock,
        set(rst, 0, true),
        Event::Clock,
        set(rst, 0, false),
    ];
    let mut rng = Rng::new(0x1760_0000 + width as u64);
    events.extend(random_events(&net, &mut rng, 600));
    Ok(entry(
        &name,
        "the committed Ingot-4 top (DFF_R on a bare reset input)",
        net,
        events,
    ))
}

// -------------------------------------------------------------- all_cells ---

fn all_cells() -> Result<Entry, String> {
    // Inputs a[3:0], b, c: six bits, so 64 vectors.
    let mut b = NetBuilder::new("all_cells", &[("a", 4), ("b", 1), ("c", 1)], 0);
    let a: Vec<u32> = (0..4).map(|k| b.input(0, k)).collect();
    let (bb, cc) = (b.input(1, 0), b.input(2, 0));
    use CellKind::*;
    let mut outs = vec![
        b.cell(Buf, &[a[0]]),
        b.cell(Not, &[a[1]]),
        b.cell(And2, &[a[0], a[1]]),
        b.cell(And3, &[a[0], a[1], a[2]]),
        b.cell(And4, &[a[0], a[1], a[2], a[3]]),
        b.cell(Or2, &[a[1], a[2]]),
        b.cell(Or3, &[a[0], a[2], bb]),
        b.cell(Or4, &[a[0], a[1], bb, cc]),
        b.cell(Nand2, &[a[2], a[3]]),
        b.cell(Nand3, &[a[0], bb, cc]),
        b.cell(Nand4, &[a[1], a[2], a[3], cc]),
        b.cell(Nor2, &[a[0], cc]),
        b.cell(Nor3, &[a[1], bb, cc]),
        b.cell(Nor4, &[a[0], a[1], a[2], a[3]]),
        b.cell(Xor2, &[a[0], bb]),
        b.cell(Xor3, &[a[1], a[2], cc]),
        b.cell(Xnor2, &[a[2], cc]),
        b.cell(Xnor3, &[a[0], a[3], bb]),
        // MUX2 pins are A B S: the select is the THIRD id (spec 2.1).
        b.cell(Mux2, &[a[0], a[1], bb]),
    ];
    // Cells reading cells and constants, and a second select position.
    let m2 = b.cell(Mux2, &[cc, a[3], a[0]]);
    let x = b.cell(And2, &[outs[0], outs[1]]);
    let y = b.cell(Xor2, &[x, m2]);
    let k = b.cell(Nor2, &[0, y]);
    let k1 = b.cell(Nand2, &[1, k]);
    outs.extend([m2, x, y, k, k1]);
    b.output("y", &outs);
    // A pass-through and a constant output: outputs may read any id but the clock.
    b.output("t", &[a[2], 0, 1]);
    let net = b.finish()?;
    // A Gray-code walk visits all 64 vectors changing one input bit per event.
    let mut events = vec![set(0, 0, false)];
    let mut prev = 0u32;
    for n in 1..64u32 {
        let g = n ^ (n >> 1);
        let bit = (g ^ prev).trailing_zeros();
        prev = g;
        let value = g >> bit & 1 == 1;
        let (port, pbit) = match bit {
            0..=3 => (0usize, bit),
            4 => (1, 0),
            _ => (2, 0),
        };
        events.push(set(port, pbit, value));
    }
    Ok(entry(
        "all_cells",
        "every cell kind, all 64 input vectors, no flop",
        net,
        events,
    ))
}

// -------------------------------------------------------------- all_flops ---

/// Where an asynchronous pin comes from.
#[derive(Clone, Copy)]
enum Pin {
    Tie(u32),
    In(u32),
    /// `NOT` of an input.
    Not(u32),
    /// `BUF(NOT(input))`, a two-cell chain.
    Chain(u32),
}

fn all_flops() -> Result<Entry, String> {
    // clk, d[3:0], and three control inputs a, b, c.
    let mut b = NetBuilder::new(
        "all_flops",
        &[("clk", 1), ("d", 4), ("a", 1), ("b", 1), ("c", 1)],
        1 + 5 + 5 + 12,
    );
    let clk = b.input(0, 0);
    let d: Vec<u32> = (0..4).map(|k| b.input(1, k)).collect();
    let (ia, ib, ic) = (b.input(2, 0), b.input(3, 0), b.input(4, 0));
    let resolve = |b: &mut NetBuilder, p: Pin| -> u32 {
        match p {
            Pin::Tie(t) => t,
            Pin::In(i) => i,
            Pin::Not(i) => b.cell(CellKind::Not, &[i]),
            Pin::Chain(i) => {
                let n = b.cell(CellKind::Not, &[i]);
                b.cell(CellKind::Buf, &[n])
            }
        }
    };
    let single = [
        Pin::In(ia),
        Pin::Not(ia),
        Pin::Chain(ib),
        Pin::Tie(0),
        Pin::Tie(1),
    ];
    let pairs = [
        (Pin::In(ia), Pin::In(ib)),
        (Pin::Not(ia), Pin::In(ib)),
        (Pin::In(ia), Pin::Not(ib)),
        (Pin::Chain(ic), Pin::In(ia)),
        (Pin::Tie(0), Pin::In(ib)),
        (Pin::In(ia), Pin::Tie(0)),
        (Pin::Tie(1), Pin::In(ib)),
        (Pin::In(ia), Pin::Tie(1)),
        (Pin::Tie(0), Pin::Tie(0)),
        (Pin::Tie(1), Pin::Tie(1)),
        (Pin::Tie(1), Pin::Tie(0)),
        (Pin::Tie(0), Pin::Tie(1)),
    ];
    // Flop k and its D: a mix of input bits, constants, feedback through a
    // cell, and another flop's output.
    let mut k = 0usize;
    let d_of = |b: &mut NetBuilder, k: usize| -> u32 {
        match k % 5 {
            0 => d[k % 4],
            1 => b.cell(CellKind::Xor2, &[b.flop(k), d[k % 4]]), // feedback
            2 => b.cell(CellKind::Mux2, &[d[0], d[1], b.flop(k.saturating_sub(1))]),
            3 => b.flop((k + 3) % 23), // another flop's output
            _ => k as u32 % 2,         // a constant D
        }
    };
    let dk = d_of(&mut b, k);
    b.set_flop(k, FlopKind::Dff, dk, clk, None, None);
    k += 1;
    for p in single {
        let r = resolve(&mut b, p);
        let dk = d_of(&mut b, k);
        b.set_flop(k, FlopKind::DffR, dk, clk, Some(r), None);
        k += 1;
    }
    for p in single {
        let s = resolve(&mut b, p);
        let dk = d_of(&mut b, k);
        b.set_flop(k, FlopKind::DffS, dk, clk, None, Some(s));
        k += 1;
    }
    for (pr, ps) in pairs {
        let r = resolve(&mut b, pr);
        let s = resolve(&mut b, ps);
        let dk = d_of(&mut b, k);
        b.set_flop(k, FlopKind::DffRs, dk, clk, Some(r), Some(s));
        k += 1;
    }
    let qs: Vec<u32> = (0..k).map(|j| b.flop(j)).collect();
    b.output("q", &qs);
    // Symbols on some flops (the `P#n` spelling) and none on the others (the
    // `#id` spelling).
    for (j, id) in qs.iter().enumerate().filter(|(j, _)| j % 3 == 0) {
        b.symbol(*id, "state", j as u32);
    }
    let net = b.finish()?;
    let mut rng = Rng::new(0xF10F);
    let events = random_events(&net, &mut rng, 900);
    Ok(entry(
        "all_flops",
        "every flop kind; pins on inputs, on BUF/NOT chains and tied to 0 and 1",
        net,
        events,
    ))
}

// ----------------------------------------------------------------- random ---

/// Names the random netlists draw from: Verilog keywords and primitives, names
/// that look like the writer's own, names with `.` and `$`, and case twins.
const HOSTILE: [&str; 30] = [
    "wire",
    "module",
    "endmodule",
    "reg",
    "assign",
    "input",
    "output",
    "always",
    "posedge",
    "begin",
    "end",
    "if",
    "else",
    "or",
    "and",
    "xor",
    "not",
    "buf",
    "case",
    "initial",
    "integer",
    "a.b$c",
    "x$y",
    "n12",
    "hnlf_5",
    "_",
    "Q",
    "q",
    "A1",
    "a1",
];

fn random_entry(seed: u64) -> Result<Entry, String> {
    let name = format!("rand_{seed}");
    // Odd seeds: arbitrary state-independent cones on R and S (Yosys-only,
    // `strict_async` refuses them).  Even seeds: pins from ties, input bits
    // and BUF/NOT chains of one input (event-simulated).
    let strict_pins = seed.is_multiple_of(2);
    let mut rng = Rng::new(0xBAD0_0000 + seed);
    // Draw distinct names.
    let mut pool: Vec<&str> = HOSTILE.to_vec();
    for i in (1..pool.len()).rev() {
        pool.swap(i, rng.below(i + 1));
    }
    let mut names = pool.into_iter();
    let mut next_name = move || names.next().map(str::to_string);
    let clk_name = next_name().ok_or("name pool")?;
    let nports = 2 + rng.below(3);
    let mut inputs: Vec<(String, u32)> = vec![(clk_name, 1)];
    for _ in 0..nports {
        inputs.push((next_name().ok_or("name pool")?, 1 + rng.below(4) as u32));
    }
    let nflops = 3 + rng.below(6);
    let port_refs: Vec<(&str, u32)> = inputs.iter().map(|(n, w)| (n.as_str(), *w)).collect();
    let mut b = NetBuilder::new(&name, &port_refs, nflops);
    let clk = b.input(0, 0);
    // All data input bits.
    let mut data: Vec<u32> = Vec::new();
    for (p, (_, w)) in inputs.iter().enumerate().skip(1) {
        for bit in 0..*w {
            data.push(b.input(p, bit));
        }
    }
    // State-independent ids (usable on R and S): ties and data inputs, then
    // every cell whose inputs are all state-independent.
    let mut indep: Vec<u32> = vec![0, 1];
    indep.extend(&data);
    let mut readable: Vec<u32> = vec![0, 1];
    readable.extend(&data);
    readable.extend((0..nflops).map(|k| b.flop(k)));
    // Pin sources for the strict seeds: input bits, ties, chains of one input.
    let mut pins: Vec<u32> = vec![0, 1];
    pins.extend(data.iter().copied());
    let mut chain_src: Vec<u32> = Vec::new(); // the input bit behind each pin
    chain_src.extend([u32::MAX, u32::MAX]);
    chain_src.extend(data.iter().copied());
    if strict_pins {
        for &bit in data.iter().take(3) {
            let n = b.cell(CellKind::Not, &[bit]);
            let m = b.cell(CellKind::Buf, &[n]);
            pins.extend([n, m]);
            chain_src.extend([bit, bit]);
        }
    }
    let kinds = CellKind::ALL;
    let ncells = 14 + rng.below(20);
    let mut cell_ids: Vec<u32> = Vec::new();
    for _ in 0..ncells {
        let kind = kinds[rng.below(kinds.len())];
        let ins: Vec<u32> = (0..kind.arity())
            .map(|_| {
                if rng.chance(1, 12) {
                    rng.below(2) as u32
                } else {
                    readable[rng.below(readable.len())]
                }
            })
            .collect();
        let all_indep = ins.iter().all(|i| indep.contains(i));
        let id = b.cell(kind, &ins);
        readable.push(id);
        cell_ids.push(id);
        if all_indep && !strict_pins {
            indep.push(id);
        }
    }
    // Flops.
    for k in 0..nflops {
        let kind = FlopKind::ALL[rng.below(4)];
        let d = readable[rng.below(readable.len())];
        let (mut r, mut s) = (None, None);
        let pick = |rng: &mut Rng| -> (u32, u32) {
            if strict_pins {
                let at = rng.below(pins.len());
                (pins[at], chain_src[at])
            } else {
                let id = indep[rng.below(indep.len())];
                (id, u32::MAX)
            }
        };
        let mut r_src = u32::MAX;
        if kind.has_r() {
            let (id, src) = pick(&mut rng);
            r = Some(id);
            r_src = src;
        }
        if kind.has_s() {
            // A DFF_RS must not take R and S from the same input bit.
            for _ in 0..20 {
                let (id, src) = pick(&mut rng);
                if src == u32::MAX || src != r_src || r_src == u32::MAX {
                    s = Some(id);
                    break;
                }
            }
            if s.is_none() {
                s = Some(0);
            }
        }
        b.set_flop(k, kind, d, clk, r, s);
    }
    // Outputs: two or three ports of mixed ids, never the clock.
    let nouts = 2 + rng.below(2);
    for _ in 0..nouts {
        let w = 1 + rng.below(4);
        let bits: Vec<u32> = (0..w)
            .map(|_| readable[rng.below(readable.len())])
            .collect();
        let oname = next_name().ok_or("name pool")?;
        b.output(&oname, &bits);
    }
    // Hostile symbols on a few flops and cells (names reused with distinct bits).
    let sym_name = next_name().unwrap_or_else(|| "sym".to_string());
    let mut sym_ids: Vec<u32> = (0..nflops).map(|k| b.flop(k)).collect();
    sym_ids.extend(cell_ids.iter().copied());
    for (bit, &id) in sym_ids.iter().enumerate().filter(|(i, _)| i % 2 == 0) {
        b.symbol(id, &sym_name, bit as u32);
    }
    let net = b.finish()?;
    let events = random_events(&net, &mut rng, 400);
    Ok(entry(
        &name,
        if strict_pins {
            "seeded random netlist, hostile names, hazard-free R/S pins"
        } else {
            "seeded random netlist, hostile names, arbitrary R/S cones (formal votes only)"
        },
        net,
        events,
    ))
}

// ------------------------------------------------------- directed (spec 7) ---

fn single_flop(
    name: &str,
    kind: FlopKind,
    with_r: bool,
    with_s: bool,
) -> Result<(FlatNetlist, usize, usize), String> {
    // clk, d, then r and/or s as 1-bit inputs.
    let mut ports: Vec<(&str, u32)> = vec![("clk", 1), ("d", 1)];
    if with_r {
        ports.push(("r", 1));
    }
    if with_s {
        ports.push(("s", 1));
    }
    let mut b = NetBuilder::new(name, &ports, 1);
    let clk = b.input(0, 0);
    let d = b.input(1, 0);
    let r = with_r.then(|| b.input(2, 0));
    let s = with_s.then(|| b.input(if with_r { 3 } else { 2 }, 0));
    b.set_flop(0, kind, d, clk, r, s);
    let q = b.flop(0);
    b.output("q", &[q]);
    let net = b.finish()?;
    let r_port = if with_r { 2 } else { usize::MAX };
    let s_port = if with_s {
        if with_r {
            3
        } else {
            2
        }
    } else {
        usize::MAX
    };
    Ok((net, r_port, s_port))
}

fn dir_dff_r() -> Result<Entry, String> {
    let (net, r, _) = single_flop("dir_dff_r", FlopKind::DffR, true, false)?;
    let d = |v| set(1, 0, v);
    let events = vec![
        Event::Clock,
        d(true),
        Event::Clock,     // q = 1
        set(r, 0, true),  // R pulse, no clock: q = 0 at once
        set(r, 0, false), // released: the 0 persists
        Event::Clock,     // D is 1: q = 1
        d(false),
        set(r, 0, true),
        Event::Clock, // R high at the edge: still 0
        set(r, 0, false),
        d(true),
        Event::Clock,
        set(r, 0, true),
        set(r, 0, false),
        d(false),
        Event::Clock, // the persisted 0, then D = 0
    ];
    Ok(entry(
        "dir_dff_r",
        "directed: an R pulse with no clock, and the value persisted across a later edge",
        net,
        events,
    ))
}

fn dir_dff_s() -> Result<Entry, String> {
    let (net, _, s) = single_flop("dir_dff_s", FlopKind::DffS, false, true)?;
    let d = |v| set(1, 0, v);
    let events = vec![
        Event::Clock,
        d(false),
        Event::Clock,    // q = 0
        set(s, 0, true), // S pulse, no clock: q = 1 at once
        set(s, 0, false),
        Event::Clock, // D is 0: q = 0
        d(true),
        set(s, 0, true),
        Event::Clock,
        set(s, 0, false),
        d(false),
        Event::Clock,
        set(s, 0, true),
        set(s, 0, false),
        d(true),
        Event::Clock,
    ];
    Ok(entry(
        "dir_dff_s",
        "directed: an S pulse with no clock, and the value persisted across a later edge",
        net,
        events,
    ))
}

fn dir_dff_rs() -> Result<Entry, String> {
    let (net, r, s) = single_flop("dir_dff_rs", FlopKind::DffRs, true, true)?;
    // Every sequence of four single-bit toggles of R and S from (0,0), then a
    // clock edge, then back to (0,0) one bit at a time.  No event ever releases
    // R and S together (spec 2.2: a documented race).
    let mut events = vec![Event::Clock];
    for code in 0..16u32 {
        let (mut rv, mut sv) = (false, false);
        for step in 0..4 {
            if code >> step & 1 == 0 {
                rv = !rv;
                events.push(set(r, 0, rv));
            } else {
                sv = !sv;
                events.push(set(s, 0, sv));
            }
        }
        events.push(set(1, 0, code % 2 == 0));
        events.push(Event::Clock);
        // Return to (0,0): reset first on even codes, set first on odd.
        let order = if code % 2 == 0 { [0, 1] } else { [1, 0] };
        for which in order {
            if which == 0 && rv {
                rv = false;
                events.push(set(r, 0, false));
            } else if which == 1 && sv {
                sv = false;
                events.push(set(s, 0, false));
            }
        }
        events.push(Event::Clock);
    }
    Ok(entry(
        "dir_dff_rs",
        "directed: every order of S/R assertion and release (never a simultaneous release)",
        net,
        events,
    ))
}

fn dir_vec_clk() -> Result<Entry, String> {
    // One 4-bit input port v: v[0] = R, v[1] = D, v[2] = CLOCK, v[3] unused by
    // the flop (it feeds a cell).  The clock is one bit of a vector.
    let mut b = NetBuilder::new("dir_vec_clk", &[("v", 4)], 1);
    let (r, d, clk, aux) = (b.input(0, 0), b.input(0, 1), b.input(0, 2), b.input(0, 3));
    b.set_flop(0, FlopKind::DffR, d, clk, Some(r), None);
    let q = b.flop(0);
    let g = b.cell(CellKind::And2, &[q, aux]);
    b.output("q", &[q]);
    b.output("g", &[g]);
    let net = b.finish()?;
    let mut rng = Rng::new(0xC10C);
    let events = random_events(&net, &mut rng, 200);
    Ok(entry(
        "dir_vec_clk",
        "directed: the clock is one bit of a vector input; R and D share the vector",
        net,
        events,
    ))
}

// ----------------------------------------------------------------- glitch ---

fn glitch() -> Result<Entry, String> {
    // Spec 2.2, verbatim apart from the top name: R = x & ~x, which is 0 in the
    // zero-delay semantics and can pulse in an event simulation.
    let text = b"hnlf 1 glitch 3 3 1 1 1 2 0\ni clk 1\ni x 1\ni d 1\no q 1 5\nf DFF_R 4 2 7\nc NOT 3\nc AND2 3 6\nend\n";
    let net = read(text, &Limits::default()).map_err(|e| format!("glitch: {e}"))?;
    let events = vec![
        Event::Clock,
        set(2, 0, true), // d = 1, no clock: the reference keeps q = 0
        set(1, 0, true), // x rises: R = x & ~x may pulse
        set(1, 0, false),
        set(1, 0, true),
        set(2, 0, false),
        set(1, 0, false),
    ];
    let mut e = entry(
        "glitch",
        "the hazard example of spec 2.2: R = x & ~x (strict_async refuses it)",
        net,
        events,
    );
    e.expect_disagree = true;
    Ok(e)
}

// -------------------------------------------------------------- time zero ---

fn time_zero(name: &str, kind: FlopKind, r: Option<u32>, s: Option<u32>) -> Result<Entry, String> {
    // clk, d; the asynchronous pins are tied to 0 or 1 (spec 2.3).
    let mut b = NetBuilder::new(name, &[("clk", 1), ("d", 1)], 1);
    let (clk, d) = (b.input(0, 0), b.input(1, 0));
    b.set_flop(0, kind, d, clk, r, s);
    let q = b.flop(0);
    b.output("q", &[q]);
    let net = b.finish()?;
    let events = vec![
        Event::Observe, // before any clock edge: unspecified (spec 2.3)
        Event::Clock,
        set(1, 0, true),
        Event::Clock,
        set(1, 0, false),
        Event::Clock,
        set(1, 0, true),
        Event::Observe,
    ];
    let mut e = entry(
        name,
        "time zero: tied-off asynchronous pins, no poke (spec 2.3)",
        net,
        events,
    );
    e.poke = false;
    e.time_zero = true;
    Ok(e)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trace::build;
    use hnl_verilog::{write_verilog, write_verilog_with, WriteOptions};

    #[test]
    fn the_corpus_builds_and_every_entry_is_writable() {
        let c = corpus().unwrap();
        assert!(c.len() >= 20);
        let mut names: Vec<&str> = c.iter().map(|e| e.name.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), c.len(), "entry names are unique");
        for e in &c {
            assert_eq!(e.net.top, e.name, "module name is the entry name");
            write_verilog(&e.net).unwrap_or_else(|err| panic!("{}: {err}", e.name));
            build(&e.net, &e.events).unwrap_or_else(|err| panic!("{}: {err}", e.name));
        }
    }

    #[test]
    fn flop_kinds_and_cell_kinds_are_all_covered() {
        let c = corpus().unwrap();
        let get = |n: &str| c.iter().find(|e| e.name == n).unwrap();
        let cells = &get("all_cells").net;
        for k in CellKind::ALL {
            assert!(cells.cells.iter().any(|c| c.kind == k), "{k:?}");
        }
        let flops = &get("all_flops").net;
        for k in FlopKind::ALL {
            assert!(flops.flops.iter().any(|f| f.kind == k), "{k:?}");
        }
        // pins on inputs, on cells and tied
        let q0 = flops.first_flop_id() as u32;
        let c0 = flops.first_cell_id() as u32;
        let pins: Vec<u32> = flops
            .flops
            .iter()
            .flat_map(|f| [f.r, f.s])
            .flatten()
            .collect();
        assert!(pins.iter().any(|&p| p < 2));
        assert!(pins.iter().any(|&p| p >= 2 && p < q0));
        assert!(pins.iter().any(|&p| p >= c0));
    }

    #[test]
    fn strict_async_accepts_the_event_simulated_entries_and_refuses_the_glitch() {
        let strict = WriteOptions {
            strict_async: true,
            ..WriteOptions::default()
        };
        let c = corpus().unwrap();
        for e in &c {
            let r = write_verilog_with(&e.net, &strict);
            let odd_random =
                e.name.starts_with("rand_") && e.name[5..].parse::<u64>().unwrap() % 2 == 1;
            if e.name == "glitch" {
                assert!(r.is_err(), "{} should be refused", e.name);
            } else if !odd_random {
                assert!(r.is_ok(), "{}: {:?}", e.name, r.err());
            }
        }
    }

    #[test]
    fn all_cells_visits_all_64_vectors() {
        let c = corpus().unwrap();
        let e = c.iter().find(|e| e.name == "all_cells").unwrap();
        let mut u = [false; 6];
        let mut seen = std::collections::BTreeSet::new();
        seen.insert(0u32);
        for ev in &e.events {
            if let Event::Set { port, bit, value } = ev {
                let g = match port {
                    0 => *bit as usize,
                    1 => 4,
                    _ => 5,
                };
                u[g] = *value;
                seen.insert(u.iter().enumerate().map(|(i, &b)| (b as u32) << i).sum());
            }
        }
        assert_eq!(seen.len(), 64);
    }
}
