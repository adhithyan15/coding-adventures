//! # The shader budget (obligation P7, GPU00 section 7.6)
//!
//! A shader group is 16 clocks: the lanes execute one byte per clock, the ROM is 16 bytes, and
//! the beam crosses four pixels per lane per group. That arithmetic only works if the **low
//! nibble of the line counter `h` is the slot number**, always:
//!
//! > **B1.** `rom_addr = h[3:0]`, `start = (h[3:0] == 0)`, `dload = (h[3:0] == 15)`, and for
//! > every legal `h` (0..799): `next(h)[3:0] = (h[3:0] + 1) mod 16`.
//!
//! It is true because `800 = 50 x 16`: the counter wraps from 799 (nibble 15) to 0 (nibble 0)
//! with no skipped or repeated slot. A counter that wrapped at 799 *and* reset the low nibble, or
//! a group that wrapped at 15 slots, shows slot 15 early on the next line and fails B1.
//!
//! ## What is checked, and on what
//!
//! A cut of the **real chip** ([`budget_cut`]): the ten flops of `h` are free (any value, reachable
//! or not), and the outputs are the nets B1 is about:
//!
//! ```text
//!   free:     h[9:0]                                              (2^10 = 1024 values)
//!   outputs:  rom_addr   the four `uio_out[3:0]` pins of the chip
//!             start      the net the front end reads as `start` (NOT of OR4(h[3:0]))
//!             dload      the D pin of the `grp` flop (the strobe is registered from it)
//!             h_next     the D pins of the ten `h` flops: the brick's next-state function
//! ```
//!
//! and the specification [`BudgetSpec`], which says what each is for **every** `h`, legal or not
//! (the claim is `domain: full`): `rom_addr = h[3:0]`, `start = (h[3:0] == 0)`, `dload = (h[3:0] ==
//! 15)`, `h_next = (h < 799) ? h + 1 : 0` (an unreachable `h >= 800` goes to 0 in one clock, the
//! self-healing of spec 7.5). The engine enumerates all 1024 `h` (rung `exhaustive`) next to the
//! SAT miter (`checked`).
//!
//! B1's last clause is then a fact about the specification alone, on the 800 legal `h`
//! ([`b1_holds`], run by the structure report and by `tests/specs.rs`), and the claim transfers
//! it to the chip's `h_next` pins. B2 (the ROM has 16 bytes, a group is 16 clocks) is a
//! compile-time assertion in this file, `const _: () = assert!(..)`, over the constants that
//! exist: the netlist generator's `SLOTS`, the ISA crate's `SLOTS` (the size of a `ShaderImage`,
//! and so of the assembler's and validator's image) and the literal 16. It is not a single
//! constant shared by the brick, assembler and validator, because those crates are not edited by
//! this program (a divergence from GPU00 7.6, recorded there). [`b2_holds`] is the runtime half:
//! a 16-byte image is accepted and a 17-byte one refused by `ShaderImage::new`.
//!
//! ## How `start` and `dload` are found
//!
//! `rom_addr` is read off the `uio_out[3:0]` pins and `dload` off the D pin of the flop on
//! `uio_out[4]`, so both are the nets the pins read. `start` is **found by pattern**: the single
//! NOT of the single OR4 over `h[3:0]`. The cut does not check that `u_front` reads that NOT, so
//! this claim does not say that the front end's `start` input *is* the net it checks; that the
//! consumers read the right nets is covered by the structure of P5s (a) and the cut claims P3
//! and P4, which are run on cuts of the same chip with the same strobes.

use crate::blocks::{free_port, symbol_flop};
use crate::cutnet::{cut, output_bits, port_index, Cut, CutSpec};
use hnl_flat::{CellKind, FlatNetlist};
use hw_proof::{BvDomain, NativeIo, NativeOut, Spec, SpecIo, SpecOut};

/// The claim id of the budget row.
pub const BUDGET_ID: &str = "gate/ingotg1/top/budget";

// B2 at compile time (GPU00 7.6, as far as the constants exist): a group of the chip is 16 clocks,
// the ISA's shader image is 16 slots, and both are the number the brick's low nibble counts.
const _: () = assert!(
    ingotg1_netlist::SLOTS == 16
        && ingotg1_isa::opcodes::SLOTS == ingotg1_netlist::SLOTS
        && ingotg1_netlist::SLOTS == 1 << 4
);

/// The width of the line counter.
pub const H_BITS: usize = 10;

/// The cut of the chip B1 is checked on.
pub fn budget_cut(top: &FlatNetlist) -> Result<Cut, String> {
    let q0 = top.first_flop_id() as u32;
    let c0 = top.first_cell_id() as u32;
    let mut h_idx = Vec::new();
    for b in 0..H_BITS {
        h_idx.push(symbol_flop(top, "u_vga_h_0", b as u32)?);
    }
    let h_ids: Vec<u32> = h_idx.iter().map(|&k| q0 + k as u32).collect();
    // rom_addr: the four low pins of uio_out must be the h[3:0] flops themselves (through the
    // buffer cell a module boundary leaves).
    let uio = output_bits(top, "uio_out")?;
    if uio.len() < 5 {
        return Err(format!(
            "uio_out has {} bits, the budget cut reads uio_out[4:0]",
            uio.len()
        ));
    }
    let through_buffer = |id: u32| {
        u64::from(id)
            .checked_sub(u64::from(c0))
            .and_then(|j| top.cells.get(j as usize))
            .filter(|c| c.kind == CellKind::Buf)
            .map_or(id, |c| c.ins[0])
    };
    if uio[..4]
        .iter()
        .map(|&i| through_buffer(i))
        .collect::<Vec<_>>()
        != h_ids[..4]
    {
        return Err("uio_out[3:0] is not h[3:0]".into());
    }
    // start: the single NOT of the single OR4 over h[3:0].
    let mut low = h_ids[..4].to_vec();
    low.sort_unstable();
    let or4: Vec<u32> = top
        .cells
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            let mut i = c.ins.clone();
            i.sort_unstable();
            c.kind == CellKind::Or4 && i == low
        })
        .map(|(j, _)| c0 + j as u32)
        .collect();
    let [nstart] = or4[..] else {
        return Err(format!("{} OR4 cells read h[3:0], expected one", or4.len()));
    };
    let start: Vec<u32> = top
        .cells
        .iter()
        .enumerate()
        .filter(|(_, c)| c.kind == CellKind::Not && c.ins == [nstart])
        .map(|(j, _)| c0 + j as u32)
        .collect();
    let [start] = start[..] else {
        return Err(format!(
            "{} NOT cells read nstart, expected one",
            start.len()
        ));
    };
    // dload: the D pin of the grp flop (the flop on uio_out[4]).
    let grp = crate::cutnet::flop_index_of(top, uio[4]).ok_or("uio_out[4] is not a flop")?;
    let dload = top.flops[grp].d;
    let h_next: Vec<u32> = h_idx.iter().map(|&k| top.flops[k].d).collect();
    let free = h_ids
        .iter()
        .enumerate()
        .map(|(b, &id)| (id, free_port("vga_h", b)))
        .collect();
    cut(
        top,
        &CutSpec {
            top: "tt_um_ingot_g1_budget".into(),
            free_nets: free,
            outputs: vec![
                ("rom_addr".into(), uio[..4].to_vec()),
                ("start".into(), vec![start]),
                ("dload".into(), vec![dload]),
                ("h_next".into(), h_next),
            ],
            ..CutSpec::default()
        },
    )
    .map_err(|e| format!("budget cut: {e}"))
}

/// The next value of `h`, as plain integers: the brick's counter, total on 10 bits.
pub fn h_next_model(h: u64) -> u64 {
    if h < 799 {
        h + 1
    } else {
        0
    }
}

/// B1's last clause, on the 800 legal `h`: the low nibble advances by one, modulo 16.
pub fn b1_holds() -> bool {
    (0..800u64).all(|h| h_next_model(h) & 15 == ((h & 15) + 1) & 15)
}

/// B2: the ROM is 16 bytes and a group is 16 clocks, and an image longer than 16 is refused.
pub fn b2_holds() -> bool {
    ingotg1_netlist::SLOTS == 16
        && ingotg1_isa::ShaderImage::new(&[0u8; 16]).is_ok()
        && ingotg1_isa::ShaderImage::new(&[0u8; 17]).is_err()
}

/// The budget specification: inputs `vga_h0..vga_h9`, outputs `rom_addr start dload h_next`.
#[derive(Clone, Debug)]
pub struct BudgetSpec {
    h: Vec<usize>,
}

impl BudgetSpec {
    /// Resolve the ports of a budget cut.
    pub fn new(net: &FlatNetlist) -> Result<BudgetSpec, String> {
        Ok(BudgetSpec {
            h: (0..H_BITS)
                .map(|b| port_index(net, &free_port("vga_h", b)))
                .collect::<Result<_, _>>()?,
        })
    }
}

impl Spec for BudgetSpec {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let mut h = io.inputs[self.h[0]].clone();
        for &p in &self.h[1..] {
            h = d.concat(&io.inputs[p], &h);
        }
        let t = d.slice(&h, 3, 0);
        let zero4 = d.constant(4, 0);
        let fifteen = d.constant(4, 15);
        let start = d.eq(&t, &zero4);
        let dload = d.eq(&t, &fifteen);
        let limit = d.constant(H_BITS, 799);
        let below = d.ult(&h, &limit);
        let one = d.constant(H_BITS, 1);
        let inc = d.add(&h, &one);
        let zero = d.constant(H_BITS, 0);
        let next = d.mux(&below, &inc, &zero);
        SpecOut {
            outputs: vec![t, start, dload, next],
            next: None,
        }
    }
}

/// The native-integer form.
pub fn budget_native(spec: &BudgetSpec) -> impl Fn(&NativeIo) -> NativeOut + '_ {
    move |io| {
        let h = spec
            .h
            .iter()
            .enumerate()
            .fold(0u64, |a, (b, &p)| a | ((io.inputs[p] & 1) << b));
        NativeOut {
            outputs: vec![
                h & 15,
                u64::from(h & 15 == 0),
                u64::from(h & 15 == 15),
                h_next_model(h),
            ],
            next: 0,
        }
    }
}
