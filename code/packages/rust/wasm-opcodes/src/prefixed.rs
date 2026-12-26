//! # The `0xFB` (GC) and `0xFC` (miscellaneous) instruction groups
//!
//! Most Wasm instructions are one byte. These two families are not: a
//! **prefix** byte says which family follows, and a second number, the
//! **sub-opcode**, says which instruction in it.
//!
//! ```text
//!   struct.set $t 1         0xFB        0x05          0x00      0x01
//!                           └─ prefix   └─ sub-opcode └─ $t     └─ field
//!
//!   memory.fill             0xFC        0x0B          0x00
//!                           └─ prefix   └─ sub-opcode └─ memory
//! ```
//!
//! ## Why one table
//!
//! The code that writes Wasm and the code that runs it used to type these
//! numbers separately, and they agreed with each other on the wrong ones:
//! `struct.set` was written and read as `0xFB 0x04`, which the specification
//! assigns to `struct.get_u`. Every round-trip test passed; a real engine
//! rejected the module. So each number is now written **once**, here, and every
//! other crate names the instruction instead:
//!
//! ```
//! use wasm_opcodes::GcOp;
//!
//! assert_eq!(GcOp::StructSet.bytes(), [0xFB, 0x05]);
//! assert_eq!(GcOp::from_sub_opcode(0x05), Some(GcOp::StructSet));
//! assert_eq!(GcOp::from_name("struct.set"), Some(GcOp::StructSet));
//! assert_eq!(GcOp::StructSet.immediates(), ["typeidx", "fieldidx"]);
//! ```
//!
//! A consumer matches on the enum with no `_` arm, so adding an instruction
//! here makes every consumer that has not handled it fail to compile.
//!
//! `tests/spec_transcription.rs` holds a second copy of both tables, typed by
//! hand from the specification.
//!
//! ## Sources
//!
//! * `0xFB`: the GC proposal, `proposals/gc/MVP.md` of `WebAssembly/gc`,
//!   "Binary Format / Instructions" (merged into Core Specification 3.0).
//! * `0xFC`: Core Specification §5.4 (the saturating truncations, bulk memory
//!   and table instructions of 2.0).

/// Declare one prefixed instruction family from a single list of rows.
///
/// Each row becomes an enum variant whose discriminant *is* the sub-opcode, a
/// name, and the kinds of the immediates that follow it in binary order. One
/// list generating all three is what keeps them from drifting apart.
macro_rules! prefixed_family {
    (
        $(#[$doc:meta])*
        $family:ident, prefix $prefix:ident = $prefix_byte:literal, table $table:ident {
            $( $variant:ident = $sub:literal, $name:literal, [$($imm:literal),*]; )*
        }
    ) => {
        /// The prefix byte that introduces this family.
        pub const $prefix: u8 = $prefix_byte;

        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        #[repr(u8)]
        pub enum $family {
            $(
                #[doc = concat!("`", $name, "`")]
                $variant = $sub,
            )*
        }

        #[doc = concat!("Every [`", stringify!($family), "`], in sub-opcode order.")]
        pub const $table: &[$family] = &[$($family::$variant),*];

        impl $family {
            /// The number that follows the prefix byte.
            pub const fn sub_opcode(self) -> u8 {
                self as u8
            }

            /// The two opcode bytes: prefix, then sub-opcode.
            ///
            /// The specification encodes the sub-opcode as an unsigned LEB128
            /// `u32`. Every sub-opcode here is below `0x80`, so its encoding
            /// is one byte (checked at compile time below).
            pub const fn bytes(self) -> [u8; 2] {
                [$prefix, self as u8]
            }

            /// The instruction with this sub-opcode, or `None` if the
            /// specification assigns it to nothing.
            ///
            /// Takes the whole decoded `u32`, so a large value cannot be
            /// truncated into a valid one.
            pub const fn from_sub_opcode(sub: u32) -> Option<Self> {
                match sub {
                    $($sub => Some($family::$variant),)*
                    _ => None,
                }
            }

            /// The instruction's text-format mnemonic.
            pub const fn name(self) -> &'static str {
                match self {
                    $($family::$variant => $name,)*
                }
            }

            /// What follows the sub-opcode in the binary format, in order.
            pub const fn immediates(self) -> &'static [&'static str] {
                match self {
                    $($family::$variant => &[$($imm),*],)*
                }
            }

            /// The first instruction with this mnemonic.
            ///
            /// `ref.test` and `ref.cast` share a mnemonic between a non-null
            /// and a nullable form; this returns the non-null one, and
            /// [`GcOp::nullable`] gives the other.
            pub fn from_name(name: &str) -> Option<Self> {
                $table.iter().copied().find(|op| op.name() == name)
            }
        }

        const _: () = { $( assert!($sub < 0x80); )* };
    };
}

prefixed_family! {
    /// The GC instructions: structs, arrays, casts and `i31` references.
    GcOp, prefix GC_PREFIX = 0xFB, table GC_OPS {
        StructNew        = 0x00, "struct.new",          ["typeidx"];
        StructNewDefault = 0x01, "struct.new_default",  ["typeidx"];
        StructGet        = 0x02, "struct.get",          ["typeidx", "fieldidx"];
        StructGetS       = 0x03, "struct.get_s",        ["typeidx", "fieldidx"];
        StructGetU       = 0x04, "struct.get_u",        ["typeidx", "fieldidx"];
        StructSet        = 0x05, "struct.set",          ["typeidx", "fieldidx"];
        ArrayNew         = 0x06, "array.new",           ["typeidx"];
        ArrayNewDefault  = 0x07, "array.new_default",   ["typeidx"];
        ArrayNewFixed    = 0x08, "array.new_fixed",     ["typeidx", "u32"];
        ArrayNewData     = 0x09, "array.new_data",      ["typeidx", "dataidx"];
        ArrayNewElem     = 0x0A, "array.new_elem",      ["typeidx", "elemidx"];
        ArrayGet         = 0x0B, "array.get",           ["typeidx"];
        ArrayGetS        = 0x0C, "array.get_s",         ["typeidx"];
        ArrayGetU        = 0x0D, "array.get_u",         ["typeidx"];
        ArraySet         = 0x0E, "array.set",           ["typeidx"];
        ArrayLen         = 0x0F, "array.len",           [];
        ArrayFill        = 0x10, "array.fill",          ["typeidx"];
        ArrayCopy        = 0x11, "array.copy",          ["typeidx", "typeidx"];
        ArrayInitData    = 0x12, "array.init_data",     ["typeidx", "dataidx"];
        ArrayInitElem    = 0x13, "array.init_elem",     ["typeidx", "elemidx"];
        RefTest          = 0x14, "ref.test",            ["heaptype"];
        RefTestNull      = 0x15, "ref.test",            ["heaptype"];
        RefCast          = 0x16, "ref.cast",            ["heaptype"];
        RefCastNull      = 0x17, "ref.cast",            ["heaptype"];
        BrOnCast         = 0x18, "br_on_cast",          ["castflags", "labelidx", "heaptype", "heaptype"];
        BrOnCastFail     = 0x19, "br_on_cast_fail",     ["castflags", "labelidx", "heaptype", "heaptype"];
        AnyConvertExtern = 0x1A, "any.convert_extern",  [];
        ExternConvertAny = 0x1B, "extern.convert_any",  [];
        RefI31           = 0x1C, "ref.i31",             [];
        I31GetS          = 0x1D, "i31.get_s",           [];
        I31GetU          = 0x1E, "i31.get_u",           [];
    }
}

prefixed_family! {
    /// The miscellaneous instructions: saturating truncation, bulk memory and
    /// bulk table operations.
    MiscOp, prefix MISC_PREFIX = 0xFC, table MISC_OPS {
        I32TruncSatF32S = 0x00, "i32.trunc_sat_f32_s", [];
        I32TruncSatF32U = 0x01, "i32.trunc_sat_f32_u", [];
        I32TruncSatF64S = 0x02, "i32.trunc_sat_f64_s", [];
        I32TruncSatF64U = 0x03, "i32.trunc_sat_f64_u", [];
        I64TruncSatF32S = 0x04, "i64.trunc_sat_f32_s", [];
        I64TruncSatF32U = 0x05, "i64.trunc_sat_f32_u", [];
        I64TruncSatF64S = 0x06, "i64.trunc_sat_f64_s", [];
        I64TruncSatF64U = 0x07, "i64.trunc_sat_f64_u", [];
        MemoryInit      = 0x08, "memory.init",         ["dataidx", "memidx"];
        DataDrop        = 0x09, "data.drop",           ["dataidx"];
        MemoryCopy      = 0x0A, "memory.copy",         ["memidx", "memidx"];
        MemoryFill      = 0x0B, "memory.fill",         ["memidx"];
        TableInit       = 0x0C, "table.init",          ["elemidx", "tableidx"];
        ElemDrop        = 0x0D, "elem.drop",           ["elemidx"];
        TableCopy       = 0x0E, "table.copy",          ["tableidx", "tableidx"];
        TableGrow       = 0x0F, "table.grow",          ["tableidx"];
        TableSize       = 0x10, "table.size",          ["tableidx"];
        TableFill       = 0x11, "table.fill",          ["tableidx"];
    }
}

impl GcOp {
    /// The nullable-target form of `ref.test` / `ref.cast`.
    ///
    /// The text format writes the difference in the type, `(ref null ht)`
    /// against `(ref ht)`; the binary format gives each its own sub-opcode.
    /// Every other instruction has no such form and is returned unchanged.
    pub const fn nullable(self) -> Self {
        match self {
            GcOp::RefTest => GcOp::RefTestNull,
            GcOp::RefCast => GcOp::RefCastNull,
            other => other,
        }
    }
}
