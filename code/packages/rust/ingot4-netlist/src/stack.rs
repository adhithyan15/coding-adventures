//! The return-address stack: 3 entries of `W` bits, silently wrapping.
//!
//! ```text
//!   push, pop, din[W] ─► ring of 3 registers + a pointer that counts mod 3
//!                              │
//!                              └─► top[W]  (combinational: the entry at the pointer)
//! ```
//!
//! * `JMS`: `push` with `din` = the address of the next instruction.
//! * `BBL`: `top` is the return address (the PC loads it) and `pop` retires it.
//! * No overflow or underflow detection (PF46 section 5): a **fourth nested
//!   call overwrites the oldest return address**, and popping an empty stack
//!   just wraps the pointer.  The oracle does exactly the same.
//! * Push beats pop if both are asserted (the decoder never does that).
//! * Reset clears the three entries and the pointer.
//!
//! ## How it differs internally from PF46's wording
//!
//! PF46 writes "push: write slot `ptr`, then `ptr <- ptr + 1`; pop: `ptr <-
//! ptr - 1`, then read slot `ptr`".  The kit's stack keeps the pointer **on the
//! top entry** instead (push: `ptr <- ptr + 1`, then write that slot; pop: `ptr
//! <- ptr - 1`).  Slot `k` of the kit equals slot `k - 1` of PF46 and the
//! oracle; the *observable* behaviour (the value `BBL` pops, including after
//! wrap-around and on an empty stack) is identical, which the 10 000-cycle
//! random test checks against `intel4004-gatelevel`.

use hnl_builder::datapath::{stack, stack_module, StackCfg, StackOut};
use hnl_builder::{Bus, NetlistBuilder, Sig};

use crate::one;
use crate::pc::check_addr_width;

/// The 4004's call-stack depth.
pub const STACK_DEPTH: usize = 3;

/// Deepest stack [`return_stack_n`] will build.
pub const MAX_STACK_DEPTH: usize = 16;

fn empty() -> StackOut {
    StackOut {
        top: Vec::new(),
        ptr: Vec::new(),
    }
}

/// Inline 3-deep return stack of `data_in.len()` bits.
pub fn return_stack(
    b: &mut NetlistBuilder,
    push: Sig,
    pop: Sig,
    data_in: &Bus,
    clk: Sig,
    rst: Sig,
) -> StackOut {
    return_stack_n(b, STACK_DEPTH, push, pop, data_in, clk, rst)
}

/// Like [`return_stack`] with an explicit depth `1..=`[`MAX_STACK_DEPTH`].
pub fn return_stack_n(
    b: &mut NetlistBuilder,
    depth: usize,
    push: Sig,
    pop: Sig,
    data_in: &Bus,
    clk: Sig,
    rst: Sig,
) -> StackOut {
    if !check_depth(b, depth) || !check_addr_width(b, "return stack width", data_in.len()) {
        return empty();
    }
    let cfg = StackCfg {
        depth,
        width: data_in.len(),
    };
    stack(b, cfg, push, pop, data_in, clk, rst)
}

fn check_depth(b: &mut NetlistBuilder, depth: usize) -> bool {
    use hnl_builder::BuildError;
    if !b.is_ok() {
        return false;
    }
    if depth == 0 {
        b.fail(BuildError::ZeroWidth("return stack depth".to_string()));
    } else if depth > MAX_STACK_DEPTH {
        b.fail(BuildError::WidthTooLarge {
            what: "return stack depth".to_string(),
            width: depth,
            max: MAX_STACK_DEPTH,
        });
    }
    b.is_ok()
}

/// Defines module `stack_d3_w{w}` (ports `push`, `pop`, `din[w]`, `clk`,
/// `rst`; outputs `top[w]`, `ptr[2]`) and returns its name.
pub fn return_stack_module(b: &mut NetlistBuilder, w: usize) -> String {
    if !check_addr_width(b, "return stack width", w) {
        return String::new();
    }
    stack_module(
        b,
        StackCfg {
            depth: STACK_DEPTH,
            width: w,
        },
    )
}

/// Instance form of [`return_stack`].
pub fn return_stack_inst(
    b: &mut NetlistBuilder,
    inst: &str,
    push: Sig,
    pop: Sig,
    data_in: &Bus,
    clk: Sig,
    rst: Sig,
) -> StackOut {
    let m = return_stack_module(b, data_in.len());
    if m.is_empty() {
        return empty();
    }
    let o = b.instance(
        inst,
        &m,
        &[
            ("push", &one(push)),
            ("pop", &one(pop)),
            ("din", data_in),
            ("clk", &one(clk)),
            ("rst", &one(rst)),
        ],
    );
    StackOut {
        top: b.out_bus(&o, "top"),
        ptr: b.out_bus(&o, "ptr"),
    }
}
