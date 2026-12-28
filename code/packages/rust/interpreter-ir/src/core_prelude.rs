//! # The core prelude: language-neutral I/O, written once in IIR
//!
//! LANG83 Amendment A3 and LANG108 §17 (rules CL01 to CL07).
//!
//! A front end writes `print_i64` or `input_str` as a *rich* form. No engine
//! is meant to know those names. Instead a shared lowering pass (in
//! `iir-builtin-lowering`) rewrites each into a `call` of one of the functions
//! here. Each function uses only core ops and the two host byte ops, so **the
//! function is the meaning of the name**: every engine that runs the same
//! instructions gets the same bytes, the same results and the same traps.
//!
//! ```text
//! front end            lowering                     engine sees
//! print_i64 v    ──▶   call __prelude_print_i64 v ──▶ div / mul / sub /
//!                      + the function itself          host_write_byte
//! ```
//!
//! The definitions live beside the operation registry, not inside the pass, so
//! that a verifier can compare a module's `__prelude_*` functions with the
//! shipped ones (LANG108 DE08).
//!
//! ## Reserved names
//!
//! Every function and global whose name starts with [`PRELUDE_PREFIX`] belongs
//! to this file. The pass refuses a module that already uses one, so user code
//! cannot overwrite the peeked byte.
//!
//! ## Input has one position
//!
//! `input_more` must look at the next byte without taking it. The host has no
//! "peek", so the prelude keeps at most one byte in the global [`PEEK`]:
//!
//! | `PEEK` | meaning                        |
//! |--------|--------------------------------|
//! | `0`    | nothing held (the start state) |
//! | `b+1`  | byte `b` has been peeked       |
//!
//! "Is a byte held?" is asked as `PEEK > 0`, never `PEEK != 0`. The two agree
//! here, since the global only holds `0..=256`. But a compiled tier does not
//! know a loaded global's kind (it could be a `bool`), and equality tells
//! kinds apart where ordering does not, so only the ordered test compiles.
//!
//! End of input needs no code of its own: the host op already keeps
//! returning `-1` once it has happened.

use crate::function::IIRFunction;
use crate::host_ops::{HOST_READ_BYTE, HOST_WRITE_BYTE};
use crate::instr::{IIRInstr, Operand};

/// The namespace reserved for the core prelude.
pub const PRELUDE_PREFIX: &str = "__prelude_";

/// `putchar v`: the low eight bits of `v`, as one byte.
pub const PUTCHAR: &str = "__prelude_putchar";
/// `write_i64 v`: the decimal text of `v`, no newline.
pub const WRITE_I64: &str = "__prelude_write_i64";
/// `print_i64 v`: the decimal text of `v`, then byte 10.
pub const PRINT_I64: &str = "__prelude_print_i64";
/// `print_str s`: the bytes of `s`, no newline.
pub const PRINT_STR: &str = "__prelude_print_str";
/// `getchar`: the next unconsumed byte, or `-1`.
pub const NEXT_BYTE: &str = "__prelude_next_byte";
/// `input_more`: `1` if an unconsumed byte exists, else `0`.
pub const INPUT_MORE: &str = "__prelude_input_more";
/// `input_i64`: one line, parsed as an `i64`.
pub const INPUT_I64: &str = "__prelude_input_i64";
/// `input_str`: one line, as a string.
pub const INPUT_STR: &str = "__prelude_input_str";

/// Builds one shipped function.
type Definition = fn() -> IIRFunction;

/// The one table of what this file ships: each name beside the builder of its
/// body. [`function`] looks names up here and [`ALL`] is read off it, so a
/// function cannot be answered without also being listed. A new prelude
/// function is one new row.
const SHIPPED: [(&str, Definition); 8] = [
    (PUTCHAR, putchar),
    (WRITE_I64, write_i64),
    (PRINT_I64, print_i64),
    (PRINT_STR, print_str),
    (NEXT_BYTE, next_byte),
    (INPUT_MORE, input_more),
    (INPUT_I64, input_i64),
    (INPUT_STR, input_str),
];

/// Every function this file ships: exactly the names [`function`] answers.
/// A table that must cover the whole prelude checks itself against this list,
/// so a new function cannot be left out of it unnoticed.
pub const ALL: [&str; SHIPPED.len()] = shipped_names();

/// The first column of [`SHIPPED`]. It runs at compile time, where iterators
/// are not available, hence the `while` loop.
const fn shipped_names() -> [&'static str; SHIPPED.len()] {
    let mut names = [""; SHIPPED.len()];
    let mut i = 0;
    while i < SHIPPED.len() {
        names[i] = SHIPPED[i].0;
        i += 1;
    }
    names
}

/// The rich I/O forms (LANG83 A3's `rich` tier). A frontend may write them;
/// the lowering layer turns each into a prelude call before an engine sees the
/// module, so **no engine implements any of these names**.
pub const RICH_IO_FORMS: [&str; 8] = [
    "putchar",
    "write_i64",
    "print_i64",
    "print_str",
    "getchar",
    "input_more",
    "input_i64",
    "input_str",
];

/// The global holding the peeked byte (see the module docs).
pub const PEEK: &str = "__prelude_peek";

/// The definition of the prelude function called `name`, or `None`.
///
/// ```
/// use interpreter_ir::core_prelude::{function, PRINT_I64};
/// assert_eq!(function(PRINT_I64).unwrap().params.len(), 1);
/// assert!(function("__prelude_nope").is_none());
/// ```
pub fn function(name: &str) -> Option<IIRFunction> {
    SHIPPED
        .iter()
        .find(|(shipped, _)| *shipped == name)
        .map(|(_, build)| build())
}

/// The prelude functions that `name` calls directly. A linker follows these so
/// that only reached functions are added (CL04).
pub fn callees(name: &str) -> &'static [&'static str] {
    match name {
        PRINT_I64 => &[WRITE_I64],
        INPUT_I64 | INPUT_STR => &[NEXT_BYTE],
        _ => &[],
    }
}

// ---------------------------------------------------------------------------
// A tiny assembler, so the functions below read like listings
// ---------------------------------------------------------------------------

/// Collects instructions for one function.
struct Asm(Vec<IIRInstr>);

fn var(name: &str) -> Operand {
    Operand::Var(name.into())
}

fn int(n: i64) -> Operand {
    Operand::Int(n)
}

impl Asm {
    fn new() -> Self {
        Asm(Vec::new())
    }

    /// `dest = op srcs : ty`
    fn def(&mut self, dest: &str, op: &str, srcs: Vec<Operand>, ty: &str) {
        self.0.push(IIRInstr::new(op, Some(dest.into()), srcs, ty));
    }

    /// An instruction with no result.
    fn act(&mut self, op: &str, srcs: Vec<Operand>) {
        self.0.push(IIRInstr::new(op, None, srcs, "void"));
    }

    fn konst(&mut self, dest: &str, n: i64) {
        self.def(dest, "const", vec![int(n)], "i64");
    }

    fn label(&mut self, name: &str) {
        self.act("label", vec![var(name)]);
    }

    fn jmp(&mut self, target: &str) {
        self.act("jmp", vec![var(target)]);
    }

    /// `if not (a OP b) goto target` — the only conditional this file needs.
    /// `tmp` receives the comparison.
    fn unless(&mut self, op: &str, a: &str, b: i64, tmp: &str, target: &str) {
        let k = format!("{tmp}_k");
        self.konst(&k, b);
        self.def(tmp, op, vec![var(a), var(&k)], "bool");
        self.act("jmp_if_false", vec![var(tmp), var(target)]);
    }

    fn ret(&mut self, name: &str, ty: &str) {
        self.0.push(IIRInstr::new("ret", None, vec![var(name)], ty));
    }

    fn ret_void(&mut self) {
        self.act("ret_void", vec![]);
    }

    fn trap(&mut self, kind: &str) {
        self.act("trap", vec![Operand::Str(kind.into())]);
    }

    fn write_const(&mut self, tmp: &str, byte: i64) {
        self.def(tmp, "const", vec![int(byte)], "u8");
        self.act(HOST_WRITE_BYTE, vec![var(tmp)]);
    }

    fn finish(self, name: &str, params: &[(&str, &str)], ret: &str) -> IIRFunction {
        let params = params.iter().map(|(n, t)| (n.to_string(), t.to_string())).collect();
        IIRFunction::new(name, params, ret, self.0)
    }
}

// ---------------------------------------------------------------------------
// Output
// ---------------------------------------------------------------------------

/// ```text
/// b = v and 255 ; write b
/// ```
fn putchar() -> IIRFunction {
    let mut a = Asm::new();
    a.konst("mask", 255);
    a.def("b", "and", vec![var("v"), var("mask")], "u8");
    a.act(HOST_WRITE_BYTE, vec![var("b")]);
    a.ret_void();
    a.finish(PUTCHAR, &[("v", "i64")], "void")
}

/// Decimal printing without a buffer.
///
/// The trap for a naive version is `MIN`, whose magnitude does not fit in an
/// `i64`. So we turn the number *negative* instead of positive (every positive
/// `i64` has a negation) and work with `n <= 0` from then on:
///
/// ```text
/// v = -305
///   write '-'                  n = -305
///   find d: the power of ten with -9 <= n/d <= 0     d = 100
///   q = n/d = -3    write '0' - q = '3'    n = n - q*d = -5     d = 10
///   q =  0          write '0'              n = -5               d = 1
///   q = -5          write '5'              n =  0               d = 0  stop
/// ```
///
/// `div` truncates toward zero, so each `q` is in `-9..=0`. The largest `d` is
/// 10^18, and `MIN / 10^18 = -9`, so nothing here can overflow.
fn write_i64() -> IIRFunction {
    let mut a = Asm::new();
    a.konst("zero", 0);
    a.konst("ten", 10);
    a.konst("ascii0", 48);
    a.unless("cmp_lt", "v", 0, "neg", "positive");
    a.write_const("minus", 45);
    a.def("n", "add", vec![var("v"), var("zero")], "i64");
    a.jmp("scale");
    a.label("positive");
    a.def("n", "sub", vec![var("zero"), var("v")], "i64");
    a.label("scale");
    a.konst("d", 1);
    a.label("grow");
    a.def("q", "div", vec![var("n"), var("d")], "i64");
    a.unless("cmp_lt", "q", -9, "big", "digit");
    a.def("d", "mul", vec![var("d"), var("ten")], "i64");
    a.jmp("grow");
    a.label("digit");
    a.def("q", "div", vec![var("n"), var("d")], "i64");
    a.def("c", "sub", vec![var("ascii0"), var("q")], "u8");
    a.act(HOST_WRITE_BYTE, vec![var("c")]);
    a.def("p", "mul", vec![var("q"), var("d")], "i64");
    a.def("n", "sub", vec![var("n"), var("p")], "i64");
    a.def("d", "div", vec![var("d"), var("ten")], "i64");
    a.unless("cmp_gt", "d", 0, "more", "done");
    a.jmp("digit");
    a.label("done");
    a.ret_void();
    a.finish(WRITE_I64, &[("v", "i64")], "void")
}

fn print_i64() -> IIRFunction {
    let mut a = Asm::new();
    a.act("call", vec![var(WRITE_I64), var("v")]);
    a.write_const("nl", 10);
    a.ret_void();
    a.finish(PRINT_I64, &[("v", "i64")], "void")
}

/// Each byte of `s`, in order. A string is bytes (LANG83 PR5b), so there is no
/// decoding to do.
fn print_str() -> IIRFunction {
    let mut a = Asm::new();
    a.def("len", "str_len", vec![var("s")], "i64");
    a.konst("i", 0);
    a.konst("one", 1);
    a.label("loop");
    a.def("more", "cmp_lt", vec![var("i"), var("len")], "bool");
    a.act("jmp_if_false", vec![var("more"), var("done")]);
    a.def("b", "str_index", vec![var("s"), var("i")], "i64");
    a.act(HOST_WRITE_BYTE, vec![var("b")]);
    a.def("i", "add", vec![var("i"), var("one")], "i64");
    a.jmp("loop");
    a.label("done");
    a.ret_void();
    a.finish(PRINT_STR, &[("s", "str")], "void")
}

// ---------------------------------------------------------------------------
// Input
// ---------------------------------------------------------------------------

/// Take the held byte if there is one, else read a fresh one.
fn next_byte() -> IIRFunction {
    let mut a = Asm::new();
    a.def("p", "global_load", vec![Operand::Str(PEEK.into())], "i64");
    a.unless("cmp_gt", "p", 0, "held", "read");
    a.konst("zero", 0);
    a.act("global_store", vec![Operand::Str(PEEK.into()), var("zero")]);
    a.konst("one", 1);
    a.def("c", "sub", vec![var("p"), var("one")], "i64");
    a.ret("c", "i64");
    a.label("read");
    a.def("r", HOST_READ_BYTE, vec![], "i64");
    a.ret("r", "i64");
    a.finish(NEXT_BYTE, &[], "i64")
}

/// Peek: read a byte if none is held, and keep it.
fn input_more() -> IIRFunction {
    let mut a = Asm::new();
    a.def("p", "global_load", vec![Operand::Str(PEEK.into())], "i64");
    a.konst("yes", 1);
    a.konst("no", 0);
    a.unless("cmp_le", "p", 0, "empty", "have");
    a.def("c", HOST_READ_BYTE, vec![], "i64");
    a.unless("cmp_ge", "c", 0, "byte", "end");
    a.def("h", "add", vec![var("c"), var("yes")], "i64");
    a.act("global_store", vec![Operand::Str(PEEK.into()), var("h")]);
    a.label("have");
    a.ret("yes", "i64");
    a.label("end");
    a.ret("no", "i64");
    a.finish(INPUT_MORE, &[], "i64")
}

/// One line, parsed strictly (LANG83 A3):
///
/// ```text
///   [ \t]*  [+-]?  [0-9]+  [ \t]*  \r?  ( \n | end of input )
/// ```
///
/// The value is collected as a **non-positive** number so that `i64::MIN` fits.
/// Before each `acc*10 - d` we ask whether the result would leave the range:
///
/// | sign | smallest allowed result | last digit allowed at `acc == -922337203685477580` |
/// |------|-------------------------|----------------------------------------------------|
/// | `-`  | `MIN`                   | 8                                                  |
/// | `+`  | `-MAX`                  | 7                                                  |
///
/// A value that leaves the range traps `Trap.Overflow` at once, before the
/// rest of the line is read. Anything else that does not match traps
/// `Trap.ConvRange`, including end of input with no bytes.
fn input_i64() -> IIRFunction {
    // The most negative `acc` that can still take one more digit.
    const EDGE: i64 = i64::MIN / 10;

    let mut a = Asm::new();
    let next = |a: &mut Asm| a.def("c", "call", vec![var(NEXT_BYTE)], "i64");
    a.konst("zero", 0);
    a.konst("ten", 10);
    a.konst("ascii0", 48);
    a.konst("acc", 0);
    a.konst("digits", 0);
    a.konst("one", 1);
    a.konst("limit", 7); // last digit allowed at the edge; 8 if negative
    a.konst("negative", 0);

    a.label("lead");
    next(&mut a);
    a.unless("cmp_ne", "c", 32, "t", "lead");
    a.unless("cmp_ne", "c", 9, "t", "lead");
    a.unless("cmp_eq", "c", 45, "t", "not_minus");
    a.konst("negative", 1);
    a.konst("limit", 8);
    next(&mut a);
    a.jmp("digit");
    a.label("not_minus");
    a.unless("cmp_eq", "c", 43, "t", "digit");
    next(&mut a);

    a.label("digit");
    a.unless("cmp_ge", "c", 48, "t", "tail");
    a.unless("cmp_le", "c", 57, "t", "tail");
    a.def("d", "sub", vec![var("c"), var("ascii0")], "i64");
    a.konst("digits", 1);
    // Range check: acc < EDGE, or acc == EDGE and d > limit.
    a.unless("cmp_ge", "acc", EDGE, "t", "overflow");
    a.unless("cmp_eq", "acc", EDGE, "t", "fits");
    a.def("t", "cmp_gt", vec![var("d"), var("limit")], "bool");
    a.act("jmp_if_false", vec![var("t"), var("fits")]);
    a.jmp("overflow");
    a.label("fits");
    a.def("m", "mul", vec![var("acc"), var("ten")], "i64");
    a.def("acc", "sub", vec![var("m"), var("d")], "i64");
    next(&mut a);
    a.jmp("digit");

    // After the digits: blanks, one CR, then the end of the line.
    a.label("tail");
    a.unless("cmp_ne", "c", 32, "t", "blank");
    a.unless("cmp_ne", "c", 9, "t", "blank");
    a.unless("cmp_eq", "c", 13, "t", "end");
    next(&mut a);
    a.jmp("end");
    a.label("blank");
    next(&mut a);
    a.jmp("tail");

    a.label("end");
    a.unless("cmp_ne", "c", 10, "t", "accept");
    a.unless("cmp_ne", "c", -1, "t", "accept");
    a.jmp("bad");

    a.label("accept");
    a.unless("cmp_ne", "digits", 0, "t", "bad");
    a.unless("cmp_eq", "negative", 1, "t", "flip");
    a.ret("acc", "i64");
    a.label("flip");
    a.def("v", "sub", vec![var("zero"), var("acc")], "i64");
    a.ret("v", "i64");

    a.label("overflow");
    a.trap(crate::exception_kind::TRAP_OVERFLOW);
    a.label("bad");
    a.trap(crate::exception_kind::TRAP_CONV_RANGE);
    a.finish(INPUT_I64, &[], "i64")
}

/// One line as a string: every byte up to byte 10 (consumed, not included) or
/// end of input. CR and NUL are data.
///
/// The registry's planned `str_from_bytes` op would build this in one step. It
/// does not exist yet, so the string is grown with `str_concat`, one byte at a
/// time, cutting each byte out of a 256-byte table: byte `b` is
/// `table[b .. b+1]`. That is quadratic in the line length. The meaning is the
/// same, including the trap: `str_concat` raises `Trap.Overflow` at the first
/// byte past the module's string ceiling.
fn input_str() -> IIRFunction {
    let mut a = Asm::new();
    let table: Vec<u8> = (0..=255).collect();
    a.def("table", "str_const", vec![Operand::Bytes(table)], "str");
    a.def("acc", "str_const", vec![Operand::Str(String::new())], "str");
    a.konst("one", 1);
    a.label("loop");
    a.def("c", "call", vec![var(NEXT_BYTE)], "i64");
    a.unless("cmp_ge", "c", 0, "t", "done");
    a.unless("cmp_ne", "c", 10, "t", "done");
    a.def("e", "add", vec![var("c"), var("one")], "i64");
    a.def("piece", "str_slice", vec![var("table"), var("c"), var("e")], "str");
    a.def("acc", "str_concat", vec![var("acc"), var("piece")], "str");
    a.jmp("loop");
    a.label("done");
    a.ret("acc", "str");
    a.finish(INPUT_STR, &[], "str")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// A row of [`SHIPPED`] pairs a name with a builder by hand, so check that
    /// each name builds the function of that name.
    #[test]
    fn every_listed_name_builds_the_function_of_that_name() {
        for name in ALL {
            assert_eq!(function(name).map(|f| f.name), Some(name.to_string()));
        }
    }

    #[test]
    fn no_name_is_listed_twice() {
        let distinct: BTreeSet<&str> = ALL.into_iter().collect();
        assert_eq!(distinct.len(), ALL.len());
    }

    #[test]
    fn an_unlisted_name_is_not_answered() {
        assert!(function("__prelude_nope").is_none());
    }
}
