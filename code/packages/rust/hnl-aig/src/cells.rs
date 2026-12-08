//! # The cell table (VER18 section 3.3), as code
//!
//! Every combinational cell becomes edges of the AIG using only `and`, `or`,
//! `xor`, `mux` and negation. This file *is* the table of spec 3.3; the
//! conformance test (`tests/cell_conformance.rs`) checks it row by row
//! against an independent truth table.
//!
//! ```text
//!   cell        pins     AIG edge for Y                    in this file
//!   ----------  -------  --------------------------------  -----------------
//!   BUF         A        A                                 a
//!   NOT         A        !A                                !a
//!   AND2/3/4    A B..    and(and(A,B),C)...                and_n
//!   OR2/3/4     A B..    or(or(A,B),C)...                  or_n
//!   NAND2/3/4            !and(...)                         !and_n
//!   NOR2/3/4             !or(...)                          !or_n
//!   XOR2/XOR3   A B [C]  xor(xor(A,B),C)                   xor_n
//!   XNOR2/XNOR3          !xor(xor(A,B),C)                  !xor_n
//!   MUX2        A B S    mux(S, B, A)    Y = S ? B : A     aig.mux(c, b, a)
//! ```
//!
//! ## The one transposition to watch
//!
//! `Aig::mux(s, t, e)` takes the *then* edge first. HNLF's `MUX2` pins are
//! `A B S` and `Y = S ? B : A`, so *then* is `B`, *else* is `A`, and the call
//! is `mux(S, B, A)`: pin 2 first, then pin 1, then pin 0. The test pins this
//! with the single row `(A=0, B=1, S=0) -> 0`, `(A=0, B=1, S=1) -> 1`.
//!
//! ## Folding order is fixed
//!
//! A multi-input gate is folded **left to right**. Any order is logically
//! equal, but the AIG's node numbering, and so the CNF and its digest in a
//! receipt, depends on it (spec 3.7), so the order is part of the contract.
//!
//! ## Closed world
//!
//! The `match` below names every [`CellKind`] and has no wildcard arm. A new
//! kind added to `hnl-flat` is a compile error here, not a runtime guess
//! (see `error.rs`, "Unknown cell kinds").

use bit_blaster::aig::{Aig, Edge};
use hnl_flat::CellKind;

/// `ins[0] & ins[1] & ...`, folded left to right. `ins` is never empty.
fn and_n(aig: &mut Aig, ins: &[Edge]) -> Edge {
    ins[1..].iter().fold(ins[0], |acc, &e| aig.and(acc, e))
}

/// `ins[0] | ins[1] | ...`, folded left to right.
fn or_n(aig: &mut Aig, ins: &[Edge]) -> Edge {
    ins[1..].iter().fold(ins[0], |acc, &e| aig.or(acc, e))
}

/// `ins[0] ^ ins[1] ^ ...`, folded left to right.
fn xor_n(aig: &mut Aig, ins: &[Edge]) -> Edge {
    ins[1..].iter().fold(ins[0], |acc, &e| aig.xor(acc, e))
}

/// The output edge of one cell of kind `kind` reading `ins` (pins `A B C D`
/// in order; only the first `kind.arity()` entries are read, so the caller
/// pads with anything and cannot get an arity wrong).
///
/// At most 9 calls of `Aig::and` per cell (`XOR3` and `XNOR3`: two XORs of
/// three ANDs each, and the 4-input AND/OR fold: three; `MUX2`: three).
pub(crate) fn lower(aig: &mut Aig, kind: CellKind, ins: &[Edge; 4]) -> Edge {
    let used = &ins[..kind.arity()];
    match kind {
        CellKind::Buf => ins[0],
        CellKind::Not => !ins[0],
        CellKind::And2 | CellKind::And3 | CellKind::And4 => and_n(aig, used),
        CellKind::Or2 | CellKind::Or3 | CellKind::Or4 => or_n(aig, used),
        CellKind::Nand2 | CellKind::Nand3 | CellKind::Nand4 => !and_n(aig, used),
        CellKind::Nor2 | CellKind::Nor3 | CellKind::Nor4 => !or_n(aig, used),
        CellKind::Xor2 | CellKind::Xor3 => xor_n(aig, used),
        CellKind::Xnor2 | CellKind::Xnor3 => !xor_n(aig, used),
        // Pins A B S; Y = S ? B : A; `Aig::mux` takes (select, then, else).
        CellKind::Mux2 => aig.mux(ins[2], ins[1], ins[0]),
    }
}

/// The flop's asynchronous rule, `!R & (S | x)`, with an absent pin read as
/// constant 0 (`DFF` has neither, `DFF_R` only `R`, `DFF_S` only `S`).
///
/// ```text
///   kind     result            used for q_eff (x = Q)      used for d (x = D)
///   DFF      x                 Q                           D
///   DFF_R    !R & x            !R & Q                      !R & D
///   DFF_S    S | x             S | Q                       S | D
///   DFF_RS   !R & (S | x)      !R & (S | Q)                !R & (S | D)
/// ```
///
/// The same function serves both, which is the point: "while R is asserted
/// the flop reads 0 *and* loads 0" is one rule, written once.
pub(crate) fn controlled(aig: &mut Aig, r: Option<Edge>, s: Option<Edge>, x: Edge) -> Edge {
    let held = match s {
        Some(s) => aig.or(s, x),
        None => x,
    };
    match r {
        Some(r) => aig.and(!r, held),
        None => held,
    }
}
