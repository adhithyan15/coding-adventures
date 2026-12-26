//! The declared external functions (LANG110 SM25): every library or runtime
//! function a module may call, with its exact signature.
//!
//! A `declare` of anything else is `Unmodelled` at load, and so is one of
//! these with another signature (rejected, since the real link would be
//! wrong). There is no default and no no-op for an unknown name (SM27).
//!
//! # What each row models
//!
//! | Source | Rows | Pinned by |
//! |--------|------|-----------|
//! | `twig-aot/runtime/twig_runtime.c` | `__twig_input_*`, `__twig_str_*`, `__twig_alloc_*` | `lang-aot`'s `tests/llvm_ir_machine_shim_pins.rs` |
//! | `twig-aot/runtime/dynval_runtime.c` | `__dyn_*` | the same file |
//! | `gc-core-capi` | `__twig_gc_*` | behaviour only: allocation never collects here (SM30) |
//! | the harness print runtime | `__print_i64` (`"%lld\n"`), `__print_str` (`fwrite`) | `lang-aot`'s `PRINT_RUNTIME_C` |
//! | the C library | `printf` (only `"%lld"`), `fflush(NULL)`, `write(2, …)`, `abort`, `putchar`, `getchar` | C17 |
//! | LLVM intrinsics | `llvm.trap`, `llvm.sqrt/floor/trunc.f64`, `llvm.s*.with.overflow.i64` | LangRef |
//!
//! `llvm.sin/cos/log/exp.f64`, `atan`, `tan` and `pow` are **not** rows: their
//! last bit comes from the C library, and a shim that used the host's would
//! not be a claim about the target's. `__twig_gc_live_bytes`,
//! `__twig_gc_collect_minor_precise` and `__twig_gc_kind_of` are not rows
//! either: they observe a collector this machine does not have.

use crate::types::{Ty, TyId, Types};

/// What a shim does; the interpreter matches on it exhaustively.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shim {
    PrintI64,
    PrintStr,
    Printf,
    Fflush,
    Write,
    Abort,
    Trap,
    Putchar,
    Getchar,
    InputMore,
    InputI64,
    InputStr,
    StrIndex,
    StrSlice,
    StrConcat,
    StrEq,
    StrCmp,
    AllocBytes,
    AllocRefArrayBytes,
    GcAlloc,
    GcAllocPair,
    GcWriteBarrier,
    GcSetAutoMinor,
    BoxInt,
    UnboxInt,
    Nil,
    Tag,
    IsNil,
    IsPair,
    PairNew,
    PairFirst,
    PairRest,
    Sqrt,
    Floor,
    Truncate,
    SAddOverflow,
    SSubOverflow,
    SMulOverflow,
}

/// One row: the name, the signature in a one-letter code, and the behaviour.
///
/// `signature` is `ret(params)`: `v` void, `l` i64, `i` i32, `d` double, `p`
/// ptr, `o` `{ i64, i1 }`, `.` variadic, and a trailing `!` for `noreturn`.
pub struct Row {
    pub name: &'static str,
    pub signature: &'static str,
    pub shim: Shim,
}

const fn row(name: &'static str, signature: &'static str, shim: Shim) -> Row {
    Row { name, signature, shim }
}

/// The table.
pub const SHIMS: &[Row] = &[
    row("__print_i64", "v(l)", Shim::PrintI64),
    row("__print_str", "v(pl)", Shim::PrintStr),
    row("printf", "i(p.)", Shim::Printf),
    row("fflush", "i(p)", Shim::Fflush),
    row("write", "l(ipl)", Shim::Write),
    row("abort", "v()!", Shim::Abort),
    row("llvm.trap", "v()", Shim::Trap),
    row("putchar", "i(i)", Shim::Putchar),
    row("getchar", "i()", Shim::Getchar),
    row("__twig_input_more", "l()", Shim::InputMore),
    row("__twig_input_i64", "l()", Shim::InputI64),
    row("__twig_input_str", "l()", Shim::InputStr),
    row("__twig_str_index", "l(ll)", Shim::StrIndex),
    row("__twig_str_slice", "l(lll)", Shim::StrSlice),
    row("__twig_str_concat", "l(lll)", Shim::StrConcat),
    row("__twig_str_eq", "l(ll)", Shim::StrEq),
    row("__twig_str_cmp", "l(ll)", Shim::StrCmp),
    row("__twig_alloc_bytes", "l(l)", Shim::AllocBytes),
    row("__twig_alloc_ref_array_bytes", "l(l)", Shim::AllocRefArrayBytes),
    row("__twig_gc_alloc", "l(l)", Shim::GcAlloc),
    row("__twig_gc_alloc_pair", "l()", Shim::GcAllocPair),
    row("__twig_gc_write_barrier", "v(ll)", Shim::GcWriteBarrier),
    row("__twig_gc_set_auto_minor", "v(l)", Shim::GcSetAutoMinor),
    row("__dyn_box_int", "l(l)", Shim::BoxInt),
    row("__dyn_unbox_int", "l(l)", Shim::UnboxInt),
    row("__dyn_nil", "l()", Shim::Nil),
    row("__dyn_tag", "l(l)", Shim::Tag),
    row("__dyn_is_nil", "l(l)", Shim::IsNil),
    row("__dyn_is_pair", "l(l)", Shim::IsPair),
    row("__dyn_pair_new", "l(ll)", Shim::PairNew),
    row("__dyn_pair_first", "l(l)", Shim::PairFirst),
    row("__dyn_pair_rest", "l(l)", Shim::PairRest),
    row("llvm.sqrt.f64", "d(d)", Shim::Sqrt),
    row("llvm.floor.f64", "d(d)", Shim::Floor),
    row("llvm.trunc.f64", "d(d)", Shim::Truncate),
    row("llvm.sadd.with.overflow.i64", "o(ll)", Shim::SAddOverflow),
    row("llvm.ssub.with.overflow.i64", "o(ll)", Shim::SSubOverflow),
    row("llvm.smul.with.overflow.i64", "o(ll)", Shim::SMulOverflow),
];

/// The signature code of a declaration, to compare with a row's.
pub fn signature_of(types: &Types, ret: TyId, params: &[TyId], variadic: bool, noreturn: bool) -> String {
    let letter = |id: TyId| match types.get(id) {
        Ty::Void => 'v',
        Ty::Int(64) => 'l',
        Ty::Int(32) => 'i',
        Ty::Double => 'd',
        Ty::Ptr => 'p',
        Ty::Struct(m) if m.len() == 2 && types.int_bits(m[0]) == Some(64) && types.int_bits(m[1]) == Some(1) => 'o',
        _ => '?',
    };
    let mut s = String::from(letter(ret));
    s.push('(');
    s.extend(params.iter().map(|p| letter(*p)));
    if variadic {
        s.push('.');
    }
    s.push(')');
    if noreturn {
        s.push('!');
    }
    s
}
