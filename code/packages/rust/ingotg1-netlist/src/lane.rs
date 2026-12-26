//! # `ig1_lane`: one lane of the Ingot-G1 array (slice G1-04)
//!
//! A lane is a register file, an ALU, a mask bit and two colour registers. The four lanes
//! of the chip are four copies of this block fed the **same** instruction byte; they differ
//! only in the `X` they read and in `lane_id`, which is therefore a **free input port**
//! (the proofs of spec section 7 need it free; [`lane_id_const`] ties it for one lane).
//!
//! ## The contract on the control lines
//!
//! The control-line ports (`rd`, `h_unary`, `h_ldi`, `h_rds`, `we`, `out`, `cmp`, `mset`,
//! `mnot`) **must be the outputs of `ig1_decoder` for this same `ir`, gated by the same `go`**
//! that feeds the lane's `nstart`/`go` ports (see [`LaneCtl::from_decoded`]). The lane takes
//! the class of the instruction from those lines and the operand fields from raw bits of `ir`;
//! it does not re-decode. Any other combination, for example `cmp` on a non-compare byte,
//! `we` on a compare, or `h_ldi` and `h_rds` both high, is **undefined** (the result mux gives
//! `h_ldi` priority over `h_rds` over the ALU, which is an accident, not a guarantee). A proof
//! over this block (slice G1-09) must constrain its inputs to what the decoder can produce, or
//! put the decoder inside the miter.
//!
//! ```text
//!   shared (from ig1_front / ig1_mask)                     this lane
//!   ir[7:0]  ---------------------------+
//!   decoded lines (rd, h_unary, h_ldi,  |        +-----------+  a  +-------------+ result
//!     h_rds, we, out, cmp, mset, mnot)  +------> | regfile   |---->|             |--+
//!   nstart, go (from done_gate)         |        | 4 x W     |  b  | ig1_lane_alu|  |   +-----+
//!   dload  (= t == 15)                  |   rd,rs| 2R 1W     |---->|  op = f(ir) |  +-->| RDS |
//!   X, Y, F, lane_id (W bits each)      |        +-----------+  |  +-------------+  |   | LDI |--> wdata
//!                                       |             ^         |        | cond     |   +-----+
//!                                       |      wr_en  |         |        v          |      ^
//!                                       |        +----+----+    |   +---------+     |  imm4 = ir[3:0]
//!                                       +------> | mask    |<---+   | colour  |
//!                                                | lane_mask|        | c  -> d |<-- b[5:0] (OUT)
//!                                                +---------+        +---------+
//! ```
//!
//! ## What each instruction does here
//!
//! The ALU does the arithmetic ([`crate::lane_alu`]); everything else is routing:
//!
//! ```text
//!   op   = { h_unary, ir[6], h_unary ? ir[1] : ir[5], h_unary ? ir[0] : ir[4] }
//!          (a two-register op `0 ooo dd ss`: op[2:0] = ooo;  a unary `1100 dd kk`: op[1:0] = kk)
//!   a    = regfile[ rd ]          rd is the decoder's field (bits 5:4 for LDI, else 3:2)
//!   b    = regfile[ rs ]          rs = ir[1:0]
//!   cond = op[0] ? a < b : a == b        (ir[4] picks EQ or LT for a compare byte)
//!   RDS  = mux_tree( X, Y, F, lane_id ) selected by ir[1:0]
//!   imm  = {0.., ir[3:0]}                       LDI: zero-extended imm4
//!
//!   wdata = h_ldi ? imm : h_rds ? RDS : alu.result       (the families are exclusive)
//!   regfile write: we = wr_en (decoder `we` AND live), address rd
//!   c'    = out_en ? b[5:0] : c                           OUT: the low six bits of rs
//!   d'    = dload  ? c'     : d                           the display copy loads the *D input*
//!                                                         of c at slot 15, so the last OUT counts
//! ```
//!
//! `moff` is clocked from `moff_next` on **every** clock with no enable of its own: a no-op
//! at slot 0 re-arms the mask (`m_eff` is forced to 1 there, so `moff' = 0`). `we` is gated
//! by `go` twice, once in the decoder and once by `live` in the mask unit: harmless, and
//! kept consistent with [`crate::lane_mask`], which this block calls rather than re-derives.
//!
//! ## State
//!
//! `4 x W` register flops, `moff`, `c` and `d` (six bits each; at `W < 6` the colour is `W`
//! bits wide, the 4-bit RGBI colour of the spec's G0 instance): **45 flip-flops** at `W = 8`,
//! the spec's figure, all `DFF_R` with asynchronous reset to 0.
//!
//! ## Why the register file's write data is a pre-allocated wire
//!
//! The write data depends on the read ports (`a`, `b`), and the read ports are made by the
//! register file, so the loop is closed through wires allocated first. The result bits are
//! driven *into* those wires by their last cell (`cell_into`), which costs no `BUF`; only the
//! one-bit write enable needs a `BUF` (the mask unit returns it as a fresh signal).

use hnl_bricks_comb::mux_tree;
use hnl_bricks_mem::{regfile, register, RegFileCfg, WritePort};
use hnl_builder::{BuildError, Bus, NetlistBuilder, Sig};

use crate::decoder::Decoded;
use crate::lane_alu::{check_width_even, lane_alu, AluFault};
use crate::mask::{lane_mask, DoneGate, MaskFault, MaskInputs};

/// The colour register width of the full chip (`RRGGBB`).
pub const COLOUR_BITS: usize = 6;

/// The shape of a lane: the chip's lane count and the datapath width (spec section 1.3:
/// 4 or 2 lanes, `W` = 8 or 4).
///
/// The datapath of one lane does not depend on `lanes` (the four copies are identical);
/// `lanes` bounds `lane_id` for [`lane_id_const`] and is what the top level instantiates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LaneCfg {
    /// Lanes in the array (2 or 4).
    pub lanes: usize,
    /// Datapath width `W` (even, at least 4).
    pub width: usize,
}

impl LaneCfg {
    /// Check the shape: exactly 4 lanes (G1) or 2 (G1-2L, spec section 1.3), and an even
    /// width of at least 4. Records a sticky build error and returns false otherwise.
    pub fn validate(&self, b: &mut NetlistBuilder) -> bool {
        if self.lanes != 2 && self.lanes != 4 {
            b.fail(BuildError::BadParameter(format!(
                "ig1 lane: {} lanes (the spec allows 2 or 4)",
                self.lanes
            )));
            return false;
        }
        check_width_even(b, "ig1 lane width", self.width)
    }

    /// The recommended G1: 4 lanes of 8 bits.
    pub const G1: LaneCfg = LaneCfg { lanes: 4, width: 8 };

    /// The colour register width: [`COLOUR_BITS`], or `W` if narrower.
    pub fn colour_bits(&self) -> usize {
        COLOUR_BITS.min(self.width)
    }
}

/// The decoded control lines a lane needs, all shared across lanes.
#[derive(Clone, Debug)]
pub struct LaneCtl {
    /// Destination register number, 2 bits.
    pub rd: Bus,
    /// A unary instruction (`SHL`, `SHR`, `NOT`, `SWP`) is executing.
    pub h_unary: Sig,
    /// `LDI`.
    pub h_ldi: Sig,
    /// `RDS`.
    pub h_rds: Sig,
    /// A register is written (decoder line, gated by `go`).
    pub we: Sig,
    /// `OUT` (gated by `go`).
    pub out: Sig,
    /// `CMPEQ` or `CMPLT` (gated by `go`).
    pub cmp: Sig,
    /// `MSET` (gated by `go`).
    pub mset: Sig,
    /// `MNOT` (gated by `go`).
    pub mnot: Sig,
}

impl LaneCtl {
    /// The lines of a [`Decoded`].
    pub fn from_decoded(d: &Decoded) -> LaneCtl {
        LaneCtl {
            rd: d.rd.clone(),
            h_unary: d.h_unary,
            h_ldi: d.h_ldi,
            h_rds: d.h_rds,
            we: d.we,
            out: d.out,
            cmp: d.cmp,
            mset: d.mset,
            mnot: d.mnot,
        }
    }
}

/// Everything a lane reads.
#[derive(Clone, Debug)]
pub struct LaneInputs {
    /// The instruction register `ir` (8 bits): `rs`, `imm4`, `kk`, `sel` and the compare kind
    /// are raw bits of it.
    pub ir: Bus,
    /// The decoder's lines.
    pub ctl: LaneCtl,
    /// The shared freeze: `nstart` and `go` are read.
    pub gate: DoneGate,
    /// `t == 15`: load the display register.
    pub dload: Sig,
    /// `X` for this lane (`4*g + k`), `W` bits.
    pub x: Bus,
    /// `Y`, `W` bits.
    pub y: Bus,
    /// `F`, `W` bits.
    pub f: Bus,
    /// The lane number `k`, `W` bits (a free input; see [`lane_id_const`]).
    pub lane_id: Bus,
    /// Clock.
    pub clk: Sig,
    /// Asynchronous active-high reset.
    pub rst: Sig,
}

/// One deliberate mistake, for the sabotage controls (spec P3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaneFault {
    /// `OUT` reads the wrong register field: the *destination* field `rd` instead of `rs`.
    OutReadsRd,
    /// The display register loads the *old* `c` instead of the D input of `c`, so the last
    /// `OUT` of a group is shown one group late.
    DisplayLoadsOldC,
    /// `RDS` selector order wrong: `X` and `Y` swapped.
    RdsSwapsXy,
    /// The compare kind is read inverted (`ir[4]` = 1 selects `EQ`).
    CondInverted,
    /// `lane_id` is not a free input: the `LANE` value of `RDS` is `x[1:0]` (the lane number
    /// as the top level will happen to wire it) with the upper bits zero.
    LaneIdFromX,
    /// `lane_id[W-1:2]` is tied to 0 (the port is only half free).
    LaneIdHighZero,
    /// A fault in the ALU.
    Alu(AluFault),
    /// A fault in the mask unit.
    Mask(MaskFault),
}

/// What a lane exposes.
#[derive(Clone, Debug)]
pub struct LaneOut {
    /// The 4-bit ALU op the lane built from `ir` (a tap, no extra cells): two-register
    /// instructions give `ir[6:4]` (0..=7), unary instructions give 12..=15.
    pub op: Bus,
    /// The inverted mask flop.
    pub moff: Sig,
    /// The colour register `c`.
    pub c: Bus,
    /// The display register `d`.
    pub d: Bus,
}

fn failed(b: &NetlistBuilder) -> LaneOut {
    LaneOut {
        op: Vec::new(),
        moff: b.placeholder(),
        c: Vec::new(),
        d: Vec::new(),
    }
}

/// Tie a lane-number bus to the constant `k` (at most `lanes - 1`). Returns an empty bus and
/// a build error if `cfg` is invalid or `k >= lanes`.
pub fn lane_id_const(b: &mut NetlistBuilder, cfg: &LaneCfg, k: usize) -> Bus {
    if !cfg.validate(b) {
        return Vec::new();
    }
    if k >= cfg.lanes {
        b.fail(BuildError::BadParameter(format!(
            "lane number {k} out of range for {} lanes",
            cfg.lanes
        )));
        return Vec::new();
    }
    b.konst_bus(k as u64, cfg.width)
}

/// Inline lane. See the module documentation.
pub fn lane(
    b: &mut NetlistBuilder,
    cfg: &LaneCfg,
    i: &LaneInputs,
    fault: Option<LaneFault>,
) -> LaneOut {
    let w = cfg.width;
    let cb = cfg.colour_bits();
    let ok = cfg.validate(b)
        && b.check_eq("ig1 lane ir", 8, i.ir.len())
        && b.check_eq("ig1 lane rd", 2, i.ctl.rd.len())
        && b.check_eq("ig1 lane x", w, i.x.len())
        && b.check_eq("ig1 lane y", w, i.y.len())
        && b.check_eq("ig1 lane f", w, i.f.len())
        && b.check_eq("ig1 lane lane_id", w, i.lane_id.len())
        // Reserve room up front. Real cost: 39 cells per bit + 51 at W = 8 (363), a little
        // less per bit at the narrow widths; 40 per bit + 100 bounds every even W >= 4
        // (the test `the_budget_bounds_cover_the_real_counts` checks W = 4..=64).
        && b.budget(w.checked_mul(40).and_then(|c| c.checked_add(100)));
    if !ok {
        return failed(b);
    }
    let alu_fault = match fault {
        Some(LaneFault::Alu(f)) => Some(f),
        _ => None,
    };
    let mask_fault = match fault {
        Some(LaneFault::Mask(f)) => Some(f),
        _ => None,
    };
    let ir = &i.ir;
    let ctl = &i.ctl;
    let rs: Bus = vec![ir[0], ir[1]];

    // ---- state wires allocated first (the loops are closed below)
    let wdata = b.wires("wdata", w);
    let wr_fb = b.wire("wr_en_fb");
    let moff = b.wire("moff");
    let c_q = b.wires("c_q", cb);

    // ---- register file: read a = r[rd], b = r[rs]; write r[rd] <- wdata when wr_en
    let cfg_rf = RegFileCfg {
        regs: 4,
        width: w,
        read_ports: 2,
        write_ports: 1,
    };
    let write = WritePort {
        we: wr_fb,
        addr: ctl.rd.clone(),
        data: wdata.clone(),
    };
    let reads = regfile(
        b,
        cfg_rf,
        i.clk,
        i.rst,
        &[write],
        &[ctl.rd.clone(), rs.clone()],
    );
    let [a, bv] = match <[Bus; 2]>::try_from(reads) {
        Ok(r) => r,
        Err(_) => return failed(b),
    };

    // ---- the ALU: op = { h_unary, ir[6], h_unary ? ir[1] : ir[5], h_unary ? ir[0] : ir[4] }
    let op: Bus = vec![
        b.mux(ir[4], ir[0], ctl.h_unary),
        b.mux(ir[5], ir[1], ctl.h_unary),
        ir[6],
        ctl.h_unary,
    ];
    let alu = lane_alu(b, &op, &a, &bv, alu_fault);
    // The compare kind is ir[4] for a compare byte (`op[0]` there).
    let cond = if fault == Some(LaneFault::CondInverted) {
        b.mux(alu.lt, alu.eq, op[0])
    } else {
        alu.cond
    };

    // ---- the result mux: ldi ? imm4 : rds ? RDS : alu
    let lane_id: Bus = match fault {
        Some(LaneFault::LaneIdFromX) => {
            let zero = b.konst(false);
            (0..w).map(|k| if k < 2 { i.x[k] } else { zero }).collect()
        }
        Some(LaneFault::LaneIdHighZero) => {
            let zero = b.konst(false);
            (0..w)
                .map(|k| if k < 2 { i.lane_id[k] } else { zero })
                .collect()
        }
        _ => i.lane_id.clone(),
    };
    let rds_inputs: Vec<Bus> = if fault == Some(LaneFault::RdsSwapsXy) {
        vec![i.y.clone(), i.x.clone(), i.f.clone(), lane_id]
    } else {
        vec![i.x.clone(), i.y.clone(), i.f.clone(), lane_id]
    };
    let rds_v = mux_tree(b, &rds_inputs, &rs);
    let other = b.mux_bus(&alu.result, &rds_v, ctl.h_rds);
    let n_ldi = b.not(ctl.h_ldi);
    if other.len() != w || wdata.len() != w {
        return failed(b);
    }
    for k in 0..w {
        if k < 4 {
            // LDI: the low four bits are imm4 = ir[3:0]
            b.cell_into("MUX2", &[other[k], ir[k], ctl.h_ldi], wdata[k]);
        } else {
            // LDI: the upper bits are zero
            b.cell_into("AND2", &[other[k], n_ldi], wdata[k]);
        }
    }

    // ---- the mask unit (G1-02, called, not re-derived)
    let lm = lane_mask(
        b,
        &i.gate,
        &MaskInputs {
            moff,
            we: ctl.we,
            out: ctl.out,
            cmp: ctl.cmp,
            cond,
            mset: ctl.mset,
            mnot: ctl.mnot,
        },
        mask_fault,
    );
    b.cell_into("BUF", &[lm.wr_en], wr_fb);
    b.dff_r_into(lm.moff_next, i.clk, i.rst, moff);

    // ---- colour: c' = out_en ? src[cb-1:0] : c ; d' = dload ? c' : d
    let out_src: &Bus = if fault == Some(LaneFault::OutReadsRd) {
        &a
    } else {
        &bv
    };
    let colour: Bus = out_src[..cb].to_vec();
    let c_next = b.mux_bus(&c_q, &colour, lm.out_en);
    b.dff_r_bus_into(&c_next, i.clk, i.rst, &c_q);
    let d_data = if fault == Some(LaneFault::DisplayLoadsOldC) {
        &c_q
    } else {
        &c_next
    };
    let d = register(b, d_data, i.dload, i.clk, i.rst);

    LaneOut {
        op,
        moff,
        c: c_q,
        d,
    }
}

/// The name of the module [`lane_module`] defines.
pub fn lane_module_name(cfg: &LaneCfg) -> String {
    format!("ig1_lane_l{}_w{}", cfg.lanes, cfg.width)
}

/// Defines module `ig1_lane_l{lanes}_w{W}` (the lane count is part of the name, so a second
/// call with a different `lanes` defines a second module rather than silently reusing the
/// first; an invalid `cfg` is a build error and defines nothing). Inputs: `ir[8]`, `rd[2]`, `h_unary`, `h_ldi`, `h_rds`,
/// `we`, `out`, `cmp`, `mset`, `mnot`, `nstart`, `go`, `dload`, `x[W]`, `y[W]`, `f[W]`,
/// `lane_id[W]`, `clk`, `rst`. Outputs: `moff`, `c[..]`, `d[..]`. Returns its name.
pub fn lane_module(b: &mut NetlistBuilder, cfg: &LaneCfg) -> String {
    let name = lane_module_name(cfg);
    let cfg = *cfg;
    if !cfg.validate(b) {
        return name;
    }
    b.define_once(&name, |b| {
        b.define_module(&name, |m| {
            let w = cfg.width;
            let ir = m.input("ir", 8);
            let rd = m.input("rd", 2);
            let h_unary = m.input_bit("h_unary");
            let h_ldi = m.input_bit("h_ldi");
            let h_rds = m.input_bit("h_rds");
            let we = m.input_bit("we");
            let out = m.input_bit("out");
            let cmp = m.input_bit("cmp");
            let mset = m.input_bit("mset");
            let mnot = m.input_bit("mnot");
            let nstart = m.input_bit("nstart");
            let go = m.input_bit("go");
            let dload = m.input_bit("dload");
            let x = m.input("x", w);
            let y = m.input("y", w);
            let f = m.input("f", w);
            let lane_id = m.input("lane_id", w);
            let clk = m.input_bit("clk");
            let rst = m.input_bit("rst");
            let inputs = LaneInputs {
                ir,
                ctl: LaneCtl {
                    rd,
                    h_unary,
                    h_ldi,
                    h_rds,
                    we,
                    out,
                    cmp,
                    mset,
                    mnot,
                },
                gate: DoneGate {
                    nstart,
                    // `lane_mask` does not read `done_eff`; a placeholder makes a future
                    // read a loud build error instead of a silent wrong wire.
                    done_eff: m.placeholder(),
                    go,
                },
                dload,
                x,
                y,
                f,
                lane_id,
                clk,
                rst,
            };
            let o = lane(m, &cfg, &inputs, None);
            m.output_sig("moff", o.moff);
            m.output_bus("c", &o.c);
            m.output_bus("d", &o.d);
        });
    });
    name
}
