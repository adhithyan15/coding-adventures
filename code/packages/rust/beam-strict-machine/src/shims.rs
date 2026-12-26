//! The library functions our artifacts call (LANG110 SM25).
//!
//! Each row is a claim about a real OTP function: how the back end calls it
//! (`gc_bif` or `call_ext`) and whether this machine models it. An import that
//! is not in the table is `Unmodelled` at load. A row that is declared but not
//! modelled is `Unmodelled` at load **when an instruction calls it**: the back
//! end puts many unused imports in every module, so the import row alone says
//! nothing.
//!
//! ## Semantics, in words
//!
//! * Arithmetic (`+ - * div rem`, bit operations, shifts) is on integers of any
//!   size in Erlang. We hold 128 bits and stop with `Unmodelled` beyond that,
//!   never wrap. The back end's checked `i64` ops need at most 127.
//! * `+ - *` on a float give a float; `/` always does. A result that is not
//!   finite, and a division by zero, are `badarith`. `rem` takes the sign of
//!   the dividend, `div` rounds toward zero.
//! * `io:put_chars/1` writes a flat byte list. The device is **latin1**, what
//!   `erl -noshell` uses under `LANG=C`: a byte goes out and comes in
//!   unchanged. A code point above 255 is `Unmodelled`.
//! * `io:get_line/1` returns the bytes up to and including `\n`, or `eof`.
//!   `io:get_chars/2` (count 1) returns a one-byte list, or `eof`.
//! * `io:format/2` knows the two format strings we emit: `~w` and `~w~n`, with
//!   one integer.
//! * `erlang:display/1` writes an integer and `\n`.
//! * `erlang:error/1` raises; it never returns.
//! * `string:trim/3` drops one given character from one end; `string:split/2`
//!   splits at the first one-character separator; `string:to_integer/1` reads
//!   an optional sign and digits and returns `{Int, Rest}` or
//!   `{error, no_integer}`. A carriage return as the character of `trim` or
//!   `split` is `Unmodelled`: OTP works on grapheme clusters, and CR LF is
//!   one (the only one a latin1 string can hold).
//! * `lists:sublist/3` walks as OTP's does, lazily: from `Start >= 2`, an
//!   empty list gives `[]` whatever `Len` is; from `Start = 1`, `Len >= 0`
//!   elements are taken, stopping at `[]`; anything else, including an
//!   improper tail it has to look at, is `function_clause`. `lists:nth/2` is
//!   strict.
//! * `atomics` cells are signed 64-bit and start at zero; indices start at 1.
//!   `ets` here is one `set` table keyed by integer.
//!
//! The float functions are declared and **not** modelled: `float_to_list`
//! needs Erlang's shortest round-trip digits, and `math:pow/sin/...` take
//! their last bit from the C library. Only `math:sqrt` is exact by IEEE 754.

/// The platform release whose library behaviour the rows below state (LANG110
/// SM26a). CI installs this release; the shim differential refuses to compare
/// against any other, so a toolchain bump forces a review of the table.
pub const PLATFORM_RELEASE: &str = "27";

/// SHA-256 of the reviewed rows and the notes above (`tests/shim_digest.rs`
/// says how the text is built).
pub const SHIM_TABLE_SHA256: &str = "2d2f096b17c96befaf276ff33dd02c98a72e5fa92502475c379e29824732e8c1";

/// How the back end calls a function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Use {
    /// `gc_bif1` or `gc_bif2`.
    Bif,
    /// `call_ext`.
    Ext,
}

/// One declared library function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShimRow {
    pub module: &'static str,
    pub name: &'static str,
    pub arity: u32,
    pub used_as: Use,
    pub modelled: bool,
}

macro_rules! shims {
    ($($id:ident = $m:literal $f:literal $a:literal $u:ident $modelled:literal,)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub(crate) enum Shim { $($id),* }

        /// The committed shim table.
        pub const SHIMS: &[ShimRow] = &[
            $(ShimRow { module: $m, name: $f, arity: $a, used_as: Use::$u, modelled: $modelled }),*
        ];

        const IDS: &[Shim] = &[$(Shim::$id),*];
    };
}

shims! {
    Add = "erlang" "+" 2 Bif true,
    Sub = "erlang" "-" 2 Bif true,
    Mul = "erlang" "*" 2 Bif true,
    Div = "erlang" "div" 2 Bif true,
    FDiv = "erlang" "/" 2 Bif true,
    Rem = "erlang" "rem" 2 Bif true,
    Neg = "erlang" "-" 1 Bif true,
    Band = "erlang" "band" 2 Bif true,
    Bor = "erlang" "bor" 2 Bif true,
    Bxor = "erlang" "bxor" 2 Bif true,
    Bnot = "erlang" "bnot" 1 Bif true,
    Bsl = "erlang" "bsl" 2 Bif true,
    Bsr = "erlang" "bsr" 2 Bif true,
    Float = "erlang" "float" 1 Bif true,
    Trunc = "erlang" "trunc" 1 Bif true,
    Floor = "erlang" "floor" 1 Bif true,
    Length = "erlang" "length" 1 Bif true,
    Hd = "erlang" "hd" 1 Bif true,
    Get = "erlang" "get" 1 Bif true,
    Display = "erlang" "display" 1 Bif true,
    Put = "erlang" "put" 2 Ext true,
    Error = "erlang" "error" 1 Ext true,
    Append = "erlang" "++" 2 Ext true,
    Apply = "erlang" "apply" 3 Ext true,
    ListToTuple = "erlang" "list_to_tuple" 1 Ext true,
    ListToInteger = "erlang" "list_to_integer" 1 Ext true,
    FloatToList = "erlang" "float_to_list" 2 Ext false,
    PutChars = "io" "put_chars" 1 Ext true,
    Format = "io" "format" 2 Ext true,
    GetLine = "io" "get_line" 1 Ext true,
    GetChars = "io" "get_chars" 2 Ext true,
    ToInteger = "string" "to_integer" 1 Ext true,
    Trim = "string" "trim" 3 Ext true,
    Split = "string" "split" 2 Ext true,
    Sqrt = "math" "sqrt" 1 Ext true,
    Pow = "math" "pow" 2 Ext false,
    Sin = "math" "sin" 1 Ext false,
    Cos = "math" "cos" 1 Ext false,
    Log = "math" "log" 1 Ext false,
    Exp = "math" "exp" 1 Ext false,
    Atan = "math" "atan" 1 Ext false,
    Tan = "math" "tan" 1 Ext false,
    AtomicsNew = "atomics" "new" 2 Ext true,
    AtomicsPut = "atomics" "put" 3 Ext true,
    AtomicsGet = "atomics" "get" 2 Ext true,
    AtomicsInfo = "atomics" "info" 1 Ext true,
    EtsNew = "ets" "new" 2 Ext true,
    EtsInsert = "ets" "insert" 2 Ext true,
    EtsLookupElement = "ets" "lookup_element" 4 Ext true,
    MapsGet = "maps" "get" 2 Ext true,
    Sublist = "lists" "sublist" 3 Ext true,
    Nth = "lists" "nth" 2 Ext true,
}

/// The row index of `module:name/arity`.
pub(crate) fn find(module: &str, name: &str, arity: u32) -> Option<usize> {
    SHIMS.iter().position(|s| s.module == module && s.name == name && s.arity == arity)
}

impl Shim {
    pub(crate) fn of(row: usize) -> Shim {
        IDS[row]
    }
}
