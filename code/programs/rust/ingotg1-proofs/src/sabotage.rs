//! # The named sabotages of GPU00 section 7.2
//!
//! Every proof ships a sabotage control that must be **rejected**: the same claim, run on a
//! netlist with one deliberate mistake, must come back SAT with a counterexample that replays on
//! the concrete netlist (VER18 7, `HW06`; the lesson `lessons.d/` records is that the control must
//! break the property the claim actually checks, not a sibling of it). The engine makes its own
//! control for every row (a single-cell mutant, `control sat` in the receipt); this module
//! builds the **named** ones the spec lists, from the same generators the chip uses, with
//! the fault hooks `ingotg1-netlist` already carries (`AluFault`, `LaneFault`, `MaskFault`)
//! and, where the generator has none, a netlist edit or a small re-build that says in one
//! line what it changes.
//!
//! ```text
//!   P1   AluFault::{AddCarryIn, SwapShifts, SignedLt}          the three of the spec row
//!   P2   DecoderFault::{ReservedIsMset, IgnoresDoneEff}        "drop one reserved code to a real
//!                                                               op; ignore done_eff"
//!   P3   LaneFault::{OutReadsRd, DisplayLoadsOldC, RdsSwapsXy, CondInverted, LaneIdFromX,
//!                    LaneIdHighZero, Alu(..)}                  "wire OUT to the wrong register field"
//!   P4   MaskFault::{ReplaceNotAnd, MnotReadsRawM, DoneNeverCleared, SlotZeroEndIgnored,
//!                    ForcingMissing, WriteIgnoresMask}, PipeFault::{OutNotFrozen, DoneClearsLate}
//!   P6b  LeadFault::{FEveryLine, GWithoutPlusOne, YWithoutNextLine}     the decode claim
//!        LeadFault::FIgnoresHold                                         the f-counter claim
//!        LeadFault::{FrmRespectsHold, GrpFromStart}                      the strobes claim (structural)
//!   P3/P4 on the REAL chip's wiring
//!        WiringFault::{CrossedMaskLines, LaneGetsAnotherX, LaneIdOffByOne}
//!                                                           faults in `build_top`'s own instances
//!   P8   TopFault::{DoneResetsToOne, SyncPinReadsFlop, FlopWithoutReset}
//! ```
//!
//! ## Two faults that are not faults of the decoded pipeline
//!
//! `MaskFault::MaskIgnoresFreeze` and `MaskFault::WriteIgnoresFreeze` are observable only on the
//! standalone mask unit (`ingotg1-netlist/src/mask.rs` says so): the decoder already gates
//! every state-changing line with `go`, so removing the second `go` in the lane changes nothing
//! the pipeline can see. They are therefore **equivalent mutants** in the harness, and the
//! test says so (the miter is UNSAT). The pipeline's rejectable control for "make `END` not
//! freeze `OUT`" breaks **both** gates at once ([`PipeFault::OutNotFrozen`]).

use crate::blocks::{fail, module_as_top, top_net, PipeIo, LANES, WIDTH};
use crate::cutnet::{flop_index_of, output_bits};
use gate_netlist_format::Netlist;
use hnl_bricks_comb::{equals_const, half_adder, mux_tree};
use hnl_bricks_io::{vga_timing_inst, VgaTimingCfg};
use hnl_builder::{Bus, NetlistBuilder, Sig};
use hnl_flat::{from_netlist, FlatNetlist, Flop, FlopKind};
use ingotg1_netlist::{
    decode, done_gate, done_next, lane, lane_alu, DoneGate, LaneCfg, LaneCtl, LaneFault,
    LaneInputs, MaskFault,
};
use ingotg1_netlist::{
    front_module, lane_module, lead_module, LeadCfg, COLOUR_BITS, DECODER_SINGLE_PORTS,
    UO_COLOUR_BIT,
};

pub use ingotg1_netlist::AluFault;

// ------------------------------------------------------------------ P1 --

/// The lane ALU with one fault, as a module-shaped top (same ports as `ig1_lane_alu_w8`).
pub fn alu_with(fault: Option<AluFault>) -> Result<FlatNetlist, String> {
    let mut b = NetlistBuilder::new("ig1_lane_alu_w8");
    let op = b.input("op", 4);
    let a = b.input("a", WIDTH);
    let x = b.input("b", WIDTH);
    let o = lane_alu(&mut b, &op, &a, &x, fault);
    b.output_bus("result", &o.result);
    b.output_sig("eq", o.eq);
    b.output_sig("lt", o.lt);
    b.output_sig("cond", o.cond);
    let nl = b.finish().map_err(fail("alu sabotage"))?;
    from_netlist(&nl).map_err(fail("alu sabotage"))
}

// ------------------------------------------------------------------ P2 --

/// A fault of the decoder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecoderFault {
    /// The reserved byte `0xE6` raises `mset` (one reserved code made a real op).
    ReservedIsMset,
    /// `go` is ignored: every state-changing line is ungated (`done_eff` has no effect).
    IgnoresDoneEff,
}

/// The decoder with one fault (same ports as `ig1_decoder`).
pub fn decoder_with(fault: DecoderFault) -> Result<FlatNetlist, String> {
    let mut b = NetlistBuilder::new("ig1_decoder");
    let byte = b.input("byte", 8);
    let go = b.input_bit("go");
    let one = b.konst(true);
    let used_go = if fault == DecoderFault::IgnoresDoneEff {
        one
    } else {
        go
    };
    let d = decode(&mut b, &byte, used_go);
    let mset = if fault == DecoderFault::ReservedIsMset {
        let nb: Bus = byte.iter().map(|&s| b.not(s)).collect();
        // 0xE6 = 1110 0110: bits 7,6,5,2,1 high, bits 4,3,0 low.
        let lits: Vec<Sig> = (0..8)
            .map(|k| {
                if (0xE6u8 >> k) & 1 == 1 {
                    byte[k]
                } else {
                    nb[k]
                }
            })
            .collect();
        let hit = b.and_n(&lits);
        let gated = b.and(hit, used_go);
        b.or(d.mset, gated)
    } else {
        d.mset
    };
    b.output_bus("rd", &d.rd);
    let singles = d.singles();
    for (k, port) in ingotg1_netlist::DECODER_SINGLE_PORTS.iter().enumerate() {
        b.output_sig(port, if *port == "mset" { mset } else { singles[k] });
    }
    let nl = b.finish().map_err(fail("decoder sabotage"))?;
    from_netlist(&nl).map_err(fail("decoder sabotage"))
}

// ------------------------------------------------------------------ P3, P4 --

/// A fault of the lane harness.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PipeFault {
    /// A fault of the lane itself (its mask unit, its ALU or its wiring); a mask fault is also
    /// applied to the shared `done` logic, where it has one.
    Lane(LaneFault),
    /// `END` does not freeze `OUT`: the decoder's `out` line ignores `go` **and** the lane's
    /// write enable ignores the freeze (either gate alone is covered by the other).
    OutNotFrozen,
    /// `done` is cleared one slot late: the freeze lifts at slot 1, not at slot 0.
    DoneClearsLate,
}

/// The harness with one fault, built inline from the chip's own functions (`decode`,
/// `done_gate`, `done_next`, `lane`); with `None` it is the same circuit as [`crate::blocks::pipe_net`]
/// (the test `the_unfaulted_inline_pipe_passes_the_same_claims` in `tests/sabotage.rs` runs the claims on it).
pub fn pipe_with(fault: Option<PipeFault>) -> Result<FlatNetlist, String> {
    let mut b = NetlistBuilder::new("ig1_pipe");
    let p = PipeIo::declare(&mut b);
    let cfg = LaneCfg {
        lanes: LANES,
        width: WIDTH,
    };
    let (lane_fault, mask_fault) = match fault {
        Some(PipeFault::Lane(f)) => (
            Some(f),
            match f {
                LaneFault::Mask(m) => Some(m),
                _ => None,
            },
        ),
        Some(PipeFault::OutNotFrozen) => {
            (Some(LaneFault::Mask(MaskFault::WriteIgnoresFreeze)), None)
        }
        _ => (None, None),
    };
    // ---- the front end (ig1_front, inline)
    let ir = b.wires("ir", 8);
    b.dff_r_bus_into(&p.rom, p.clk, p.rst, &ir);
    let done = b.wire("done");
    let g = if fault == Some(PipeFault::DoneClearsLate) {
        let one_nib = equals_const(&mut b, &p.t, 1);
        let late = done_gate(&mut b, done, one_nib, None);
        // The lane still sees the real slot-0 strobe for the mask forcing.
        DoneGate {
            nstart: p.nstart,
            done_eff: late.done_eff,
            go: late.go,
        }
    } else {
        done_gate(&mut b, done, p.start, mask_fault)
    };
    let dec = decode(&mut b, &ir, g.go);
    let nxt = done_next(&mut b, &g, dec.end, mask_fault);
    b.dff_r_into(nxt, p.clk, p.rst, done);
    let mut ctl = LaneCtl::from_decoded(&dec);
    if fault == Some(PipeFault::OutNotFrozen) {
        let one = b.konst(true);
        ctl.out = decode(&mut b, &ir, one).out;
    }
    // ---- the lane
    let o = lane(
        &mut b,
        &cfg,
        &LaneInputs {
            ir: ir.clone(),
            ctl,
            gate: g,
            dload: p.dload,
            x: p.x.clone(),
            y: p.y.clone(),
            f: p.f.clone(),
            lane_id: p.lane_id.clone(),
            clk: p.clk,
            rst: p.rst,
        },
        lane_fault,
    );
    PipeIo::outputs(&mut b, o.moff, &o.c, &o.d, &ir, done);
    let nl = b.finish().map_err(fail("pipe sabotage"))?;
    from_netlist(&nl).map_err(fail("pipe sabotage"))
}

// ------------------------------------------------------------------ P3, P4 wiring --

/// A fault in the way `build_top` wires the instances of one lane (the lane is the fault's
/// argument of [`top_wiring_with`]). None of them is a fault of a module: every module is the
/// chip's own, and only the instance connections differ. They are what the first, hand-wired
/// harness `ig1_pipe` could not see.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WiringFault {
    /// The `mset` and `mnot` input ports of the lane are connected to each other's decoder line.
    CrossedMaskLines,
    /// Lane `k` is given the `x` bus of lane `LANES - 1 - k`.
    LaneGetsAnotherX,
    /// The `lane_id` constant of lane `k` is `k + 1` (modulo 256), not `k`.
    LaneIdOffByOne,
    /// The write enable of lane `k` is `we OR moff` of lane `k - 1` (a lane's mask feeds another
    /// lane's write enable): a wire between two lanes. Only for `k >= 1`.
    WriteEnableFromPreviousLaneMoff,
}

/// Which counter bits select the lane whose register the display shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Select {
    /// `h[3:2]`: the chip.
    Normal,
    /// `h[1:0]`: the fault of the G1-09 review (the pixel's low bits pick the lane).
    LowBits,
    /// `{h[2], h[3]}`: the right bits in the wrong order.
    Reversed,
}

/// The whole chip as `build_top` wires it, with the choices a planted fault can change. The
/// default ([`TopPlan::real`]) is the chip. Everything else is a fault; see [`top_plan_netlist`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TopPlan {
    /// A wiring fault of one lane's instance (see [`WiringFault`]).
    pub wiring: Option<(WiringFault, usize)>,
    /// The timing brick's parameters (`vga_640x480` in the chip).
    pub brick: VgaTimingCfg,
    /// The display select.
    pub select: Select,
    /// The `uio_in` bit read as `hold` (6 in the chip).
    pub hold_pin: usize,
    /// `hs` is stored as the brick gives it (active-low) and the `hsync_n` pin reads the flop.
    pub hs_stored_active_low: bool,
}

impl TopPlan {
    /// The chip.
    pub fn real() -> TopPlan {
        TopPlan {
            wiring: None,
            brick: VgaTimingCfg::vga_640x480(),
            select: Select::Normal,
            hold_pin: 6,
            hs_stored_active_low: false,
        }
    }
}

/// The wiring of `ingotg1_netlist::build_top(4, 8)`, re-typed from its source, with the
/// lane `faulty` wired wrongly as `fault` says. With `None` it is the chip's circuit as far as
/// anything can see.
///
/// Everything of `build_top` is re-typed, display and pins included, so that the unfaulted
/// rebuild is **the same flat netlist as the real chip** (the test
/// `the_unfaulted_wiring_rebuild_is_the_real_chip` asserts equality); the faults are then
/// planted in a netlist that is known to be the chip's. The rebuild exists for the planted
/// faults: the claims are made on [`top_net`], never on this.
pub fn top_wiring_with(fault: Option<(WiringFault, usize)>) -> Result<FlatNetlist, String> {
    let nl = top_plan_netlist(&TopPlan {
        wiring: fault,
        ..TopPlan::real()
    })?;
    from_netlist(&nl).map_err(fail("wiring rebuild"))
}

/// [`top_wiring_with`] for a whole [`TopPlan`], as the netlist the simulator takes. With
/// [`TopPlan::real`] it is `build_top(4, 8)` (the test `the_unfaulted_wiring_rebuild_is_the_real_chip`
/// asserts that the flat forms are equal).
pub fn top_plan_netlist(plan: &TopPlan) -> Result<Netlist, String> {
    let fault = plan.wiring;
    let mut b = NetlistBuilder::new("tt_um_ingot_g1");
    let (lane_cfg, lead_cfg) = (
        LaneCfg {
            lanes: LANES,
            width: WIDTH,
        },
        LeadCfg {
            lanes: LANES,
            width: WIDTH,
        },
    );
    let ui_in = b.input("ui_in", 8);
    let uio_in = b.input("uio_in", 8);
    let clk = b.input_bit("clk");
    let rst_n = b.input_bit("rst_n");
    let _ena = b.input_bit("ena");
    let rst = b.not(rst_n);
    let vga = vga_timing_inst(&mut b, "u_vga", &plan.brick, clk, rst)
        .ok_or("the timing brick did not build")?;
    let lead_name = lead_module(&mut b, &lead_cfg);
    let hold = *uio_in
        .get(plan.hold_pin)
        .ok_or("the hold pin is not a uio_in bit")?;
    let lead = b.instance(
        "u_lead",
        &lead_name,
        &[
            ("h", &vga.h),
            ("v", &vga.v),
            ("hold", &vec![hold]),
            ("clk", &vec![clk]),
            ("rst", &vec![rst]),
        ],
    );
    let (start, nstart, dload) = (
        b.out_sig(&lead, "start"),
        b.out_sig(&lead, "nstart"),
        b.out_sig(&lead, "dload"),
    );
    let (y, f) = (b.out_bus(&lead, "y"), b.out_bus(&lead, "f"));
    let (b_grp, b_frm) = (b.out_sig(&lead, "grp"), b.out_sig(&lead, "frm"));
    let front_name = front_module(&mut b);
    let fr = b.instance(
        "u_front",
        &front_name,
        &[
            ("rom_data", &ui_in),
            ("start", &vec![start]),
            ("clk", &vec![clk]),
            ("rst", &vec![rst]),
        ],
    );
    let ir = b.out_bus(&fr, "ir");
    let go = b.out_sig(&fr, "go");
    let rd = b.out_bus(&fr, "rd");
    let lines: Vec<_> = DECODER_SINGLE_PORTS
        .iter()
        .map(|p| (*p, b.out_sig(&fr, p)))
        .collect();
    let line = |name: &str| {
        lines
            .iter()
            .find(|(p, _)| *p == name)
            .map(|&(_, s)| vec![s])
            .unwrap_or_default()
    };
    let xs: Vec<Bus> = (0..LANES)
        .map(|k| b.out_bus(&lead, &format!("x{k}")))
        .collect();
    let lane_name = lane_module(&mut b, &lane_cfg);
    let mut d_buses: Vec<Bus> = Vec::new();
    let mut moffs: Vec<Sig> = Vec::new();
    for k in 0..LANES {
        let planted = |what: WiringFault| fault == Some((what, k));
        let we = match moffs.last() {
            Some(&prev) if planted(WiringFault::WriteEnableFromPreviousLaneMoff) => {
                vec![b.or(line("we")[0], prev)]
            }
            _ => line("we"),
        };
        let (mset, mnot) = if planted(WiringFault::CrossedMaskLines) {
            (line("mnot"), line("mset"))
        } else {
            (line("mset"), line("mnot"))
        };
        let x = if planted(WiringFault::LaneGetsAnotherX) {
            &xs[LANES - 1 - k]
        } else {
            &xs[k]
        };
        let id = if planted(WiringFault::LaneIdOffByOne) {
            (k as u64 + 1) & 0xFF
        } else {
            k as u64
        };
        let lane_id = b.konst_bus(id, WIDTH);
        let o = b.instance(
            &format!("u_lane{k}"),
            &lane_name,
            &[
                ("ir", &ir),
                ("rd", &rd),
                ("h_unary", &line("h_unary")),
                ("h_ldi", &line("h_ldi")),
                ("h_rds", &line("h_rds")),
                ("we", &we),
                ("out", &line("out")),
                ("cmp", &line("cmp")),
                ("mset", &mset),
                ("mnot", &mnot),
                ("nstart", &vec![nstart]),
                ("go", &vec![go]),
                ("dload", &vec![dload]),
                ("x", x),
                ("y", &y),
                ("f", &f),
                ("lane_id", &lane_id),
                ("clk", &vec![clk]),
                ("rst", &vec![rst]),
            ],
        );
        d_buses.push(b.out_bus(&o, "d"));
        moffs.push(b.out_sig(&o, "moff"));
    }
    // ---- the display, the output registers and the pins, as in `build_top`
    let lane_bits = lead_cfg.lane_bits();
    let sel: Bus = match plan.select {
        Select::Normal => vga.h[4 - lane_bits..4].to_vec(),
        Select::LowBits => vga.h[..lane_bits].to_vec(),
        Select::Reversed => vga.h[4 - lane_bits..4].iter().rev().copied().collect(),
    };
    let shown = mux_tree(&mut b, &d_buses, &sel);
    let zero = b.konst(false);
    let colour: Vec<_> = (0..COLOUR_BITS)
        .map(|i| {
            let src = shown.get(i).copied().unwrap_or(zero);
            b.and(src, vga.active)
        })
        .collect();
    let colour_q: Vec<_> = colour.iter().map(|&c| b.dff_r(c, clk, rst)).collect();
    let hs_in = if plan.hs_stored_active_low {
        vga.hsync
    } else {
        b.not(vga.hsync)
    };
    let vs_in = b.not(vga.vsync);
    let hs = b.dff_r(hs_in, clk, rst);
    let vs = b.dff_r(vs_in, clk, rst);
    let hsync_n = if plan.hs_stored_active_low {
        hs
    } else {
        b.not(hs)
    };
    let vsync_n = b.not(vs);
    let uo: Bus = UO_COLOUR_BIT
        .iter()
        .enumerate()
        .map(|(i, c)| match c {
            Some(bit) => colour_q[*bit],
            None if i == 3 => vsync_n,
            None => hsync_n,
        })
        .collect();
    b.output_bus("uo_out", &uo);
    let mut uio: Bus = vga.h[..4].to_vec();
    uio.push(b_grp);
    uio.push(b_frm);
    uio.push(zero);
    uio.push(zero);
    b.output_bus("uio_out", &uio);
    let oe = b.konst_bus(0x3F, 8);
    b.output_bus("uio_oe", &oe);
    b.finish().map_err(fail("wiring rebuild"))
}

// ------------------------------------------------------------------ P5, P5s, P7 --

/// A wire that should not exist, or a counter that should not wrap where it does, planted in the
/// flat netlist of the real chip (see [`crate::flatedit`]). The first six are the controls of
/// GPU00 section 7.2's rows P5 and P5s; the last is that of P7.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NiFault {
    /// Lane 1's `rs` read-port mux reads lane 0's `r1` in place of its own (P5, P5s (a)):
    /// "cross-wire lane 0's `r1` read port to lane 1's `rs` mux".
    Lane1RsReadsLane0R1,
    /// The `moff` of lane `k` is fed into the next value of `done` (P5s (b), P5): a lane
    /// perturbs the shared side.
    MoffIntoDone(usize),
    /// The `d` of lane `k` is fed into the next value of the `grp` strobe (P5s (b), P5).
    DIntoGrp(usize),
    /// The next value of `done` reads a colour flop (`uo_out[0]`, the R1 register): a shared
    /// flop reads a display register, whose value depends on every lane (P5: all four miters,
    /// because the colour flops are free per copy).
    ColourIntoDone,
    /// The next value of lane 0's `moff` reads the R1 colour flop (P5: lane 0's miter only, which
    /// compares lane 0's flops).
    ColourIntoLane0,
    /// The group wraps at 15 slots: after nibble 14 the low nibble of `h` is 0 and the
    /// upper bits do not advance (P7: B1 fails).
    GroupWrapsAt15,
}

/// The real chip with `fault` planted in its flat netlist.
pub fn top_flat_with(fault: NiFault) -> Result<FlatNetlist, String> {
    use crate::blocks::symbol_flop;
    use crate::flatedit::{add_cell, feed_flop_d, flop_q, retarget_cell_input, validated};
    use hnl_flat::CellKind;
    let mut net = top_net()?;
    match fault {
        NiFault::Lane1RsReadsLane0R1 => {
            let d_pins: Vec<u32> = net.flops.iter().map(|f| f.d).collect();
            let c0 = net.first_cell_id() as u32;
            for bit in 0..WIDTH {
                let own = flop_q(&net, symbol_flop(&net, &format!("u_lane1_r1_q_{bit}"), 0)?);
                let other = flop_q(&net, symbol_flop(&net, &format!("u_lane0_r1_q_{bit}"), 0)?);
                // The read ports are the first multiplexers that read the register and do not
                // drive a flop's D pin themselves (the write-back mux does).
                let (cell, pin) = net
                    .cells
                    .iter()
                    .enumerate()
                    .filter(|(j, c)| {
                        c.kind == CellKind::Mux2 && !d_pins.contains(&(c0 + *j as u32))
                    })
                    .find_map(|(j, c)| c.ins.iter().position(|&i| i == own).map(|p| (j, p)))
                    .ok_or("lane 1's r1 has no read-port multiplexer")?;
                retarget_cell_input(&mut net, cell, pin, other)?;
            }
        }
        NiFault::MoffIntoDone(lane) => {
            let done = symbol_flop(&net, "u_front_done_0", 0)?;
            let moff = symbol_flop(&net, &format!("u_lane{lane}_moff_0"), 0)?;
            let q = flop_q(&net, moff);
            feed_flop_d(&mut net, done, q)?;
        }
        NiFault::ColourIntoDone => {
            let uo = output_bits(&net, "uo_out")?;
            let colour = flop_index_of(&net, uo[0]).ok_or("uo_out[0] is not a colour flop")?;
            let done = symbol_flop(&net, "u_front_done_0", 0)?;
            let q = flop_q(&net, colour);
            feed_flop_d(&mut net, done, q)?;
        }
        NiFault::ColourIntoLane0 => {
            let uo = output_bits(&net, "uo_out")?;
            let colour = flop_index_of(&net, uo[0]).ok_or("uo_out[0] is not a colour flop")?;
            let moff = symbol_flop(&net, "u_lane0_moff_0", 0)?;
            let q = flop_q(&net, colour);
            feed_flop_d(&mut net, moff, q)?;
        }
        NiFault::DIntoGrp(lane) => {
            let uio = output_bits(&net, "uio_out")?;
            let grp = flop_index_of(&net, uio[4]).ok_or("uio_out[4] is not the grp flop")?;
            let d = symbol_flop(&net, &format!("u_lane{lane}_d_0"), 0)?;
            let q = flop_q(&net, d);
            feed_flop_d(&mut net, grp, q)?;
        }
        NiFault::GroupWrapsAt15 => {
            let h: Vec<usize> = (0..4)
                .map(|b| symbol_flop(&net, "u_vga_h_0", b))
                .collect::<Result<_, _>>()?;
            let q: Vec<u32> = h.iter().map(|&k| flop_q(&net, k)).collect();
            // is14 = (h[3:0] == 14) = AND4(NOT h0, h1, h2, h3)
            let n0 = add_cell(&mut net, CellKind::Not, &[q[0]]);
            let is14 = add_cell(&mut net, CellKind::And4, &[n0, q[1], q[2], q[3]]);
            let not14 = add_cell(&mut net, CellKind::Not, &[is14]);
            for &k in &h {
                let d = net.flops[k].d;
                net.flops[k].d = add_cell(&mut net, CellKind::And2, &[d, not14]);
            }
        }
    }
    validated(net, "sabotaged chip")
}

// ------------------------------------------------------------------ P6b --

/// A fault of the glue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeadFault {
    /// `f` increments every line (`tick` ignores `v == 524`).
    FEveryLine,
    /// `g` without the `+ 1`: the group computed is the group displayed.
    GWithoutPlusOne,
    /// `y` without the next-line step: no `v + 1` during the pre-roll.
    YWithoutNextLine,
    /// The frame counter ignores `hold`: `f` advances on `tick_raw` whether or not the held
    /// synchroniser says to stop. It breaks the property the **f-counter** claim states
    /// (`f' = f + (tick_raw AND NOT hold_s)`), and no other claim of the glue.
    FIgnoresHold,
    /// `frm` respects `hold` (its `D` pin is `tick_raw AND NOT hold_s`), where the glue specifies
    /// that the frame strobe ignores it (spec 4.6). `tick_raw` is no longer a net of the decode
    /// logic alone, so [`crate::blocks::LeadCuts::of`] refuses to cut the module: the **strobes**
    /// claim's structural check (`tick_raw` is the `D` pin of `frm`) is what rejects it.
    FrmRespectsHold,
    /// `grp` is registered from `start` (`t == 0`) and not from `dload` (`t == 15`): the group
    /// strobe is high in slot 1, not in slot 0. [`crate::blocks::LeadCuts::of`] refuses it: the
    /// `dload` output must be the `D` pin of the `grp` flop (the **strobes** claim's structural
    /// check).
    GrpFromStart,
}

/// `a + cin` modulo `2^len`, the glue's own incrementer.
fn increment(b: &mut NetlistBuilder, a: &Bus, cin: Sig) -> Bus {
    let mut carry = cin;
    let mut sum = Vec::with_capacity(a.len());
    for (i, &ai) in a.iter().enumerate() {
        if i + 1 == a.len() {
            sum.push(b.xor(ai, carry));
        } else {
            let (s, c) = half_adder(b, ai, carry);
            sum.push(s);
            carry = c;
        }
    }
    sum
}

/// `ig1_lead_l4_w8` rebuilt from the recipe of `ingotg1-netlist/src/lead.rs` with one fault (the
/// ports are the module's). With `None` it is the module's circuit again; the test
/// `the_lead_rebuild_without_a_fault_matches_the_chip_modules_cuts` in `tests/sabotage.rs` runs the three claims on it.
pub fn lead_with(fault: Option<LeadFault>) -> Result<FlatNetlist, String> {
    let mut b = NetlistBuilder::new("ig1_lead_l4_w8");
    let h = b.input("h", 10);
    let v = b.input("v", 10);
    let hold = b.input_bit("hold");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let w = WIDTH;
    let t: Bus = h[..4].to_vec();
    let nstart = b.cell("OR4", &t);
    let start = b.not(nstart);
    let dload = b.cell("AND4", &t);
    let grp_d = if fault == Some(LeadFault::GrpFromStart) {
        start
    } else {
        dload
    };
    let grp = b.dff_r(grp_d, clk, rst);
    let hi: Bus = h[4..].to_vec();
    let pre = equals_const(&mut b, &hi, 49);
    let one = b.konst(true);
    let g_src: Bus = if fault == Some(LeadFault::GWithoutPlusOne) {
        hi.clone()
    } else {
        increment(&mut b, &hi, one)
    };
    let npre = b.not(pre);
    let g: Bus = g_src.iter().map(|&s| b.and(s, npre)).collect();
    let zero = b.konst(false);
    let x: Vec<Bus> = (0..LANES)
        .map(|k| {
            (0..w)
                .map(|i| {
                    if i < 2 {
                        b.konst((k >> i) & 1 == 1)
                    } else {
                        g.get(i - 2).copied().unwrap_or(zero)
                    }
                })
                .collect()
        })
        .collect();
    let cin = if fault == Some(LeadFault::YWithoutNextLine) {
        zero
    } else {
        b.and(pre, v[0])
    };
    let ve: Bus = v[1..=w].to_vec();
    let ye = increment(&mut b, &ve, cin);
    let v_last = equals_const(&mut b, &v, 524);
    let wrap = b.and(pre, v_last);
    let keep = b.not(wrap);
    let y = b.wires("y", w);
    for (&src, &dst) in ye.iter().zip(&y) {
        b.cell_into("AND2", &[src, keep], dst);
    }
    let h_783 = equals_const(&mut b, &h, 783);
    let tick_raw = if fault == Some(LeadFault::FEveryLine) {
        h_783
    } else {
        b.and(h_783, v_last)
    };
    // The synchroniser is made before `frm` so that the fault `FrmRespectsHold` can read it.
    let hold_a = b.dff_r(hold, clk, rst);
    let hold_s = b.dff_r(hold_a, clk, rst);
    let go_on = b.not(hold_s);
    let tick = b.and(tick_raw, go_on);
    let frm_d = if fault == Some(LeadFault::FrmRespectsHold) {
        tick
    } else {
        tick_raw
    };
    let frm = b.dff_r(frm_d, clk, rst);
    let tick = if fault == Some(LeadFault::FIgnoresHold) {
        tick_raw
    } else {
        tick
    };
    let f = b.wires("f", w);
    let f_next = increment(&mut b, &f, tick);
    b.dff_r_bus_into(&f_next, clk, rst, &f);
    b.output_sig("nstart", nstart);
    b.output_sig("start", start);
    b.output_sig("dload", dload);
    b.output_sig("grp", grp);
    b.output_sig("frm", frm);
    for (k, xk) in x.iter().enumerate() {
        b.output_bus(&format!("x{k}"), xk);
    }
    b.output_bus("y", &y);
    b.output_bus("f", &f);
    let nl = b.finish().map_err(fail("lead sabotage"))?;
    from_netlist(&nl).map_err(fail("lead sabotage"))
}

// ------------------------------------------------------------------ P8 --

/// A fault of the whole chip's reset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TopFault {
    /// The `done` flop resets to 1 (an asynchronous *set* in place of the reset).
    DoneResetsToOne,
    /// The `hsync_n` pin reads the stored flop directly, so the pin is low in the reset image
    /// (the stored polarity and the pin polarity agree, where the design stores the pulse
    /// active-high and inverts once).
    SyncPinReadsFlop,
    /// One `ir` flop has no reset at all (a plain `DFF`): it keeps its state through reset.
    FlopWithoutReset,
}

/// The index of the flop carrying the symbol `name[0]`.
fn flop_named(net: &FlatNetlist, name: &str) -> Result<usize, String> {
    crate::blocks::symbol_flop(net, name, 0)
}

/// The whole chip with one reset fault, as a netlist edit.
pub fn top_with(fault: TopFault) -> Result<FlatNetlist, String> {
    let mut net = top_net()?;
    match fault {
        TopFault::DoneResetsToOne => {
            let k = flop_named(&net, "u_front_done_0")?;
            let f = &mut net.flops[k];
            let r = f.r.ok_or("the done flop has no reset")?;
            *f = Flop {
                kind: FlopKind::DffS,
                d: f.d,
                clk: f.clk,
                r: None,
                s: Some(r),
            };
        }
        TopFault::SyncPinReadsFlop => {
            let uo = output_bits(&net, "uo_out")?;
            let pin = uo[7];
            let c0 = net.first_cell_id() as u32;
            let cell = &net.cells[(pin - c0) as usize];
            let q = *cell.ins.first().ok_or("the hsync pin is not a gate")?;
            flop_index_of(&net, q).ok_or("the hsync pin is not driven from a flop")?;
            let port = net
                .outputs
                .iter_mut()
                .find(|p| p.name == "uo_out")
                .ok_or("no uo_out")?;
            port.bits[7] = q;
        }
        TopFault::FlopWithoutReset => {
            let k = flop_named(&net, "u_front_ir_0")
                .or_else(|_| crate::blocks::symbol_flop(&net, "u_front_ir_0", 3))?;
            let f = &mut net.flops[k];
            f.kind = FlopKind::Dff;
            f.r = None;
        }
    }
    net.validate()
        .map_err(|e| format!("sabotaged top: {e:?}"))?;
    Ok(net)
}

/// A module-as-top helper re-exported for the tests that build a block from a different
/// generator than the chip's own module.
pub fn as_top(
    what: &str,
    define: impl FnOnce(&mut NetlistBuilder) -> String,
) -> Result<FlatNetlist, String> {
    module_as_top(what, define)
}
