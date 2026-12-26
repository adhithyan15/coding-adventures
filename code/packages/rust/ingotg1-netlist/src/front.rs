//! # `ig1_front`: the `ir` capture, the `done` flop and the decoder (slice G1-05)
//!
//! The chip registers the instruction byte (spec section 3.3, id
//! `gate.memory.external-rom-registered-1clk`): every rising edge samples `rom_data` into the
//! instruction register `ir` and the lanes execute `ir` on the *next* clock. So the external
//! ROM has a whole clock period to answer.
//!
//! ```text
//!                    +-------------------------------------------------------+
//!   rom_data[7:0] -->| ir: 8 x DFF_R (reset 0x00 = MOV r0,r0, a no-op)       |--> ir[7:0]
//!                    |        |                                              |
//!   start ---------->| done_gate: done_eff = done AND NOT start;  go = NOT   |--> go, done_eff
//!                    |        |                       |                      |
//!                    |        +-------> ig1_decoder <-+  (byte = ir)         |--> lines
//!                    |  done: 1 x DFF_R (reset 0)  <-- done_eff OR end       |--> done
//!                    +-------------------------------------------------------+
//! ```
//!
//! The decoder looks at `ir`, so `end` is the `END` instruction **being executed**, and the
//! `done` flop it sets freezes the *following* clocks (the lanes' next byte is already in
//! `ir`). That is the model's `done_step(done, t, byte)` with `byte = ir`.
//!
//! State: 9 flip-flops (8 + 1), all `DFF_R` (asynchronous active-high reset to 0, the Ingot-4
//! convention, spec section 3.5). Reset `ir = 0x00` means slot 0 of the very first group
//! executes a no-op, once.

use hnl_builder::{Bus, NetlistBuilder, Sig};

use crate::decoder::{decode, Decoded, DECODER_SINGLE_PORTS};
use crate::mask::{done_gate, done_next};

/// What [`front`] produces.
#[derive(Clone, Debug)]
pub struct Front {
    /// The instruction register: the byte being executed this clock.
    pub ir: Bus,
    /// The `done` flop.
    pub done: Sig,
    /// `done AND NOT start`.
    pub done_eff: Sig,
    /// `NOT done_eff`.
    pub go: Sig,
    /// The decoded control lines for `ir`.
    pub dec: Decoded,
}

/// Inline front end. `rom_data` must be 8 bits.
pub fn front(b: &mut NetlistBuilder, rom_data: &Bus, start: Sig, clk: Sig, rst: Sig) -> Front {
    let ph = b.placeholder();
    if !b.check_eq("ig1 front rom_data", 8, rom_data.len()) {
        return Front {
            ir: Vec::new(),
            done: ph,
            done_eff: ph,
            go: ph,
            dec: Decoded::failed_for(b),
        };
    }
    let ir = b.wires("ir", 8);
    b.dff_r_bus_into(rom_data, clk, rst, &ir);
    let done = b.wire("done");
    let g = done_gate(b, done, start, None);
    let dec = decode(b, &ir, g.go);
    let next = done_next(b, &g, dec.end, None);
    b.dff_r_into(next, clk, rst, done);
    Front {
        ir,
        done,
        done_eff: g.done_eff,
        go: g.go,
        dec,
    }
}

/// Defines module `ig1_front`: inputs `rom_data[8]`, `start`, `clk`, `rst`; outputs `ir[8]`,
/// `done`, `done_eff`, `go`, `rd[2]` and the 1-bit lines of
/// [`DECODER_SINGLE_PORTS`]. Returns its name.
pub fn front_module(b: &mut NetlistBuilder) -> String {
    let name = "ig1_front".to_string();
    b.define_once(&name, |b| {
        b.define_module(&name, |m| {
            let rom = m.input("rom_data", 8);
            let start = m.input_bit("start");
            let clk = m.input_bit("clk");
            let rst = m.input_bit("rst");
            let f = front(m, &rom, start, clk, rst);
            m.output_bus("ir", &f.ir);
            m.output_sig("done", f.done);
            m.output_sig("done_eff", f.done_eff);
            m.output_sig("go", f.go);
            m.output_bus("rd", &f.dec.rd);
            for (port, sig) in DECODER_SINGLE_PORTS.iter().zip(f.dec.singles()) {
                m.output_sig(port, sig);
            }
        });
    });
    name
}
