//! # The netlists under check
//!
//! Every netlist here is built by `ingotg1-netlist` (the chip's own generators), converted to the
//! flat form the engine reads (`hnl_flat::from_netlist`), and, where a proof needs a smaller
//! piece than the module the chip ships, cut out of it by [`crate::cutnet`].
//!
//! ```text
//!   obligation  netlist                       how it is made
//!   ----------  ----------------------------  ----------------------------------------------
//!   P1          ig1_lane_alu_w8               the module itself is the top (like ingot4)
//!   P2          ig1_decoder                   the module itself is the top
//!   P3 P4       ig1_pipe                      ig1_front + ig1_lane, wired exactly as build_top
//!                                              wires one lane (module instances), with the shared
//!                                              wires as input ports and `t` for the strobes
//!   P6b         ig1_lead_l4_w8, cut in three  decode (comb), f counter, strobe registers
//!   P8          tt_um_ingot_g1 (4 x 8)        build_top(4, 8), the whole chip
//!   P8 pins     the same, every flop tied 0   the pins of the reset image
//! ```
//!
//! ## Why a harness for the lane (`ig1_pipe`)
//!
//! `ig1_lane` takes the decoder's control lines as input ports, and its own header says that any
//! combination the decoder cannot produce is **undefined**. A claim "the lane equals
//! `lane_step`" over all values of those ports would therefore be false, and a claim over the
//! values the decoder can produce needs the decoder in it. The harness puts the chip's own
//! `ig1_front` (the `ir` capture, the `done` flop and the decoder) and the chip's own `ig1_lane`
//! together with the wiring of `build_top`, so the miter quantifies over what the chip can do:
//!
//! ```text
//!   rom_data --> [ ig1_front: ir, done, decoder ] --lines--> [ ig1_lane ] --> moff c d
//!   t[3:0] ---> nstart = OR4(t), start = NOT, dload = AND4(t)        x y f lane_id (free)
//! ```
//!
//! The two strobe decodes are the two cells `ig1_lead` uses for them (`OR4`, `AND4`); that
//! `ig1_lead` really computes `start` and `dload` that way is the P6b decode claim, so the two
//! halves meet at `t`.

use crate::cutnet::{cut, flop_index_of, output_bits, output_flops, Cut, CutSpec};
use hnl_builder::NetlistBuilder;
use hnl_flat::{from_netlist, FlatNetlist, FlopKind};
use ingotg1_netlist::{
    build_top, decoder_module, front_module, lane_alu_module, lane_module, lead_module, LaneCfg,
    LeadCfg, DECODER_SINGLE_PORTS,
};

/// The chip configuration proved: four lanes of eight bits (GPU00 O1 default, section 11).
pub const LANES: usize = 4;
/// The datapath width proved.
pub const WIDTH: usize = 8;

/// A `String` error from a builder or a converter, with what was being built.
pub(crate) fn fail<E: std::fmt::Debug>(what: &str) -> impl FnOnce(E) -> String + '_ {
    move |e| format!("{what}: {e:?}")
}

/// Define a block's module with `define` and make **that module the top** of the netlist, so
/// the flat netlist has exactly the module's own ports.
pub(crate) fn module_as_top(
    what: &str,
    define: impl FnOnce(&mut NetlistBuilder) -> String,
) -> Result<FlatNetlist, String> {
    let mut b = NetlistBuilder::new("ingotg1_unused_root");
    let name = define(&mut b);
    let mut nl = b.finish().map_err(fail(what))?;
    nl.top = name;
    from_netlist(&nl).map_err(fail(what))
}

/// The lane ALU module (`ig1_lane_alu_w8`).
pub fn alu_net() -> Result<FlatNetlist, String> {
    module_as_top("alu netlist", |b| lane_alu_module(b, WIDTH))
}

/// The shader decoder module (`ig1_decoder`).
pub fn decoder_net() -> Result<FlatNetlist, String> {
    module_as_top("decoder netlist", decoder_module)
}

/// The `ig1_lead` glue module at 4 lanes of 8 bits.
pub fn lead_net() -> Result<FlatNetlist, String> {
    module_as_top("lead netlist", |b| {
        lead_module(
            b,
            &LeadCfg {
                lanes: LANES,
                width: WIDTH,
            },
        )
    })
}

/// The whole chip, `build_top(4, 8)`, flat.
pub fn top_net() -> Result<FlatNetlist, String> {
    let nl = build_top(LANES, WIDTH).map_err(fail("top netlist"))?;
    from_netlist(&nl).map_err(fail("top netlist"))
}

/// The pipeline harness of one lane: see the module documentation. Built from the chip's own
/// modules (`ig1_front`, `ig1_lane`) with the wiring `build_top` uses.
pub fn pipe_net() -> Result<FlatNetlist, String> {
    let mut b = NetlistBuilder::new("ig1_pipe");
    let p = PipeIo::declare(&mut b);
    let front_name = front_module(&mut b);
    let fr = b.instance(
        "u_front",
        &front_name,
        &[
            ("rom_data", &p.rom),
            ("start", &vec![p.start]),
            ("clk", &vec![p.clk]),
            ("rst", &vec![p.rst]),
        ],
    );
    let ir = b.out_bus(&fr, "ir");
    let go = b.out_sig(&fr, "go");
    let rd = b.out_bus(&fr, "rd");
    let done = b.out_sig(&fr, "done");
    let lines: Vec<_> = DECODER_SINGLE_PORTS
        .iter()
        .map(|name| (*name, b.out_sig(&fr, name)))
        .collect();
    let line = |name: &str| {
        lines
            .iter()
            .find(|(n, _)| *n == name)
            .map(|&(_, s)| vec![s])
            .unwrap_or_default()
    };
    let lane_name = lane_module(
        &mut b,
        &LaneCfg {
            lanes: LANES,
            width: WIDTH,
        },
    );
    let o = b.instance(
        "u_lane",
        &lane_name,
        &[
            ("ir", &ir),
            ("rd", &rd),
            ("h_unary", &line("h_unary")),
            ("h_ldi", &line("h_ldi")),
            ("h_rds", &line("h_rds")),
            ("we", &line("we")),
            ("out", &line("out")),
            ("cmp", &line("cmp")),
            ("mset", &line("mset")),
            ("mnot", &line("mnot")),
            ("nstart", &vec![p.nstart]),
            ("go", &vec![go]),
            ("dload", &vec![p.dload]),
            ("x", &p.x),
            ("y", &p.y),
            ("f", &p.f),
            ("lane_id", &p.lane_id),
            ("clk", &vec![p.clk]),
            ("rst", &vec![p.rst]),
        ],
    );
    let moff = b.out_sig(&o, "moff");
    let c = b.out_bus(&o, "c");
    let d = b.out_bus(&o, "d");
    PipeIo::outputs(&mut b, moff, &c, &d, &ir, done);
    let nl = b.finish().map_err(fail("pipe netlist"))?;
    from_netlist(&nl).map_err(fail("pipe netlist"))
}

/// The input and output ports of the harness, shared by the real harness and the sabotaged
/// builds of [`crate::sabotage`], so they cannot drift apart.
pub struct PipeIo {
    /// `rom_data[8]`: what the `ir` flops capture.
    pub rom: hnl_builder::Bus,
    /// The slot number `t[3:0]`.
    pub t: hnl_builder::Bus,
    /// The slot strobes derived from `t`.
    pub nstart: hnl_builder::Sig,
    /// `NOT nstart`.
    pub start: hnl_builder::Sig,
    /// `AND4(t)`.
    pub dload: hnl_builder::Sig,
    /// `X`.
    pub x: hnl_builder::Bus,
    /// `Y`.
    pub y: hnl_builder::Bus,
    /// `F`.
    pub f: hnl_builder::Bus,
    /// The lane number, a free input.
    pub lane_id: hnl_builder::Bus,
    /// Clock.
    pub clk: hnl_builder::Sig,
    /// Reset.
    pub rst: hnl_builder::Sig,
}

impl PipeIo {
    /// Declare the harness inputs, in the port order the specifications read.
    pub fn declare(b: &mut NetlistBuilder) -> PipeIo {
        let rom = b.input("rom_data", 8);
        let t = b.input("t", 4);
        let x = b.input("x", WIDTH);
        let y = b.input("y", WIDTH);
        let f = b.input("f", WIDTH);
        let lane_id = b.input("lane_id", WIDTH);
        let clk = b.input_bit("clk");
        let rst = b.input_bit("rst");
        let nstart = b.cell("OR4", &t);
        let start = b.not(nstart);
        let dload = b.cell("AND4", &t);
        PipeIo {
            rom,
            t,
            nstart,
            start,
            dload,
            x,
            y,
            f,
            lane_id,
            clk,
            rst,
        }
    }

    /// Declare the harness outputs, in the order the specifications return them.
    pub fn outputs(
        b: &mut NetlistBuilder,
        moff: hnl_builder::Sig,
        c: &hnl_builder::Bus,
        d: &hnl_builder::Bus,
        ir: &hnl_builder::Bus,
        done: hnl_builder::Sig,
    ) {
        b.output_sig("moff", moff);
        b.output_bus("c", c);
        b.output_bus("d", d);
        b.output_bus("ir", ir);
        b.output_sig("done", done);
    }
}

/// The index of the flop that carries the flat symbol `name[bit]`, searched by exact name.
pub fn symbol_flop(net: &FlatNetlist, name: &str, bit: u32) -> Result<usize, String> {
    let hits: Vec<usize> = net
        .symbols
        .iter()
        .filter(|s| s.name == name && s.bit == bit)
        .filter_map(|s| flop_index_of(net, s.id))
        .collect();
    match hits.as_slice() {
        [one] => Ok(*one),
        _ => Err(format!(
            "{} flops carry the symbol {name}[{bit}] in {}, expected one",
            hits.len(),
            net.top
        )),
    }
}

/// The index of the flop whose symbol is `<anything>` followed by `suffix` (bit 0), exactly one.
pub fn symbol_flop_suffix(net: &FlatNetlist, suffix: &str) -> Result<usize, String> {
    let hits: Vec<usize> = net
        .symbols
        .iter()
        .filter(|s| s.name.ends_with(suffix) && s.bit == 0)
        .filter_map(|s| flop_index_of(net, s.id))
        .collect();
    match hits.as_slice() {
        [one] => Ok(*one),
        _ => Err(format!(
            "{} flops carry a symbol ending in {suffix} in {}, expected one",
            hits.len(),
            net.top
        )),
    }
}

/// The position of every state field of the harness, as indices into its flop list (the order of
/// the `state` vector a specification reads).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PipeLayout {
    /// The `done` flop.
    pub done: usize,
    /// `ir[0..8]`.
    pub ir: Vec<usize>,
    /// `c[0..6]`.
    pub c: Vec<usize>,
    /// `moff`.
    pub moff: usize,
    /// `d[0..6]`.
    pub d: Vec<usize>,
    /// `r[k][0..8]`.
    pub r: [Vec<usize>; 4],
}

impl PipeLayout {
    /// Resolve the layout of a harness netlist (the real one or a sabotaged build): the state
    /// fields that are also output ports are read off the port, the registers by their names.
    pub fn of(net: &FlatNetlist) -> Result<PipeLayout, String> {
        let one = |name: &str| -> Result<usize, String> {
            let v = output_flops(net, name)?;
            match v.as_slice() {
                [k] => Ok(*k),
                _ => Err(format!("output {name} is {} bits, expected 1", v.len())),
            }
        };
        let reg = |r: usize| -> Result<Vec<usize>, String> {
            (0..WIDTH)
                .map(|b| symbol_flop_suffix(net, &format!("r{r}_q_{b}")))
                .collect()
        };
        let lay = PipeLayout {
            done: one("done")?,
            ir: output_flops(net, "ir")?,
            c: output_flops(net, "c")?,
            moff: one("moff")?,
            d: output_flops(net, "d")?,
            r: [reg(0)?, reg(1)?, reg(2)?, reg(3)?],
        };
        lay.check(net)?;
        Ok(lay)
    }

    /// Every flop appears exactly once, and the widths are the chip's.
    pub fn check(&self, net: &FlatNetlist) -> Result<(), String> {
        let mut all: Vec<usize> = vec![self.done, self.moff];
        all.extend(&self.ir);
        all.extend(&self.c);
        all.extend(&self.d);
        for r in &self.r {
            all.extend(r);
        }
        let shape_ok = self.ir.len() == 8 && self.c.len() == 6 && self.d.len() == 6;
        all.sort_unstable();
        let covers = all.len() == net.flops.len() && all.iter().enumerate().all(|(i, &k)| i == k);
        if shape_ok && covers {
            Ok(())
        } else {
            Err(format!(
                "the harness state is {} flops; the layout names {} distinct ones (widths ok: {shape_ok})",
                net.flops.len(),
                all.len()
            ))
        }
    }
}

/// The three pieces of `ig1_lead` and where each flop of the original went.
#[derive(Clone, Debug)]
pub struct LeadCuts {
    /// The combinational decode of `(h, v)`: `nstart start dload x0..x3 y tick_raw`.
    pub decode: Cut,
    /// The `f` counter, with `tick_raw` and `hold_s` as free inputs.
    pub fcnt: Cut,
    /// `grp`, `frm` and the two-flop `hold` synchroniser, with `dload` and `tick_raw` free.
    pub strobes: Cut,
    /// Original flop indices, for the specifications: `grp`.
    pub grp: usize,
    /// `frm`.
    pub frm: usize,
    /// The first synchroniser flop (its `D` is the `hold` pin).
    pub hold_a: usize,
    /// The second synchroniser flop.
    pub hold_s: usize,
    /// `f[0..8]`.
    pub f: Vec<usize>,
}

/// The id of bit `bit` of the input port `name`.
pub fn input_bit_id(net: &FlatNetlist, name: &str, bit: u32) -> Result<u32, String> {
    let mut first = 2u32;
    for p in &net.inputs {
        if p.name == name {
            return (bit < p.width)
                .then_some(first + bit)
                .ok_or_else(|| format!("input {name} has no bit {bit}"));
        }
        first += p.width;
    }
    Err(format!("no input {name} in {}", net.top))
}

impl LeadCuts {
    /// Cut a flat `ig1_lead` (the real one, or a sabotaged build of the same ports) into the
    /// three pieces. Every net the pieces are joined at is read off the netlist: `tick_raw` is
    /// the `D` pin of the `frm` flop, `dload` the `D` pin of the `grp` flop, and `hold_s` the
    /// output of the synchroniser flop that is not driven by the `hold` pin.
    pub fn of(lead: &FlatNetlist) -> Result<LeadCuts, String> {
        let one = |name: &str| -> Result<usize, String> {
            match output_flops(lead, name)?.as_slice() {
                [k] => Ok(*k),
                _ => Err(format!("output {name} is not one flop")),
            }
        };
        let grp = one("grp")?;
        let frm = one("frm")?;
        let f = output_flops(lead, "f")?;
        let others: Vec<usize> = (0..lead.flops.len())
            .filter(|k| *k != grp && *k != frm && !f.contains(k))
            .collect();
        let hold_id = input_bit_id(lead, "hold", 0)?;
        let q0 = lead.first_flop_id() as u32;
        let [a, b] = <[usize; 2]>::try_from(others)
            .map_err(|o| format!("{} flops besides grp, frm and f, expected 2", o.len()))?;
        // hold_a reads the pin, hold_s reads hold_a.
        let (hold_a, hold_s) = if lead.flops[a].d == hold_id {
            (a, b)
        } else {
            (b, a)
        };
        if lead.flops[hold_a].d != hold_id || lead.flops[hold_s].d != q0 + hold_a as u32 {
            return Err("the two synchroniser flops do not form hold pin -> hold_a -> hold_s".into());
        }
        let tick_raw = lead.flops[frm].d;
        let dload = lead.flops[grp].d;
        if output_bits(lead, "dload")? != vec![dload] {
            return Err("the dload output is not the D pin of the grp flop".into());
        }
        let hold_s_q = q0 + hold_s as u32;

        let mut decode_out: Vec<(String, Vec<u32>)> = Vec::new();
        for name in ["nstart", "start", "dload", "x0", "x1", "x2", "x3", "y"] {
            decode_out.push((name.to_string(), output_bits(lead, name)?));
        }
        decode_out.push(("tick_raw".to_string(), vec![tick_raw]));
        let decode = cut(
            lead,
            &CutSpec {
                top: "ig1_lead_decode".into(),
                outputs: decode_out,
                ..CutSpec::default()
            },
        )?;
        let fcnt = cut(
            lead,
            &CutSpec {
                top: "ig1_lead_fcnt".into(),
                keep_flops: f.clone(),
                free_nets: vec![
                    (tick_raw, "tick_raw".into()),
                    (hold_s_q, "hold_s".into()),
                ],
                outputs: vec![("f".into(), output_bits(lead, "f")?)],
                ..CutSpec::default()
            },
        )?;
        let strobes = cut(
            lead,
            &CutSpec {
                top: "ig1_lead_strobes".into(),
                keep_flops: vec![grp, frm, hold_a, hold_s],
                free_nets: vec![(dload, "dload".into()), (tick_raw, "tick_raw".into())],
                outputs: vec![
                    ("grp".into(), output_bits(lead, "grp")?),
                    ("frm".into(), output_bits(lead, "frm")?),
                    ("hold_s".into(), vec![hold_s_q]),
                ],
                ..CutSpec::default()
            },
        )?;
        // The three flops of the glue that no piece may drop.
        let covered: usize = fcnt.kept.len() + strobes.kept.len();
        if covered != lead.flops.len() || !decode.net.flops.is_empty() {
            return Err(format!(
                "the pieces keep {covered} flops, the lead has {}",
                lead.flops.len()
            ));
        }
        Ok(LeadCuts {
            decode,
            fcnt,
            strobes,
            grp,
            frm,
            hold_a,
            hold_s,
            f,
        })
    }
}

/// The chip with every flop tied to 0: its pins are then a function of the reset image alone.
pub fn tied_top(top: &FlatNetlist) -> Result<FlatNetlist, String> {
    let spec = CutSpec {
        top: "tt_um_ingot_g1_reset_image".into(),
        tie: (0..top.flops.len()).map(|k| (k, false)).collect(),
        outputs: top
            .outputs
            .iter()
            .map(|p| (p.name.clone(), p.bits.clone()))
            .collect(),
        keep_all_inputs: true,
        ..CutSpec::default()
    };
    cut(top, &spec).map(|c| c.net)
}

/// Every netlist the receipts are about.
#[derive(Clone, Debug)]
pub struct Blocks {
    /// `ig1_lane_alu_w8`.
    pub alu: FlatNetlist,
    /// `ig1_decoder`.
    pub decoder: FlatNetlist,
    /// The lane harness `ig1_pipe`.
    pub pipe: FlatNetlist,
    /// The state layout of the harness.
    pub pipe_layout: PipeLayout,
    /// The three pieces of `ig1_lead`.
    pub lead: LeadCuts,
    /// The whole chip.
    pub top: FlatNetlist,
    /// The whole chip with every flop tied to 0.
    pub top_pins: FlatNetlist,
}

impl Blocks {
    /// Build everything.
    pub fn build() -> Result<Blocks, String> {
        let pipe = pipe_net()?;
        let pipe_layout = PipeLayout::of(&pipe)?;
        let top = top_net()?;
        let top_pins = tied_top(&top)?;
        Ok(Blocks {
            alu: alu_net()?,
            decoder: decoder_net()?,
            pipe,
            pipe_layout,
            lead: LeadCuts::of(&lead_net()?)?,
            top,
            top_pins,
        })
    }
}

/// Is `kind` an asynchronous-reset flop? (The reset claim reads `R` pins; the chip uses only
/// `DFF_R`, and a flop of another kind would change what "reset" means.)
pub fn all_dff_r(net: &FlatNetlist) -> bool {
    net.flops.iter().all(|f| f.kind == FlopKind::DffR)
}
