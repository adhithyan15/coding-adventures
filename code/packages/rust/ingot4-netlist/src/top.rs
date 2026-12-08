//! The Ingot-4 top level: the six blocks wired into a CPU (spec PF46d).
//!
//! [`build_top`]`(W)` composes the decoder, ALU, accumulator + carry, register
//! file, program counter, return stack and the `JCN` condition into one
//! netlist `ingot4_top_w{W}`, adding only what PF46 section 6 calls "control
//! state": a **fetch phase** flop, an 8-bit **instruction register** and a
//! **HALTED** flop, plus a few multiplexers.  Everything is written with the
//! [`hnl_builder`] kit; nothing here is hand-wired JSON.
//!
//! # The machine in one picture
//!
//! ```text
//!                    rom_data[8]                          test
//!                        │                                  │
//!        phase ───► cur = phase ? IR : rom_data             │
//!                        │                                  │
//!                  ┌─────▼─────┐   alu_op b_imm acc_we cy_we xch fim
//!                  │  u_dec    ├── push ret jump jcn halt next_phase
//!                  └─────┬─────┘      (each state-changing line AND run)
//!       ┌────────────────┼───────────────────────────────┐
//!       ▼                ▼                               ▼
//!  ┌─────────┐  Rn  ┌─────────┐ result,cy_out  ┌────────────────┐   ┌────────┐
//!  │ u_regs  ├─────►│  u_alu  ├───────────────►│ u_acc  ACC+CY  ├──►│ u_jcn  │─ taken
//!  │ 16 × 4  │◄─────┤ a = ACC │◄───────────────┤ (5 flops)      │   └────────┘
//!  └─────────┘ XCH  └─────────┘     ACC, CY    └────────────────┘
//!
//!   rom_addr[W] ◄── u_pc (W flops) ──next──► u_stack (3 × W) ──top──┐
//!                     ▲  load_val = ret ? top                       │
//!                     │               : jump ? {IR[3:0], rom_data}  │
//!                     └─────────────────: {page(next), rom_data} ◄──┘
//! ```
//!
//! # One clock
//!
//! Every rising edge the CPU reads `rom_data` (the byte at `rom_addr = PC`):
//!
//! | `phase` | byte is | `cur` | effect of the clock |
//! |---|---|---|---|
//! | 0 | one-byte instruction | `rom_data` | execute; `PC <- PC + 1` |
//! | 0 | first byte of `JCN FIM JUN JMS` | `rom_data` | `IR <- rom_data`, `phase <- 1`, `PC <- PC + 1` |
//! | 1 | second byte | `IR` | execute with `rom_data` as operand; `phase <- 0` |
//!
//! `HLT` sets the `HALTED` flop; from then on every write enable and the PC
//! enable are 0 (they are all ANDed with `run = NOT HALTED`), so the machine
//! holds until reset.  While halted, `rom_data[3:0]` selects a register that
//! the `dbg` port shows (the debug peek).
//!
//! # Truth table of the control gating
//!
//! ```text
//!   halted │ run │ acc_we, cy_we, xch_we, fim_we, push, pop, next_phase, halt, PC en
//!   ───────┼─────┼────────────────────────────────────────────────────────────────
//!      0   │  1  │ the decoder's value
//!      1   │  0  │ 0 (nothing can change, whatever rom_data does)
//! ```
//!
//! # Why instances, and what the `BUF` glue is
//!
//! The six blocks are instantiated as modules (`u_dec`, `u_alu`, ...), so the
//! hierarchy mirrors the block diagram and the per-block cell counts can be
//! read straight off the netlist ([`block_counts`]).  Two facts about the kit
//! cost a few `BUF` cells, which the counts report separately as *glue*:
//!
//! 1. A bus that is fed into an instance and is built from several nets (for
//!    example the output of a `mux_bus`) is gathered into one net by `BUF`
//!    cells at `finish()`.
//! 2. A feedback loop that crosses an instance (ACC feeds the ALU which feeds
//!    ACC) needs a pre-allocated wire, and the kit cannot drive such a wire from
//!    an instance output directly, so one `BUF` closes each loop bit.
//!
//! The flattened netlist is the physical one; a synthesis tool removes
//! buffers.  See the README for the measured numbers.
//!
//! # Errors
//!
//! Nothing here panics.  A bad width is the builder's sticky error and comes
//! back from [`build_top`] as `Err(BuildError)`.

use gate_netlist_format::Netlist;
use hnl_builder::datapath::is_zero;
use hnl_builder::{BuildError, Bus, NetlistBuilder, Sig};

use crate::pc::check_addr_width;
use crate::{
    acc_cy_inst, alu_inst, decode_inst, jcn_taken_module, one, pc_inst, regfile_inst,
    return_stack_inst, RegWrite, NIBBLE,
};

/// The widths the spec names: the Tiny Tapeout profile and the architectural
/// width of the original 4004.
pub const PROFILE_WIDTHS: [usize; 2] = [8, 12];

/// Instance names of the six blocks (plus the `JCN` condition) in the top level.
pub mod inst {
    /// Instruction decoder.
    pub const DECODER: &str = "u_dec";
    /// 4-bit ALU.
    pub const ALU: &str = "u_alu";
    /// Accumulator + carry.
    pub const ACC: &str = "u_acc";
    /// Register file `R0..R15`.
    pub const REGS: &str = "u_regs";
    /// Program counter.
    pub const PC: &str = "u_pc";
    /// Return stack.
    pub const STACK: &str = "u_stack";
    /// `JCN` condition test.
    pub const JCN: &str = "u_jcn";
}

/// Close a feedback loop: drive the pre-allocated wires `to` from `from`.
fn stitch(b: &mut NetlistBuilder, from: &[Sig], to: &[Sig]) {
    for (&f, &t) in from.iter().zip(to) {
        b.cell_into("BUF", &[f], t);
    }
}

/// `{IR[3:0], rom_data}` or `{page, rom_data}` fitted to `w` bits: the low
/// byte is the operand, the upper bits are `hi` (zero-padded; truncated when
/// `w < 8`).
fn target(b: &mut NetlistBuilder, byte: &Bus, hi: &[Sig], w: usize) -> Bus {
    let mut t: Bus = byte.clone();
    t.extend_from_slice(hi);
    let zero = b.konst(false);
    t.resize(w, zero);
    t
}

/// Build the Ingot-4 CPU with a `width`-bit program counter into `b`.
///
/// Declares the ports of PF46d section 2 on `b` and returns without calling
/// `finish()`; most callers want [`build_top`].  A refused width (`0`, or above
/// [`crate::MAX_PC_WIDTH`]) is recorded as the builder's sticky error.
pub fn top(b: &mut NetlistBuilder, w: usize) {
    if !check_addr_width(b, "top-level width", w) {
        return;
    }
    // ---- ports --------------------------------------------------------------
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let rom_data = b.input("rom_data", 8);
    let test = b.input_bit("test");
    let one_ = b.konst(true);

    // ---- control state and feedback wires (allocated before their users) ----
    let phase = b.wire("phase_q");
    let halted = b.wire("halted_q");
    let ir = b.wires("ir_q", 8);
    let acc_fb = b.wires("acc_fb", NIBBLE);
    let cy_fb = b.wire("cy_fb");
    let lv_fb = b.wires("lv_fb", w);
    let load_fb = b.wire("load_fb");

    // ---- fetch and decode ---------------------------------------------------
    // In phase 1 the instruction is the one captured in IR; its second byte
    // is on rom_data.
    let cur = b.mux_bus(&rom_data, &ir, phase);
    // Everything below slices `cur` and `rom_data` by fixed nibble offsets.  A
    // builder that has already failed (a port name the caller declared
    // first, `top` called twice, a resource limit) hands back empty buses;
    // its error is sticky and `finish()` reports it, so stop here rather
    // than index an empty bus (security review, MEDIUM).
    if !b.is_ok() || cur.len() != 8 || rom_data.len() != 8 {
        return;
    }
    let ctl = decode_inst(b, inst::DECODER, &cur, phase);
    let run = b.not(halted);
    let gate = |b: &mut NetlistBuilder, s: Sig| b.and(s, run);
    let acc_we = gate(b, ctl.acc_we);
    let cy_we = gate(b, ctl.cy_we);
    let xch = gate(b, ctl.xch_we);
    let fim = gate(b, ctl.fim_we);
    let push = gate(b, ctl.push);
    let pop = gate(b, ctl.ret);
    let next_phase = gate(b, ctl.next_phase);
    let halt = gate(b, ctl.halt);

    // ---- program counter ----------------------------------------------------
    let pco = pc_inst(b, inst::PC, &lv_fb, load_fb, run, clk, rst);

    // ---- register file ------------------------------------------------------
    // Port 0: XCH (ACC -> Rn) or the high half of FIM.  Port 1: the low half
    // of FIM into the odd register of the pair.
    let lo4: Bus = cur[..NIBBLE].to_vec();
    let we0 = b.or(xch, fim);
    let d0 = b.mux_bus(&acc_fb, &rom_data[NIBBLE..].to_vec(), fim);
    let w0 = RegWrite {
        we: we0,
        addr: lo4.clone(),
        data: d0,
    };
    let w1 = RegWrite {
        we: fim,
        addr: vec![one_, cur[1], cur[2], cur[3]],
        data: rom_data[..NIBBLE].to_vec(),
    };
    // The debug peek: while halted the read index comes from the ROM pins.
    let raddr = b.mux_bus(&lo4, &rom_data[..NIBBLE].to_vec(), halted);
    let rdata = regfile_inst(b, inst::REGS, clk, rst, &w0, &w1, &raddr);

    // ---- ALU and accumulator ------------------------------------------------
    let opb = b.mux_bus(&rdata, &lo4, ctl.b_imm);
    let alu_o = alu_inst(b, inst::ALU, &ctl.alu_op, &acc_fb, &opb, cy_fb);
    let (acc, cy) = acc_cy_inst(
        b,
        inst::ACC,
        &alu_o.result,
        acc_we,
        alu_o.cy_out,
        cy_we,
        clk,
        rst,
    );
    stitch(b, &acc, &acc_fb);
    stitch(b, &[cy], &[cy_fb]);

    // ---- return stack: JMS pushes pc.next, BBL pops into the PC -------------
    let stk = return_stack_inst(b, inst::STACK, push, pop, &pco.next, clk, rst);

    // ---- JCN and the three kinds of jump target -----------------------------
    let acc_zero = is_zero(b, &acc);
    let jcn_mod = jcn_taken_module(b);
    let jo = b.instance(
        inst::JCN,
        &jcn_mod,
        &[
            ("cond", &lo4),
            ("acc_zero", &one(acc_zero)),
            ("cy", &one(cy)),
            ("test", &one(test)),
        ],
    );
    let taken = b.out_sig(&jo, "taken");
    // JUN/JMS: {IR[3:0], byte2} (12 bits, fitted to w).  JCN: {page of the
    // *next* instruction, byte2}; pc.next is the incrementer's own output, so
    // at w = 8 the page is empty and every JCN target is in-page.
    let jump_tgt = target(b, &rom_data, &cur[..NIBBLE], w);
    let page: Bus = pco.next.get(8..).unwrap_or_default().to_vec();
    let jcn_tgt = target(b, &rom_data, &page, w);
    let t1 = b.mux_bus(&jcn_tgt, &jump_tgt, ctl.jump);
    let lv = b.mux_bus(&t1, &stk.top, ctl.ret);
    stitch(b, &lv, &lv_fb);
    let jt = b.and(ctl.jcn, taken);
    let any = b.or_n(&[ctl.ret, ctl.jump, jt]);
    let load = b.and(any, run);
    stitch(b, &[load], &[load_fb]);

    // ---- control flops: phase, instruction register, HALTED -----------------
    b.dff_r_into(next_phase, clk, rst, phase);
    b.reg_we_into(&rom_data, next_phase, clk, rst, &ir);
    let halted_next = b.or(halted, halt);
    b.dff_r_into(halted_next, clk, rst, halted);

    // ---- outputs ------------------------------------------------------------
    let shown = b.mux_bus(&acc, &rdata, halted);
    b.output_bus("rom_addr", &pco.q);
    b.output_bus("dbg", &shown);
    b.output_sig("cy", cy);
    b.output_sig("halted", halted);
    b.output_sig("phase", phase);
}

/// The Ingot-4 CPU netlist `ingot4_top_w{width}` (hierarchical: the blocks are
/// module instances).  `Err` for a width outside `1..=`[`crate::MAX_PC_WIDTH`].
///
/// ```
/// use ingot4_netlist::build_top;
///
/// let nl = build_top(8).expect("W = 8 builds");
/// assert!(nl.validate().ok());
/// assert!(nl.flatten().expect("flattens").validate().ok());
/// assert!(build_top(0).is_err() && build_top(17).is_err());
/// ```
pub fn build_top(width: usize) -> Result<Netlist, BuildError> {
    let mut b = NetlistBuilder::new(&format!("ingot4_top_w{width}"));
    top(&mut b, width);
    b.finish()
}

/// Cells and flip-flops of one part of the design (flattened).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Count {
    /// Total cells, flip-flops included.
    pub cells: usize,
    /// Flip-flop cells (`DFF*`).
    pub flops: usize,
}

/// The measured cost of the top level: each block as instantiated, the glue,
/// and the total.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TopCounts {
    /// Program-counter width.
    pub width: usize,
    /// `(instance name, count)` for every block instance, in a fixed order.
    pub blocks: Vec<(&'static str, Count)>,
    /// Cells the top module itself holds (control muxes, gating, the
    /// phase/IR/HALTED flops, constants and the `BUF` stitches).
    pub top_logic: Count,
    /// Of `top_logic`, how many cells are `BUF` (gather and loop-closing glue).
    pub bufs: usize,
    /// Whole flattened netlist.
    pub total: Count,
}

/// Flattened `(cells, flops)` of `nl`, or `None` if it does not flatten.
fn flat_count(nl: &Netlist) -> Option<(Count, usize)> {
    let flat = nl.flatten().ok()?;
    let stats = flat.stats();
    let flops = stats
        .cell_counts
        .iter()
        .filter(|(k, _)| k.starts_with("DFF"))
        .map(|(_, v)| *v)
        .sum();
    let bufs = stats.cell_counts.get("BUF").copied().unwrap_or(0);
    Some((
        Count {
            cells: stats.total_cells,
            flops,
        },
        bufs,
    ))
}

/// Build the top level at `width` and measure it: per-block cells and flops
/// (each block's module flattened on its own), the top module's own logic, and
/// the total.  `None` if `width` is refused or the netlist does not flatten.
pub fn block_counts(width: usize) -> Option<TopCounts> {
    use gate_netlist_format::Netlist as Nl;
    let nl = build_top(width).ok()?;
    let (total, bufs) = flat_count(&nl)?;
    let top_mod = nl.modules.get(&nl.top)?;
    let mut blocks = Vec::new();
    let mut inside = Count::default();
    for name in [
        inst::DECODER,
        inst::ALU,
        inst::ACC,
        inst::REGS,
        inst::PC,
        inst::STACK,
        inst::JCN,
    ] {
        let cell = top_mod
            .instances
            .iter()
            .find(|i| i.name.starts_with(name))?;
        // Re-root the netlist at the instantiated module and flatten that.
        let sub = Nl {
            top: cell.cell_type.clone(),
            ..nl.clone()
        };
        let (c, _) = flat_count(&sub)?;
        inside.cells += c.cells;
        inside.flops += c.flops;
        blocks.push((name, c));
    }
    // total = blocks + the top module's own cells (the instance records are
    // not cells once flattened).
    let top_logic = Count {
        cells: total.cells.checked_sub(inside.cells)?,
        flops: total.flops.checked_sub(inside.flops)?,
    };
    // BUFs of the flat netlist all live in the top module (no block has one).
    Some(TopCounts {
        width,
        blocks,
        top_logic,
        bufs,
        total,
    })
}
