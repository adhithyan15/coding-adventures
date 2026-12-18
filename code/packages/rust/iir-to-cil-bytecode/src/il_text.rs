//! # Textual CIL (`.il`) emitter — the **real CoreCLR** path (CLR-real C1).
//!
//! The CLR backend's primary output ([`lower_iir_to_cil`](crate::lower_iir_to_cil))
//! is a [`CILProgramArtifact`](crate::CILProgramArtifact) — raw CIL method bodies
//! that the in-repo `clr-simulator` interprets. That gives zero-external-dep
//! verification, but the simulator can't *independently* catch a backend bug the
//! way a real runtime can.
//!
//! This module emits the **same program as textual CIL** (`.il`), which the real
//! `ilasm` assembles into a loadable PE assembly that runs on real CoreCLR
//! (`dotnet`). It is the exact CLR analog of [`iir-to-llvm`](../iir_to_llvm), which
//! emits textual LLVM IR and runs it through real `clang`: hand the *symbolic*
//! program to the real toolchain and let it own the metadata (PE headers, the
//! `#~`/`#Strings`/`#Blob` streams, token resolution). No hand-rolled metadata.
//!
//! ## Scope (C1–C5)
//!
//! * **C1 — scalar:** the entry function as a straight line of integer `const` /
//!   `mov` / `ret`; each register an `int32` or (CLR-int64) `int64` local, a
//!   generated launcher emits the result so a runner reads it by running.
//! * **C2 — cons / car / cdr:** a cons cell is a 2-element `System.Object[]`
//!   (`alloc` → `newarr object`), atoms are `box`ed `System.Int32`, `field_*` are
//!   `stelem.ref`/`ldelem.ref`, with mixed-type locals (`object[]`/`object`/`int32`).
//! * **C3 — predicates + COND:** `pair?` → `isinst object[]; ldnull; ceq; ldc.i4.0;
//!   ceq`, `not` → `xor 1`, `equal?` → `unbox.any int32` ×2 + `ceq`; `COND` lowers
//!   to `label` (`<name>:`) / `jmp` (`br`) / `jmp_if_false` (`brfalse`), and a nil
//!   fall-through `const … : ref<…>` becomes `ldnull` (never `ldc.i4 0`).
//! * **C4 — symbols:** no new ops. `intern_symbols_structural` lowers each `(QUOTE
//!   S)` to a *tagged integer id* (`A` → `0x20000000`, …), which on the CLR is just
//!   a boxed `System.Int32` atom — so `EQ`/`ATOM` on symbols reuse the C1–C3
//!   `const`/`box`/`equal?`/`pair?` path unchanged.
//! * **C5 — lambda / LABEL / recursion:** the module is now **multi-function**.
//!   Every IIR function becomes its own static `.method` (the entry → `MccarthyEntry`,
//!   the rest keep their hoisted names `lambda_<n>`/`label_<n>`); a `call` is a
//!   by-name `call <ret> <Class>::<m>(<argtys>)` (`ilasm` resolves the token), so
//!   self-recursive `LABEL` is just a method calling itself. Parameters live in
//!   `ldarg`/`starg` slots (locals stay in `ldloc`/`stloc`); `is_null` is `ldnull;
//!   ceq`; and a `field_*` whose array operand is statically `object` (a lambda
//!   parameter, not a freshly-`alloc`-ed `object[]`) gets a `castclass object[]`
//!   first — real CoreCLR's `ldelem.ref`/`stelem.ref` require an array on the stack,
//!   a constraint the lenient simulator never enforced.
//!
//! Every other op returns [`IIRClrError::UnsupportedOp`]; `ilasm` already owns the
//! metadata each emitted construct needs.

use crate::lower::{IIRClrConfig, IIRClrError};
use interpreter_ir::opcodes::{array_elem_type, is_array_type};
use interpreter_ir::{IIRFunction, IIRInstr, IIRModule, Operand};
use std::collections::HashMap;
use std::fmt::Write as _;

/// The variable name at `instr.srcs[idx]`, or an `InvalidOperand` error.
fn var_src<'a>(
    f: &IIRFunction,
    instr: &'a IIRInstr,
    idx: usize,
    op: &str,
) -> Result<&'a str, IIRClrError> {
    match instr.srcs.get(idx) {
        Some(Operand::Var(s)) => Ok(s.as_str()),
        other => Err(IIRClrError::InvalidOperand {
            function: f.name.clone(),
            detail: format!("{op} src[{idx}] must be a variable, got {other:?}"),
        }),
    }
}

/// The CIL identifier token for `name`, ready to be written **verbatim** into the
/// `.il` text (a `label`/branch target, or a `.method`/`call` name) — either the
/// bare name or an ILAsm single-quoted identifier.
///
/// These names — unlike register operands, which are resolved to numeric
/// `V_<slot>`/`ldarg <n>` and never reach the text — come from `Operand::Var`
/// strings, i.e. arbitrary unbounded input. If one carried whitespace, newlines,
/// `}`, or CIL directives (`.entrypoint`, `.method`, `//` comments…), a hostile IIR
/// could inject arbitrary CIL into the assembled program. We stay fail-**closed**:
///
/// - A non-empty run of `[A-Za-z0-9_$]` (a safe subset of legal CIL identifier
///   characters) is emitted **bare** — synthetic names (`L_cond_next_<n>`,
///   `lambda_<n>`, `label_<n>`, `main`) always take this path unchanged.
/// - A name with other **graphic ASCII** characters — a Twig union predicate
///   `Some?` or a record accessor `point-x`, whose `?`/`-` are legal in an ILAsm
///   *quoted* identifier but not a bare one — is emitted single-quoted
///   (`'Some?'`), with `'` and `\` backslash-escaped so it cannot break out of the
///   quotes. ILAsm resolves `'Some?'` and any bare spelling of the same characters
///   to the same member, and the quoted form is emitted identically at the
///   `.method` definition and every `call` site.
/// - Anything else (control chars, whitespace, non-ASCII) is rejected — a
///   legitimate lisp identifier is printable ASCII with no spaces, so this can only
///   be hostile input. This preserves the original injection guarantee; the binary
///   emitter is immune by construction (numeric offsets / tokens).
fn checked_cil_ident(ctx: &str, name: &str) -> Result<String, IIRClrError> {
    // Quote ALWAYS. A single-quoted identifier is legal everywhere ILAsm expects
    // one, so quoting can never be wrong — while leaving a name bare is wrong
    // whenever it collides with an ILAsm keyword, and there are hundreds of those
    // (every instruction mnemonic, every type name, every directive).
    //
    // The old rule left any purely-alphanumeric name bare, which is most of them.
    // ALGOL 60 lets a procedure be called `neg` or `add`, and `neg`/`add` are CIL
    // instructions, so `call int32 MainProgram::neg(int32)` is a syntax error and
    // ilasm rejected the whole assembly:
    //
    //     Main.il(14) : error : syntax error at token 'neg' in:
    //         call int32 MainProgram::neg(int32)
    //
    // Enumerating the keywords instead would be a denylist against a frontend's
    // entire identifier space — it only has to miss one. Quoting unconditionally
    // has no such failure mode.
    if name.is_empty() {
        return Err(IIRClrError::InvalidOperand {
            function: ctx.to_string(),
            detail: "CIL identifier is empty".to_string(),
        });
    }
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_graphic()) {
        return Err(IIRClrError::InvalidOperand {
            function: ctx.to_string(),
            detail: format!("CIL identifier {name:?} contains an illegal character"),
        });
    }
    let mut quoted = String::with_capacity(name.len() + 2);
    quoted.push('\'');
    for c in name.chars() {
        match c {
            '\'' => quoted.push_str("\\'"),
            '\\' => quoted.push_str("\\\\"),
            _ => quoted.push(c),
        }
    }
    quoted.push('\'');
    Ok(quoted)
}

/// A `label`/branch target name, validated for the current function's context.
fn checked_label(f: &IIRFunction, name: &str) -> Result<String, IIRClrError> {
    checked_cil_ident(&f.name, name)
}

/// The (int32-range-checked) integer literal at `instr.srcs[idx]`.
fn int_src(f: &IIRFunction, instr: &IIRInstr, idx: usize, op: &str) -> Result<i32, IIRClrError> {
    match instr.srcs.get(idx) {
        Some(Operand::Int(n)) => i32::try_from(*n).map_err(|_| IIRClrError::InvalidOperand {
            function: f.name.clone(),
            detail: format!("{op} index {n} out of int32 range"),
        }),
        other => Err(IIRClrError::InvalidOperand {
            function: f.name.clone(),
            detail: format!("{op} src[{idx}] must be an integer literal, got {other:?}"),
        }),
    }
}

/// Quote a string literal for textual IL's `ldstr`.
///
/// This slice deliberately supports the ASCII BASIC literal path first. The shared
/// E4 string VM defines strings as UTF-8 byte sequences; mapping every byte-level
/// operation to `System.String` needs a fuller representation decision. For the
/// source-language proof here, ASCII literals are exact and safe to embed.
fn cil_string_literal(ctx: &str, s: &str) -> Result<String, IIRClrError> {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_ascii_graphic() || c == ' ' => out.push(c),
            c => {
                return Err(IIRClrError::InvalidOperand {
                    function: ctx.to_string(),
                    detail: format!(
                        "str_const literal contains unsupported non-printable/non-ASCII character U+{:04X}",
                        c as u32
                    ),
                })
            }
        }
    }
    out.push('"');
    Ok(out)
}

// ---------------------------------------------------------------------------
// LANG83 PR5b — a CLR string holds one char per byte
// ---------------------------------------------------------------------------
//
// An IIR `str` is bytes. On the CLR it is a `System.String` whose every char
// is one byte (U+0000–U+00FF), so `get_Length`, `get_Chars`, `Substring`,
// `Concat` and `CompareOrdinal` compute the byte semantics unchanged. Only the
// edges know the rule:
//
// | edge          | how                                                         |
// |---------------|-------------------------------------------------------------|
// | a literal     | `ldstr bytearray (b0 00 b1 00 …)`: the UTF-16LE of one char per byte |
// | `print_str`   | `__iir_write_bytes(string)`: each char becomes one byte      |
// | `putchar`     | the masked byte as a one-char string, through the same method |
// | `input_str`   | the launcher sets `Console.InputEncoding` to Latin-1          |
//
// `Console.Write(string)` / `Write(char)` encode with the console's encoding
// (UTF-8 on CI), so the char U+00FF came out as the two bytes `C3 BF`.

/// The literal operand of an `ldstr` for a string of `bytes` (LANG83 PR5b).
///
/// Printable ASCII (with `\t`, `\n`, `\r`) keeps the quoted form every
/// earlier slice emitted, so existing IL does not change. Any other literal
/// is a `bytearray`: the string's UTF-16LE code units, one char per byte, so
/// NUL and 0x80–0xFF need no escape at all.
///
/// ```text
///   "HELLO"         → ldstr "HELLO"
///   C3 A9 ("é")     → ldstr bytearray (C3 00 A9 00)
///   00 FF           → ldstr bytearray (00 00 FF 00)
/// ```
fn cil_byte_string_literal(ctx: &str, bytes: &[u8]) -> Result<String, IIRClrError> {
    let printable = bytes.iter().all(|&b| matches!(b, b'\n' | b'\r' | b'\t' | 0x20..=0x7e));
    if printable {
        // Printable ASCII is valid UTF-8, so this cannot fail.
        let text = std::str::from_utf8(bytes).unwrap_or_default();
        return cil_string_literal(ctx, text);
    }
    let mut out = String::from("bytearray (");
    for (i, b) in bytes.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let _ = write!(out, "{b:02X} 00");
    }
    out.push(')');
    Ok(out)
}

/// The synthetic byte writer and its cached stdout stream (LANG83 PR5b).
const WRITE_BYTES_METHOD: &str = "__iir_write_bytes";
const STDOUT_FIELD: &str = "__iir_stdout";

/// `void __iir_write_bytes(string s)`: write each char of `s` as one byte.
///
/// ```text
///   Console.Out.Flush();                 // what Console.Write wrote goes first
///   n = s.Length; b = new uint8[n];
///   for (i = 0; i < n; i++) b[i] = (uint8) s[i];
///   if (__iir_stdout == null) __iir_stdout = Console.OpenStandardOutput();
///   __iir_stdout.Write(b, 0, n); __iir_stdout.Flush();
/// ```
///
/// `Console.Out` and the raw stream share the process's stdout, and each
/// flushes before the other writes, so `print_str`, `putchar`, `write_i64`
/// and `print_i64` stay one ordered stream; the trap sequence's
/// `Console.Out.Flush()` finds the raw stream already flushed. As in the
/// float helpers, the stack is empty at every label and branch (CoreCLR
/// rejects IL whose stack shape differs between the edges into a label).
/// `{ASM}` is replaced with the assembly name.
const WRITE_BYTES_IL: &str = r#"  .method private static void __iir_write_bytes(string s) cil managed {
    .maxstack 8
    .locals init (uint8[] bytes, int32 i, int32 n)
    call class [System.Runtime]System.IO.TextWriter [System.Console]System.Console::get_Out()
    callvirt instance void [System.Runtime]System.IO.TextWriter::Flush()
    ldarg 0
    callvirt instance int32 [System.Runtime]System.String::get_Length()
    stloc n
    ldloc n
    newarr [System.Runtime]System.Byte
    stloc bytes
    ldc.i4 0
    stloc i
    br IIR_WB_COND
  IIR_WB_LOOP:
    ldloc bytes
    ldloc i
    ldarg 0
    ldloc i
    callvirt instance char [System.Runtime]System.String::get_Chars(int32)
    conv.u1
    stelem.i1
    ldloc i
    ldc.i4 1
    add
    stloc i
  IIR_WB_COND:
    ldloc i
    ldloc n
    blt IIR_WB_LOOP
    ldsfld class [System.Runtime]System.IO.Stream {ASM}Program::__iir_stdout
    brtrue IIR_WB_OPEN
    call class [System.Runtime]System.IO.Stream [System.Console]System.Console::OpenStandardOutput()
    stsfld class [System.Runtime]System.IO.Stream {ASM}Program::__iir_stdout
  IIR_WB_OPEN:
    ldsfld class [System.Runtime]System.IO.Stream {ASM}Program::__iir_stdout
    ldloc bytes
    ldc.i4 0
    ldloc n
    callvirt instance void [System.Runtime]System.IO.Stream::Write(uint8[], int32, int32)
    ldsfld class [System.Runtime]System.IO.Stream {ASM}Program::__iir_stdout
    callvirt instance void [System.Runtime]System.IO.Stream::Flush()
    ret
  }
"#;

/// `true` if any instruction is `call_builtin <name>`.
fn module_uses_builtin(module: &IIRModule, name: &str) -> bool {
    module
        .functions
        .iter()
        .flat_map(|f| &f.instructions)
        .any(|i| i.op == "call_builtin" && matches!(i.srcs.first(), Some(Operand::Var(n)) if n == name))
}

/// The CIL local type for an IIR register, from the producing instruction's
/// `type_hint`. A cons cell (`ref<LispyPair>`) is a `System.Object[]`; a boxed
/// atom or a loaded field (`ref<any>`) is a `System.Object`; a 64-bit integer is
/// a real `int64`; every narrower integer is a raw machine `int32` (the McCarthy
/// CLR value model boxes ints into the cells).
///
/// ## Why `i64` is its own width (CLR-int64)
///
/// This backend used to collapse **every** scalar — `i64` included — to `int32`,
/// and `const` refused any literal outside the `int32` range. That refusal was
/// *correct*: truncating silently is the one thing a backend must never do. But
/// it made a whole class of program inexpressible. COBOL's `COMPUTE R = A / B +
/// C` over `PIC 9(4)V99` carries the division at a fixed **scale-12**
/// intermediate, so `10^12` is inherent to the language's arithmetic, not an
/// accident — and the CLR simply refused to compile it.
///
/// Real CoreCLR has a native 64-bit integer stack type, so the fix is to
/// *represent* the width rather than reject it. `i64`/`u64` now declare `int64`
/// locals, `const` emits `ldc.i8`, and every place the two widths can meet
/// inserts an explicit `conv.i4`/`conv.i8` (see [`emit_width_conv`]).
///
/// | IIR hint            | CIL local  |
/// |---------------------|------------|
/// | `i64`, `u64`        | `int64`    |
/// | `i32`,`u32`,`u16`,`u8`,`u4`,`bool`,… | `int32` |
/// | `f64` / `f32`       | `float64` / `float32` |
/// | `str`               | `string`   |
/// | `array<T>`          | `T[]` (see [`cil_array_elem`]) |
/// | `ref<LispyPair>`    | `object[]` |
/// | `ref<…>`            | `object`   |
fn cil_local_type(type_hint: &str) -> &'static str {
    if type_hint == "i64" || type_hint == "u64" {
        // CLR-int64: the CLR's second integer stack width. Everything narrower
        // rides an `int32` slot, exactly as before.
        "int64"
    } else if type_hint == "ref<LispyPair>" {
        "object[]"
    } else if type_hint.starts_with("ref<") {
        "object"
    } else if is_array_type(type_hint) {
        // LANG-FULL E5: an `array<T>` handle is a CIL single-dimensional array
        // (`int32[]`/`float64[]`/…). Like the Brainfuck byte-tape (`unsigned int8[]`)
        // it's a reference-typed local loaded/stored with the ordinary `ldloc`/
        // `stloc`; the element op (`ldelem.i4`/`stelem.r8`/…) is chosen per access.
        // The element name comes from `cil_array_elem`; an unsupported element
        // falls back to `object[]` (the validator rejects it before lowering).
        match array_elem_type(type_hint).and_then(|e| cil_array_elem(&e)) {
            Some((cil_array_ty, _, _, _)) => cil_array_ty,
            None => "object[]",
        }
    } else if type_hint == "str" {
        "string"
    } else if type_hint == "f64" {
        // ALGOL `real` (LANG-FULL E3): an IEEE-754 double. The `.locals`
        // declaration carries `float64`, and an `f64`-typed register is loaded/
        // stored with the same `ldloc`/`stloc` (CIL stack slots are typed by the
        // local signature, not the instruction). CIL's `add`/`sub`/`mul`/`div`
        // and `ceq`/`cgt`/`clt` are stack-type-overloaded, so they operate on
        // `float64` operands with no opcode change.
        "float64"
    } else if type_hint == "f32" {
        "float32"
    } else {
        "int32"
    }
}

/// For an `array<T>` element type `elem`, the CIL pieces needed to lower the E5
/// array ops: `(array-local type, ldelem op, stelem op, newarr element type)`.
///
/// The element is resolved through [`cil_local_type`], so the element width
/// **follows the scalar width** — `i64`/`u64` elements are a genuine
/// `int64[]` (`ldelem.i8`/`stelem.i8`), `i32` and narrower are `int32[]`.
///
/// This deliberately tracks the CLR-int64 scalar model rather than staying at
/// `int32[]`. The alternative — keeping `int32[]` while scalars became `int64` —
/// would need a `conv.i4` on every `array_set`, i.e. an unannounced truncation of
/// the top 32 bits of an `i64` element on the way into the array. Loud is fine;
/// silently dropping half a value is not.
///
/// The array *handle*'s local type and the element ops both come from this one
/// function, so they agree **whenever the frontend spells the element type
/// consistently**. That is a precondition, not a guarantee, and the difference
/// is memory safety: `array_get`/`array_set` take the element op from the
/// *access* instruction's `type_hint`, while the handle's local type comes from
/// the *producing* instruction's hint. If those disagree, CoreCLR's JIT scales
/// the element address by the opcode's width (8 for `stelem.i8`) while
/// bounds-checking against the array's element count — an 8× address scale
/// behind a 1× bounds check, i.e. an out-of-bounds heap write that raises no
/// exception. So [`checked_array_access`] **enforces** the agreement rather than
/// assuming it.
///
/// `f64`/`f32` map to `float64[]`/`float32[]`. Returns `None` for an element type
/// that can't be a primitive CIL array element here (`object`/nested arrays — a
/// future phase; the validator rejects them before lowering).
fn cil_array_elem(elem: &str) -> Option<(&'static str, &'static str, &'static str, &'static str)> {
    match cil_local_type(elem) {
        "int64" => Some(("int64[]", "ldelem.i8", "stelem.i8", "[System.Runtime]System.Int64")),
        "int32" => Some(("int32[]", "ldelem.i4", "stelem.i4", "[System.Runtime]System.Int32")),
        "float64" => Some(("float64[]", "ldelem.r8", "stelem.r8", "[System.Runtime]System.Double")),
        "float32" => Some(("float32[]", "ldelem.r4", "stelem.r4", "[System.Runtime]System.Single")),
        // E4d-BA-arr: a `str` element (BASIC `DIM A$(n)`) is a **reference**
        // element — a native `System.String[]`.  Unlike the primitive element
        // arrays, it uses the reference element ops `ldelem.ref`/`stelem.ref`
        // (the same pair the McCarthy `object[]` cons cells use), and its str
        // values are real `System.String` references (no handle materialisation
        // needed, unlike the static backends).
        "string" => Some(("string[]", "ldelem.ref", "stelem.ref", "[System.Runtime]System.String")),
        _ => None,
    }
}

/// Resolve the element ops for an `array_get`/`array_set`, **cross-checking**
/// the access instruction's element `type_hint` against the array handle
/// register's own declared type.
///
/// ## Why this check is not optional
///
/// The two facts come from different instructions and nothing else reconciles
/// them: the handle's local type is fixed by whatever *produced* the handle
/// (`alloc_array`'s `array<T>` hint, or an `array<T>` parameter), while the
/// element opcode here comes from the *access*'s hint. `validate_iir_for_clr`
/// does not compare them either.
///
/// While every element collapsed to `int32[]`/`.i4` a disagreement was
/// invisible. It is not any more. `stelem.i8` against an `int32[]` makes the
/// CoreCLR JIT scale the address by 8 while the bounds check still uses the
/// array's element count — so writing index 1023 of an `int32[1024]` stores
/// eight bytes about 4 KB past the end, into whatever object follows on the
/// heap, and the process exits 0 with no exception. The reverse (`ldelem.i4` on
/// an `int64[]`) quietly returns half an element.
///
/// A frontend that spells its types consistently never sees this. A frontend
/// that does not — or a hostile `IIRModule`, the same input class
/// [`checked_cil_ident`] already hardens against — now gets a refusal at emit
/// time instead of a silent out-of-bounds write at run time.
fn checked_array_access(
    f: &IIRFunction,
    regs: &FnRegs,
    handle: &str,
    elem_hint: &str,
    op: &str,
) -> Result<(&'static str, &'static str, &'static str, &'static str), IIRClrError> {
    let pieces = cil_array_elem(elem_hint).ok_or_else(|| IIRClrError::InvalidOperand {
        function: f.name.clone(),
        detail: format!("{op} element type {elem_hint:?} is not a supported CIL array element"),
    })?;
    let handle_ty = regs.home(handle)?.ty;
    if handle_ty != pieces.0 {
        return Err(IIRClrError::InvalidOperand {
            function: f.name.clone(),
            detail: format!(
                "{op} element type {elem_hint:?} implies a {} handle, but {handle:?} is declared \
                 {handle_ty} — element-width disagreement would emit a bounds-check/address-scale \
                 mismatch (an out-of-bounds heap access), so it is refused",
                pieces.0
            ),
        });
    }
    Ok(pieces)
}

/// Is `op` one of the six IIR comparison ops? Their result is always a 0/1
/// `int32` (CIL `ceq`/`cgt`/`clt`), independent of the operand width carried by
/// `type_hint` — which matters for `float64` operands (LANG-FULL E3).
fn is_comparison_op(op: &str) -> bool {
    matches!(
        op,
        "cmp_eq" | "cmp_ne" | "cmp_lt" | "cmp_le" | "cmp_gt" | "cmp_ge"
    )
}

/// The resolved entry-point function name — the module's `entry_point`, or `"main"`
/// as the fallback. Resolved **once** here and used everywhere (the early existence
/// check, the `MccarthyEntry` rename, `is_entry`, and the `call` callee) so the
/// launcher's hardcoded `call …::MccarthyEntry()` can never dangle on a `None`
/// `entry_point`.
fn entry_name(module: &IIRModule) -> &str {
    module.entry_point.as_deref().unwrap_or("main")
}

/// The CIL return type for an IIR function. The entry returns `int32` (the printed
/// program result); a hoisted lambda/label returns its IIR `return_type` mapped by
/// [`cil_local_type`] (McCarthy lambdas return a lisp value → `object`).
fn cil_ret_type(module: &IIRModule, f: &IIRFunction) -> &'static str {
    if f.name == entry_name(module) {
        "int32"
    } else if f.return_type == "void" {
        // A void function (e.g. Oct's `fn bump() { … }`) has no return value;
        // its CIL signature must say `void` and its body ends in a bare `ret`
        // (see the `ret_void` op).  `cil_local_type` has no `void` case (it's a
        // type for *values*), so this must be handled before delegating.
        "void"
    } else {
        cil_local_type(&f.return_type)
    }
}

/// Where an IIR register lives in a CIL method body: a method **argument**
/// (`ldarg`/`starg`) or a **local** (`ldloc`/`stloc`). Before C5 every register was
/// a local; McCarthy lambda/LABEL functions take parameters, so a register can now
/// be an argument too.
struct RegHome {
    is_param: bool,
    slot: usize,
    ty: &'static str,
}

/// Per-function register allocation: parameters get argument slots (in declaration
/// order), every other distinct destination register gets a local slot (first-seen
/// order), each typed by [`cil_local_type`].
struct FnRegs {
    fn_name: String,
    homes: HashMap<String, RegHome>,
    local_tys: Vec<&'static str>,
}

impl FnRegs {
    fn build(f: &IIRFunction) -> FnRegs {
        let mut homes: HashMap<String, RegHome> = HashMap::new();
        for (i, (pname, pty)) in f.params.iter().enumerate() {
            homes.entry(pname.clone()).or_insert(RegHome {
                is_param: true,
                slot: i,
                ty: cil_local_type(pty),
            });
        }
        // A register that is the dest of `alloc_bytes` is a Brainfuck byte tape, an
        // `unsigned int8[]` — not the scalar `int32` its (concretised) `type_hint`
        // would suggest. Type it so the `.locals` declaration matches the `newarr
        // [System.Runtime]System.Byte` + `ldelem.u1`/`stelem.i1` access (LM-C Brainfuck).
        let tape_vars: std::collections::HashSet<&str> = f
            .instructions
            .iter()
            .filter(|i| i.op == "alloc_bytes")
            .filter_map(|i| i.dest.as_deref())
            .collect();
        let mut local_tys: Vec<&'static str> = Vec::new();
        for instr in &f.instructions {
            if let Some(dest) = &instr.dest {
                if !homes.contains_key(dest) {
                    let ty = if tape_vars.contains(dest.as_str()) {
                        "unsigned int8[]"
                    } else if is_comparison_op(&instr.op) {
                        // A comparison ALWAYS yields a 0/1 `int32` (`ceq`/`cgt`/
                        // `clt`), even over `float64` operands (whose `type_hint`
                        // is the operand width `f64`, not the result type). Typing
                        // the result `float64` would `stloc` an `int32` into a
                        // `float64` local — an ill-typed slot (LANG-FULL E3). For
                        // integer comparisons this is already `int32` via
                        // `cil_local_type`; floats are the case that needs the
                        // override.
                        "int32"
                    } else {
                        cil_local_type(&instr.type_hint)
                    };
                    homes.insert(
                        dest.clone(),
                        RegHome {
                            is_param: false,
                            slot: local_tys.len(),
                            ty,
                        },
                    );
                    local_tys.push(ty);
                }
            }
        }
        FnRegs {
            fn_name: f.name.clone(),
            homes,
            local_tys,
        }
    }

    fn home(&self, name: &str) -> Result<&RegHome, IIRClrError> {
        self.homes
            .get(name)
            .ok_or_else(|| IIRClrError::UndefinedVariable {
                function: self.fn_name.clone(),
                name: name.to_string(),
            })
    }
}

// ---------------------------------------------------------------------------
// LANG83 PR6a / PR7b — the shortest round-trip digits
// ---------------------------------------------------------------------------
//
// Since .NET Core 3.0, `double.ToString("R", CultureInfo.InvariantCulture)`
// prints the SHORTEST decimal that reads back as the value. The module's own
// `string __iir_f64_shortest(float64 ax, int32& e10)` re-reads that string's
// digits `D` and decimal exponent `e`, because .NET's own layout (`1E+16`,
// `1E-05`, `123.456`) is not the digits alone. It returns `D` and stores `e`
// through the managed pointer:
//
// ```text
// s    = Math.Abs(x).ToString("R", Invariant)       "1.5E-05" | "123.456" | "100"
// idx  = s.IndexOf('E')                             exponent part, if any
// exp  = idx < 0 ? 0 : Int32.Parse(s.Substring(idx + 1), Invariant)
// m    = idx < 0 ? s : s.Substring(0, idx)          the mantissa
// dot  = m.IndexOf('.')
// ilen = dot < 0 ? m.Length : dot                   digits before the point
// all  = dot < 0 ? m : m.Remove(dot, 1)
// d1   = all.TrimStart('0');  lz = all.Length - d1.Length
// D    = d1.TrimEnd('0');     n  = D.Length
// e    = ilen - 1 - lz + exp                        exponent of D[0]
// ```
//
// The PR7b `f64_digits` / `f64_exp10` helpers call it, so the two can never
// disagree on a digit. PR6a wrote this parse inside the float writer
// `__iir_write_f64(float64, int32)`, which also laid `D` out in Python's or
// JavaScript's style for `write_f64_py` / `write_f64_js`. LANG83 PR7e removed
// the writers: a compiler lays a float out itself, in its own module.
//
// The stack is EMPTY at every label and every branch: each value goes
// straight to a local. CoreCLR rejects IL whose stack shape differs between
// the edges into a label, even when `ilasm` assembles it (lesson from Perl
// 4a). The unit tests run a stack-depth model over these methods to hold
// that rule and to check `.maxstack 8`.

/// Every synthetic float method a class may carry (LANG83 PR7b); a module
/// function with one of these names is refused.
const SYNTHETIC_F64_METHODS: &[&str] = &["__iir_f64_shortest", "__iir_f64_digits", "__iir_f64_exp10"];

/// `true` if the module uses the PR7b op `op` (`f64_digits` / `f64_exp10`).
fn module_uses_op(module: &IIRModule, op: &str) -> bool {
    module.functions.iter().flat_map(|f| &f.instructions).any(|i| i.op == op)
}

/// LANG83 PR7b: the shared digit parse, `__iir_f64_shortest(ax, out e10)` —
/// returns `D` (the shortest digits of `ax = |x|`, finite and non-zero, as a
/// string with no leading or trailing zeros) and stores the exponent of its
/// first digit through `e10`. Moved here unchanged from PR6a's
/// `__iir_write_f64` (removed in PR7e); the two queries below call it.
/// `{ASM}` is replaced with the assembly name at emission.
const F64_SHORTEST_IL: &str = r#"  .method private static string __iir_f64_shortest(float64 ax, int32& e10) cil managed {
    .maxstack 8
    .locals init (float64 v, string s, int32 idx, int32 exp, string m, int32 dot, int32 ilen, string all, string d1, int32 lz, string d)
    ldarg 0
    stloc v
    ldloca v
    ldstr "R"
    call class [System.Runtime]System.Globalization.CultureInfo [System.Runtime]System.Globalization.CultureInfo::get_InvariantCulture()
    call instance string [System.Runtime]System.Double::ToString(string, class [System.Runtime]System.IFormatProvider)
    stloc s
    ldloc s
    ldc.i4 69
    callvirt instance int32 [System.Runtime]System.String::IndexOf(char)
    stloc idx
    ldloc idx
    ldc.i4.0
    blt F64S_NO_EXP
    ldloc s
    ldloc idx
    ldc.i4.1
    add
    callvirt instance string [System.Runtime]System.String::Substring(int32)
    call class [System.Runtime]System.Globalization.CultureInfo [System.Runtime]System.Globalization.CultureInfo::get_InvariantCulture()
    call int32 [System.Runtime]System.Int32::Parse(string, class [System.Runtime]System.IFormatProvider)
    stloc exp
    ldloc s
    ldc.i4.0
    ldloc idx
    callvirt instance string [System.Runtime]System.String::Substring(int32, int32)
    stloc m
    br F64S_MANTISSA
  F64S_NO_EXP:
    ldc.i4.0
    stloc exp
    ldloc s
    stloc m
  F64S_MANTISSA:
    ldloc m
    ldc.i4 46
    callvirt instance int32 [System.Runtime]System.String::IndexOf(char)
    stloc dot
    ldloc dot
    ldc.i4.0
    blt F64S_NO_DOT
    ldloc dot
    stloc ilen
    ldloc m
    ldloc dot
    ldc.i4.1
    callvirt instance string [System.Runtime]System.String::Remove(int32, int32)
    stloc all
    br F64S_ALL
  F64S_NO_DOT:
    ldloc m
    callvirt instance int32 [System.Runtime]System.String::get_Length()
    stloc ilen
    ldloc m
    stloc all
  F64S_ALL:
    ldloc all
    ldc.i4 48
    callvirt instance string [System.Runtime]System.String::TrimStart(char)
    stloc d1
    ldloc all
    callvirt instance int32 [System.Runtime]System.String::get_Length()
    ldloc d1
    callvirt instance int32 [System.Runtime]System.String::get_Length()
    sub
    stloc lz
    ldloc d1
    ldc.i4 48
    callvirt instance string [System.Runtime]System.String::TrimEnd(char)
    stloc d
    ldarg 1
    ldloc ilen
    ldc.i4.1
    sub
    ldloc lz
    sub
    ldloc exp
    add
    stind.i4
    ldloc d
    ret
  }
"#;

/// LANG83 PR7b `f64_digits`: `0` for ±0, ±Infinity and NaN (the magnitude's
/// bits are 0 or at least +Infinity's), else `Int64.Parse(D)` (at most 17
/// digits, so it fits).
const F64_DIGITS_IL: &str = r#"  .method private static int64 __iir_f64_digits(float64 x) cil managed {
    .maxstack 8
    .locals init (int64 m, int32 e)
    ldarg 0
    call int64 [System.Runtime]System.BitConverter::DoubleToInt64Bits(float64)
    ldc.i8 9223372036854775807
    and
    stloc m
    ldloc m
    ldc.i8 0
    beq F64D_NONE
    ldloc m
    ldc.i8 9218868437227405312
    bge F64D_NONE
    ldarg 0
    call float64 [System.Runtime]System.Math::Abs(float64)
    ldloca e
    call string {ASM}Program::__iir_f64_shortest(float64, int32&)
    call class [System.Runtime]System.Globalization.CultureInfo [System.Runtime]System.Globalization.CultureInfo::get_InvariantCulture()
    call int64 [System.Runtime]System.Int64::Parse(string, class [System.Runtime]System.IFormatProvider)
    ret
  F64D_NONE:
    ldc.i8 0
    ret
  }
"#;

/// LANG83 PR7b `f64_exp10`: `0` for ±0, ±Infinity and NaN, else the `e10` the
/// shared parse stored.
const F64_EXP10_IL: &str = r#"  .method private static int64 __iir_f64_exp10(float64 x) cil managed {
    .maxstack 8
    .locals init (int64 m, int32 e)
    ldarg 0
    call int64 [System.Runtime]System.BitConverter::DoubleToInt64Bits(float64)
    ldc.i8 9223372036854775807
    and
    stloc m
    ldloc m
    ldc.i8 0
    beq F64E_NONE
    ldloc m
    ldc.i8 9218868437227405312
    bge F64E_NONE
    ldarg 0
    call float64 [System.Runtime]System.Math::Abs(float64)
    ldloca e
    call string {ASM}Program::__iir_f64_shortest(float64, int32&)
    pop
    ldloc e
    conv.i8
    ret
  F64E_NONE:
    ldc.i8 0
    ret
  }
"#;

/// The LANG83 trap sequence (PR1b): flush `Console.Out`, then throw a
/// `System.Exception` whose message is the trap kind. Never falls through.
fn emit_lang83_trap(il: &mut String, fn_name: &str, kind: &str) -> Result<(), IIRClrError> {
    let _ = writeln!(
        il,
        "    call class [System.Runtime]System.IO.TextWriter [System.Console]System.Console::get_Out()"
    );
    let _ = writeln!(il, "    callvirt instance void [System.Runtime]System.IO.TextWriter::Flush()");
    let _ = writeln!(il, "    ldstr {}", cil_string_literal(fn_name, kind)?);
    let _ = writeln!(il, "    newobj instance void [System.Runtime]System.Exception::.ctor(string)");
    let _ = writeln!(il, "    throw");
    Ok(())
}

/// Push the length of the string in `name` as an `int64` (LANG83 PR5a), so a
/// bound can be compared with an `int64` index without narrowing it.
fn emit_string_length_i8(il: &mut String, regs: &FnRegs, name: &str) -> Result<(), IIRClrError> {
    load_var(il, regs, name)?;
    let _ = writeln!(il, "    callvirt instance int32 [System.Runtime]System.String::get_Length()");
    let _ = writeln!(il, "    conv.i8");
    Ok(())
}

/// Emit a load (`ldarg`/`ldloc`) of `name` onto the CIL stack.
fn load_var(il: &mut String, regs: &FnRegs, name: &str) -> Result<(), IIRClrError> {
    let h = regs.home(name)?;
    if h.is_param {
        let _ = writeln!(il, "    ldarg {}", h.slot);
    } else {
        let _ = writeln!(il, "    ldloc V_{}", h.slot);
    }
    Ok(())
}

/// Convert the value on top of the CIL stack from width `from` to width `to`.
///
/// ## The whole discipline of the CLR-int64 model in one function
///
/// CIL arithmetic is **stack-type-overloaded**: one `add` opcode serves `int32 +
/// int32 → int32` and `int64 + int64 → int64`, but `int32 + int64` is simply not
/// a legal stack transition — `ilasm` accepts it and CoreCLR then throws
/// `System.InvalidProgramException` at JIT time. There is no implicit promotion.
/// So the rule everywhere below is: *know each operand's width, and make the
/// widths agree before the opcode.*
///
/// | from → to       | emits      | effect                                  |
/// |-----------------|------------|-----------------------------------------|
/// | `int32`→`int64` | `conv.i8`  | sign-extend                             |
/// | `int64`→`int32` | `conv.i4`  | truncate to the low 32 bits (wrapping)  |
/// | same width      | *(nothing)* | already well-typed                     |
/// | anything else   | *(nothing)* | not an integer-width pair (see below)  |
///
/// **Sign.** `conv.i8` sign-extends. The unsigned narrow widths (`u8`/`u16`/
/// `u32`) all ride an `int32` slot and carry no signedness in the CIL type, so a
/// `u32` holding `0xFFFF_FFFF` widens to `-1i64`. That is the *pre-existing*
/// representation of those values in this backend (they were `int32` before this
/// change too); giving `u32` its own zero-extending width is a separate model
/// decision, deliberately not smuggled in here.
///
/// **Non-integer pairs are a no-op on purpose.** `float64`/`float32`/`object`/
/// `object[]`/`string`/array handles never need a width conversion — either both
/// sides already match, or the mismatch is a type error the emitter would have
/// produced before this change too. This function widens/narrows integers; it is
/// not a general coercion oracle, and must not quietly invent one.
fn emit_width_conv(il: &mut String, from: &str, to: &str) {
    match (from, to) {
        ("int32", "int64") => {
            let _ = writeln!(il, "    conv.i8");
        }
        ("int64", "int32") => {
            let _ = writeln!(il, "    conv.i4");
        }
        _ => {}
    }
}

/// Load `name` and bring it to CIL width `want` — the workhorse of every
/// mixed-width expression (see [`emit_width_conv`]).
fn load_var_as(
    il: &mut String,
    regs: &FnRegs,
    name: &str,
    want: &str,
) -> Result<(), IIRClrError> {
    let from = regs.home(name)?.ty;
    load_var(il, regs, name)?;
    emit_width_conv(il, from, want);
    Ok(())
}

/// Store the top of the stack — currently of CIL width `from` — into `name`,
/// converting to the destination local/argument's declared width first.
fn store_var_from(
    il: &mut String,
    regs: &FnRegs,
    name: &str,
    from: &str,
) -> Result<(), IIRClrError> {
    let to = regs.home(name)?.ty;
    emit_width_conv(il, from, to);
    store_var(il, regs, name)
}

/// The CIL width two comparison operands are both brought to.
///
/// A comparison's `type_hint` is the *operand* width, but its result is always a
/// 0/1 `int32`, so the destination's type cannot pick the width — the operands
/// do. Widen rather than narrow: comparing `1i64 << 40` against `0` must not
/// first throw away the bits that make the answer true.
///
/// **Known gap — a mixed float/integer comparison is not actually reconciled.**
/// This returns `float64` for a `(float64, int64)` pair, but [`emit_width_conv`]
/// only converts between the two *integer* widths, so the integer side reaches
/// `clt`/`cgt`/`ceq` unconverted and the comparison is wrong (`1.5 < 2` returns
/// `0`). That is **pre-existing** — before the CLR-int64 work this arm emitted no
/// conversions at all, so every mixed-width comparison, float or not, was equally
/// unreconciled — and it is deliberately left alone here: emitting `conv.r8` for
/// the integer side would be adopting a numeric-promotion rule for the whole IIR,
/// which is a language-semantics decision, not a register-width one. Recorded
/// rather than quietly implied: no frontend currently emits the shape, and the
/// honest statement is that this function reconciles integer widths only.
fn cmp_operand_width(a: &'static str, b: &'static str) -> &'static str {
    match (a, b) {
        ("float64", _) | (_, "float64") => "float64",
        ("float32", _) | (_, "float32") => "float32",
        ("int64", _) | (_, "int64") => "int64",
        _ => "int32",
    }
}

/// Emit `ldc.i4 <mask>; and` to wrap a just-computed narrow-width result back
/// into its declared width — the textual-`.il` twin of the bytecode path's
/// [`crate::lower::emit_narrow_width_mask`].
///
/// LANG-FULL **E2 — register width & wrap**.  A CIL `add`/`mul`/`shl`/… runs on
/// a full 32-bit slot, so `200u8 + 100u8` lands as `300` on the stack; the
/// `u8` contract requires it to wrap to `300 & 0xFF = 44`.  After the op we
/// AND-mask the result down to the width:
///
/// | type_hint | emits                | wraps                         |
/// |-----------|----------------------|-------------------------------|
/// A positive mask + `and` (not `conv.u1`, which would sign-extend) keeps the
/// unsigned widths unsigned — identical semantics to the JVM `iand` and wasm
/// `i32.and` masks.
///
/// ## `stack_ty` — which widths are free depends on the slot
///
/// `stack_ty` is the width the result currently occupies. It matters twice.
///
/// First, `and` is stack-type-overloaded like every other CIL arithmetic op:
/// masking an `int64` with an `ldc.i4` constant is an illegal `int64 & int32`
/// transition, so the constant must be `ldc.i8`.
///
/// Second — and this is the part that is easy to get wrong — **which widths need
/// no mask at all is a property of the slot, not of the type.** On a 32-bit slot
/// `u32`/`i32` wrap for free, because the 32-bit opcode already discards
/// everything above bit 31. On a 64-bit slot nothing above bit 31 is discarded,
/// so `u32`/`i32` need a mask of their own; leaving them out let
/// `0x7FFFFFFF + 0x7FFFFFFF` hinted `u32` land as `4294967294` instead of
/// wrapping. Only `i64`/`u64` are genuinely free there.
///
/// | type_hint | on an `int32` slot   | on an `int64` slot          |
/// |-----------|----------------------|-----------------------------|
/// | `u4`      | `ldc.i4 0xF; and`    | `ldc.i8 15; and`            |
/// | `u8`      | `ldc.i4 0xFF; and`   | `ldc.i8 255; and`           |
/// | `u16`     | `ldc.i4 0xFFFF; and` | `ldc.i8 65535; and`         |
/// | `u32`     | *(free — 32-bit op)* | `ldc.i8 4294967295; and`    |
/// | `i32`     | *(free — 32-bit op)* | `conv.i4; conv.i8` (signed) |
/// | `i64`,`u64` | *(nothing)*        | *(nothing)*                 |
///
/// `i32` takes `conv.i4; conv.i8` rather than a mask because it is **signed**:
/// truncating to 32 bits and sign-extending back reproduces two's-complement
/// wrap (`0x7FFFFFFF + 1` → `-2147483648`), where an `and` would leave a large
/// positive value.
fn emit_narrow_width_mask(il: &mut String, type_hint: &str, stack_ty: &str) {
    if stack_ty != "int64" {
        // 32-bit slot: the opcode itself already wrapped mod-2³², so only the
        // sub-32-bit widths need anything.
        let mask: i64 = match type_hint {
            "u4" => 0xF,
            "u8" => 0xFF,
            "u16" => 0xFFFF,
            _ => return, // u32/i32 wrap via the 32-bit op; wider/signed unchanged
        };
        let _ = writeln!(il, "    ldc.i4 0x{mask:X}");
        let _ = writeln!(il, "    and");
        return;
    }
    // 64-bit slot: nothing narrower than 64 bits is free any more.
    // Decimal, not hex: `ldc.i8` must push an int64 constant, and a plain
    // decimal literal is the spelling ILAsm reads unambiguously as one.
    let mask: i64 = match type_hint {
        "u4" => 0xF,
        "u8" => 0xFF,
        "u16" => 0xFFFF,
        "u32" => 0xFFFF_FFFF,
        "i32" => {
            // Signed 32-bit wrap: truncate, then sign-extend back to the slot.
            let _ = writeln!(il, "    conv.i4");
            let _ = writeln!(il, "    conv.i8");
            return;
        }
        _ => return, // i64/u64 (and anything wider) genuinely need nothing
    };
    let _ = writeln!(il, "    ldc.i8 {mask}");
    let _ = writeln!(il, "    and");
}

/// Emit a store (`starg`/`stloc`) popping the top of the CIL stack into `name`.
fn store_var(il: &mut String, regs: &FnRegs, name: &str) -> Result<(), IIRClrError> {
    let h = regs.home(name)?;
    if h.is_param {
        let _ = writeln!(il, "    starg {}", h.slot);
    } else {
        let _ = writeln!(il, "    stloc V_{}", h.slot);
    }
    Ok(())
}

/// Emit a complete, `ilasm`-assemblable `.il` source for `module`.
///
/// The result defines one static class `<asm>Program` whose methods are: every IIR
/// function (the entry as `MccarthyEntry()` returning `int32`, each hoisted
/// lambda/label as `<name>(…)`), plus the `Run()` `.entrypoint` launcher that prints
/// `MccarthyEntry()`'s result so a runner reads it by running.
pub fn emit_il(module: &IIRModule, config: &IIRClrConfig) -> Result<String, IIRClrError> {
    // LANG83 PR5a: the module's string ceiling, before anything is emitted
    // (#18800). This path skips `validate_iir_for_clr`, so it asks directly.
    crate::validate::check_str_ceiling(module)?;
    let entry = entry_name(module);
    if !module.functions.iter().any(|f| f.name == entry) {
        return Err(IIRClrError::InvalidOperand {
            function: entry.to_string(),
            detail: "module has no entry-point function".to_string(),
        });
    }

    let asm = &config.assembly_name;
    let mut il = String::new();
    // External assembly references the runtime + Console live in. `ilasm` resolves
    // these against the framework reference assemblies at assemble time.
    let _ = writeln!(il, ".assembly extern System.Runtime {{ .ver 9:0:0:0 }}");
    let _ = writeln!(il, ".assembly extern System.Console {{ .ver 9:0:0:0 }}");
    let _ = writeln!(il, ".assembly {asm} {{ }}");
    let _ = writeln!(il, ".module {asm}.dll");
    let _ = writeln!(
        il,
        ".class public auto ansi abstract sealed beforefieldinit {asm}Program \
         extends [System.Runtime]System.Object {{"
    );

    // ── Module static globals (LANG-FULL E6 layer 1) ──────────────────────────
    //
    // Each distinct global name read/written by `global_load`/`global_store`
    // becomes a typed static field. Numeric fields retain `int64`; string and
    // array fields use their concrete reference type. Field names are index-based so an
    // arbitrary source identifier can never form an invalid or colliding CIL
    // field name. CLR zero-initialises static fields, matching every backend's
    // never-written-global-reads-0 convention.
    let globals = collect_global_fields(module);
    {
        let mut ordered: Vec<(&String, &(String, &'static str))> = globals.iter().collect();
        ordered.sort_by(|a, b| a.1.0.cmp(&b.1.0));
        for (_name, (field, field_ty)) in ordered {
            let _ = writeln!(il, "  .field public static {field_ty} {field}");
        }
    }

    // LANG83 PR5b: the byte writer's cached stdout stream, when used.
    let writes_bytes = module_uses_op(module, "print_str") || module_uses_builtin(module, "putchar");
    if writes_bytes {
        let _ = writeln!(il, "  .field private static class [System.Runtime]System.IO.Stream {STDOUT_FIELD}");
    }

    // Every IIR function becomes a static method. Order is irrelevant — `ilasm`
    // resolves `call`s by name across the whole class, so forward references and
    // self-recursion just work.
    for f in &module.functions {
        emit_method(&mut il, module, f, asm, &globals)?;
    }

    // LANG83 PR5b: the byte writer behind `print_str` and `putchar`.
    if writes_bytes {
        if let Some(f) = module.functions.iter().find(|f| f.name == WRITE_BYTES_METHOD) {
            return Err(IIRClrError::InvalidOperand {
                function: f.name.clone(),
                detail: format!("a module function may not take the synthetic method name {WRITE_BYTES_METHOD}"),
            });
        }
        il.push_str(&WRITE_BYTES_IL.replace("{ASM}", asm));
    }

    // LANG83 PR7b: the two digit queries, each once and only when used,
    // both calling ONE shared digit parse (`__iir_f64_shortest`).
    let uses_digits = module_uses_op(module, "f64_digits");
    let uses_exp10 = module_uses_op(module, "f64_exp10");
    if uses_digits || uses_exp10 {
        if let Some(f) = module.functions.iter().find(|f| SYNTHETIC_F64_METHODS.contains(&f.name.as_str())) {
            return Err(IIRClrError::InvalidOperand {
                function: f.name.clone(),
                detail: "a module function may not take a synthetic float method's name".to_string(),
            });
        }
        // The helpers call each other through the class, whose name is the
        // assembly name plus `Program` (see the launcher below).
        il.push_str(&F64_SHORTEST_IL.replace("{ASM}", asm));
        for (used, helper) in [(uses_digits, F64_DIGITS_IL), (uses_exp10, F64_EXP10_IL)] {
            if used {
                il.push_str(&helper.replace("{ASM}", asm));
            }
        }
    }

    // Launcher. For an **expression** program the result is the program — so we
    // `Console.WriteLine(MccarthyEntry())` to make it observable by running the
    // assembly (matches how the BEAM/JVM e2e runners read a printout). For an **I/O**
    // program (one that calls `print_i64` — Dartmouth BASIC's `PRINT`) the program has
    // already written its own output as a side effect inside `MccarthyEntry`, so the
    // launcher merely runs it and **discards** the (unused) `int32` return with `pop`,
    // rather than printing it a second time. (The entry's CIL return type is always
    // `int32`, so the `call`/`pop` are well-typed either way.)
    // A program "prints" (writes its own stdout as a side effect) if it calls
    // The entry's `int32` result goes to **stderr**, bracketed by sentinels,
    // and never to stdout.
    //
    // The old rule wrote it to stdout, but only when the module did NOT print —
    // otherwise a Brainfuck program would emit both its own output and a
    // meaningless int. That avoided the double-print at the cost of making one
    // program shape INEXPRESSIBLE: an ALGOL program that both prints and has a
    // meaningful result got its result silently discarded, so the matrix could
    // assert its stdout or its exit value but never both.
    //
    // Separate channels fix it without a conditional. stdout is exclusively the
    // program's own output; stderr carries the result; and the process exit
    // status stays free to mean what it always meant — a crash — which is what
    // the runner's trap detection keys on. `Environment.ExitCode` would have
    // collided with exactly that.
    //
    // The sentinels matter because stderr is not guaranteed to be ours alone:
    // the .NET host can write diagnostics there. Bracketing lets the runner
    // extract the value instead of parsing whatever happens to be present.
    //
    // The writer is fetched before each `Write` so no local slot is needed, and
    // the entry call sits between the opening and closing markers.
    let _ = writeln!(il, "  .method public static void Run() cil managed {{");
    let _ = writeln!(il, "    .entrypoint");
    let _ = writeln!(il, "    .maxstack 2");
    let err = "call class [System.Runtime]System.IO.TextWriter \
[System.Console]System.Console::get_Error()";
    let write_str =
        "callvirt instance void [System.Runtime]System.IO.TextWriter::Write(string)";
    let write_int =
        "callvirt instance void [System.Runtime]System.IO.TextWriter::Write(int32)";
    // LANG83 PR5b: `input_str` reads one char per input byte. `ReadLine`
    // decodes with `Console.InputEncoding` (UTF-8 on CI), which would turn the
    // input byte 0xFF into U+FFFD; Latin-1 maps each byte to the char of the
    // same value. Set before the entry runs, so `Console.In` is created with it.
    if module_uses_builtin(module, "input_str") {
        let _ = writeln!(
            il,
            "    call class [System.Runtime]System.Text.Encoding [System.Runtime]System.Text.Encoding::get_Latin1()"
        );
        let _ = writeln!(
            il,
            "    call void [System.Console]System.Console::set_InputEncoding(class [System.Runtime]System.Text.Encoding)"
        );
    }
    let _ = writeln!(il, "    {err}");
    let _ = writeln!(il, "    ldstr \"<<EXIT>>\"");
    let _ = writeln!(il, "    {write_str}");
    let _ = writeln!(il, "    {err}");
    let _ = writeln!(il, "    call int32 {asm}Program::MccarthyEntry()");
    let _ = writeln!(il, "    {write_int}");
    let _ = writeln!(il, "    {err}");
    let _ = writeln!(il, "    ldstr \"<</EXIT>>\"");
    let _ = writeln!(il, "    {write_str}");
    let _ = writeln!(il, "    ret");
    let _ = writeln!(il, "  }}");
    let _ = writeln!(il, "}}");
    Ok(il)
}

/// Emit one static `.method` for IIR function `f`.
/// Collect every distinct module-global name (read or written) into a map
/// `name → ("G_N", CIL type)`, numbered in first-seen order across all functions
/// (LANG-FULL E6 layer 1). Field names are index-based so an arbitrary source
/// identifier can never form an invalid or colliding CIL field name.
fn collect_global_fields(module: &IIRModule) -> HashMap<String, (String, &'static str)> {
    let mut map: HashMap<String, (String, &'static str)> = HashMap::new();
    for f in &module.functions {
        let mut types: HashMap<&str, &str> = f
            .params
            .iter()
            .map(|(name, ty)| (name.as_str(), ty.as_str()))
            .collect();
        for i in &f.instructions {
            if let Some(dest) = &i.dest {
                types.insert(dest, &i.type_hint);
            }
            if i.op == "global_load" || i.op == "global_store" {
                if let Some(Operand::Str(name)) = i.srcs.first() {
                    if !map.contains_key(name) {
                        let field = format!("G_{}", map.len());
                        let type_hint = if i.op == "global_load" {
                            i.type_hint.as_str()
                        } else {
                            match i.srcs.get(1) {
                                Some(Operand::Var(value)) => {
                                    types.get(value.as_str()).copied().unwrap_or("i64")
                                }
                                _ => "i64",
                            }
                        };
                        let field_ty = if is_array_type(type_hint) || type_hint == "str" {
                            cil_local_type(type_hint)
                        } else {
                            "int64"
                        };
                        map.insert(name.clone(), (field, field_ty));
                    }
                }
            }
        }
    }
    map
}

/// Resolve the `G_N` field name for the string-literal global name at
/// `instr.srcs[0]`. The name must be an `Operand::Str` (never a register) and
/// must have been collected into the module's global map.
fn global_field<'a>(
    globals: &'a HashMap<String, (String, &'static str)>,
    instr: &IIRInstr,
    fn_name: &str,
    op: &str,
) -> Result<(&'a str, &'static str), IIRClrError> {
    let name = match instr.srcs.first() {
        Some(Operand::Str(s)) => s,
        _ => return Err(IIRClrError::InvalidOperand {
            function: fn_name.to_string(),
            detail: format!("{op} expects a string-literal global name at srcs[0]"),
        }),
    };
    globals
        .get(name)
        .map(|(field, field_ty)| (field.as_str(), *field_ty))
        .ok_or_else(|| IIRClrError::InvalidOperand {
            function: fn_name.to_string(),
            detail: format!("{op}: global {name:?} was not collected (internal error)"),
        })
}

/// Does `op` end its basic block with **no** fall-through edge?
///
/// `ret`/`ret_void` leave the method, `jmp` always goes to its label and
/// `trap` ends in a CIL `throw`.  Conditional jumps (`jmp_if_true`,
/// `jmp_if_false`) do fall through, so they are *not* listed.
fn is_unconditional_terminator(op: &str) -> bool {
    matches!(op, "ret" | "ret_void" | "jmp" | "trap")
}

/// The instructions of `f` that control flow can actually reach, in order.
///
/// # Why unreachable IL must not be emitted (CLR stack-state verification)
///
/// CIL has no basic blocks: a method is one flat byte stream, and the verifier
/// (and the JIT's importer) walks it assuming the evaluation stack is *empty
/// at the start of every instruction that follows an unconditional
/// transfer* (`ret`, `br`, `throw`) unless a forward branch has already
/// recorded a stack state for it.  Straight-line code after a terminator is
/// therefore not "skipped harmlessly": it is still imported, and if it is the
/// tail of the method the importer reaches the end of the stream with no
/// terminator at all ("falling off the end of the method"), which the runtime
/// rejects with `InvalidProgramException`.  `ilasm` happily assembles it, so
/// only a real `dotnet` run notices.
///
/// ```text
///   fn main() -> u8 { return 1; let d: u8 = 2; }
///
///       ldc.i4.1        ; push 1
///       ret             ; <- unconditional terminator
///       ldc.i4.2        ; dead: no edge leads here
///       stloc 1
///   }                   ; <- method ends without `ret`: invalid program
/// ```
///
/// The fix is to not emit what nothing can run.  Reachability on the flat
/// instruction list is a small fixed point:
///
/// 1. instruction 0 is reachable;
/// 2. the instruction after a reachable `i` is reachable unless `i` is an
///    unconditional terminator (see [`is_unconditional_terminator`]);
/// 3. a `label` is reachable if the instruction before it falls through *or*
///    some **reachable** `jmp`/`jmp_if_*` names it.
///
/// Rule 3 is why labels are kept when a live branch targets them even though
/// the code before them is dead (`return` inside an `if` arm followed by the
/// `else` label), and why a label whose only referrers are themselves dead is
/// dropped together with its block.  Reachable code is never altered.
fn reachable_instructions(f: &IIRFunction) -> Vec<&IIRInstr> {
    let instrs = &f.instructions;
    let mut label_at: HashMap<&str, usize> = HashMap::new();
    for (i, instr) in instrs.iter().enumerate() {
        if instr.op == "label" {
            if let Some(Operand::Var(name)) = instr.srcs.first() {
                label_at.entry(name.as_str()).or_insert(i);
            }
        }
    }
    let mut live = vec![false; instrs.len()];
    let mut work: Vec<usize> = Vec::new();
    if !instrs.is_empty() {
        work.push(0);
    }
    while let Some(start) = work.pop() {
        let mut i = start;
        // Walk one straight-line run, queueing branch targets as we pass them.
        while i < instrs.len() && !live[i] {
            live[i] = true;
            let instr = &instrs[i];
            let target = match instr.op.as_str() {
                "jmp" => instr.srcs.first(),
                "jmp_if_true" | "jmp_if_false" => instr.srcs.get(1),
                _ => None,
            };
            if let Some(Operand::Var(name)) = target {
                if let Some(&at) = label_at.get(name.as_str()) {
                    work.push(at);
                }
            }
            if is_unconditional_terminator(&instr.op) {
                break;
            }
            i += 1;
        }
    }
    instrs.iter().zip(live).filter_map(|(instr, l)| l.then_some(instr)).collect()
}

fn emit_method(
    il: &mut String,
    module: &IIRModule,
    f: &IIRFunction,
    asm: &str,
    globals: &HashMap<String, (String, &'static str)>,
) -> Result<(), IIRClrError> {
    let is_entry = f.name == entry_name(module);
    // The entry's CIL name is the fixed, safe `MccarthyEntry`; a hoisted function's
    // name is emitted verbatim, so validate it (injection guard).
    let method_name = if is_entry {
        "MccarthyEntry".to_string()
    } else {
        checked_cil_ident(&f.name, &f.name)?
    };
    let ret_ty = cil_ret_type(module, f);
    let regs = FnRegs::build(f);

    // Method signature: parameters as `<ty> A_<i>` (the name is cosmetic — the body
    // addresses them by `ldarg <i>`).
    let sig: Vec<String> = f
        .params
        .iter()
        .enumerate()
        .map(|(i, (_, pty))| format!("{} A_{i}", cil_local_type(pty)))
        .collect();
    let _ = writeln!(
        il,
        "  .method public static {ret_ty} {method_name}({}) cil managed {{",
        sig.join(", ")
    );

    // A `call` pushes all its arguments before the call instruction, so the stack
    // can grow to (arg count + a little working space). Keep a floor of 8 (covers
    // the predicate/cons idioms) and grow for arg-heavy calls.
    let max_call_args = f
        .instructions
        .iter()
        .filter(|i| i.op == "call")
        .map(|i| i.srcs.len().saturating_sub(1))
        .max()
        .unwrap_or(0);
    let _ = writeln!(il, "    .maxstack {}", 8usize.max(max_call_args + 2));

    // TryParse writes through a managed address. Scratch locals keep this safe
    // even when the IIR destination is an argument rather than a local slot.
    let input_i32_slot = regs.local_tys.len();
    let input_i64_slot = input_i32_slot + 1;
    let mut local_tys = regs.local_tys.clone();
    if f.instructions.iter().any(|i| i.op == "call_builtin"
        && matches!(i.srcs.first(), Some(Operand::Var(name)) if name == "input_i64")) {
        local_tys.extend(["int32", "int64"]);
    }
    if !local_tys.is_empty() {
        let locals: Vec<String> = local_tys.iter().enumerate()
            .map(|(i, ty)| format!("{ty} V_{i}")).collect();
        let _ = writeln!(il, "    .locals init ({})", locals.join(", "));
    }

    // LANG83 PR1b: internal branch labels for the floor-division guards,
    // numbered per function (`'<prefix><n>'`; quoted like every IIR label).
    //
    // The labels must be unforgeable: IIR labels share the CIL label namespace,
    // so a user label (or a branch to one) spelled `__lang83_1` would collide
    // with an internal one. The prefix is `k` underscores then `lang83_`,
    // with `k` one more than the longest leading-underscore run of any name
    // the function mentions that continues with `lang83_` (and at least 2).
    // A name starts with `"_"×k + "lang83_"` only if its leading underscore
    // run is exactly `k`, so no user label or branch target can equal
    // `<prefix><n>`. One linear pass — a growing-prefix search would rescan
    // every name per extra `_` and go super-linear on hostile label sets.
    // (Every `Var` operand is checked, a superset of the label names, so the
    // rule needs no list of which ops take labels.)
    let longest_underscore_run = f.instructions.iter()
        .flat_map(|i| i.srcs.iter())
        .filter_map(|s| match s { Operand::Var(n) => Some(n.as_str()), _ => None })
        .filter_map(|n| {
            let run = n.bytes().take_while(|&b| b == b'_').count();
            n[run..].starts_with("lang83_").then_some(run)
        })
        .max()
        .unwrap_or(0);
    let lang83_prefix = format!("{}lang83_", "_".repeat((longest_underscore_run + 1).max(2)));
    let mut lang83_labels = 0usize;
    let mut lang83_label = || {
        lang83_labels += 1;
        format!("'{lang83_prefix}{lang83_labels}'")
    };
    for instr in reachable_instructions(f) {
        match instr.op.as_str() {
            // ── LANG83 PR1b: `trap "<kind>"` ────────────────────────────────
            //
            //   call TextWriter Console::get_Out(); callvirt TextWriter::Flush()
            //   ldstr "<kind>"; newobj Exception::.ctor(string); throw
            //
            // Uncaught, CoreCLR prints `Unhandled exception. System.Exception:
            // <kind>` on stderr and exits non-zero — after the flush.
            "trap" => {
                let kind = match instr.srcs.as_slice() {
                    [Operand::Str(k)] if interpreter_ir::exception_kind::is_trap_kind(k) => k,
                    other => {
                        return Err(IIRClrError::InvalidOperand {
                            function: f.name.clone(),
                            detail: format!("trap requires srcs = [Operand::Str(registered trap kind)], got {other:?}"),
                        })
                    }
                };
                emit_lang83_trap(il, &f.name, kind)?;
            }
            // ── LANG83 PR1b: `i64_div_floor` / `i64_mod_floor` ───────────────
            //
            // CIL `div` throws `DivideByZeroException` for a zero divisor and
            // `div`/`rem` throw `OverflowException` for `MIN / -1` — neither is a
            // LANG83 trap — so both edges are branched around first:
            //
            //     ld b; ldc.i8 0; bne.un NZ;  <trap Trap.DivZero>
            //   NZ:
            //     ld b; ldc.i8 -1; bne.un OK
            //       div: ld a; ldc.i8 MIN; bne.un OK; <trap Trap.Overflow>
            //       mod: ldc.i8 0; st dest; br DONE        (MIN mod -1 = 0)
            //   OK:
            //     ld a; ld b; div|rem                       ; truncating q | r
            //     adj = (a rem b) ^ b < 0  &  (a rem b) != 0   ; int32 0/1
            //     div: conv.i8 adj; sub                      ; q - adj
            //     mod: conv.i8 adj; ld b; mul; add           ; r + adj*b
            //     st dest
            //   DONE:
            "i64_div_floor" | "i64_mod_floor" => {
                use interpreter_ir::exception_kind::{TRAP_DIV_ZERO, TRAP_OVERFLOW};
                let want_mod = instr.op == "i64_mod_floor";
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: format!("{} must have a dest", instr.op),
                })?;
                let a = var_src(f, instr, 0, instr.op.as_str())?;
                let b = var_src(f, instr, 1, instr.op.as_str())?;
                if regs.home(dest)?.ty != "int64" {
                    return Err(IIRClrError::InvalidOperand {
                        function: f.name.clone(),
                        detail: format!("{} needs an int64 dest (it is defined on i64)", instr.op),
                    });
                }
                let (nonzero, ok, done) = (lang83_label(), lang83_label(), lang83_label());
                load_var_as(il, &regs, b, "int64")?;
                let _ = writeln!(il, "    ldc.i8 0");
                let _ = writeln!(il, "    bne.un {nonzero}");
                emit_lang83_trap(il, &f.name, TRAP_DIV_ZERO)?;
                let _ = writeln!(il, "  {nonzero}:");
                load_var_as(il, &regs, b, "int64")?;
                let _ = writeln!(il, "    ldc.i8 -1");
                let _ = writeln!(il, "    bne.un {ok}");
                if want_mod {
                    let _ = writeln!(il, "    ldc.i8 0");
                    store_var_from(il, &regs, dest, "int64")?;
                    let _ = writeln!(il, "    br {done}");
                } else {
                    load_var_as(il, &regs, a, "int64")?;
                    let _ = writeln!(il, "    ldc.i8 {}", i64::MIN);
                    let _ = writeln!(il, "    bne.un {ok}");
                    emit_lang83_trap(il, &f.name, TRAP_OVERFLOW)?;
                }
                let _ = writeln!(il, "  {ok}:");
                load_var_as(il, &regs, a, "int64")?;
                load_var_as(il, &regs, b, "int64")?;
                let _ = writeln!(il, "    {}", if want_mod { "rem" } else { "div" });
                // adj, part 1: sign(r) != sign(b)  ⇔  (r ^ b) < 0
                load_var_as(il, &regs, a, "int64")?;
                load_var_as(il, &regs, b, "int64")?;
                let _ = writeln!(il, "    rem");
                load_var_as(il, &regs, b, "int64")?;
                let _ = writeln!(il, "    xor");
                let _ = writeln!(il, "    ldc.i8 0");
                let _ = writeln!(il, "    clt");
                // adj, part 2: r != 0
                load_var_as(il, &regs, a, "int64")?;
                load_var_as(il, &regs, b, "int64")?;
                let _ = writeln!(il, "    rem");
                let _ = writeln!(il, "    ldc.i8 0");
                let _ = writeln!(il, "    ceq");
                let _ = writeln!(il, "    ldc.i4.0");
                let _ = writeln!(il, "    ceq");
                let _ = writeln!(il, "    and");
                let _ = writeln!(il, "    conv.i8");
                if want_mod {
                    load_var_as(il, &regs, b, "int64")?;
                    let _ = writeln!(il, "    mul");
                    let _ = writeln!(il, "    add");
                } else {
                    let _ = writeln!(il, "    sub");
                }
                store_var_from(il, &regs, dest, "int64")?;
                let _ = writeln!(il, "  {done}:");
            }
            // ── LANG83 PR4: overflow-checked arithmetic ──────────────────────
            //
            // CIL's `add.ovf`/`sub.ovf`/`mul.ovf` throw `OverflowException`,
            // which is not a LANG83 trap (no kind, no `Console.Out` flush);
            // turning it into one needs a `.try`/`catch` region, which this
            // path has never emitted and CoreCLR checks more strictly than
            // `ilasm`. So, like the floor ops above, the overflow condition is
            // branched around first, with the evaluation stack empty at every
            // branch and label, and the plain wrapping instruction runs last:
            //
            //   add:  ((a ^ (a+b)) & (b ^ (a+b))) >= 0 → OK    else trap
            //   sub:  ((a ^ b) & (a ^ (a-b))) >= 0     → OK    else trap
            //   neg:  a != MIN                          → OK    else trap
            //   mul:  a != -1 || b != MIN               → CHK   else trap
            //   CHK:  a == 0 || (a*b) / a == b           → OK    else trap
            //   OK:   ld a; [ld b]; add|sub|mul|neg; st dest
            //
            // The `-1 × MIN` guard also keeps the check's own `div` from ever
            // seeing `MIN / -1`, which would throw.
            "i64_add_ovf" | "i64_sub_ovf" | "i64_mul_ovf" | "i64_neg_ovf" => {
                use interpreter_ir::exception_kind::TRAP_OVERFLOW;
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: format!("{} must have a dest", instr.op),
                })?;
                let unary = instr.op == "i64_neg_ovf";
                let a = var_src(f, instr, 0, instr.op.as_str())?;
                let b = if unary { a } else { var_src(f, instr, 1, instr.op.as_str())? };
                if regs.home(dest)?.ty != "int64" {
                    return Err(IIRClrError::InvalidOperand {
                        function: f.name.clone(),
                        detail: format!("{} needs an int64 dest (it is defined on i64)", instr.op),
                    });
                }
                let ok = lang83_label();
                match instr.op.as_str() {
                    "i64_add_ovf" | "i64_sub_ovf" => {
                        let arith = if instr.op == "i64_add_ovf" { "add" } else { "sub" };
                        if arith == "add" {
                            // (a ^ r) & (b ^ r)
                            load_var_as(il, &regs, a, "int64")?;
                            load_var_as(il, &regs, a, "int64")?;
                            load_var_as(il, &regs, b, "int64")?;
                            let _ = writeln!(il, "    add");
                            let _ = writeln!(il, "    xor");
                            load_var_as(il, &regs, b, "int64")?;
                            load_var_as(il, &regs, a, "int64")?;
                            load_var_as(il, &regs, b, "int64")?;
                            let _ = writeln!(il, "    add");
                            let _ = writeln!(il, "    xor");
                        } else {
                            // (a ^ b) & (a ^ r)
                            load_var_as(il, &regs, a, "int64")?;
                            load_var_as(il, &regs, b, "int64")?;
                            let _ = writeln!(il, "    xor");
                            load_var_as(il, &regs, a, "int64")?;
                            load_var_as(il, &regs, a, "int64")?;
                            load_var_as(il, &regs, b, "int64")?;
                            let _ = writeln!(il, "    sub");
                            let _ = writeln!(il, "    xor");
                        }
                        let _ = writeln!(il, "    and");
                        let _ = writeln!(il, "    ldc.i8 0");
                        let _ = writeln!(il, "    bge {ok}");
                        emit_lang83_trap(il, &f.name, TRAP_OVERFLOW)?;
                        let _ = writeln!(il, "  {ok}:");
                        load_var_as(il, &regs, a, "int64")?;
                        load_var_as(il, &regs, b, "int64")?;
                        let _ = writeln!(il, "    {arith}");
                    }
                    "i64_neg_ovf" => {
                        load_var_as(il, &regs, a, "int64")?;
                        let _ = writeln!(il, "    ldc.i8 {}", i64::MIN);
                        let _ = writeln!(il, "    bne.un {ok}");
                        emit_lang83_trap(il, &f.name, TRAP_OVERFLOW)?;
                        let _ = writeln!(il, "  {ok}:");
                        load_var_as(il, &regs, a, "int64")?;
                        let _ = writeln!(il, "    neg");
                    }
                    _ => {
                        let chk = lang83_label();
                        load_var_as(il, &regs, a, "int64")?;
                        let _ = writeln!(il, "    ldc.i8 -1");
                        let _ = writeln!(il, "    bne.un {chk}");
                        load_var_as(il, &regs, b, "int64")?;
                        let _ = writeln!(il, "    ldc.i8 {}", i64::MIN);
                        let _ = writeln!(il, "    bne.un {chk}");
                        emit_lang83_trap(il, &f.name, TRAP_OVERFLOW)?;
                        let _ = writeln!(il, "  {chk}:");
                        load_var_as(il, &regs, a, "int64")?;
                        let _ = writeln!(il, "    ldc.i8 0");
                        let _ = writeln!(il, "    beq {ok}");
                        load_var_as(il, &regs, a, "int64")?;
                        load_var_as(il, &regs, b, "int64")?;
                        let _ = writeln!(il, "    mul");
                        load_var_as(il, &regs, a, "int64")?;
                        let _ = writeln!(il, "    div");
                        load_var_as(il, &regs, b, "int64")?;
                        let _ = writeln!(il, "    beq {ok}");
                        emit_lang83_trap(il, &f.name, TRAP_OVERFLOW)?;
                        let _ = writeln!(il, "  {ok}:");
                        load_var_as(il, &regs, a, "int64")?;
                        load_var_as(il, &regs, b, "int64")?;
                        let _ = writeln!(il, "    mul");
                    }
                }
                store_var_from(il, &regs, dest, "int64")?;
            }
            // str_const <dest> = Str(s)  ->  ldstr "..."; st<dest>
            //
            // LANG-FULL E4 first managed foothold: Dartmouth BASIC string
            // literal PRINT lowers to `str_const` + `print_str`; literal
            // string length, equality, ordering, and append lower to `str_len`,
            // `str_eq`, `str_cmp`, and `str_concat`. These map naturally to CoreCLR's
            // `System.String`.
            // The richer byte-oriented string algebra remains deliberately
            // unsupported here until the representation is specified for
            // non-ASCII and byte indexing.
            "str_const" => {
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: "str_const must have a dest".to_string(),
                })?;
                // A `Str` or raw-byte `Bytes` literal: any bytes, one char
                // per byte (LANG83 PR5b; this accepted printable ASCII only).
                let literal = match instr.srcs.first() {
                    Some(lit @ (Operand::Str(_) | Operand::Bytes(_))) => {
                        cil_byte_string_literal(&f.name, lit.as_lit_bytes().unwrap_or_default())?
                    }
                    other => {
                        return Err(IIRClrError::InvalidOperand {
                            function: f.name.clone(),
                            detail: format!("str_const expects a string literal, got {other:?}"),
                        })
                    }
                };
                let _ = writeln!(il, "    ldstr {literal}");
                store_var(il, &regs, dest)?;
            }
            // str_concat <dest>, <left>, <right>  ->  System.String::Concat(string,string)
            "str_concat" => {
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: "str_concat must have a dest".to_string(),
                })?;
                let left = var_src(f, instr, 0, "str_concat")?;
                let right = var_src(f, instr, 1, "str_concat")?;
                // LANG83 PR5a: the module's string ceiling, checked before the
                // new string exists, on lengths widened to int64 (no wrap):
                //   ld a; get_Length; conv.i8; ld b; get_Length; conv.i8; add
                //   ldc.i8 <ceiling>; ble.un OK; <trap Trap.Overflow>
                // OK:
                let ok = lang83_label();
                emit_string_length_i8(il, &regs, left)?;
                emit_string_length_i8(il, &regs, right)?;
                let _ = writeln!(il, "    add");
                let _ = writeln!(il, "    ldc.i8 {}", module.str_ceiling());
                let _ = writeln!(il, "    ble.un {ok}");
                emit_lang83_trap(il, &f.name, interpreter_ir::exception_kind::TRAP_OVERFLOW)?;
                let _ = writeln!(il, "  {ok}:");
                load_var(il, &regs, left)?;
                load_var(il, &regs, right)?;
                let _ = writeln!(
                    il,
                    "    call string [System.Runtime]System.String::Concat(string, string)"
                );
                store_var(il, &regs, dest)?;
            }
            // str_slice <dest>, <src>, <start>, <end>
            //     -> System.String::Substring(start, end - start)
            "str_slice" => {
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: "str_slice must have a dest".to_string(),
                })?;
                let src = var_src(f, instr, 0, "str_slice")?;
                let start = var_src(f, instr, 1, "str_slice")?;
                let end = var_src(f, instr, 2, "str_slice")?;
                // LANG83 PR5a: `0 <= start <= end <= len` on the full int64
                // values, BEFORE the narrowing below. Two unsigned compares cover
                // it: `end >u len` rejects a negative or too-large end, and then
                // `start >u end` rejects a negative start or a backwards range.
                //   ld end:i8; ld src; get_Length; conv.i8; bgt.un TRAP
                //   ld start:i8; ld end:i8; bgt.un TRAP; br OK
                // TRAP: <trap Trap.Bounds>
                // OK:
                let (trap, ok) = (lang83_label(), lang83_label());
                load_var_as(il, &regs, end, "int64")?;
                emit_string_length_i8(il, &regs, src)?;
                let _ = writeln!(il, "    bgt.un {trap}");
                load_var_as(il, &regs, start, "int64")?;
                load_var_as(il, &regs, end, "int64")?;
                let _ = writeln!(il, "    bgt.un {trap}");
                let _ = writeln!(il, "    br {ok}");
                let _ = writeln!(il, "  {trap}:");
                emit_lang83_trap(il, &f.name, interpreter_ir::exception_kind::TRAP_BOUNDS)?;
                let _ = writeln!(il, "  {ok}:");
                // `Substring(int32, int32)` is an int32-argument method, so both
                // offsets are narrowed at the boundary; the check above has
                // proved both lie in [0, len], so the narrowing is exact.
                load_var(il, &regs, src)?;
                load_var_as(il, &regs, start, "int32")?;
                load_var_as(il, &regs, end, "int32")?;
                load_var_as(il, &regs, start, "int32")?;
                let _ = writeln!(il, "    sub");
                let _ = writeln!(
                    il,
                    "    callvirt instance string [System.Runtime]System.String::Substring(int32, int32)"
                );
                store_var(il, &regs, dest)?;
            }
            // str_len <dest>, <src>  ->  System.String::get_Length()
            //
            // The v1 literal slice accepts only printable ASCII strings, so
            // CLR's UTF-16 character count is byte-identical to the E4 byte
            // length.
            "str_len" => {
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: "str_len must have a dest".to_string(),
                })?;
                let src = var_src(f, instr, 0, "str_len")?;
                load_var(il, &regs, src)?;
                let _ = writeln!(
                    il,
                    "    callvirt instance int32 [System.Runtime]System.String::get_Length()"
                );
                store_var_from(il, &regs, dest, "int32")?;
            }
            // str_index <dest>, <src>, <idx>  ->  System.String::get_Chars(idx)
            //
            // The v1 literal slice accepts only printable ASCII strings, so CLR's
            // UTF-16 char value is byte-identical to E4's indexed byte.
            "str_index" => {
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: "str_index must have a dest".to_string(),
                })?;
                let src = var_src(f, instr, 0, "str_index")?;
                let idx = var_src(f, instr, 1, "str_index")?;
                // LANG83 PR5a: `0 <= idx < len` on the full int64 index, BEFORE
                // it is narrowed to the int32 `get_Chars` takes. One unsigned
                // compare covers both ends (a negative index is a huge unsigned):
                //   ld idx:i8; ld src; get_Length; conv.i8; blt.un OK
                //   <trap Trap.Bounds>
                // OK:
                let ok = lang83_label();
                load_var_as(il, &regs, idx, "int64")?;
                emit_string_length_i8(il, &regs, src)?;
                let _ = writeln!(il, "    blt.un {ok}");
                emit_lang83_trap(il, &f.name, interpreter_ir::exception_kind::TRAP_BOUNDS)?;
                let _ = writeln!(il, "  {ok}:");
                load_var(il, &regs, src)?;
                load_var_as(il, &regs, idx, "int32")?;
                let _ = writeln!(
                    il,
                    "    callvirt instance char [System.Runtime]System.String::get_Chars(int32)"
                );
                // `get_Chars` yields a `char`, which occupies an `int32` stack slot.
                store_var_from(il, &regs, dest, "int32")?;
            }
            // str_eq <dest>, <left>, <right>  ->  System.String::Equals(string,string)
            "str_eq" => {
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: "str_eq must have a dest".to_string(),
                })?;
                let left = var_src(f, instr, 0, "str_eq")?;
                let right = var_src(f, instr, 1, "str_eq")?;
                load_var(il, &regs, left)?;
                load_var(il, &regs, right)?;
                let _ = writeln!(
                    il,
                    "    call bool [System.Runtime]System.String::Equals(string, string)"
                );
                // A `bool` result occupies an `int32` stack slot.
                store_var_from(il, &regs, dest, "int32")?;
            }
            // str_cmp <dest>, <left>, <right>
            //     -> Math.Sign(String.CompareOrdinal(left, right))
            "str_cmp" => {
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: "str_cmp must have a dest".to_string(),
                })?;
                let left = var_src(f, instr, 0, "str_cmp")?;
                let right = var_src(f, instr, 1, "str_cmp")?;
                load_var(il, &regs, left)?;
                load_var(il, &regs, right)?;
                let _ = writeln!(
                    il,
                    "    call int32 [System.Runtime]System.String::CompareOrdinal(string, string)"
                );
                let _ = writeln!(il, "    call int32 [System.Runtime]System.Math::Sign(int32)");
                store_var_from(il, &regs, dest, "int32")?;
            }
            // print_str <src>  ->  __iir_write_bytes(string) (LANG83 PR5b: one
            // byte per char; Console.Write(string) encoded with the console's
            // encoding, so U+00E9 came out as C3 A9)
            "print_str" => {
                if instr.dest.is_some() {
                    return Err(IIRClrError::InvalidOperand {
                        function: f.name.clone(),
                        detail: "print_str is a side-effecting op and must not have a dest".into(),
                    });
                }
                let src = var_src(f, instr, 0, "print_str")?;
                load_var(il, &regs, src)?;
                let _ = writeln!(il, "    call void {asm}Program::{WRITE_BYTES_METHOD}(string)");
            }
            // const <dest> = Int(n)  →  ldc.i4 n / ldc.i8 n; st<dest>
            //
            // CLR-int64: the opcode follows the **destination local's** width.
            // An `int64` local takes `ldc.i8` and the full 64-bit literal range;
            // an `int32` local keeps `ldc.i4` and still **refuses** — loudly —
            // any literal that does not fit. That refusal is not weakened here:
            // it now only fires for a genuinely 32-bit destination, where
            // emitting the literal at all would mean truncating it.
            //
            // A `const` whose *result type* is a reference (`ref<…>`) is the
            // McCarthy **nil** — an empty list is a null `object[]`. The structural
            // `COND` lowering emits `const <r> = 0 : ref<LispyPair>` for the
            // fall-through when no clause matched. Storing an `int32` into an
            // object-typed local is ill-typed CIL, so emit a genuine `ldnull` (the
            // canonical nil), never `ldc.i4 0`. (Mirrors the binary emitter.)
            "const" => {
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: "const must have a dest".to_string(),
                })?;
                if instr.type_hint.starts_with("ref<") {
                    match instr.srcs.first() {
                        Some(Operand::Int(0)) | None => {}
                        other => {
                            return Err(IIRClrError::InvalidOperand {
                                function: f.name.clone(),
                                detail: format!(
                                    "const of reference type {:?} must be nil (0), got {other:?}",
                                    instr.type_hint
                                ),
                            })
                        }
                    }
                    let _ = writeln!(il, "    ldnull");
                    store_var(il, &regs, dest)?;
                } else if let Some(Operand::Float(v)) = instr.srcs.first() {
                    // ALGOL `real` literal (LANG-FULL E3): push an IEEE-754 float.
                    // We emit the *raw little-endian bytes* (`ldc.r8 (b0 b1 … b7)`)
                    // rather than a decimal so the constant round-trips bit-exactly
                    // — a decimal like `0.1` would be re-parsed by ilasm and could
                    // differ from the IIR value. `f32` uses the 4-byte `ldc.r4`.
                    if instr.type_hint == "f32" {
                        let bytes = (*v as f32).to_le_bytes();
                        let hex: Vec<String> = bytes.iter().map(|b| format!("{b:02X}")).collect();
                        let _ = writeln!(il, "    ldc.r4 ({})", hex.join(" "));
                    } else {
                        let bytes = v.to_le_bytes();
                        let hex: Vec<String> = bytes.iter().map(|b| format!("{b:02X}")).collect();
                        let _ = writeln!(il, "    ldc.r8 ({})", hex.join(" "));
                    }
                    store_var(il, &regs, dest)?;
                } else {
                    let n = match instr.srcs.first() {
                        Some(Operand::Int(n)) => *n,
                        // Booleans are represented as int32 0/1 in CIL, exactly
                        // as the binary backend's `emit_ldc_i4(if *b {1} else {0})`.
                        Some(Operand::Bool(b)) => if *b { 1 } else { 0 },
                        other => {
                            return Err(IIRClrError::InvalidOperand {
                                function: f.name.clone(),
                                detail: format!("const expects an integer literal, got {other:?}"),
                            })
                        }
                    };
                    if regs.home(dest)?.ty == "int64" {
                        let _ = writeln!(il, "    ldc.i8 {n}");
                    } else {
                        let n32 = i32::try_from(n).map_err(|_| IIRClrError::InvalidOperand {
                            function: f.name.clone(),
                            detail: format!("integer literal {n} out of int32 range"),
                        })?;
                        let _ = writeln!(il, "    ldc.i4 {n32}");
                    }
                    store_var(il, &regs, dest)?;
                }
            }
            // mov <dest>, <src>  →  ld<src>; [conv]; st<dest>
            //
            // CLR-int64: a `mov` is the one op that exists purely to cross slots,
            // so it is also the commonest place the two integer widths meet — an
            // `i64` temporary copied into an `i32` accumulator, or the reverse.
            // `store_var_from` inserts the `conv.i4`/`conv.i8`.
            "mov" => {
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: "mov must have a dest".to_string(),
                })?;
                let src = var_src(f, instr, 0, "mov")?;
                let src_ty = regs.home(src)?.ty;
                load_var(il, &regs, src)?;
                store_var_from(il, &regs, dest, src_ty)?;
            }
            // ── LANG-FULL E8: int_to_real ───────────────────────────────────
            //
            // Widen an integer to a real. CIL `conv.r8` converts whatever
            // numeric is on the stack — `int32` or `int64` — to `float64`, exact
            // for every integer value, so no per-width opcode is needed. An
            // `f32` destination uses `conv.r4`.
            "int_to_real" => {
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: "int_to_real must have a dest".to_string(),
                })?;
                let src = var_src(f, instr, 0, "int_to_real")?;
                load_var(il, &regs, src)?;
                let _ = writeln!(
                    il,
                    "    {}",
                    if instr.type_hint == "f32" { "conv.r4" } else { "conv.r8" }
                );
                store_var(il, &regs, dest)?;
            }
            // ── LANG-FULL E8: real_to_int_trunc / real_to_int_floor ─────────
            //
            // Narrow a real to an integer. `real_to_int_floor` (ALGOL
            // `entier`) rounds toward −∞ first with `System.Math::Floor`;
            // `real_to_int_trunc` needs no rounding call, because the
            // conversion itself truncates toward zero.
            //
            // A value that cannot fit — NaN, ±∞, or outside the destination's
            // range — raises LANG83's typed `Trap.ConvRange` through the same
            // [`emit_lang83_trap`] sequence `Trap.DivZero` uses:
            //
            //     ld src; [call Math::Floor]; ldc.r8 LO; blt.un|ble.un TRAP
            //     ld src; [call Math::Floor]; ldc.r8 HI; blt OK
            //   TRAP:
            //     <flush Console.Out; throw Exception("Trap.ConvRange")>
            //   OK:
            //     ld src; [call Math::Floor]; conv.ovf.i8 | conv.ovf.i4; st dest
            //
            // | dest    | LO (trap if v …)          | HI (ok if v <) |
            // |---------|---------------------------|----------------|
            // | `int64` | `blt.un` −2⁶³ (inclusive) | 2⁶³            |
            // | `int32` | `ble.un` −2³¹−1           | 2³¹            |
            //
            // The `.un` branch is taken when the comparison is *unordered*,
            // so NaN goes to TRAP at the first test; ±∞ fails one bound.
            // Both bounds are exact doubles. The operand is reloaded (and
            // re-floored) for each use instead of `dup`'d, so the evaluation
            // stack is empty at every branch and label — the same shape as
            // the `Trap.DivZero` check — and no scratch local is needed.
            // The overflow-checked `conv.ovf.*` after the check can never
            // throw its untyped `OverflowException`; it stays so that a
            // wrong check would still fail closed. The destination's width
            // follows the local's type (CLR-int64): an `int64` destination
            // accepts the whole i64 range.
            "real_to_int_trunc" | "real_to_int_floor" => {
                use interpreter_ir::exception_kind::TRAP_CONV_RANGE;
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: format!("{} must have a dest", instr.op),
                })?;
                let src = var_src(f, instr, 0, &instr.op)?;
                // Push the operand, rounded toward −∞ for `real_to_int_floor`.
                let push_rounded = |il: &mut String| -> Result<(), IIRClrError> {
                    load_var(il, &regs, src)?;
                    if instr.op == "real_to_int_floor" {
                        let _ = writeln!(
                            il,
                            "    call float64 [System.Runtime]System.Math::Floor(float64)"
                        );
                    }
                    Ok(())
                };
                let wide = regs.home(dest)?.ty == "int64";
                let (lo, lo_branch, hi, conv) = if wide {
                    (-9_223_372_036_854_775_808.0_f64, "blt.un", 9_223_372_036_854_775_808.0_f64, "conv.ovf.i8")
                } else {
                    (-2_147_483_649.0_f64, "ble.un", 2_147_483_648.0_f64, "conv.ovf.i4")
                };
                // `ldc.r8 (b0 … b7)`: the exact little-endian bytes, as for
                // a `real` literal, so ilasm never re-parses the bound.
                let r8 = |x: f64| {
                    x.to_le_bytes().iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
                };
                let (trap, ok) = (lang83_label(), lang83_label());
                push_rounded(il)?;
                let _ = writeln!(il, "    ldc.r8 ({})", r8(lo));
                let _ = writeln!(il, "    {lo_branch} {trap}");
                push_rounded(il)?;
                let _ = writeln!(il, "    ldc.r8 ({})", r8(hi));
                let _ = writeln!(il, "    blt {ok}");
                let _ = writeln!(il, "  {trap}:");
                emit_lang83_trap(il, &f.name, TRAP_CONV_RANGE)?;
                let _ = writeln!(il, "  {ok}:");
                push_rounded(il)?;
                let _ = writeln!(il, "    {conv}");
                store_var(il, &regs, dest)?;
            }
            // ── AL8 sqrt + transcendentals: System.Math calls ────────────────
            //
            // `System.Math::Sqrt(float64)float64` — every .NET JIT lowers this
            // to a hardware `sqrtsd`/`fsqrt` with no P/Invoke overhead.  NaN
            // propagates; negative inputs return NaN (IEEE-754, matches VM).
            //
            // `sin`/`cos`/`exp` map directly to the .NET method names; ALGOL's
            // `ln` maps to `System.Math::Log(float64)float64` (natural log).
            "f64_sqrt" | "f64_sin" | "f64_cos" | "f64_ln" | "f64_exp"
            | "f64_atan" | "f64_tan" => {
                let dotnet_method = match instr.op.as_str() {
                    "f64_sqrt" => "Sqrt",
                    "f64_sin"  => "Sin",
                    "f64_cos"  => "Cos",
                    "f64_ln"   => "Log",
                    "f64_exp"  => "Exp",
                    "f64_atan" => "Atan",
                    "f64_tan"  => "Tan",
                    _ => unreachable!(),
                };
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: format!("{} must have a dest", instr.op),
                })?;
                let src = var_src(f, instr, 0, &instr.op.clone())?;
                load_var(il, &regs, src)?;
                let _ = writeln!(
                    il,
                    "    call float64 [System.Runtime]System.Math::{dotnet_method}(float64)"
                );
                store_var(il, &regs, dest)?;
            }
            // ── LANG83 PR6c: IEEE-754 binary64, never a trap ─────────────────
            //
            // ECMA-335 §III.3 `add`/`sub`/`mul`/`div`/`neg` on `float64`
            // follow IEEE-754 and never throw (`1.0/0.0` is `+inf`, `0.0/0.0`
            // is `NaN`; `div` throws only for INTEGER zero). `neg` flips the
            // sign, so `-0.0` survives. The sign bit is read from the raw bits:
            //
            //   f64_add d <- a, b   ldloc a; ldloc b; add; stloc d
            //   f64_sub / f64_mul / f64_div   … sub / mul / div …
            //   f64_neg d <- a      ldloc a; neg; stloc d
            //   f64_signbit d <- a  ldloc a;
            //                       call int64 BitConverter::DoubleToInt64Bits(float64);
            //                       ldc.i4.s 63; shr.un; stloc d   (0 or 1)
            //
            // Sources must live in `float64` homes and the dest in a
            // `float64` (arithmetic) or `int64` (`f64_signbit`) home: anything
            // else is a compile error here, never IL the verifier rejects.
            "f64_add" | "f64_sub" | "f64_mul" | "f64_div" | "f64_neg" | "f64_signbit" => {
                let op = instr.op.as_str();
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: format!("{op} must have a dest"),
                })?;
                let unary = matches!(op, "f64_neg" | "f64_signbit");
                let mut srcs = vec![var_src(f, instr, 0, op)?];
                if !unary {
                    srcs.push(var_src(f, instr, 1, op)?);
                }
                let want_dest = if op == "f64_signbit" { "int64" } else { "float64" };
                let bad = srcs.iter().find(|s| regs.home(s).map(|h| h.ty != "float64").unwrap_or(true));
                if bad.is_some() || regs.home(dest)?.ty != want_dest {
                    return Err(IIRClrError::InvalidOperand {
                        function: f.name.clone(),
                        detail: format!("{op} needs float64 sources and a {want_dest} dest"),
                    });
                }
                for src in &srcs {
                    load_var(il, &regs, src)?;
                }
                match op {
                    "f64_add" => { let _ = writeln!(il, "    add"); }
                    "f64_sub" => { let _ = writeln!(il, "    sub"); }
                    "f64_mul" => { let _ = writeln!(il, "    mul"); }
                    "f64_div" => { let _ = writeln!(il, "    div"); }
                    "f64_neg" => { let _ = writeln!(il, "    neg"); }
                    _ => {
                        let _ = writeln!(
                            il,
                            "    call int64 [System.Runtime]System.BitConverter::DoubleToInt64Bits(float64)"
                        );
                        let _ = writeln!(il, "    ldc.i4.s 63");
                        let _ = writeln!(il, "    shr.un");
                    }
                }
                store_var(il, &regs, dest)?;
            }
            // ── LANG83 PR7b: the language-neutral float primitives ───────────
            //
            // `f64_class` is inline and branch-free: three unsigned compares
            // of the magnitude `m` (the raw bits with bit 63 masked off),
            // each 0 or 1, summed:
            //
            //   class = (m >u 0) + (m >u 0x7FEF…F) + (m >u 0x7FF0…0)
            //           ±0 → 0   finite ≠ 0 → 1   ±Infinity → 2   NaN → 3
            //
            //   ldloc a; call int64 BitConverter::DoubleToInt64Bits(float64);
            //   ldc.i8 0x7FFF…F; and; ldc.i8 <bound>; cgt.un      (× 3, summed)
            //   add; add; conv.i8; stloc d
            //
            // (`m >u 0x7FEF…F` is `m >= +Infinity's bits`.) `f64_digits` /
            // `f64_exp10` call the class's own `__iir_f64_digits(float64)` /
            // `__iir_f64_exp10(float64)`, which share the PR6a writer's `"R"`
            // digit parse:  ldloc a; call int64 <Asm>Program::__iir_f64_digits(float64); stloc d
            "f64_class" | "f64_digits" | "f64_exp10" => {
                let op = instr.op.as_str();
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: format!("{op} must have a dest"),
                })?;
                let src = var_src(f, instr, 0, op)?;
                if regs.home(src)?.ty != "float64" || regs.home(dest)?.ty != "int64" {
                    return Err(IIRClrError::InvalidOperand {
                        function: f.name.clone(),
                        detail: format!("{op} needs a float64 source and an int64 dest"),
                    });
                }
                if op == "f64_class" {
                    for bound in ["0", "9218868437227405311", "9218868437227405312"] {
                        load_var(il, &regs, src)?;
                        let _ = writeln!(
                            il,
                            "    call int64 [System.Runtime]System.BitConverter::DoubleToInt64Bits(float64)"
                        );
                        let _ = writeln!(il, "    ldc.i8 9223372036854775807");
                        let _ = writeln!(il, "    and");
                        let _ = writeln!(il, "    ldc.i8 {bound}");
                        let _ = writeln!(il, "    cgt.un");
                    }
                    let _ = writeln!(il, "    add");
                    let _ = writeln!(il, "    add");
                    let _ = writeln!(il, "    conv.i8");
                } else {
                    load_var(il, &regs, src)?;
                    let _ = writeln!(il, "    call int64 {asm}Program::__iir_{op}(float64)");
                }
                store_var(il, &regs, dest)?;
            }
            // ── BA-pow: two-argument pow(base, exp) via System.Math::Pow ─────
            //
            // `System.Math::Pow(float64,float64)float64` — the CLR JIT lowers
            // this to the FPU/SSE pow path.  NaN propagates per IEEE-754.
            "f64_pow" => {
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: "f64_pow must have a dest".to_string(),
                })?;
                let base = var_src(f, instr, 0, "f64_pow")?;
                let exp_ = var_src(f, instr, 1, "f64_pow")?;
                load_var(il, &regs, base)?;
                load_var(il, &regs, exp_)?;
                let _ = writeln!(
                    il,
                    "    call float64 [System.Runtime]System.Math::Pow(float64, float64)"
                );
                store_var(il, &regs, dest)?;
            }
            // ret <src>  →  ld<src>; [conv]; ret
            //
            // CLR-int64: the value must leave at the method's **declared** return
            // width. The entry method always returns `int32` (the launcher writes
            // it to stderr as an `int32`), so an entry whose result rides an
            // `int64` local narrows here with `conv.i4` — exactly the point where
            // a 64-bit computation meets a 32-bit process result.
            "ret" => {
                let src = var_src(f, instr, 0, "ret")?;
                let src_ty = regs.home(src)?.ty;
                load_var(il, &regs, src)?;
                emit_width_conv(il, src_ty, ret_ty);
                let _ = writeln!(il, "    ret");
            }
            // ret_void → a bare `ret` with nothing on the stack (the method's
            // CIL signature is `void`, see `cil_ret_type`).  Oct's void
            // functions (`fn bump() { … }`) end here.
            //
            // The one exception is the **entry**. Whatever the IIR `main`
            // declares, `cil_ret_type` gives `MccarthyEntry` the fixed `int32`
            // signature the launcher (`Run`) calls and prints. A void `main`
            // (Perl's `print` program: a statement list ending in `ret_void`)
            // must therefore still leave one `int32` on the stack, or the CLR
            // verifier rejects the method outright:
            //
            // | method's CIL return | `ret_void` lowers to | stack at `ret` |
            // |---------------------|----------------------|----------------|
            // | `void` (helper)     | `ret`                | empty — valid  |
            // | `int32` (entry)     | `ldc.i4.0; ret`      | one `int32`    |
            //
            // A bare `ret` in an `int32` method is "Common Language Runtime
            // detected an invalid program" (`InvalidProgramException`) at JIT
            // time — `ilasm` assembles it without complaint, so only a real
            // `dotnet` run notices. `0` is the natural result: a statement
            // program that falls off its end succeeded, like `exit(0)`.
            "ret_void" => {
                if ret_ty == "int32" {
                    let _ = writeln!(il, "    ldc.i4.0");
                }
                let _ = writeln!(il, "    ret");
            }
            // alloc <dest> : ref<LispyPair>  →  a fresh 2-element System.Object[]
            //   ldc.i4.2; newarr [System.Runtime]System.Object; st<dest>
            "alloc" => {
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: "alloc must have a dest".to_string(),
                })?;
                let _ = writeln!(il, "    ldc.i4.2");
                let _ = writeln!(il, "    newarr [System.Runtime]System.Object");
                store_var(il, &regs, dest)?;
            }
            // ── alloc_bytes <dest> <- <size>  (LM-C Brainfuck) ───────────────
            //
            // The Brainfuck tape: an `unsigned int8[]` of `size` bytes, zero-filled
            // by `newarr`. `dest` (the tape base) is an array-typed local (see
            // `FnRegs::build`); `load_byte`/`store_byte` index it directly.
            //   ld<size>; newarr [System.Runtime]System.Byte; st<dest>
            "alloc_bytes" => {
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: "alloc_bytes must have a dest".to_string(),
                })?;
                let size = var_src(f, instr, 0, "alloc_bytes")?;
                // `newarr` takes an `int32`/native-int element count, never an
                // `int64` — narrow an i64-typed size at the boundary.
                load_var_as(il, &regs, size, "int32")?;
                let _ = writeln!(il, "    newarr [System.Runtime]System.Byte");
                store_var(il, &regs, dest)?;
            }
            // ── load_byte <dest> <- <base>, <idx>  (LM-C Brainfuck) ──────────
            //
            // Read one tape cell, zero-extended to `int32`. `ldelem.u1` loads an
            // unsigned byte (so a cell value 200 reads as 200, not -56). The
            // (concretised) `int32` index addresses the array directly.
            //   ld<base>; ld<idx>; ldelem.u1; st<dest>
            "load_byte" => {
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: "load_byte must have a dest".to_string(),
                })?;
                let base = var_src(f, instr, 0, "load_byte")?;
                let idx = var_src(f, instr, 1, "load_byte")?;
                load_var(il, &regs, base)?;
                // An array index is `int32`/native int; `ldelem.u1` yields `int32`.
                load_var_as(il, &regs, idx, "int32")?;
                let _ = writeln!(il, "    ldelem.u1");
                store_var_from(il, &regs, dest, "int32")?;
            }
            // ── store_byte <base>, <idx>, <val>  (no dest; LM-C Brainfuck) ───
            //
            // Write the low byte of `val` into `tape[idx]`. `stelem.i1` truncates
            // the `int32` value to a byte, which is exactly Brainfuck's 8-bit cell
            // wrap-around (`255 + 1 == 0`).
            //   ld<base>; ld<idx>; ld<val>; stelem.i1
            "store_byte" => {
                if instr.dest.is_some() {
                    return Err(IIRClrError::InvalidOperand {
                        function: f.name.clone(),
                        detail: "store_byte must not have a dest".to_string(),
                    });
                }
                let base = var_src(f, instr, 0, "store_byte")?;
                let idx = var_src(f, instr, 1, "store_byte")?;
                let val = var_src(f, instr, 2, "store_byte")?;
                load_var(il, &regs, base)?;
                load_var_as(il, &regs, idx, "int32")?;
                // `stelem.i1` truncates an `int32` value to the byte cell; an i64
                // cell value narrows to `int32` first (its low byte is unchanged,
                // which is exactly Brainfuck's 8-bit wrap-around).
                load_var_as(il, &regs, val, "int32")?;
                let _ = writeln!(il, "    stelem.i1");
            }
            // ── alloc_array <dest> <- <count>  : array<T>  (LANG-FULL E5) ─────
            //
            // A fresh single-dimensional CIL array `new T[count]`, zero-filled by
            // `newarr`, bound to `dest` (an array-typed local — see `FnRegs::build`
            // via `cil_local_type`). The element System type comes from `T`.
            //   ld<count>; newarr <Elem>; st<dest>
            // ── global_load <dest> <- "g"  (LANG-FULL E6 layer 1) ────────────
            //
            // Scalar globals retain their `public static int64 G_N` field; array
            // globals use their concrete CIL array type. `ldsfld` pushes the
            // typed value, with scalar narrowing only for a 32-bit local.
            "global_load" => {
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: "global_load must have a dest".to_string(),
                })?;
                let (field, field_ty) = global_field(globals, instr, &f.name, "global_load")?;
                let dest_ty = regs.home(dest)?.ty;
                let _ = writeln!(il, "    ldsfld {field_ty} {asm}Program::{field}");
                if field_ty == "int64" {
                    // CLR-int64: a scalar global is always an `int64` field, and
                    // the receiving local may now be `int64` too — in which case
                    // `emit_width_conv` correctly emits nothing.
                    emit_width_conv(il, field_ty, dest_ty);
                } else if dest_ty != field_ty {
                    return Err(IIRClrError::InvalidOperand {
                        function: f.name.clone(),
                        detail: format!(
                            "global_load of {field_ty} field {field:?} into incompatible {dest_ty} local"
                        ),
                    });
                }
                store_var(il, &regs, dest)?;
            }
            // ── global_store "g", <val>  (no dest; LANG-FULL E6) ─────────────
            //   ld<val> ; [conv.i8 for scalar] ; stsfld <field type> <asm>Program::G_N
            "global_store" => {
                if instr.dest.is_some() {
                    return Err(IIRClrError::InvalidOperand {
                        function: f.name.clone(),
                        detail: "global_store must not have a dest".to_string(),
                    });
                }
                let (field, field_ty) = global_field(globals, instr, &f.name, "global_store")?;
                let val = var_src(f, instr, 1, "global_store")?;
                load_var(il, &regs, val)?;
                let value_ty = regs.home(val)?.ty;
                if field_ty == "int64" {
                    emit_width_conv(il, value_ty, field_ty);
                } else if value_ty != field_ty {
                    return Err(IIRClrError::InvalidOperand {
                        function: f.name.clone(),
                        detail: format!(
                            "global_store of {value_ty} local into incompatible {field_ty} field {field:?}"
                        ),
                    });
                }
                let _ = writeln!(il, "    stsfld {field_ty} {asm}Program::{field}");
            }
            "alloc_array" => {
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: "alloc_array must have a dest".to_string(),
                })?;
                let count = var_src(f, instr, 0, "alloc_array")?;
                let elem = array_elem_type(&instr.type_hint).ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: format!("alloc_array type_hint must be array<T>, got {:?}", instr.type_hint),
                })?;
                let (_, _, _, newarr_elem) = cil_array_elem(&elem).ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: format!("alloc_array element type {elem:?} is not a supported CIL array element"),
                })?;
                // `newarr` takes an `int32`/native-int element count.
                load_var_as(il, &regs, count, "int32")?;
                let _ = writeln!(il, "    newarr {newarr_elem}");
                store_var(il, &regs, dest)?;
            }
            // ── array_get <dest> <- <handle>, <idx>  : T  (LANG-FULL E5) ──────
            //
            // Read `handle[idx]`. The element op is chosen from `T` (the
            // instruction's type_hint). CoreCLR bounds-checks `ldelem` natively —
            // an out-of-range index throws `System.IndexOutOfRangeException`, which
            // is E5's trap, so no explicit guard is emitted.
            //   ld<handle>; ld<idx>; ldelem.<t>; st<dest>
            "array_get" => {
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: "array_get must have a dest".to_string(),
                })?;
                let handle = var_src(f, instr, 0, "array_get")?;
                let idx = var_src(f, instr, 1, "array_get")?;
                let (_, ldelem, _, _) =
                    checked_array_access(f, &regs, handle, &instr.type_hint, "array_get")?;
                load_var(il, &regs, handle)?;
                load_var_as(il, &regs, idx, "int32")?;
                let _ = writeln!(il, "    {ldelem}");
                // The element arrives at the element type's own width
                // (`ldelem.i8` → `int64`, `ldelem.i4` → `int32`).
                store_var_from(il, &regs, dest, cil_local_type(&instr.type_hint))?;
            }
            // ── array_set <handle>, <idx>, <val>  : T  (no dest; E5) ──────────
            //
            // Write `handle[idx] = val`. `stelem.<t>` bounds-checks natively
            // (OOB → `IndexOutOfRangeException`).
            //   ld<handle>; ld<idx>; ld<val>; stelem.<t>
            "array_set" => {
                if instr.dest.is_some() {
                    return Err(IIRClrError::InvalidOperand {
                        function: f.name.clone(),
                        detail: "array_set must not have a dest".to_string(),
                    });
                }
                let handle = var_src(f, instr, 0, "array_set")?;
                let idx = var_src(f, instr, 1, "array_set")?;
                let val = var_src(f, instr, 2, "array_set")?;
                let (_, _, stelem, _) =
                    checked_array_access(f, &regs, handle, &instr.type_hint, "array_set")?;
                load_var(il, &regs, handle)?;
                load_var_as(il, &regs, idx, "int32")?;
                // The value must arrive at the *element's* width: `stelem.i8`
                // wants `int64`, `stelem.i4` wants `int32`. Because the element
                // width comes from the same `cil_local_type` the scalar locals
                // use, an `array<i64>` stores an `i64` with no conversion at all —
                // there is no hidden truncation on the way into the array.
                load_var_as(il, &regs, val, cil_local_type(&instr.type_hint))?;
                let _ = writeln!(il, "    {stelem}");
            }
            // ── array_len <dest> <- <handle>  (LANG-FULL E5) ──────────────────
            //
            // `ldlen` pushes the array length as a `native uint`; `conv.i4` brings
            // it to the `int32` dest.
            //   ld<handle>; ldlen; conv.i4; st<dest>
            "array_len" => {
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: "array_len must have a dest".to_string(),
                })?;
                let handle = var_src(f, instr, 0, "array_len")?;
                load_var(il, &regs, handle)?;
                let _ = writeln!(il, "    ldlen");
                // `ldlen` pushes a `native uint`; convert straight to the
                // destination's own width rather than via `int32`.
                let _ = writeln!(
                    il,
                    "    {}",
                    if regs.home(dest)?.ty == "int64" { "conv.i8" } else { "conv.i4" }
                );
                store_var(il, &regs, dest)?;
            }
            // box <dest> = <src>  →  ld<src>; [box [System.Runtime]System.Int32]; st<dest>
            //
            // `box` produces a boxed `DynValue`. In the CLR value model a `ref<any>`
            // / `ref<LispyPair>` local is ALREADY a reference (`object` / `object[]`
            // — an `any` param arrives boxed at the call boundary, a `field_load`
            // result is `object`, a cons cell is `object[]`). For those, `box` is the
            // **identity** — a plain copy — exactly as on the WASM/JVM structural
            // backends. Emitting `box System.Int32` on a reference would box the
            // *pointer* as an int (E6d-6b union field: `box(object 42)` → a truncated
            // handle, not 42). Only a raw value-type source (`int32`/`int64`, e.g. an
            // E6d-2 dynamic-arithmetic result or the union tag const) is really boxed;
            // an `int64` is narrowed with `conv.i4` first.
            "box" => {
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: "box must have a dest".to_string(),
                })?;
                let src = var_src(f, instr, 0, "box")?;
                load_var(il, &regs, src)?;
                match regs.home(src)?.ty {
                    "int64" => {
                        let _ = writeln!(il, "    conv.i4");
                        let _ = writeln!(il, "    box [System.Runtime]System.Int32");
                    }
                    "int32" => {
                        let _ = writeln!(il, "    box [System.Runtime]System.Int32");
                    }
                    // A `float64`/`float32` source is a value type that is NOT an
                    // `Int32`: boxing it as one, or passing it through into an
                    // `object` slot a later `unbox.any System.Int32` trusts, is type
                    // confusion. The dynamic value model is integer-based, so `box`
                    // of a float is never emitted today — fail **closed** rather than
                    // silently mis-type it (a `box System.Double` path can be added
                    // when a float dynamic value actually exists).
                    ty @ ("float64" | "float32") => {
                        return Err(IIRClrError::InvalidOperand {
                            function: f.name.clone(),
                            detail: format!("box of a floating-point source ({ty}) is unsupported"),
                        });
                    }
                    // Already a reference (`object` / `object[]` / `string` / an
                    // array handle) — box is the identity, a plain copy.
                    _ => {}
                }
                store_var(il, &regs, dest)?;
            }
            // unbox <dest> = <src>  →  ld<src>; unbox.any [System.Runtime]System.Int32; st<dest>
            "unbox" => {
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: "unbox must have a dest".to_string(),
                })?;
                let src = var_src(f, instr, 0, "unbox")?;
                load_var(il, &regs, src)?;
                let _ = writeln!(il, "    unbox.any [System.Runtime]System.Int32");
                // `unbox.any System.Int32` yields a 32-bit value. When the
                // destination rides an `int64` local (E6d-2 dynamic arithmetic
                // works in i64), `store_var_from` widens with `conv.i8`.
                store_var_from(il, &regs, dest, "int32")?;
            }
            // field_store <arr>[<idx>] = <val>  (srcs = arr, Int(idx), val)
            //   ld<arr>; [castclass object[]]; ldc.i4 <idx>; ld<val>; stelem.ref
            //
            // If `arr` is statically typed `object` (a lambda parameter, not a
            // freshly-`alloc`-ed `object[]`), insert a `castclass object[]` so real
            // CoreCLR's `stelem.ref` sees an array on the stack.
            "field_store" => {
                let arr = var_src(f, instr, 0, "field_store")?;
                let idx = int_src(f, instr, 1, "field_store")?;
                let val = var_src(f, instr, 2, "field_store")?;
                let needs_cast = regs.home(arr)?.ty != "object[]";
                load_var(il, &regs, arr)?;
                if needs_cast {
                    let _ = writeln!(il, "    castclass object[]");
                }
                let _ = writeln!(il, "    ldc.i4 {idx}");
                load_var(il, &regs, val)?;
                let _ = writeln!(il, "    stelem.ref");
            }
            // field_load <dest> = <arr>[<idx>]  (srcs = arr, Int(idx))
            //   ld<arr>; [castclass object[]]; ldc.i4 <idx>; ldelem.ref; st<dest>
            "field_load" => {
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: "field_load must have a dest".to_string(),
                })?;
                let arr = var_src(f, instr, 0, "field_load")?;
                let idx = int_src(f, instr, 1, "field_load")?;
                let needs_cast = regs.home(arr)?.ty != "object[]";
                load_var(il, &regs, arr)?;
                if needs_cast {
                    let _ = writeln!(il, "    castclass object[]");
                }
                let _ = writeln!(il, "    ldc.i4 {idx}");
                let _ = writeln!(il, "    ldelem.ref");
                store_var(il, &regs, dest)?;
            }
            // is_null <dest> = <src>  →  ld<src>; ldnull; ceq; st<dest>
            "is_null" => {
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: "is_null must have a dest".to_string(),
                })?;
                let src = var_src(f, instr, 0, "is_null")?;
                load_var(il, &regs, src)?;
                let _ = writeln!(il, "    ldnull");
                let _ = writeln!(il, "    ceq");
                store_var_from(il, &regs, dest, "int32")?;
            }
            // ── Control flow (COND lowers to label / jmp / jmp_if_*) ──────────
            //
            // CIL labels are not opcodes — they are named positions in the byte
            // stream — so a `label` emits a `<name>:` anchor and the branches
            // reference it by name. `ilasm` resolves every name to the right offset.
            "label" => {
                let name = checked_label(f, var_src(f, instr, 0, "label")?)?;
                let _ = writeln!(il, "  {name}:");
            }
            // jmp <label>  →  br <label>
            "jmp" => {
                let label = checked_label(f, var_src(f, instr, 0, "jmp")?)?;
                let _ = writeln!(il, "    br {label}");
            }
            // jmp_if_false <cond>, <label>  →  ld<cond>; brfalse <label>
            "jmp_if_false" => {
                let cond = var_src(f, instr, 0, "jmp_if_false")?;
                let label = checked_label(f, var_src(f, instr, 1, "jmp_if_false")?)?;
                load_var(il, &regs, cond)?;
                let _ = writeln!(il, "    brfalse {label}");
            }
            // jmp_if_true <cond>, <label>  →  ld<cond>; brtrue <label>
            "jmp_if_true" => {
                let cond = var_src(f, instr, 0, "jmp_if_true")?;
                let label = checked_label(f, var_src(f, instr, 1, "jmp_if_true")?)?;
                load_var(il, &regs, cond)?;
                let _ = writeln!(il, "    brtrue {label}");
            }
            // ── call <dest> = <fn>(<args…>)  (srcs = fn_name, arg0, arg1, …) ──
            //
            // A same-module call. The callee is found by name; its CIL signature is
            // derived from its IIR params/return type. We emit a by-name
            // `call <ret> <Class>::<m>(<argtys>)` and let `ilasm` resolve the token —
            // self-recursive `LABEL` is just a method calling itself.
            "call" => {
                // A value-returning call binds a `dest`; a void call (Oct's
                // `bump()` as a statement) has `dest == None` and leaves
                // nothing on the stack — so we must NOT `store_var` afterwards.
                let dest = instr.dest.as_deref();
                let callee = var_src(f, instr, 0, "call")?;
                let callee_fn = module
                    .functions
                    .iter()
                    .find(|g| g.name == callee)
                    .ok_or_else(|| IIRClrError::UndefinedLabel {
                        function: f.name.clone(),
                        label: callee.to_string(),
                    })?;
                let callee_ret = cil_ret_type(module, callee_fn);
                let arg_tys: Vec<&'static str> = callee_fn
                    .params
                    .iter()
                    .map(|(_, t)| cil_local_type(t))
                    .collect();
                // Push arguments in order, each at the callee's **declared**
                // parameter width. A call is a hard type boundary: CoreCLR checks
                // the pushed stack types against the signature, so an `int32`
                // local feeding an `int64` parameter (or the reverse) must be
                // converted here rather than at the callee.
                for (k, src) in instr.srcs.iter().enumerate().skip(1) {
                    // `k` counts from 1 (srcs[0] is the callee name), so the
                    // parameter index is `k - 1`. A call with more arguments than
                    // the callee declares is malformed IIR; fall back to `int32`
                    // and let the emitted signature mismatch fail loudly at
                    // assembly time rather than panicking on an index.
                    let want = arg_tys.get(k - 1).copied().unwrap_or("int32");
                    match src {
                        Operand::Var(n) => load_var_as(il, &regs, n, want)?,
                        Operand::Int(n) => {
                            if want == "int64" {
                                let _ = writeln!(il, "    ldc.i8 {n}");
                            } else {
                                let n32 =
                                    i32::try_from(*n).map_err(|_| IIRClrError::InvalidOperand {
                                        function: f.name.clone(),
                                        detail: format!("call arg {n} out of int32 range"),
                                    })?;
                                let _ = writeln!(il, "    ldc.i4 {n32}");
                            }
                        }
                        Operand::Bool(b) => {
                            let _ = writeln!(il, "    ldc.i4.{}", if *b { 1 } else { 0 });
                            emit_width_conv(il, "int32", want);
                        }
                        other => {
                            return Err(IIRClrError::InvalidOperand {
                                function: f.name.clone(),
                                detail: format!("call arg[{k}] unsupported operand {other:?}"),
                            })
                        }
                    }
                }
                // Validate the callee's emitted name (the entry's fixed name is safe).
                let callee_method = if callee == entry_name(module) {
                    "MccarthyEntry".to_string()
                } else {
                    checked_cil_ident(&f.name, callee)?
                };
                let _ = writeln!(
                    il,
                    "    call {callee_ret} {asm}Program::{callee_method}({})",
                    arg_tys.join(", ")
                );
                // Bind the result only for a value-returning call; a void call
                // (`callee_ret == "void"`) pushed nothing, so there is no stack
                // value to store. The result arrives at the callee's return
                // width and is converted to the destination local's.
                if let Some(dest) = dest {
                    store_var_from(il, &regs, dest, callee_ret)?;
                }
            }
            // ── McCarthy predicate primitives (call_builtin) ──────────────────
            //
            // | builtin     | CIL |
            // |-------------|-----|
            // | `pair?`     | `ld x; isinst object[]; ldnull; ceq; ldc.i4.0; ceq` |
            // | `not`       | `ld x; ldc.i4.1; xor` |
            // | `equal?`    | `ld a; unbox.any int32; ld b; unbox.any int32; ceq` |
            // | `print_i64` | `ld val; call void Console::WriteLine(int32)`  (no dest) |
            "call_builtin" => {
                let builtin = var_src(f, instr, 0, "call_builtin")?;
                // `print_i64` is the I/O primitive Dartmouth BASIC's `PRINT` lowers to.
                // Unlike the predicate builtins it has **no dest** (it's a side effect),
                // so handle it before the dest lookup. The value is loaded and handed to
                // `System.Console.WriteLine(int32)` — the CLR analogue of the wasm
                // `env.__print_i64` host import / JVM `env.BasicRuntime.println(J)V`.
                // CLR-int64: `Console.WriteLine` is overloaded on both integer
                // widths, so pick the overload that matches the value's own
                // slot — an `int64` value prints in full instead of being
                // narrowed to fit an `int32` overload. (BASIC's `PRINT` of a
                // value beyond 2³¹ is the case this buys.)
                if builtin == "print_i64" {
                    let val = var_src(f, instr, 1, "print_i64")?;
                    let val_ty = regs.home(val)?.ty;
                    let overload = if val_ty == "int64" { "int64" } else { "int32" };
                    load_var_as(il, &regs, val, overload)?;
                    let _ = writeln!(
                        il,
                        "    call void [System.Console]System.Console::WriteLine({overload})"
                    );
                    continue;
                }
                // `putchar` — Brainfuck's `.`. Also a dest-less side effect, so handle
                // it before the dest lookup. Write the cell's low byte as a *character*
                // (not its decimal value): mask to 8 bits, widen to the 16-bit `char`,
                // and call `Console.Write(char)` — so `.` of 65 emits `A`, not `65`.
                // The CLR analogue of LLVM's libc `putchar` / wasm's `env.putchar`.
                // `write_i64` (LANG83 PR1b) — decimal, NO newline:
                // `Console.Write(int64)`, the same `Console.Out` writer as
                // `print_i64`/`putchar`/`print_str`, so the stream stays ordered.
                if builtin == "write_i64" {
                    let val = var_src(f, instr, 1, "write_i64")?;
                    load_var_as(il, &regs, val, "int64")?;
                    let _ = writeln!(
                        il,
                        "    call void [System.Console]System.Console::Write(int64)"
                    );
                    continue;
                }
                if builtin == "putchar" {
                    let val = var_src(f, instr, 1, "putchar")?;
                    // The mask, `conv.u2` and `Write(char)` are all `int32`-shaped,
                    // so an i64 cell value narrows first — its low byte, the only
                    // part a character can carry, is unchanged.
                    load_var_as(il, &regs, val, "int32")?;
                    // LANG83 PR5b: the byte as a one-char string, written by
                    // `__iir_write_bytes`. `Console.Write(char)` encoded the
                    // char with the console's encoding, so 0xFF came out as
                    // the two bytes C3 BF.
                    let _ = writeln!(il, "    ldc.i4 0xFF");
                    let _ = writeln!(il, "    and");
                    let _ = writeln!(il, "    conv.u2");
                    let _ = writeln!(
                        il,
                        "    call string [System.Runtime]System.Char::ToString(char)"
                    );
                    let _ = writeln!(il, "    call void {asm}Program::{WRITE_BYTES_METHOD}(string)");
                    continue;
                }
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: "call_builtin must have a dest".to_string(),
                })?;
                match builtin {
                    "pair?" => {
                        let arg = var_src(f, instr, 1, "pair?")?;
                        load_var(il, &regs, arg)?;
                        let _ = writeln!(il, "    isinst object[]");
                        let _ = writeln!(il, "    ldnull");
                        let _ = writeln!(il, "    ceq");
                        let _ = writeln!(il, "    ldc.i4.0");
                        let _ = writeln!(il, "    ceq");
                        store_var_from(il, &regs, dest, "int32")?;
                    }
                    "not" => {
                        let arg = var_src(f, instr, 1, "not")?;
                        // A boolean negate: the `xor` mate is `ldc.i4.1`, so the
                        // operand must be on an `int32` slot.
                        load_var_as(il, &regs, arg, "int32")?;
                        let _ = writeln!(il, "    ldc.i4.1");
                        let _ = writeln!(il, "    xor");
                        store_var_from(il, &regs, dest, "int32")?;
                    }
                    "equal?" => {
                        let a = var_src(f, instr, 1, "equal?")?;
                        let b = var_src(f, instr, 2, "equal?")?;
                        load_var(il, &regs, a)?;
                        let _ = writeln!(il, "    unbox.any [System.Runtime]System.Int32");
                        load_var(il, &regs, b)?;
                        let _ = writeln!(il, "    unbox.any [System.Runtime]System.Int32");
                        let _ = writeln!(il, "    ceq");
                        store_var_from(il, &regs, dest, "int32")?;
                    }
                    // `getchar` — Brainfuck's `,`. Read one character from stdin.
                    // `Console.Read()` returns the next char as an `int32`, or `-1` at
                    // EOF; the result is stored raw (a later `store_byte` truncates it
                    // to the 8-bit cell — EOF lands as `0xFF`, the conventional BF
                    // behaviour). The CLR analogue of libc `getchar` / wasm `env.getchar`.
                    "getchar" => {
                        let _ = writeln!(
                            il,
                            "    call int32 [System.Console]System.Console::Read()"
                        );
                        store_var_from(il, &regs, dest, "int32")?;
                    }
                    // Peek the same TextReader that Console.ReadLine consumes.
                    // EOF is -1; exceptions propagate rather than becoming EOF.
                    "input_more" => {
                        let _ = writeln!(il, "    call class [System.Runtime]System.IO.TextReader [System.Console]System.Console::get_In()");
                        let _ = writeln!(il, "    callvirt instance int32 [System.Runtime]System.IO.TextReader::Peek()");
                        let _ = writeln!(il, "    ldc.i4.m1\n    cgt");
                        store_var_from(il, &regs, dest, "int32")?;
                    }
                    // Match the destination width and the permissive numeric
                    // input contract: TryParse writes zero for null or invalid
                    // input. Its success boolean is intentionally discarded.
                    "input_i64" => {
                        let wide = regs.home(dest)?.ty == "int64";
                        let (width, prim, slot) = if wide {
                            ("Int64", "int64", input_i64_slot)
                        } else {
                            ("Int32", "int32", input_i32_slot)
                        };
                        let _ = writeln!(il, "    call string [System.Console]System.Console::ReadLine()");
                        let _ = writeln!(il, "    ldloca {slot}");
                        let _ = writeln!(il, "    call bool [System.Runtime]System.{width}::TryParse(string, {prim}&)");
                        let _ = writeln!(il, "    pop\n    ldloc {slot}");
                        store_var_from(il, &regs, dest, prim)?;
                    }
                    // `input_str` — BASIC's string `INPUT A$` (E4-dyn). Reads one
                    // whole line from stdin *as the string value itself* — no
                    // `Int32.Parse`, unlike `input_i64`. `Console.ReadLine()`
                    // already returns a `System.String`, which is exactly the CLR
                    // representation of a `str` local (`cil_local_type("str")`), so
                    // the result stores straight into the `str`-typed dest. Like
                    // numeric input, this retains the host string representation:
                    // at EOF ReadLine yields null. Numeric input instead maps
                    // EOF to zero through TryParse.
                    "input_str" => {
                        let _ = writeln!(
                            il,
                            "    call string [System.Console]System.Console::ReadLine()"
                        );
                        store_var(il, &regs, dest)?;
                    }
                    other => {
                        return Err(IIRClrError::UnsupportedOp {
                            function: f.name.clone(),
                            op: format!("call_builtin {other:?}"),
                        })
                    }
                }
            }
            // ── Binary integer arithmetic ─────────────────────────────────────
            //
            // `dest = <op>(a, b)` with both operands scalar `int32` — the scalar
            // concretization pass has already lowered every scalar value to i32, so
            // we load both and emit the single CIL arithmetic opcode.
            //
            // | IIR op | CIL  | note                          |
            // |--------|------|-------------------------------|
            // | add    | add  | integer addition              |
            // | sub    | sub  | integer subtraction           |
            // | mul    | mul  | integer multiplication        |
            // | div    | div  | signed integer division       |
            // | mod    | rem  | signed remainder (CIL `rem`)  |
            //
            // (CoreCLR's `div`/`rem` raise on divide-by-zero, matching the other
            // backends' trap-on-zero behaviour — no guard needed here.)
            // Unary bitwise NOT (`~`, LANG-FULL N3) → the CIL `not` opcode (one's
            // complement), then the E2 narrow mask so a `u4`/`u8`/`u16` result is the
            // width's complement, not the full register's: `~0u8 = 255` (`-1 & 0xFF`),
            // `~15u4 = 0`. This is the unary IIR `not` op (one source operand) — distinct
            // from the lispy `call_builtin "not"` (boolean negate) handled above.
            "not" => {
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: "not must have a dest".into(),
                })?;
                let a = var_src(f, instr, 0, "not")?;
                let width = regs.home(dest)?.ty;
                load_var_as(il, &regs, a, width)?;
                let _ = writeln!(il, "    not");
                emit_narrow_width_mask(il, &instr.type_hint, width);
                store_var(il, &regs, dest)?;
            }
            // ── Unary arithmetic negation (neg) ──────────────────────────────
            //
            // `dest = neg(a)` — arithmetic negation; the CIL `neg` opcode (0x65)
            // works for both integer and float operands.  Matches the binary path
            // (`builder.emit_raw(vec![0x65])` in lower.rs).  BASIC `ABS(x)` emits
            // a conditional that calls this for the x < 0 branch.
            "neg" => {
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: "neg must have a dest".into(),
                })?;
                let a = var_src(f, instr, 0, "neg")?;
                let width = regs.home(dest)?.ty;
                load_var_as(il, &regs, a, width)?;
                let _ = writeln!(il, "    neg");
                emit_narrow_width_mask(il, &instr.type_hint, width);
                store_var(il, &regs, dest)?;
            }
            // Bitwise `and`/`or`/`xor` map to the identically-named CIL opcodes
            // (LANG-FULL N3). `shl`/`shr` are the CIL shift ops; included here so
            // the textual path matches the bytecode path's binary-op coverage.
            "add" | "sub" | "mul" | "div" | "mod" | "and" | "or" | "xor" | "shl" | "shr" => {
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: format!("{} must have a dest", instr.op),
                })?;
                let a = var_src(f, instr, 0, instr.op.as_str())?;
                let b = var_src(f, instr, 1, instr.op.as_str())?;
                // CLR-int64: the op computes at the **destination's** width, and
                // both operands are brought to it first. Deriving the width from
                // the destination (not from the operands) is what makes a narrow
                // op over wide operands collapse correctly: `200u8 + 100u8` whose
                // consts are `i64` narrows both to `int32`, adds, and masks with
                // an `int32` `0xFF` — one consistent width end to end.
                //
                // `shl`/`shr` are the exception the CIL spec forces: their shift
                // *count* is always `int32`/native int, never `int64`, whatever
                // the value's width (`int64 shl int32 → int64`).
                let width = regs.home(dest)?.ty;
                let is_shift = matches!(instr.op.as_str(), "shl" | "shr");
                load_var_as(il, &regs, a, width)?;
                load_var_as(il, &regs, b, if is_shift { "int32" } else { width })?;
                let cil = match instr.op.as_str() {
                    "add" => "add",
                    "sub" => "sub",
                    "mul" => "mul",
                    "div" => "div",
                    "mod" => "rem",
                    "and" => "and",
                    "or" => "or",
                    "xor" => "xor",
                    "shl" => "shl",
                    "shr" => "shr",
                    _ => unreachable!(),
                };
                let _ = writeln!(il, "    {cil}");
                // E2: wrap a narrow `u4`/`u8`/`u16` result mod-2ⁿ
                // (`200u8+100u8=44`); a no-op for u32/i32/i64.
                emit_narrow_width_mask(il, &instr.type_hint, width);
                store_var(il, &regs, dest)?;
            }
            // ── Integer comparisons → a 0/1 `int32` result ────────────────────
            //
            // CIL only has `ceq` / `clt` / `cgt`; the other three relations are the
            // logical negation of one of those — negate a boolean by `ldc.i4.0; ceq`
            // (i.e. "== 0"). The 0/1 result feeds either a `st<dest>` or directly a
            // `brfalse`/`brtrue` (Oct's `if x == 1` does exactly this).
            //
            // | IIR op | CIL                | meaning              |
            // |--------|--------------------|----------------------|
            // | cmp_eq | ceq                | a == b               |
            // | cmp_ne | ceq; ldc.i4.0; ceq | !(a == b)            |
            // | cmp_lt | clt                | a <  b               |
            // | cmp_gt | cgt                | a >  b               |
            // | cmp_le | cgt; ldc.i4.0; ceq | !(a >  b)  ⇔  a ≤ b  |
            // | cmp_ge | clt; ldc.i4.0; ceq | !(a <  b)  ⇔  a ≥ b  |
            "cmp_eq" | "cmp_ne" | "cmp_lt" | "cmp_le" | "cmp_gt" | "cmp_ge" => {
                let dest = instr.dest.as_deref().ok_or_else(|| IIRClrError::InvalidOperand {
                    function: f.name.clone(),
                    detail: format!("{} must have a dest", instr.op),
                })?;
                let a = var_src(f, instr, 0, instr.op.as_str())?;
                let b = var_src(f, instr, 1, instr.op.as_str())?;
                // CLR-int64: a comparison's result width is fixed (`int32`), so
                // the *operands* choose the width the compare runs at — and it is
                // the wider of the two, never the narrower. Narrowing first would
                // let `(1i64 << 40) > 0` compare two truncated zeros.
                let width = cmp_operand_width(regs.home(a)?.ty, regs.home(b)?.ty);
                load_var_as(il, &regs, a, width)?;
                load_var_as(il, &regs, b, width)?;
                match instr.op.as_str() {
                    "cmp_eq" => {
                        let _ = writeln!(il, "    ceq");
                    }
                    "cmp_lt" => {
                        let _ = writeln!(il, "    clt");
                    }
                    "cmp_gt" => {
                        let _ = writeln!(il, "    cgt");
                    }
                    "cmp_ne" => {
                        let _ = writeln!(il, "    ceq");
                        let _ = writeln!(il, "    ldc.i4.0");
                        let _ = writeln!(il, "    ceq");
                    }
                    "cmp_le" => {
                        let _ = writeln!(il, "    cgt");
                        let _ = writeln!(il, "    ldc.i4.0");
                        let _ = writeln!(il, "    ceq");
                    }
                    "cmp_ge" => {
                        let _ = writeln!(il, "    clt");
                        let _ = writeln!(il, "    ldc.i4.0");
                        let _ = writeln!(il, "    ceq");
                    }
                    _ => unreachable!(),
                }
                // `ceq`/`clt`/`cgt` always yield a 0/1 `int32`, whatever width
                // their operands were compared at.
                store_var_from(il, &regs, dest, "int32")?;
            }
            other => {
                return Err(IIRClrError::UnsupportedOp {
                    function: f.name.clone(),
                    op: other.to_string(),
                })
            }
        }
    }

    let _ = writeln!(il, "  }}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use interpreter_ir::{IIRFunction, IIRInstr, IIRModule};

    // ── E6d-6c — CIL name quoting + box-of-reference passthrough ─────────────

    /// A function named after an ILAsm instruction must still assemble.
    ///
    /// ALGOL 60 lets a procedure be called `neg` or `add`, and both are CIL
    /// instruction mnemonics. Emitted bare, `call int32 MainProgram::neg(int32)`
    /// is a syntax error and `ilasm` rejects the ENTIRE assembly:
    ///
    /// ```text
    /// Main.il(14) : error : syntax error at token 'neg' in:
    ///     call int32 MainProgram::neg(int32)
    /// ```
    ///
    /// Enumerating the keywords instead would be a denylist against a frontend's
    /// whole identifier space — it only has to miss one. Quoting always has no
    /// such failure mode.
    #[test]
    fn a_function_named_after_a_cil_instruction_is_quoted() {
        for name in ["neg", "add", "ret", "call", "box", "not", "or", "and", "switch"] {
            let f = IIRFunction::new(
                name,
                vec![],
                "i32",
                vec![
                    IIRInstr::new("const", Some("v".into()), vec![Operand::Int(1)], "i32"),
                    IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "i32"),
                ],
            );
            let mut m = IIRModule::new("Main", "algol60");
            m.functions.push(f);
            m.functions.push(IIRFunction::new(
                "main",
                vec![],
                "i32",
                vec![
                    IIRInstr::new("call", Some("r".into()), vec![Operand::Var(name.into())], "i32"),
                    IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i32"),
                ],
            ));
            m.entry_point = Some("main".into());
            let il = emit_il(&m, &IIRClrConfig::new("Main")).expect("emits");
            assert!(
                il.contains(&format!("'{name}'")),
                "`{name}` collides with a CIL mnemonic and must be quoted; got:\n{il}"
            );
            assert!(
                !il.contains(&format!("MainProgram::{name}(")),
                "`{name}` must never appear bare at a call site; got:\n{il}"
            );
        }
    }

    #[test]
    fn checked_cil_ident_always_quotes() {
        // Quoting is legal wherever ILAsm expects an identifier, and leaving a
        // name bare is wrong whenever it collides with an ILAsm keyword — of
        // which there are hundreds. So every identifier is quoted; there is no
        // "safe bare subset" to get wrong.
        assert_eq!(checked_cil_ident("ctx", "main").unwrap(), "'main'");
        assert_eq!(checked_cil_ident("ctx", "L_cond_next_3").unwrap(), "'L_cond_next_3'");
        assert_eq!(checked_cil_ident("ctx", "lambda_0$x").unwrap(), "'lambda_0$x'");
    }

    #[test]
    fn checked_cil_ident_single_quotes_special_chars() {
        // Twig union predicate `Some?` and record accessor `point-x` need an ILAsm
        // single-quoted identifier (`?`/`-` are illegal bare).
        assert_eq!(checked_cil_ident("ctx", "Some?").unwrap(), "'Some?'");
        assert_eq!(checked_cil_ident("ctx", "point-x").unwrap(), "'point-x'");
    }

    #[test]
    fn checked_cil_ident_escapes_quote_and_backslash() {
        // A `'` or `\` inside the name is escaped so it cannot break out of the quotes.
        assert_eq!(checked_cil_ident("ctx", "a'b").unwrap(), r"'a\'b'");
        assert_eq!(checked_cil_ident("ctx", r"a\b").unwrap(), r"'a\\b'");
    }

    #[test]
    fn checked_cil_ident_fails_closed_on_hostile_chars() {
        // Whitespace / control / non-ASCII stays rejected (injection guard).
        for hostile in ["a b", "x\n.entrypoint", "", "caf\u{00e9}"] {
            assert!(
                checked_cil_ident("ctx", hostile).is_err(),
                "must reject {hostile:?}"
            );
        }
    }

    /// A `box` whose source is already a reference (`ref<any>` = `object`) must NOT
    /// emit `box System.Int32` — that would box the pointer. A `box` of a raw int
    /// value type still boxes. (E6d-6c: a union field, read back via `field_load` as
    /// `ref<any>`, is already boxed; re-boxing it gave the 63576 truncated handle.)
    #[test]
    fn box_of_reference_is_passthrough_but_int_is_boxed() {
        // f(p: ref<any>) { r = field_load p[0] : ref<any>; box b <- r; ret b }
        // `r` is `object`, so `box b <- r` must be a plain copy (no `box Int32`),
        // while the `int32` const in a separate box IS boxed.
        let boxref = IIRFunction::new(
            "boxref",
            vec![("p".into(), "ref<LispyPair>".into())],
            "any",
            vec![
                IIRInstr::new("field_load", Some("r".into()),
                    vec![Operand::Var("p".into()), Operand::Int(0)], "ref<any>"),
                IIRInstr::new("box", Some("b".into()), vec![Operand::Var("r".into())], "ref<any>"),
                // A raw int box in the SAME function proves the value-type arm still fires.
                // (It sits *before* the `ret`: code after a `ret` is unreachable and is
                // no longer emitted — #21506 — so it could not be counted from there.)
                IIRInstr::new("const", Some("n".into()), vec![Operand::Int(7)], "i32"),
                IIRInstr::new("box", Some("nb".into()), vec![Operand::Var("n".into())], "ref<any>"),
                IIRInstr::new("ret", None, vec![Operand::Var("b".into())], "any"),
            ],
        );
        let mut m = IIRModule::new("Main", "mccarthy-lisp");
        m.functions.push(IIRFunction::new("main", vec![], "any",
            vec![IIRInstr::new("const", Some("z".into()), vec![Operand::Int(0)], "i64"),
                 IIRInstr::new("ret", None, vec![Operand::Var("z".into())], "any")]));
        m.functions.push(boxref);
        m.entry_point = Some("main".into());
        let il = emit_il(&m, &IIRClrConfig::new("Main")).unwrap();
        let body: String = il.lines().skip_while(|l| !l.contains("boxref")).collect::<Vec<_>>().join("\n");
        // Exactly one `box System.Int32` — the raw `n`, not the object `r`.
        assert_eq!(
            body.matches("box [System.Runtime]System.Int32").count(),
            1,
            "only the value-type box should fire (object source is passthrough); got:\n{body}"
        );
    }

    fn scalar_module(n: i64) -> IIRModule {
        let instrs = vec![
            IIRInstr::new("const", Some("v0".into()), vec![Operand::Int(n)], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("v0".into())], "any"),
        ];
        let mut m = IIRModule::new("Main", "mccarthy-lisp");
        m.functions.push(IIRFunction::new("main", vec![], "any", instrs));
        m.entry_point = Some("main".into());
        m
    }

    #[test]
    fn scalar_emits_well_formed_il() {
        let il = emit_il(&scalar_module(42), &IIRClrConfig::new("Main")).unwrap();
        assert!(il.contains(".entrypoint"), "must declare a process entry point");
        assert!(il.contains("int32 MccarthyEntry()"), "entry method returns int32");
        // `scalar_module` hints the const `i64`, so CLR-int64 loads it with
        // `ldc.i8` into an `int64` local and narrows at the `int32` entry `ret`.
        assert!(il.contains("ldc.i8 42"), "loads the literal 42; got:\n{il}");
        // The entry's result now leaves on STDERR between sentinels, never on
        // stdout — see the `Run()` launcher. Pinning `WriteLine(int32)` here
        // would re-assert the old contract that made "prints AND returns a
        // value" inexpressible.
        assert!(il.contains("<<EXIT>>") && il.contains("<</EXIT>>"),
            "launcher must bracket the entry result with sentinels; got:\n{il}");
        assert!(il.contains("System.Console::get_Error()"),
            "the result must go to stderr, not stdout; got:\n{il}");
    }

    // ── LANG-FULL E5 — array opcode lowering ────────────────────────────────

    #[test]
    fn array_handle_local_typing() {
        assert_eq!(cil_local_type("array<i32>"), "int32[]");
        // CLR-int64: the element width follows the scalar width, so an i64
        // element is a real `int64[]`. Leaving it at `int32[]` would have meant
        // a `conv.i4` on every `array_set` — an unannounced truncation of the
        // top 32 bits on the way into the array.
        assert_eq!(cil_local_type("array<i64>"), "int64[]");
        assert_eq!(cil_local_type("array<f64>"), "float64[]");
    }

    #[test]
    fn array_element_opcode_table() {
        assert_eq!(cil_array_elem("i32").map(|t| (t.1, t.2)), Some(("ldelem.i4", "stelem.i4")));
        assert_eq!(cil_array_elem("i64").map(|t| (t.1, t.2)), Some(("ldelem.i8", "stelem.i8")));
        assert_eq!(
            cil_array_elem("i64").map(|t| (t.0, t.3)),
            Some(("int64[]", "[System.Runtime]System.Int64"))
        );
        assert_eq!(cil_array_elem("f64").map(|t| (t.1, t.2)), Some(("ldelem.r8", "stelem.r8")));
        // E4d-BA-arr: a `str` element is a reference element (String[]).
        assert_eq!(cil_array_elem("str").map(|t| (t.1, t.2)), Some(("ldelem.ref", "stelem.ref")));
        assert_eq!(cil_array_elem("ref<LispyPair>"), None);
    }

    /// `int32[]` alloc/set/get/len lower to `newarr System.Int32` + `stelem.i4`/
    /// `ldelem.i4` + `ldlen`; CoreCLR bounds-checks every element access natively.
    #[test]
    fn int_array_emits_cil_array_ops() {
        let instrs = vec![
            IIRInstr::new("const", Some("c3".into()), vec![Operand::Int(3)], "i32"),
            IIRInstr::new("alloc_array", Some("a".into()), vec![Operand::Var("c3".into())], "array<i32>"),
            IIRInstr::new("const", Some("i0".into()), vec![Operand::Int(0)], "i32"),
            IIRInstr::new("const", Some("v7".into()), vec![Operand::Int(7)], "i32"),
            IIRInstr::new("array_set", None,
                vec![Operand::Var("a".into()), Operand::Var("i0".into()), Operand::Var("v7".into())], "i32"),
            IIRInstr::new("array_get", Some("r".into()),
                vec![Operand::Var("a".into()), Operand::Var("i0".into())], "i32"),
            IIRInstr::new("array_len", Some("n".into()), vec![Operand::Var("a".into())], "i32"),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i32"),
        ];
        let mut m = IIRModule::new("Main", "algol60");
        m.functions.push(IIRFunction::new("main", vec![], "i32", instrs));
        m.entry_point = Some("main".into());
        let il = emit_il(&m, &IIRClrConfig::new("Main")).unwrap();
        assert!(il.contains("newarr [System.Runtime]System.Int32"), "alloc_array → newarr int32; got:\n{il}");
        assert!(il.contains("stelem.i4"), "array_set → stelem.i4");
        assert!(il.contains("ldelem.i4"), "array_get → ldelem.i4");
        assert!(il.contains("ldlen") && il.contains("conv.i4"), "array_len → ldlen; conv.i4");
        assert!(il.contains("int32[]"), "handle local declared int32[]");
    }

    /// `float64[]` uses `newarr System.Double` + `stelem.r8`/`ldelem.r8`.
    #[test]
    fn double_array_emits_r8_ops() {
        let instrs = vec![
            IIRInstr::new("const", Some("c2".into()), vec![Operand::Int(2)], "i32"),
            IIRInstr::new("alloc_array", Some("a".into()), vec![Operand::Var("c2".into())], "array<f64>"),
            IIRInstr::new("const", Some("i0".into()), vec![Operand::Int(0)], "i32"),
            IIRInstr::new("const", Some("v".into()), vec![Operand::Float(2.5)], "f64"),
            IIRInstr::new("array_set", None,
                vec![Operand::Var("a".into()), Operand::Var("i0".into()), Operand::Var("v".into())], "f64"),
            IIRInstr::new("array_get", Some("r".into()),
                vec![Operand::Var("a".into()), Operand::Var("i0".into())], "f64"),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "f64"),
        ];
        let mut m = IIRModule::new("Main", "algol60");
        m.functions.push(IIRFunction::new("main", vec![], "f64", instrs));
        m.entry_point = Some("main".into());
        let il = emit_il(&m, &IIRClrConfig::new("Main")).unwrap();
        assert!(il.contains("newarr [System.Runtime]System.Double"), "newarr double; got:\n{il}");
        assert!(il.contains("stelem.r8"), "array_set → stelem.r8");
        assert!(il.contains("ldelem.r8"), "array_get → ldelem.r8");
        assert!(il.contains("float64[]"), "handle local declared float64[]");
    }

    /// E4d-BA-arr: `string[]` (BASIC `DIM A$(n)`) uses `newarr System.String` +
    /// `stelem.ref`/`ldelem.ref` — the reference element ops, since a str value
    /// is a native `System.String` (not a primitive boxed into the array).
    #[test]
    fn string_array_emits_ref_ops() {
        let instrs = vec![
            IIRInstr::new("const", Some("c2".into()), vec![Operand::Int(2)], "i32"),
            IIRInstr::new("alloc_array", Some("a".into()), vec![Operand::Var("c2".into())], "array<str>"),
            IIRInstr::new("const", Some("i0".into()), vec![Operand::Int(0)], "i32"),
            IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("HI".into())], "str"),
            IIRInstr::new("array_set", None,
                vec![Operand::Var("a".into()), Operand::Var("i0".into()), Operand::Var("s".into())], "str"),
            IIRInstr::new("array_get", Some("r".into()),
                vec![Operand::Var("a".into()), Operand::Var("i0".into())], "str"),
            IIRInstr::new("array_len", Some("n".into()), vec![Operand::Var("a".into())], "i32"),
            IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i32"),
        ];
        let mut m = IIRModule::new("Main", "dartmouth_basic");
        m.functions.push(IIRFunction::new("main", vec![], "i32", instrs));
        m.entry_point = Some("main".into());
        let il = emit_il(&m, &IIRClrConfig::new("Main")).unwrap();
        assert!(il.contains("newarr [System.Runtime]System.String"), "alloc_array → newarr string; got:\n{il}");
        assert!(il.contains("stelem.ref"), "array_set → stelem.ref");
        assert!(il.contains("ldelem.ref"), "array_get → ldelem.ref");
        assert!(il.contains("string[]"), "handle local declared string[]");
    }

    /// A void IIR function (`return_type == "void"`, body ends in `ret_void`)
    /// must emit a `void` CIL signature and a bare `ret`; a *call* to it has no
    /// `dest` and must emit `call void …` with no following `store`.  This is
    /// the Oct O3 `bump()` path — a void user function called as a statement
    /// that mutates a `static` global.  Before the fix the textual emitter
    /// rejected `ret_void` (`UnsupportedOp`) and the `call` arm panicked
    /// because it required a `dest`.
    #[test]
    fn void_function_and_void_call_lower() {
        let bump = IIRFunction::new(
            "bump",
            vec![],
            "void",
            vec![IIRInstr::new("ret_void", None, vec![], "void")],
        );
        let main = IIRFunction::new(
            "main",
            vec![],
            "i32",
            vec![
                IIRInstr::new("call", None, vec![Operand::Var("bump".into())], "void"),
                IIRInstr::new("const", Some("z".into()), vec![Operand::Int(0)], "i32"),
                IIRInstr::new("ret", None, vec![Operand::Var("z".into())], "i32"),
            ],
        );
        let mut m = IIRModule::new("Main", "oct");
        m.functions.push(bump);
        m.functions.push(main);
        m.entry_point = Some("main".into());
        let il = emit_il(&m, &IIRClrConfig::new("Main")).unwrap();
        assert!(il.contains("public static void 'bump'()"),
            "void function must have a `void` CIL signature; got:\n{il}");
        assert!(il.contains("Program::'bump'()"),
            "the call must name bump; got:\n{il}");
        // The call line is `call void …Program::bump()` with no trailing store.
        assert!(il.lines().any(|l| l.trim_start().starts_with("call void")
            && l.contains("Program::'bump'()")),
            "void call must be `call void …bump()`; got:\n{il}");
    }

    /// The lines of one emitted method's body, from its `.method` header up to
    /// its closing `}` — so an assertion about "the instruction before `ret`"
    /// looks only inside that method.
    fn method_body<'a>(il: &'a str, header_fragment: &str) -> Vec<&'a str> {
        il.lines()
            .skip_while(|l| !(l.contains(".method") && l.contains(header_fragment)))
            .take_while(|l| l.trim() != "}")
            .map(str::trim)
            .collect()
    }

    /// A **void entry** — Perl's `print` program shape: `main` is declared
    /// `void`, its body is statements (`call_builtin write_i64 …`) and it ends
    /// in `ret_void`. The entry's CIL signature is nonetheless the launcher's
    /// fixed `int32 MccarthyEntry()`, so `ret_void` must push an `int32` before
    /// `ret`. A bare `ret` assembles fine under `ilasm` but real CoreCLR
    /// rejects it with `InvalidProgramException` (PR #17850's macOS failure);
    /// this structural check catches that with no `dotnet` on the host. A void
    /// *helper* keeps its bare `ret` (an `int32` there would be just as
    /// invalid, in the other direction).
    #[test]
    fn void_entry_ret_void_still_returns_an_int32() {
        let helper = IIRFunction::new(
            "helper",
            vec![],
            "void",
            vec![IIRInstr::new("ret_void", None, vec![], "void")],
        );
        let main = IIRFunction::new(
            "main",
            vec![],
            "void",
            vec![
                IIRInstr::new("const", Some("n".into()), vec![Operand::Int(3)], "i64"),
                IIRInstr::new(
                    "call_builtin",
                    None,
                    vec![Operand::Var("write_i64".into()), Operand::Var("n".into())],
                    "void",
                ),
                IIRInstr::new("call", None, vec![Operand::Var("helper".into())], "void"),
                IIRInstr::new("ret_void", None, vec![], "void"),
            ],
        );
        let mut m = IIRModule::new("Main", "perl");
        m.functions.push(helper);
        m.functions.push(main);
        m.entry_point = Some("main".into());
        let il = emit_il(&m, &IIRClrConfig::new("Main")).unwrap();

        let entry = method_body(&il, "int32 MccarthyEntry()");
        let ret_at = entry.iter().rposition(|l| *l == "ret").expect("entry ends in ret");
        assert_eq!(
            entry[ret_at - 1], "ldc.i4.0",
            "a void entry's ret_void must push an int32 result; got:\n{il}"
        );

        let helper_body = method_body(&il, "void 'helper'()");
        let ret_at = helper_body.iter().rposition(|l| *l == "ret").expect("helper ends in ret");
        assert_ne!(
            helper_body[ret_at - 1], "ldc.i4.0",
            "a void helper's ret_void stays a bare ret; got:\n{il}"
        );
    }

    /// Build a one-function module `c = <op>(a, b); ret c` over two `i32` constants.
    fn binop_module(op: &str) -> IIRModule {
        let instrs = vec![
            IIRInstr::new("const", Some("a".into()), vec![Operand::Int(17)], "i32"),
            IIRInstr::new("const", Some("b".into()), vec![Operand::Int(5)], "i32"),
            IIRInstr::new(
                op,
                Some("c".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())],
                "i32",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("c".into())], "i32"),
        ];
        let mut m = IIRModule::new("Main", "test");
        m.functions.push(IIRFunction::new("main", vec![], "i32", instrs));
        m.entry_point = Some("main".into());
        m
    }

    #[test]
    fn binary_arithmetic_emits_cil_opcodes() {
        // Each IIR arithmetic op lowers to a single CIL opcode (note `mod` → `rem`).
        for (op, cil) in
            [("add", "add"), ("sub", "sub"), ("mul", "mul"), ("div", "div"), ("mod", "rem")]
        {
            let il = emit_il(&binop_module(op), &IIRClrConfig::new("Main")).unwrap();
            assert!(
                il.lines().any(|l| l.trim() == cil),
                "op {op:?} must emit a bare `{cil}` instruction; got:\n{il}"
            );
        }
    }

    #[test]
    fn bitwise_ops_emit_cil_opcodes() {
        // LANG-FULL N3: the textual `.il` path must emit the bitwise CIL opcodes
        // (the bytecode path already did) so Nib `& | ^` runs on real CoreCLR.
        for (op, cil) in [("and", "and"), ("or", "or"), ("xor", "xor")] {
            let il = emit_il(&binop_module(op), &IIRClrConfig::new("Main")).unwrap();
            assert!(
                il.lines().any(|l| l.trim() == cil),
                "op {op:?} must emit a bare `{cil}` instruction; got:\n{il}"
            );
        }
    }

    #[test]
    fn unary_not_emits_cil_not_then_masks() {
        // LANG-FULL N3: the textual `.il` path must lower the unary `not` op (Nib `~`)
        // to the CIL `not` opcode (the bytecode path already did), followed by the E2
        // narrow mask for a `u8` width — so `~0u8 = 255` on real CoreCLR, not the
        // register's all-ones. (The lispy `call_builtin "not"` is a different path.)
        let instrs = vec![
            IIRInstr::new("const", Some("a".into()), vec![Operand::Int(0)], "i32"),
            IIRInstr::new("not", Some("c".into()), vec![Operand::Var("a".into())], "u8"),
            IIRInstr::new("ret", None, vec![Operand::Var("c".into())], "u8"),
        ];
        let mut m = IIRModule::new("Main", "test");
        m.functions.push(IIRFunction::new("main", vec![], "u8", instrs));
        m.entry_point = Some("main".into());
        let il = emit_il(&m, &IIRClrConfig::new("Main")).unwrap();
        let lines: Vec<&str> = il.lines().map(|l| l.trim()).collect();
        let not_at = lines.iter().position(|l| *l == "not").expect("emits a bare `not`");
        // The mask is `ldc.i4 0xFF` (or `ldc.i4 255`) then `and` immediately after.
        assert!(
            lines[not_at + 1..].iter().take(2).any(|l| *l == "and"),
            "u8 not must be followed by the `and` mask; got:\n{il}"
        );
    }

    /// Build `c = <op>(a, b); ret c` with a chosen result-`type_hint` width,
    /// so the E2 narrow-width mask fires on the binary op (the operand `const`s
    /// stay `i32`; only the op's `type_hint` selects the width).
    fn binop_module_typed(op: &str, hint: &str) -> IIRModule {
        let instrs = vec![
            IIRInstr::new("const", Some("a".into()), vec![Operand::Int(200)], "i32"),
            IIRInstr::new("const", Some("b".into()), vec![Operand::Int(100)], "i32"),
            IIRInstr::new(
                op,
                Some("c".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())],
                hint,
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("c".into())], hint),
        ];
        let mut m = IIRModule::new("Main", "test");
        m.functions.push(IIRFunction::new("main", vec![], hint, instrs));
        m.entry_point = Some("main".into());
        m
    }

    /// LANG-FULL E2 integration regression: a narrow `u8` op whose **operands
    /// are `i64`** — the shape a real frontend emits (Nib materialises every
    /// const/let as i64 and carries the narrow width only on the op).
    ///
    /// ## What this test used to pin, and why it changed
    ///
    /// It used to assert the emitted IL contained **no** `int64` and no
    /// `ldc.i8`: the backend was uniformly int32, so an `i64` operand collapsed
    /// to `int32` *for free*, and the `ldc.i4 0xFF; and` mask was trivially
    /// width-consistent. That was a real design decision and it deserved a pin.
    ///
    /// CLR-int64 changes the premise, not the outcome. `i64` is now a genuine
    /// `int64` local — that is the whole point of the change, and asserting its
    /// absence would now assert the bug back in. What must **not** change is the
    /// arithmetic: `200u8 + 100u8` is still `44`.
    ///
    /// So the collapse is still there; it is simply no longer free. It is now an
    /// explicit `conv.i4` on each operand, chosen because the op's *destination*
    /// is a `u8` — an `int32` local — and every operand is brought to the
    /// destination's width before the opcode. The mask stays `ldc.i4 0xFF`,
    /// because after the two `conv.i4`s the whole expression is int32:
    ///
    /// ```text
    ///     ldc.i8 200      // a : i64  → a real int64 local
    ///     stloc V_0
    ///     ldc.i8 100      // b : i64
    ///     stloc V_1
    ///     ldloc V_0
    ///     conv.i4         // ← the collapse, now explicit
    ///     ldloc V_1
    ///     conv.i4         // ←
    ///     add             // int32 + int32 → int32 (300)
    ///     ldc.i4 0xFF     // int32 mask, width-consistent with the add
    ///     and             // 300 & 0xFF = 44
    ///     stloc V_2       // x : u8 → int32 local
    /// ```
    ///
    /// Truncating to 32 bits before masking to 8 is exact: the low byte of a
    /// value is unaffected by any bits above bit 31.
    ///
    /// `e2_u8_over_i64_operands_still_wraps_to_44_on_real_clr` in
    /// `tests/test_backend.rs` pins the same claim by *running* it on CoreCLR.
    #[test]
    fn e2_u8_op_over_i64_operands_collapses_to_int32_via_conv() {
        let f = IIRFunction::new("main", vec![], "i64", vec![
            IIRInstr::new("const", Some("a".into()), vec![Operand::Int(200)], "i64"),
            IIRInstr::new("const", Some("b".into()), vec![Operand::Int(100)], "i64"),
            IIRInstr::new("add", Some("x".into()),
                vec![Operand::Var("a".into()), Operand::Var("b".into())], "u8"),
            IIRInstr::new("ret", None, vec![Operand::Var("x".into())], "i64"),
        ]);
        let mut m = IIRModule::new("Main", "nib");
        m.functions.push(f);
        m.entry_point = Some("main".into());
        let il = emit_il(&m, &IIRClrConfig::new("Main")).unwrap();

        // The i64 operands are REAL int64 now — the inversion of the old pin.
        assert!(il.contains("int64 V_0") && il.contains("int64 V_1"),
            "an i64 const must declare an int64 local; got:\n{il}");
        assert!(il.contains("ldc.i8 200") && il.contains("ldc.i8 100"),
            "an i64 const must load with ldc.i8; got:\n{il}");
        // …while the u8 destination stays a 32-bit slot.
        assert!(il.contains("int32 V_2"),
            "a u8 result rides an int32 local; got:\n{il}");

        let lines: Vec<&str> = il.lines().map(|l| l.trim()).collect();
        let add_at = lines.iter().position(|l| *l == "add").expect("emits add");
        // Both operands are narrowed immediately before the add — the collapse.
        assert_eq!(lines[add_at - 1], "conv.i4",
            "the second operand must be narrowed to int32 before the add; got:\n{il}");
        assert_eq!(lines[add_at - 3], "conv.i4",
            "the first operand must be narrowed to int32 before the add; got:\n{il}");
        // …and the mask is the int32 one, matching the int32 add.
        assert_eq!(lines[add_at + 1], "ldc.i4 0xFF",
            "u8 add masks with the int32 constant, not ldc.i8; got:\n{il}");
        assert_eq!(lines[add_at + 2], "and");
    }

    /// The other side of the same decision: when the narrow op's **destination**
    /// is itself 64-bit (a `u8`-hinted op writing an `i64` parameter), the op
    /// computes on `int64` and the mask must follow it there — `int64 & int32`
    /// is not a legal CIL stack transition, so the constant becomes `ldc.i8`.
    /// The wrapped value is identical; only the width it is wrapped in differs.
    #[test]
    fn e2_narrow_mask_follows_the_op_width_to_int64() {
        let mut il = String::new();
        emit_narrow_width_mask(&mut il, "u8", "int64");
        assert_eq!(il, "    ldc.i8 255\n    and\n", "int64 mask must use ldc.i8");
        let mut il32 = String::new();
        emit_narrow_width_mask(&mut il32, "u8", "int32");
        assert_eq!(il32, "    ldc.i4 0xFF\n    and\n", "int32 mask keeps ldc.i4");
        // Only the genuinely 64-bit widths are free, and at either slot width.
        for stack in ["int32", "int64"] {
            for wide in ["i64", "u64"] {
                let mut none = String::new();
                emit_narrow_width_mask(&mut none, wide, stack);
                assert!(none.is_empty(), "{wide} must not be masked at {stack}");
            }
        }
    }

    /// Regression: **which widths need no mask is a property of the slot, not of
    /// the type.** On a 32-bit slot `u32`/`i32` wrap for free because the 32-bit
    /// opcode discards everything above bit 31. On a 64-bit slot nothing is
    /// discarded, so they need masks of their own.
    ///
    /// Introducing `int64` locals silently broke this: the arithmetic arm
    /// computes at the destination's width, so a `u32`-hinted op writing an
    /// `i64` home suddenly ran at 64 bits while `emit_narrow_width_mask` still
    /// returned early for `u32`/`i32` — `0x7FFFFFFF + 0x7FFFFFFF` gave
    /// `4294967294` where 32-bit wrap requires `-2`. That is precisely the
    /// silent-divergence class the CLR-int64 work exists to remove, so it is
    /// pinned at both slot widths.
    #[test]
    fn e2_u32_and_i32_wrap_on_an_int64_slot_too() {
        // Free on a 32-bit slot — the opcode already wrapped.
        for hint in ["u32", "i32"] {
            let mut il = String::new();
            emit_narrow_width_mask(&mut il, hint, "int32");
            assert!(il.is_empty(), "{hint} needs no mask on an int32 slot; got {il:?}");
        }
        // NOT free on a 64-bit slot.
        let mut u32_il = String::new();
        emit_narrow_width_mask(&mut u32_il, "u32", "int64");
        assert_eq!(u32_il, "    ldc.i8 4294967295\n    and\n",
            "u32 must zero-extend-mask to 32 bits on an int64 slot");
        // `i32` is signed, so truncate-and-sign-extend, not an `and` (which
        // would leave 0x7FFFFFFF+1 as a large positive instead of -2147483648).
        let mut i32_il = String::new();
        emit_narrow_width_mask(&mut i32_il, "i32", "int64");
        assert_eq!(i32_il, "    conv.i4\n    conv.i8\n",
            "i32 must wrap via truncate + sign-extend on an int64 slot");
    }

    /// Regression (memory safety): an `array_get`/`array_set` whose element
    /// `type_hint` disagrees with the array handle's declared type must be
    /// **refused**, not emitted.
    ///
    /// The element opcode comes from the access instruction; the handle's local
    /// type comes from whatever produced the handle. Nothing else reconciles
    /// them — `validate_iir_for_clr` does not compare them either. While every
    /// element collapsed to `int32[]`/`.i4` a disagreement was invisible; with
    /// real `int64[]` it is not. `stelem.i8` against an `int32[]` makes the
    /// CoreCLR JIT scale the address by 8 while bounds-checking against the
    /// element count, so index 1023 of an `int32[1024]` writes eight bytes ~4 KB
    /// past the end — into another live object, with no exception and exit 0.
    #[test]
    fn array_access_refuses_an_element_width_the_handle_disagrees_with() {
        // `alloc_array : array<i32>` (an int32[] handle) + `array_set : i64`.
        let mismatched = |access: &str| {
            let mut instrs = vec![
                IIRInstr::new("const", Some("n".into()), vec![Operand::Int(4)], "i32"),
                IIRInstr::new("alloc_array", Some("a".into()),
                    vec![Operand::Var("n".into())], "array<i32>"),
                IIRInstr::new("const", Some("i".into()), vec![Operand::Int(0)], "i32"),
                IIRInstr::new("const", Some("v".into()), vec![Operand::Int(1)], "i64"),
            ];
            if access == "array_set" {
                instrs.push(IIRInstr::new("array_set", None,
                    vec![Operand::Var("a".into()), Operand::Var("i".into()),
                         Operand::Var("v".into())], "i64"));
            } else {
                instrs.push(IIRInstr::new("array_get", Some("g".into()),
                    vec![Operand::Var("a".into()), Operand::Var("i".into())], "i64"));
            }
            instrs.push(IIRInstr::new("ret", None, vec![Operand::Var("i".into())], "i32"));
            let mut m = IIRModule::new("Main", "test");
            m.functions.push(IIRFunction::new("main", vec![], "i32", instrs));
            m.entry_point = Some("main".into());
            m
        };
        for access in ["array_set", "array_get"] {
            let err = emit_il(&mismatched(access), &IIRClrConfig::new("Main"))
                .expect_err("{access} over a mismatched handle must be refused");
            let msg = format!("{err:?}");
            assert!(msg.contains("int64[]") && msg.contains("int32[]"),
                "the refusal must name both widths; got {msg}");
        }
        // …and the consistent spelling still lowers, at BOTH widths.
        for (arr, elem, stelem) in
            [("array<i32>", "i32", "stelem.i4"), ("array<i64>", "i64", "stelem.i8")]
        {
            let instrs = vec![
                IIRInstr::new("const", Some("n".into()), vec![Operand::Int(4)], "i32"),
                IIRInstr::new("alloc_array", Some("a".into()),
                    vec![Operand::Var("n".into())], arr),
                IIRInstr::new("const", Some("i".into()), vec![Operand::Int(0)], "i32"),
                IIRInstr::new("const", Some("v".into()), vec![Operand::Int(1)], elem),
                IIRInstr::new("array_set", None,
                    vec![Operand::Var("a".into()), Operand::Var("i".into()),
                         Operand::Var("v".into())], elem),
                IIRInstr::new("ret", None, vec![Operand::Var("i".into())], "i32"),
            ];
            let mut m = IIRModule::new("Main", "test");
            m.functions.push(IIRFunction::new("main", vec![], "i32", instrs));
            m.entry_point = Some("main".into());
            let il = emit_il(&m, &IIRClrConfig::new("Main"))
                .unwrap_or_else(|e| panic!("consistent {arr} must lower: {e:?}"));
            assert!(il.contains(stelem), "{arr} must use {stelem}; got:\n{il}");
        }
    }

    /// The same check protects an `array<T>` **parameter**, whose handle type
    /// comes from the signature rather than from an `alloc_array` — the ALGOL
    /// array-procedure shape.
    #[test]
    fn array_access_checks_a_parameter_handle_too() {
        let helper = |param_ty: &str, elem: &str| {
            let f = IIRFunction::new(
                "touch",
                vec![("a".into(), param_ty.into()), ("i".into(), "i32".into())],
                "i32",
                vec![
                    IIRInstr::new("array_get", Some("g".into()),
                        vec![Operand::Var("a".into()), Operand::Var("i".into())], elem),
                    IIRInstr::new("ret", None, vec![Operand::Var("i".into())], "i32"),
                ],
            );
            let mut m = IIRModule::new("Main", "algol60");
            m.functions.push(f);
            m.functions.push(IIRFunction::new("main", vec![], "i32", vec![
                IIRInstr::new("const", Some("z".into()), vec![Operand::Int(0)], "i32"),
                IIRInstr::new("ret", None, vec![Operand::Var("z".into())], "i32"),
            ]));
            m.entry_point = Some("main".into());
            m
        };
        assert!(emit_il(&helper("array<i64>", "i64"), &IIRClrConfig::new("Main")).is_ok(),
            "a consistent array<i64> parameter must lower");
        assert!(emit_il(&helper("array<i32>", "i64"), &IIRClrConfig::new("Main")).is_err(),
            "an array<i32> parameter read with an i64 element must be refused");
    }

    /// CLR-int64 core: `i64`/`u64` are a genuine `int64` local, everything
    /// narrower keeps riding `int32`. This is the single decision the rest of
    /// the width discipline follows from.
    #[test]
    fn i64_scalars_get_a_real_int64_local() {
        assert_eq!(cil_local_type("i64"), "int64");
        assert_eq!(cil_local_type("u64"), "int64");
        for narrow in ["i32", "u32", "u16", "u8", "u4", "i16", "i8", "bool"] {
            assert_eq!(cil_local_type(narrow), "int32", "{narrow} rides an int32 slot");
        }
    }

    /// A 64-bit literal is now representable: it declares an `int64` local and
    /// loads with `ldc.i8`. The int32 refusal is **not** weakened — it still
    /// fires, loudly, for a genuinely 32-bit destination, which is the only case
    /// where emitting the literal would mean truncating it.
    #[test]
    fn wide_literal_emits_ldc_i8_but_int32_dest_still_refuses() {
        let wide = 1_000_000_000_000i64; // COBOL's scale-12 intermediate
        let mut ok = IIRModule::new("Main", "cobol60");
        ok.functions.push(IIRFunction::new("main", vec![], "i64", vec![
            IIRInstr::new("const", Some("p".into()), vec![Operand::Int(wide)], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("p".into())], "i64"),
        ]));
        ok.entry_point = Some("main".into());
        let il = emit_il(&ok, &IIRClrConfig::new("Main")).expect("an i64 dest holds it");
        assert!(il.contains(&format!("ldc.i8 {wide}")), "must emit ldc.i8; got:\n{il}");
        // The entry returns int32, so the wide value narrows at the boundary —
        // visibly, with a conv.i4, never silently.
        assert!(il.contains("conv.i4"),
            "an int64 result returned from the int32 entry must narrow explicitly; got:\n{il}");

        let mut bad = IIRModule::new("Main", "cobol60");
        bad.functions.push(IIRFunction::new("main", vec![], "i32", vec![
            IIRInstr::new("const", Some("p".into()), vec![Operand::Int(wide)], "i32"),
            IIRInstr::new("ret", None, vec![Operand::Var("p".into())], "i32"),
        ]));
        bad.entry_point = Some("main".into());
        let err = emit_il(&bad, &IIRClrConfig::new("Main"))
            .expect_err("an i32 dest must still refuse a literal it cannot hold");
        assert!(format!("{err:?}").contains("out of int32 range"), "got {err:?}");
    }

    /// Mixed-width expressions must be made to agree before the opcode: CIL has
    /// no implicit promotion, so `int32 + int64` is an illegal stack transition
    /// that CoreCLR rejects at JIT time. A `mov` across widths converts, a call
    /// argument arrives at the callee's declared width, and a comparison runs at
    /// the **wider** of its two operands.
    #[test]
    fn mixed_width_operands_are_converted_before_the_opcode() {
        // callee(w: i64) -> i64 ; main: n:i32 → call callee(n) → i64 result
        // moved into an i32 local, and an i32/i64 comparison.
        let callee = IIRFunction::new("callee", vec![("w".into(), "i64".into())], "i64",
            vec![IIRInstr::new("ret", None, vec![Operand::Var("w".into())], "i64")]);
        let main = IIRFunction::new("main", vec![], "i32", vec![
            IIRInstr::new("const", Some("n".into()), vec![Operand::Int(7)], "i32"),
            IIRInstr::new("call", Some("wide".into()),
                vec![Operand::Var("callee".into()), Operand::Var("n".into())], "i64"),
            IIRInstr::new("mov", Some("back".into()), vec![Operand::Var("wide".into())], "i32"),
            IIRInstr::new("cmp_lt", Some("lt".into()),
                vec![Operand::Var("n".into()), Operand::Var("wide".into())], "i64"),
            IIRInstr::new("ret", None, vec![Operand::Var("back".into())], "i32"),
        ]);
        let mut m = IIRModule::new("Main", "test");
        m.functions.push(callee);
        m.functions.push(main);
        m.entry_point = Some("main".into());
        let il = emit_il(&m, &IIRClrConfig::new("Main")).expect("emit_il");
        let lines: Vec<&str> = il.lines().map(|l| l.trim()).collect();

        // The callee's signature carries the real width.
        assert!(il.contains("int64 'callee'(int64 A_0)"),
            "an i64 param/return must be int64 in the signature; got:\n{il}");
        // The i32 argument widens before the call…
        let call_at = lines.iter().position(|l| l.starts_with("call int64")).expect("the call");
        assert_eq!(lines[call_at - 1], "conv.i8",
            "an int32 argument must widen to the int64 parameter; got:\n{il}");
        // …the int64 result narrows into the i32 `mov` destination…
        assert!(lines.contains(&"conv.i4"),
            "the int64 value must narrow into the int32 local; got:\n{il}");
        // …and the comparison runs at int64, so the int32 side widens.
        let clt_at = lines.iter().position(|l| *l == "clt").expect("the comparison");
        assert!(lines[..clt_at].iter().rev().take(4).any(|l| *l == "conv.i8"),
            "a mixed-width comparison must widen the int32 operand; got:\n{il}");
    }

    #[test]
    fn e2_narrow_width_add_masks_result() {
        // LANG-FULL E2: a `u8` add wraps mod-256 — the textual `.il` must emit
        // `add` immediately followed by `ldc.i4 0xFF; and` so `200u8+100u8=44`.
        let il = emit_il(&binop_module_typed("add", "u8"), &IIRClrConfig::new("Main")).unwrap();
        let lines: Vec<&str> = il.lines().map(|l| l.trim()).collect();
        let add_at = lines.iter().position(|l| *l == "add").expect("emits add");
        assert_eq!(lines[add_at + 1], "ldc.i4 0xFF", "u8 add → push 0xFF mask; got:\n{il}");
        assert_eq!(lines[add_at + 2], "and", "u8 add → `and` the mask; got:\n{il}");
    }

    #[test]
    fn e2_narrow_width_masks_match_hint() {
        // u4 → 0xF, u8 → 0xFF, u16 → 0xFFFF.
        for (hint, mask) in [("u4", "0xF"), ("u8", "0xFF"), ("u16", "0xFFFF")] {
            let il = emit_il(&binop_module_typed("mul", hint), &IIRClrConfig::new("Main")).unwrap();
            assert!(
                il.lines().any(|l| l.trim() == format!("ldc.i4 {mask}")),
                "{hint} mul must mask with `ldc.i4 {mask}`; got:\n{il}"
            );
            assert!(il.lines().any(|l| l.trim() == "and"), "{hint} mul must `and`; got:\n{il}");
        }
    }

    #[test]
    fn e2_wide_widths_are_not_masked() {
        // u32/i32 already wrap mod-2³² via the 32-bit op; i64 is wider — none of
        // them gets a mask, so the IL is byte-for-byte the legacy output.
        for hint in ["i32", "u32", "i64"] {
            let il = emit_il(&binop_module_typed("add", hint), &IIRClrConfig::new("Main")).unwrap();
            let masked = il.lines().any(|l| {
                let t = l.trim();
                t == "ldc.i4 0xFF" || t == "ldc.i4 0xFFFF" || t == "ldc.i4 0xF"
            });
            assert!(!masked, "{hint} add must NOT emit a width mask; got:\n{il}");
        }
    }

    #[test]
    fn print_i64_emits_console_writeline_and_discards_result() {
        // A printing program: `print_i64(7); ret 0` — BASIC's `PRINT 7` shape.
        let instrs = vec![
            IIRInstr::new("const", Some("v".into()), vec![Operand::Int(7)], "i32"),
            IIRInstr::new(
                "call_builtin",
                None,
                vec![Operand::Var("print_i64".into()), Operand::Var("v".into())],
                "void",
            ),
            IIRInstr::new("const", Some("z".into()), vec![Operand::Int(0)], "i32"),
            IIRInstr::new("ret", None, vec![Operand::Var("z".into())], "i32"),
        ];
        let mut m = IIRModule::new("Main", "test");
        m.functions.push(IIRFunction::new("main", vec![], "i32", instrs));
        m.entry_point = Some("main".into());
        let il = emit_il(&m, &IIRClrConfig::new("Main")).unwrap();
        // The value is written via Console.WriteLine(int32) inside the entry method…
        assert!(
            il.contains("call void [System.Console]System.Console::WriteLine(int32)"),
            "print_i64 must call Console.WriteLine(int32); got:\n{il}"
        );
        // …and the launcher must DISCARD (pop) the entry's result, not re-print it:
        // for a printing program there is exactly one WriteLine and a `pop`.
        assert_eq!(
            il.matches("System.Console::WriteLine(int32)").count(),
            1,
            "a printing program prints exactly once (no double-print); got:\n{il}"
        );
        let launcher = il.split(".entrypoint").nth(1).expect("a launcher");
        // The launcher no longer discards anything. A printing program used to
        // have its result `pop`ped to avoid a double-print on stdout; the result
        // now goes to stderr instead, so both channels carry their own thing and
        // no program shape is lost.
        assert!(!launcher.contains("pop"),
            "launcher must not discard the entry result any more; got:\n{il}");
        assert!(launcher.contains("<<EXIT>>"),
            "launcher must emit the result to stderr; got:\n{il}");
    }

    #[test]
    fn string_literal_print_emits_ldstr_console_write_and_discards_result() {
        // Dartmouth BASIC `PRINT "HELLO"` lowers to this shape: the literal is a
        // string local, `print_str` writes it with no implicit newline, and the
        // normal PRINT newline comes later through `putchar`.
        let instrs = vec![
            IIRInstr::new(
                "str_const",
                Some("s".into()),
                vec![Operand::Str("HELLO".into())],
                "str",
            ),
            IIRInstr::new("print_str", None, vec![Operand::Var("s".into())], "void"),
            IIRInstr::new("const", Some("z".into()), vec![Operand::Int(0)], "i32"),
            IIRInstr::new("ret", None, vec![Operand::Var("z".into())], "i32"),
        ];
        let mut m = IIRModule::new("Main", "test");
        m.functions.push(IIRFunction::new("main", vec![], "i32", instrs));
        m.entry_point = Some("main".into());
        let il = emit_il(&m, &IIRClrConfig::new("Main")).unwrap();
        assert!(il.contains("string V_"), "str_const must allocate a string local; got:\n{il}");
        assert!(il.contains("ldstr \"HELLO\""), "str_const must emit ldstr; got:\n{il}");
        // LANG83 PR5b: through the byte writer, not Console.Write(string),
        // which encoded with the console's encoding.
        assert!(
            il.contains("call void MainProgram::__iir_write_bytes(string)"),
            "print_str must call the byte writer; got:\n{il}"
        );
        assert!(!il.contains("System.Console::Write(string)"), "{il}");
        assert_eq!(il.matches(".method private static void __iir_write_bytes(string s)").count(), 1, "{il}");
        let launcher = il.split(".entrypoint").nth(1).expect("a launcher");
        assert!(!launcher.contains("pop"),
            "a string-printing program keeps its result too, on stderr; got:\n{il}");
        assert!(launcher.contains("<<EXIT>>"),
            "launcher must emit the result to stderr; got:\n{il}");
        assert!(
            !launcher.contains("WriteLine"),
            "launcher must not print the entry result for print_str programs; got:\n{il}"
        );
    }

    #[test]
    fn string_literal_len_emits_string_length() {
        let instrs = vec![
            IIRInstr::new(
                "str_const",
                Some("s".into()),
                vec![Operand::Str("HELLO".into())],
                "str",
            ),
            IIRInstr::new("str_len", Some("n".into()), vec![Operand::Var("s".into())], "i32"),
            IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i32"),
        ];
        let mut m = IIRModule::new("Main", "test");
        m.functions.push(IIRFunction::new("main", vec![], "i32", instrs));
        m.entry_point = Some("main".into());
        let il = emit_il(&m, &IIRClrConfig::new("Main")).unwrap();
        assert!(il.contains("ldstr \"HELLO\""), "str_const must emit ldstr; got:\n{il}");
        assert!(
            il.contains("callvirt instance int32 [System.Runtime]System.String::get_Length()"),
            "str_len must call System.String::get_Length(); got:\n{il}"
        );
    }

    #[test]
    fn string_literal_index_emits_string_get_chars() {
        let instrs = vec![
            IIRInstr::new(
                "str_const",
                Some("s".into()),
                vec![Operand::Str("ABC".into())],
                "str",
            ),
            IIRInstr::new("const", Some("i".into()), vec![Operand::Int(1)], "i32"),
            IIRInstr::new("str_index", Some("b".into()), vec![
                Operand::Var("s".into()),
                Operand::Var("i".into()),
            ], "i32"),
            IIRInstr::new("ret", None, vec![Operand::Var("b".into())], "i32"),
        ];
        let mut m = IIRModule::new("Main", "test");
        m.functions.push(IIRFunction::new("main", vec![], "i32", instrs));
        m.entry_point = Some("main".into());
        let il = emit_il(&m, &IIRClrConfig::new("Main")).unwrap();
        assert!(il.contains("ldstr \"ABC\""), "str_const must emit ldstr; got:\n{il}");
        assert!(
            il.contains("callvirt instance char [System.Runtime]System.String::get_Chars(int32)"),
            "str_index must call System.String::get_Chars(int32); got:\n{il}"
        );
    }

    #[test]
    fn string_literal_concat_len_emits_string_concat() {
        let instrs = vec![
            IIRInstr::new(
                "str_const",
                Some("a".into()),
                vec![Operand::Str("AB".into())],
                "str",
            ),
            IIRInstr::new(
                "str_const",
                Some("b".into()),
                vec![Operand::Str("CDE".into())],
                "str",
            ),
            IIRInstr::new("str_concat", Some("s".into()), vec![
                Operand::Var("a".into()),
                Operand::Var("b".into()),
            ], "str"),
            IIRInstr::new("str_len", Some("n".into()), vec![Operand::Var("s".into())], "i32"),
            IIRInstr::new("ret", None, vec![Operand::Var("n".into())], "i32"),
        ];
        let mut m = IIRModule::new("Main", "test");
        m.functions.push(IIRFunction::new("main", vec![], "i32", instrs));
        m.entry_point = Some("main".into());
        let il = emit_il(&m, &IIRClrConfig::new("Main")).unwrap();
        assert!(
            il.contains("call string [System.Runtime]System.String::Concat(string, string)"),
            "str_concat must call System.String::Concat(string,string); got:\n{il}"
        );
        assert!(
            il.contains("callvirt instance int32 [System.Runtime]System.String::get_Length()"),
            "str_len must call System.String::get_Length(); got:\n{il}"
        );
    }

    #[test]
    fn string_literal_slice_index_emits_string_substring() {
        let instrs = vec![
            IIRInstr::new(
                "str_const",
                Some("s".into()),
                vec![Operand::Str("ABCDE".into())],
                "str",
            ),
            IIRInstr::new("const", Some("start".into()), vec![Operand::Int(1)], "i32"),
            IIRInstr::new("const", Some("end".into()), vec![Operand::Int(4)], "i32"),
            IIRInstr::new(
                "str_slice",
                Some("sub".into()),
                vec![
                    Operand::Var("s".into()),
                    Operand::Var("start".into()),
                    Operand::Var("end".into()),
                ],
                "str",
            ),
            IIRInstr::new("const", Some("i".into()), vec![Operand::Int(1)], "i32"),
            IIRInstr::new(
                "str_index",
                Some("b".into()),
                vec![Operand::Var("sub".into()), Operand::Var("i".into())],
                "i32",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("b".into())], "i32"),
        ];
        let mut m = IIRModule::new("Main", "test");
        m.functions.push(IIRFunction::new("main", vec![], "i32", instrs));
        m.entry_point = Some("main".into());
        let il = emit_il(&m, &IIRClrConfig::new("Main")).unwrap();
        assert!(
            il.contains("    sub"),
            "str_slice must compute end-start for System.String::Substring; got:\n{il}"
        );
        assert!(
            il.contains(
                "callvirt instance string [System.Runtime]System.String::Substring(int32, int32)"
            ),
            "str_slice must call System.String::Substring(int32,int32); got:\n{il}"
        );
        assert!(
            il.contains("callvirt instance char [System.Runtime]System.String::get_Chars(int32)"),
            "str_index after str_slice must call System.String::get_Chars(int32); got:\n{il}"
        );
    }

    #[test]
    fn string_literal_eq_emits_string_equals() {
        let instrs = vec![
            IIRInstr::new(
                "str_const",
                Some("a".into()),
                vec![Operand::Str("HELLO".into())],
                "str",
            ),
            IIRInstr::new(
                "str_const",
                Some("b".into()),
                vec![Operand::Str("HELLO".into())],
                "str",
            ),
            IIRInstr::new("str_eq", Some("ok".into()), vec![
                Operand::Var("a".into()),
                Operand::Var("b".into()),
            ], "i32"),
            IIRInstr::new("ret", None, vec![Operand::Var("ok".into())], "i32"),
        ];
        let mut m = IIRModule::new("Main", "test");
        m.functions.push(IIRFunction::new("main", vec![], "i32", instrs));
        m.entry_point = Some("main".into());
        let il = emit_il(&m, &IIRClrConfig::new("Main")).unwrap();
        assert!(il.contains("ldstr \"HELLO\""), "str_const must emit ldstr; got:\n{il}");
        assert!(
            il.contains("call bool [System.Runtime]System.String::Equals(string, string)"),
            "str_eq must call System.String::Equals(string,string); got:\n{il}"
        );
    }

    #[test]
    fn string_literal_cmp_emits_compare_ordinal_and_sign() {
        let instrs = vec![
            IIRInstr::new(
                "str_const",
                Some("a".into()),
                vec![Operand::Str("ALPHA".into())],
                "str",
            ),
            IIRInstr::new(
                "str_const",
                Some("b".into()),
                vec![Operand::Str("BETA".into())],
                "str",
            ),
            IIRInstr::new("str_cmp", Some("ord".into()), vec![
                Operand::Var("a".into()),
                Operand::Var("b".into()),
            ], "i32"),
            IIRInstr::new("ret", None, vec![Operand::Var("ord".into())], "i32"),
        ];
        let mut m = IIRModule::new("Main", "test");
        m.functions.push(IIRFunction::new("main", vec![], "i32", instrs));
        m.entry_point = Some("main".into());
        let il = emit_il(&m, &IIRClrConfig::new("Main")).unwrap();
        assert!(
            il.contains("call int32 [System.Runtime]System.String::CompareOrdinal(string, string)"),
            "str_cmp must call System.String::CompareOrdinal(string,string); got:\n{il}"
        );
        assert!(
            il.contains("call int32 [System.Runtime]System.Math::Sign(int32)"),
            "str_cmp must normalize via System.Math::Sign(int32); got:\n{il}"
        );
    }

    #[test]
    fn comparisons_emit_cil_opcodes() {
        // The three primitive relations are single opcodes.
        for (op, cil) in [("cmp_eq", "ceq"), ("cmp_lt", "clt"), ("cmp_gt", "cgt")] {
            let il = emit_il(&binop_module(op), &IIRClrConfig::new("Main")).unwrap();
            assert!(
                il.lines().any(|l| l.trim() == cil),
                "op {op:?} must emit a bare `{cil}` instruction; got:\n{il}"
            );
        }
        // The negated relations build on a primitive then `ldc.i4.0; ceq` (i.e. "== 0").
        for (op, base) in [("cmp_ne", "ceq"), ("cmp_le", "cgt"), ("cmp_ge", "clt")] {
            let il = emit_il(&binop_module(op), &IIRClrConfig::new("Main")).unwrap();
            assert!(il.lines().any(|l| l.trim() == base), "op {op:?} builds on `{base}`; got:\n{il}");
            assert!(
                il.contains("ldc.i4.0"),
                "negated relation {op:?} pushes 0 to invert; got:\n{il}"
            );
        }
    }

    #[test]
    fn cons_car_emits_object_array_box_and_unbox() {
        // The lowered shape of `(CAR (CONS 7 9))` (C2): a 2-element object[] cons
        // cell, boxed int atoms, ldelem.ref for CAR, unbox.any for the int result.
        let instrs = vec![
            IIRInstr::new("const", Some("v0".into()), vec![Operand::Int(7)], "i32"),
            IIRInstr::new("const", Some("v1".into()), vec![Operand::Int(9)], "i32"),
            IIRInstr::new("alloc", Some("v2".into()), vec![], "ref<LispyPair>"),
            IIRInstr::new("box", Some("v0b".into()), vec![Operand::Var("v0".into())], "ref<any>"),
            IIRInstr::new(
                "field_store",
                None,
                vec![Operand::Var("v2".into()), Operand::Int(0), Operand::Var("v0b".into())],
                "void",
            ),
            IIRInstr::new("box", Some("v1b".into()), vec![Operand::Var("v1".into())], "ref<any>"),
            IIRInstr::new(
                "field_store",
                None,
                vec![Operand::Var("v2".into()), Operand::Int(1), Operand::Var("v1b".into())],
                "void",
            ),
            IIRInstr::new(
                "field_load",
                Some("v3".into()),
                vec![Operand::Var("v2".into()), Operand::Int(0)],
                "ref<any>",
            ),
            IIRInstr::new("unbox", Some("v3u".into()), vec![Operand::Var("v3".into())], "i32"),
            IIRInstr::new("ret", None, vec![Operand::Var("v3u".into())], "i32"),
        ];
        let mut m = IIRModule::new("Main", "mccarthy-lisp");
        m.functions.push(IIRFunction::new("main", vec![], "i32", instrs));
        m.entry_point = Some("main".into());

        let il = emit_il(&m, &IIRClrConfig::new("Main")).unwrap();
        assert!(il.contains("newarr [System.Runtime]System.Object"), "cons → object[]:\n{il}");
        assert!(il.contains("box [System.Runtime]System.Int32"), "atoms are boxed");
        assert!(il.contains("stelem.ref"), "field_store → stelem.ref");
        assert!(il.contains("ldelem.ref"), "CAR → ldelem.ref");
        assert!(il.contains("unbox.any [System.Runtime]System.Int32"), "result unboxed");
        // The cons cell local is typed object[], the boxed atoms object, ints int32.
        assert!(il.contains("object[] V_2"), "cons cell local is object[]; got:\n{il}");
        assert!(il.contains("object V_3"), "loaded field local is object");
        // The cons array is statically object[], so NO castclass is needed.
        assert!(!il.contains("castclass"), "alloc-ed cons needs no castclass; got:\n{il}");
    }

    #[test]
    fn atom_emits_isinst_xor_predicate_chain() {
        // `(ATOM 7)` lowers to `not (pair? (box 7))`: box the int, test it against
        // object[], collapse to a 0/1 bool, then xor-1 to negate.
        let instrs = vec![
            IIRInstr::new("const", Some("v0".into()), vec![Operand::Int(7)], "i32"),
            IIRInstr::new("box", Some("v0b".into()), vec![Operand::Var("v0".into())], "ref<any>"),
            IIRInstr::new(
                "call_builtin",
                Some("v1".into()),
                vec![Operand::Var("pair?".into()), Operand::Var("v0b".into())],
                "bool",
            ),
            IIRInstr::new(
                "call_builtin",
                Some("v2".into()),
                vec![Operand::Var("not".into()), Operand::Var("v1".into())],
                "bool",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("v2".into())], "i32"),
        ];
        let mut m = IIRModule::new("Main", "mccarthy-lisp");
        m.functions.push(IIRFunction::new("main", vec![], "i32", instrs));
        m.entry_point = Some("main".into());

        let il = emit_il(&m, &IIRClrConfig::new("Main")).unwrap();
        assert!(il.contains("isinst object[]"), "pair? → isinst object[]; got:\n{il}");
        assert!(il.contains("ceq"), "pair? collapses ref/null to a bool with ceq");
        assert!(il.contains("ldc.i4.1\n    xor"), "not → xor 1; got:\n{il}");
        assert!(il.contains("int32 V_"), "predicate result is an int32 local");
    }

    #[test]
    fn eq_emits_double_unbox_then_ceq() {
        // `(EQ 7 7)` lowers to `equal? (box 7) (box 7)`: unbox both, compare.
        let instrs = vec![
            IIRInstr::new("const", Some("a".into()), vec![Operand::Int(7)], "i32"),
            IIRInstr::new("const", Some("b".into()), vec![Operand::Int(7)], "i32"),
            IIRInstr::new("box", Some("ab".into()), vec![Operand::Var("a".into())], "ref<any>"),
            IIRInstr::new("box", Some("bb".into()), vec![Operand::Var("b".into())], "ref<any>"),
            IIRInstr::new(
                "call_builtin",
                Some("r".into()),
                vec![
                    Operand::Var("equal?".into()),
                    Operand::Var("ab".into()),
                    Operand::Var("bb".into()),
                ],
                "bool",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i32"),
        ];
        let mut m = IIRModule::new("Main", "mccarthy-lisp");
        m.functions.push(IIRFunction::new("main", vec![], "i32", instrs));
        m.entry_point = Some("main".into());

        let il = emit_il(&m, &IIRClrConfig::new("Main")).unwrap();
        assert_eq!(
            il.matches("unbox.any [System.Runtime]System.Int32").count(),
            2,
            "equal? unboxes both operands; got:\n{il}"
        );
        assert!(il.contains("ceq"), "equal? → ceq");
    }

    #[test]
    fn symbol_eq_emits_tagged_id_consts_unboxed_and_compared() {
        // `(EQ (QUOTE A) (QUOTE A))` after `intern_symbols_structural`: each symbol
        // is a *tagged integer id* (here `A` → 0x20000000 = 536870912), boxed as an
        // atom — the exact scalar/predicate shape C1–C3 already emit. Symbols need
        // NO new CIL ops: two equal `ldc.i4 <id>`, boxed, then `equal?`-unboxed.
        const SYM_A: i64 = 0x2000_0000; // 536870912, the interned id of `A`
        let instrs = vec![
            IIRInstr::new("const", Some("v0".into()), vec![Operand::Int(SYM_A)], "i32"),
            IIRInstr::new("const", Some("v1".into()), vec![Operand::Int(SYM_A)], "i32"),
            IIRInstr::new("box", Some("v0b".into()), vec![Operand::Var("v0".into())], "ref<any>"),
            IIRInstr::new("box", Some("v1b".into()), vec![Operand::Var("v1".into())], "ref<any>"),
            IIRInstr::new(
                "call_builtin",
                Some("r".into()),
                vec![
                    Operand::Var("equal?".into()),
                    Operand::Var("v0b".into()),
                    Operand::Var("v1b".into()),
                ],
                "bool",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i32"),
        ];
        let mut m = IIRModule::new("Main", "mccarthy-lisp");
        m.functions.push(IIRFunction::new("main", vec![], "i32", instrs));
        m.entry_point = Some("main".into());

        let il = emit_il(&m, &IIRClrConfig::new("Main")).unwrap();
        assert!(il.contains("ldc.i4 536870912"), "tagged symbol id is a const; got:\n{il}");
        assert!(il.contains("box [System.Runtime]System.Int32"), "symbol id boxed as an atom");
        assert_eq!(
            il.matches("unbox.any [System.Runtime]System.Int32").count(),
            2,
            "equal? unboxes both symbol ids"
        );
    }

    #[test]
    fn cond_emits_branches_labels_and_nil_fallthrough() {
        // A minimal COND skeleton: branch on a bool to a label, an unconditional
        // jump to the end, and a nil (`const 0 : ref<LispyPair>`) fall-through that
        // must become `ldnull` (not `ldc.i4 0`) so the object-typed local is sound.
        let instrs = vec![
            IIRInstr::new("const", Some("c".into()), vec![Operand::Int(1)], "bool"),
            IIRInstr::new(
                "jmp_if_false",
                None,
                vec![Operand::Var("c".into()), Operand::Var("L_next".into())],
                "void",
            ),
            IIRInstr::new("const", Some("r".into()), vec![Operand::Int(11)], "i32"),
            IIRInstr::new("jmp", None, vec![Operand::Var("L_end".into())], "void"),
            IIRInstr::new("label", None, vec![Operand::Var("L_next".into())], "void"),
            IIRInstr::new("const", Some("nil".into()), vec![Operand::Int(0)], "ref<LispyPair>"),
            IIRInstr::new("label", None, vec![Operand::Var("L_end".into())], "void"),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i32"),
        ];
        let mut m = IIRModule::new("Main", "mccarthy-lisp");
        m.functions.push(IIRFunction::new("main", vec![], "i32", instrs));
        m.entry_point = Some("main".into());

        let il = emit_il(&m, &IIRClrConfig::new("Main")).unwrap();
        assert!(il.contains("brfalse 'L_next'"), "jmp_if_false → brfalse; got:\n{il}");
        assert!(il.contains("br 'L_end'"), "jmp → br");
        assert!(il.contains("'L_next':"), "label → named anchor");
        assert!(il.contains("'L_end':"), "label → named anchor");
        assert!(il.contains("ldnull"), "const-of-ref-type nil → ldnull; got:\n{il}");
        assert!(il.contains("object[] V_"), "nil local is object[]");
        assert!(!il.contains("ldc.i4 0\n    stloc"), "nil must not be ldc.i4 0");
    }

    #[test]
    fn lambda_emits_second_method_param_ldarg_and_call() {
        // `((LAMBDA (X) (CAR X)) (CONS 7 9))`: a second method `lambda_0(object)`
        // that reads param 0 (ldarg), casts it to object[] (param is statically
        // object), CARs it; `main` builds the cons and `call`s lambda_0 by name.
        let lambda = IIRFunction::new(
            "lambda_0",
            vec![("X".into(), "ref<any>".into())],
            "ref<any>",
            vec![
                IIRInstr::new(
                    "field_load",
                    Some("v0".into()),
                    vec![Operand::Var("X".into()), Operand::Int(0)],
                    "ref<any>",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("v0".into())], "ref<any>"),
            ],
        );
        let main = IIRFunction::new(
            "main",
            vec![],
            "i32",
            vec![
                IIRInstr::new("const", Some("a".into()), vec![Operand::Int(7)], "i32"),
                IIRInstr::new("alloc", Some("c".into()), vec![], "ref<LispyPair>"),
                IIRInstr::new("box", Some("ab".into()), vec![Operand::Var("a".into())], "ref<any>"),
                IIRInstr::new(
                    "field_store",
                    None,
                    vec![Operand::Var("c".into()), Operand::Int(0), Operand::Var("ab".into())],
                    "void",
                ),
                IIRInstr::new(
                    "call",
                    Some("r".into()),
                    vec![Operand::Var("lambda_0".into()), Operand::Var("c".into())],
                    "ref<any>",
                ),
                IIRInstr::new("unbox", Some("ru".into()), vec![Operand::Var("r".into())], "i32"),
                IIRInstr::new("ret", None, vec![Operand::Var("ru".into())], "i32"),
            ],
        );
        let mut m = IIRModule::new("Main", "mccarthy-lisp");
        m.functions.push(lambda);
        m.functions.push(main);
        m.entry_point = Some("main".into());

        let il = emit_il(&m, &IIRClrConfig::new("Main")).unwrap();
        // A distinct lambda method with one object parameter.
        assert!(
            il.contains("object 'lambda_0'(object A_0)"),
            "lambda emitted as its own method; got:\n{il}"
        );
        // The parameter is read with ldarg, not ldloc.
        assert!(il.contains("ldarg 0"), "param read via ldarg; got:\n{il}");
        // The object-typed param must be cast to object[] before ldelem.ref.
        assert!(il.contains("castclass object[]"), "object param cast before CAR; got:\n{il}");
        // main calls lambda_0 by name with the right signature.
        assert!(
            il.contains("call object MainProgram::'lambda_0'(object)"),
            "by-name call; got:\n{il}"
        );
    }

    #[test]
    fn recursive_label_calls_itself_by_name() {
        // A self-recursive LABEL function: `label_0` calls `label_0`. The call is
        // resolved by name, so recursion needs no special handling.
        let label = IIRFunction::new(
            "label_0",
            vec![("X".into(), "ref<any>".into())],
            "ref<any>",
            vec![
                IIRInstr::new(
                    "field_load",
                    Some("h".into()),
                    vec![Operand::Var("X".into()), Operand::Int(0)],
                    "ref<any>",
                ),
                IIRInstr::new(
                    "call",
                    Some("r".into()),
                    vec![Operand::Var("label_0".into()), Operand::Var("h".into())],
                    "ref<any>",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "ref<any>"),
            ],
        );
        let main = IIRFunction::new(
            "main",
            vec![],
            "i32",
            vec![
                IIRInstr::new("const", Some("z".into()), vec![Operand::Int(0)], "i32"),
                IIRInstr::new("ret", None, vec![Operand::Var("z".into())], "i32"),
            ],
        );
        let mut m = IIRModule::new("Main", "mccarthy-lisp");
        m.functions.push(label);
        m.functions.push(main);
        m.entry_point = Some("main".into());

        let il = emit_il(&m, &IIRClrConfig::new("Main")).unwrap();
        assert!(
            il.contains("call object MainProgram::'label_0'(object)"),
            "self-recursive call by name; got:\n{il}"
        );
    }

    #[test]
    fn malicious_label_name_is_rejected_not_injected() {
        // A hostile IIR label carrying CIL directives / newlines must NOT reach the
        // `.il` text — `checked_label` fails closed on any non-identifier character.
        for bad in [
            "L_end\n    .entrypoint\n  ", // newline + directive injection
            "L }",                        // brace closes the method early
            "L_end // comment",           // line comment
            "",                           // empty
        ] {
            let instrs = vec![
                IIRInstr::new("label", None, vec![Operand::Var(bad.into())], "void"),
                IIRInstr::new("const", Some("v0".into()), vec![Operand::Int(1)], "i32"),
                IIRInstr::new("ret", None, vec![Operand::Var("v0".into())], "i32"),
            ];
            let mut m = IIRModule::new("Main", "mccarthy-lisp");
            m.functions.push(IIRFunction::new("main", vec![], "i32", instrs));
            m.entry_point = Some("main".into());
            let err = emit_il(&m, &IIRClrConfig::new("Main")).unwrap_err();
            assert!(
                matches!(err, IIRClrError::InvalidOperand { .. }),
                "label {bad:?} must be rejected, got {err:?}"
            );
        }
        // A legitimate synthetic COND label still passes.
        let instrs = vec![
            IIRInstr::new("label", None, vec![Operand::Var("L_cond_next_1".into())], "void"),
            IIRInstr::new("const", Some("v0".into()), vec![Operand::Int(1)], "i32"),
            IIRInstr::new("ret", None, vec![Operand::Var("v0".into())], "i32"),
        ];
        let mut m = IIRModule::new("Main", "mccarthy-lisp");
        m.functions.push(IIRFunction::new("main", vec![], "i32", instrs));
        m.entry_point = Some("main".into());
        assert!(emit_il(&m, &IIRClrConfig::new("Main")).unwrap().contains("'L_cond_next_1':"));
    }

    #[test]
    fn malicious_function_name_is_rejected_not_injected() {
        // A hostile *function* name flows into `.method`/`call` text — it must be
        // rejected by the same identifier whitelist, never emitted verbatim.
        let evil = IIRFunction::new(
            "f\n  .method public static void Hacked() cil managed { ret }\n  .method x",
            vec![],
            "ref<any>",
            vec![IIRInstr::new("ret", None, vec![Operand::Var("X".into())], "ref<any>")],
        );
        let main = IIRFunction::new(
            "main",
            vec![],
            "i32",
            vec![
                IIRInstr::new("const", Some("z".into()), vec![Operand::Int(0)], "i32"),
                IIRInstr::new("ret", None, vec![Operand::Var("z".into())], "i32"),
            ],
        );
        let mut m = IIRModule::new("Main", "mccarthy-lisp");
        m.functions.push(evil);
        m.functions.push(main);
        m.entry_point = Some("main".into());
        let err = emit_il(&m, &IIRClrConfig::new("Main")).unwrap_err();
        assert!(matches!(err, IIRClrError::InvalidOperand { .. }), "got {err:?}");
    }

    #[test]
    fn const_of_reference_type_rejects_non_nil() {
        // A non-zero constant of reference type is not representable (only nil is a
        // constant ref) — reject rather than emit an ill-typed store.
        let instrs = vec![
            IIRInstr::new("const", Some("x".into()), vec![Operand::Int(5)], "ref<LispyPair>"),
            IIRInstr::new("ret", None, vec![Operand::Var("x".into())], "i32"),
        ];
        let mut m = IIRModule::new("Main", "mccarthy-lisp");
        m.functions.push(IIRFunction::new("main", vec![], "i32", instrs));
        m.entry_point = Some("main".into());
        let err = emit_il(&m, &IIRClrConfig::new("Main")).unwrap_err();
        assert!(matches!(err, IIRClrError::InvalidOperand { .. }));
    }

    #[test]
    fn none_entry_point_falls_back_to_main_and_names_mccarthy_entry() {
        // With `entry_point = None`, the emitter resolves the entry to `"main"`
        // *consistently* — `main` is renamed to `MccarthyEntry` so the launcher's
        // hardcoded `call …::MccarthyEntry()` resolves (never dangles).
        let instrs = vec![
            IIRInstr::new("const", Some("v0".into()), vec![Operand::Int(42)], "i32"),
            IIRInstr::new("ret", None, vec![Operand::Var("v0".into())], "i32"),
        ];
        let mut m = IIRModule::new("Main", "mccarthy-lisp");
        m.functions.push(IIRFunction::new("main", vec![], "i32", instrs));
        m.entry_point = None; // <- the edge case

        let il = emit_il(&m, &IIRClrConfig::new("Main")).unwrap();
        assert!(il.contains("int32 MccarthyEntry()"), "main renamed to MccarthyEntry; got:\n{il}");
        assert!(il.contains("call int32 MainProgram::MccarthyEntry()"), "launcher resolves");
    }

    #[test]
    fn call_to_unknown_function_is_rejected() {
        // A `call` to a function not in the module must be rejected, not emit a
        // dangling by-name call that `ilasm` would fail on later.
        let instrs = vec![
            IIRInstr::new(
                "call",
                Some("r".into()),
                vec![Operand::Var("nonexistent".into())],
                "ref<any>",
            ),
            IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i32"),
        ];
        let mut m = IIRModule::new("Main", "mccarthy-lisp");
        m.functions.push(IIRFunction::new("main", vec![], "i32", instrs));
        m.entry_point = Some("main".into());
        let err = emit_il(&m, &IIRClrConfig::new("Main")).unwrap_err();
        assert!(matches!(err, IIRClrError::UndefinedLabel { .. }), "got {err:?}");
    }

    #[test]
    fn unsupported_op_is_rejected_not_emitted() {
        // A `call_builtin` to a name outside the CLR whitelist (only pair?/not/
        // equal? are emittable today) must be rejected explicitly, not emit junk —
        // e.g. `dyn_pair_new` is a heap builtin handled structurally, never here.
        let mut m = scalar_module(1);
        m.functions[0].instructions.insert(
            0,
            IIRInstr::new(
                "call_builtin",
                Some("p".into()),
                vec![Operand::Var("dyn_pair_new".into())],
                "ref<LispyPair>",
            ),
        );
        let err = emit_il(&m, &IIRClrConfig::new("Main")).unwrap_err();
        assert!(matches!(err, IIRClrError::UnsupportedOp { .. }));
    }

    // ── Byte-tape ops + putchar (LANG-MATRIX LM-C Brainfuck) ─────────────────

    /// A Brainfuck-shaped program: allocate a tape, store a byte, load it, print it
    /// with `putchar`. The `.il` declares an `unsigned int8[]` tape local and uses
    /// `newarr Byte` / `ldelem.u1` / `stelem.i1` to access it; `.` becomes
    /// one byte through `__iir_write_bytes` (LANG83 PR5b); the launcher discards the entry result (no double-print).
    #[test]
    fn brainfuck_byte_tape_and_putchar_lower_to_cil() {
        let instrs = vec![
            IIRInstr::new("const", Some("size".into()), vec![Operand::Int(30_000)], "i32"),
            IIRInstr::new("alloc_bytes", Some("tape".into()), vec![Operand::Var("size".into())], "i32"),
            IIRInstr::new("const", Some("idx".into()), vec![Operand::Int(0)], "i32"),
            IIRInstr::new("const", Some("val".into()), vec![Operand::Int(65)], "i32"),
            IIRInstr::new("store_byte", None, vec![
                Operand::Var("tape".into()), Operand::Var("idx".into()), Operand::Var("val".into()),
            ], "i32"),
            IIRInstr::new("load_byte", Some("got".into()), vec![
                Operand::Var("tape".into()), Operand::Var("idx".into()),
            ], "i32"),
            IIRInstr::new("call_builtin", None, vec![
                Operand::Var("putchar".into()), Operand::Var("got".into()),
            ], "void"),
            IIRInstr::new("const", Some("z".into()), vec![Operand::Int(0)], "i32"),
            IIRInstr::new("ret", None, vec![Operand::Var("z".into())], "i32"),
        ];
        let mut m = IIRModule::new("Main", "test");
        m.functions.push(IIRFunction::new("main", vec![], "i32", instrs));
        m.entry_point = Some("main".into());
        let il = emit_il(&m, &IIRClrConfig::new("Main")).unwrap();

        assert!(il.contains("unsigned int8[] V_"), "the tape is an unsigned int8[] local; got:\n{il}");
        assert!(il.contains("newarr [System.Runtime]System.Byte"), "alloc_bytes → newarr Byte; got:\n{il}");
        assert!(il.contains("ldelem.u1"), "load_byte → ldelem.u1 (unsigned); got:\n{il}");
        assert!(il.contains("stelem.i1"), "store_byte → stelem.i1; got:\n{il}");
        // LANG83 PR5b: the masked byte as a one-char string through the byte
        // writer (so `.` of 65 is the byte `A`, and 255 is the byte FF, not
        // Console.Write(char)'s UTF-8 C3 BF).
        assert!(
            il.contains("call string [System.Runtime]System.Char::ToString(char)\n    call void MainProgram::__iir_write_bytes(string)"),
            "putchar writes one byte; got:\n{il}"
        );
        assert!(!il.contains("System.Console::Write(char)"), "{il}");
        // A putchar program "prints" → the launcher discards the entry result.
        let launcher = il.split(".entrypoint").nth(1).expect("a launcher");
        // A putchar program keeps its result too now — it goes to stderr, so it
        // cannot double-print onto the stdout the program itself is writing.
        assert!(!launcher.contains("pop"),
            "launcher must not discard the entry result any more; got:\n{il}");
        assert!(launcher.contains("<<EXIT>>"),
            "launcher must emit the result to stderr; got:\n{il}");
        assert!(
            !launcher.contains("WriteLine"),
            "a printing (putchar) program must not re-print the exit value; got:\n{il}"
        );
    }

    /// `getchar` reads a character via `Console::Read()`.
    #[test]
    fn getchar_reads_via_console_read() {
        let instrs = vec![
            IIRInstr::new("call_builtin", Some("c".into()), vec![Operand::Var("getchar".into())], "i32"),
            IIRInstr::new("ret", None, vec![Operand::Var("c".into())], "i32"),
        ];
        let mut m = IIRModule::new("Main", "test");
        m.functions.push(IIRFunction::new("main", vec![], "i32", instrs));
        m.entry_point = Some("main".into());
        let il = emit_il(&m, &IIRClrConfig::new("Main")).unwrap();
        assert!(
            il.contains("call int32 [System.Console]System.Console::Read()"),
            "getchar → Console.Read(); got:\n{il}"
        );
    }

    /// E4-dyn: BASIC string `INPUT A$` lowers to `call_builtin "input_str"`,
    /// which reads a whole line as the string value via `Console.ReadLine()` —
    /// and, unlike numeric `input_i64`, does *not* parse it (`Int32.Parse` must
    /// not appear). The `str` result stores into a `System.String` local.
    #[test]
    fn input_str_reads_line_via_console_readline() {
        let instrs = vec![
            IIRInstr::new("call_builtin", Some("s".into()), vec![Operand::Var("input_str".into())], "str"),
            IIRInstr::new("const", Some("z".into()), vec![Operand::Int(0)], "i32"),
            IIRInstr::new("ret", None, vec![Operand::Var("z".into())], "i32"),
        ];
        let mut m = IIRModule::new("Main", "test");
        m.functions.push(IIRFunction::new("main", vec![], "i32", instrs));
        m.entry_point = Some("main".into());
        let il = emit_il(&m, &IIRClrConfig::new("Main")).unwrap();
        assert!(
            il.contains("call string [System.Console]System.Console::ReadLine()"),
            "input_str → Console.ReadLine(); got:\n{il}"
        );
        assert!(
            !il.contains("Int32::Parse"),
            "input_str is a raw string read — it must NOT parse the line; got:\n{il}"
        );
    }

    /// `store_byte` with a dest is rejected — it produces no value.
    #[test]
    fn store_byte_with_dest_is_rejected() {
        let instrs = vec![
            IIRInstr::new("const", Some("size".into()), vec![Operand::Int(8)], "i32"),
            IIRInstr::new("alloc_bytes", Some("tape".into()), vec![Operand::Var("size".into())], "i32"),
            IIRInstr::new("const", Some("idx".into()), vec![Operand::Int(0)], "i32"),
            IIRInstr::new("const", Some("val".into()), vec![Operand::Int(1)], "i32"),
            IIRInstr::new("store_byte", Some("oops".into()), vec![
                Operand::Var("tape".into()), Operand::Var("idx".into()), Operand::Var("val".into()),
            ], "i32"),
            IIRInstr::new("ret", None, vec![Operand::Var("idx".into())], "i32"),
        ];
        let mut m = IIRModule::new("Main", "test");
        m.functions.push(IIRFunction::new("main", vec![], "i32", instrs));
        m.entry_point = Some("main".into());
        let err = emit_il(&m, &IIRClrConfig::new("Main")).unwrap_err();
        assert!(matches!(err, IIRClrError::InvalidOperand { .. }), "store_byte must not have a dest");
    }

    // ── f64 (double) support — LANG-FULL E3 (ALGOL `real`) ───────────

    /// An `f64` program: a `real` local seeded with `2.5`, multiplied by `2.0`,
    /// compared `== 5.0`, folding to an integer exit code. The `.il` must declare
    /// the real registers as `float64`, push their literals with `ldc.r8`, and
    /// use the stack-type-overloaded `mul`/`ceq` (no opcode change for doubles).
    #[test]
    fn f64_program_emits_float64_locals_ldc_r8_and_mul() {
        let instrs = vec![
            IIRInstr::new("const", Some("r".into()), vec![Operand::Float(2.5)], "f64"),
            IIRInstr::new("const", Some("two".into()), vec![Operand::Float(2.0)], "f64"),
            IIRInstr::new("mul", Some("p".into()),
                vec![Operand::Var("r".into()), Operand::Var("two".into())], "f64"),
            IIRInstr::new("const", Some("five".into()), vec![Operand::Float(5.0)], "f64"),
            IIRInstr::new("cmp_eq", Some("eq".into()),
                vec![Operand::Var("p".into()), Operand::Var("five".into())], "f64"),
            IIRInstr::new("ret", None, vec![Operand::Var("eq".into())], "i32"),
        ];
        let mut m = IIRModule::new("Main", "test");
        m.functions.push(IIRFunction::new("main", vec![], "i32", instrs));
        m.entry_point = Some("main".into());
        let il = emit_il(&m, &IIRClrConfig::new("Main")).unwrap();
        assert!(il.contains("float64 V_"), "real registers must be float64 locals; got:\n{il}");
        assert!(il.contains("ldc.r8 ("), "f64 literals must use ldc.r8 (byte form); got:\n{il}");
        assert!(il.contains("    mul\n"), "f64 multiply uses the overloaded `mul`; got:\n{il}");
        assert!(il.contains("    ceq\n"), "f64 equality uses the overloaded `ceq`; got:\n{il}");
        // The comparison result is an int32 (the exit-code fold), not a float.
        assert!(il.contains("int32 V_"), "the cmp_eq result is an int32 local; got:\n{il}");
    }

    /// `ldc.r8` uses the exact little-endian IEEE-754 bytes so a `real` constant
    /// round-trips bit-for-bit (2.0 → `00 00 00 00 00 00 00 40`).
    #[test]
    fn f64_constant_uses_exact_byte_form() {
        let instrs = vec![
            IIRInstr::new("const", Some("two".into()), vec![Operand::Float(2.0)], "f64"),
            IIRInstr::new("ret", None, vec![Operand::Var("two".into())], "i32"),
        ];
        let mut m = IIRModule::new("Main", "test");
        m.functions.push(IIRFunction::new("main", vec![], "i32", instrs));
        m.entry_point = Some("main".into());
        let il = emit_il(&m, &IIRClrConfig::new("Main")).unwrap();
        assert!(il.contains("ldc.r8 (00 00 00 00 00 00 00 40)"),
            "2.0 should be the exact IEEE-754 LE bytes; got:\n{il}");
    }

    #[test]
    fn string_procedure_return_and_call_use_string_signatures() {
        let pick = IIRFunction::new(
            "pick",
            vec![("n".into(), "i32".into())],
            "str",
            vec![
                IIRInstr::new("str_const", Some("answer".into()), vec![Operand::Str("HI".into())], "str"),
                IIRInstr::new("ret", None, vec![Operand::Var("answer".into())], "str"),
            ],
        );
        let main = IIRFunction::new(
            "main",
            vec![],
            "i32",
            vec![
                IIRInstr::new("const", Some("n".into()), vec![Operand::Int(1)], "i32"),
                IIRInstr::new(
                    "call",
                    Some("returned".into()),
                    vec![Operand::Var("pick".into()), Operand::Var("n".into())],
                    "str",
                ),
                IIRInstr::new("str_const", Some("expected".into()), vec![Operand::Str("HI".into())], "str"),
                IIRInstr::new(
                    "str_eq",
                    Some("matches".into()),
                    vec![Operand::Var("returned".into()), Operand::Var("expected".into())],
                    "i64",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("matches".into())], "i32"),
            ],
        );
        let mut module = IIRModule::new("StringProcedure", "test");
        module.functions.extend([pick, main]);
        module.entry_point = Some("main".into());
        let il = emit_il(&module, &IIRClrConfig::new("StringProcedure")).unwrap();
        assert!(il.contains("string 'pick'(int32 A_0)"), "missing string procedure signature:\n{il}");
        assert!(
            il.contains("call string StringProcedureProgram::'pick'(int32)"),
            "missing string call signature:\n{il}"
        );
        assert!(
            il.contains("System.String::Equals(string, string)"),
            "string equality must use System.String::Equals:\n{il}"
        );
    }

    /// An `array_set` whose element hint disagrees with the array handle's own
    /// declared type must be REFUSED, not emitted.
    ///
    /// This is memory safety, not tidiness. `stelem.i8` against an `int32[]`
    /// makes the CoreCLR JIT scale the element address by 8 while the bounds
    /// check still uses the array's element COUNT — an 8x address scale behind a
    /// 1x bounds check. Writing index 1023 of an `int32[1024]` stores eight
    /// bytes ~4 KB past the end, into whatever object follows on the heap, and
    /// the process exits 0 with no exception. While every element collapsed to
    /// `int32[]`/`.i4` the disagreement was invisible; giving the backend a real
    /// int64 model is what made it reachable.
    #[test]
    fn array_access_refuses_a_narrower_element_than_the_handle() {
        // The sibling test above covers the widening direction (`int32[]` handle
        // + `.i8` access, the out-of-bounds write). This is the narrowing one:
        // `ldelem.i4`/`stelem.i4` on an `int64[]` quietly reads or writes half an
        // element — no fault, just a wrong value.
        let (alloc_hint, access_hint) = ("array<i64>", "i32");
        {
            let f = IIRFunction::new("main", vec![], "i32", vec![
                IIRInstr::new("const", Some("n".into()), vec![Operand::Int(4)], "i32"),
                IIRInstr::new("alloc_array", Some("a".into()),
                    vec![Operand::Var("n".into())], alloc_hint),
                IIRInstr::new("const", Some("i".into()), vec![Operand::Int(0)], "i32"),
                IIRInstr::new("const", Some("v".into()), vec![Operand::Int(7)], access_hint),
                IIRInstr::new("array_set", None,
                    vec![Operand::Var("a".into()), Operand::Var("i".into()), Operand::Var("v".into())],
                    access_hint),
                IIRInstr::new("const", Some("z".into()), vec![Operand::Int(0)], "i32"),
                IIRInstr::new("ret", None, vec![Operand::Var("z".into())], "i32"),
            ]);
            let mut m = IIRModule::new("Main", "test");
            m.functions.push(f);
            m.entry_point = Some("main".into());

            let err = emit_il(&m, &IIRClrConfig::new("Main")).expect_err(
                "an element/handle type disagreement must be refused, not emitted                  ({alloc_hint} handle vs {access_hint} access)",
            );
            let text = format!("{err:?}");
            assert!(
                text.contains("array_set") || text.contains("element"),
                "the refusal must name the offending access; got {text}"
            );
        }
    }

    // ── #21506: unreachable IL after an unconditional terminator ─────────────

    /// The `main` method body of `il` as trimmed lines (after `.locals`/`.maxstack`).
    fn entry_body(il: &str) -> Vec<String> {
        let start = il.find("MccarthyEntry(").expect("entry method");
        let rest = &il[start..];
        let end = rest.find("\n  }").expect("method end");
        rest[..end].lines().skip(1).map(|l| l.trim().to_string())
            .filter(|l| !l.starts_with(".maxstack") && !l.starts_with(".locals")).collect()
    }

    fn il_of(instrs: Vec<IIRInstr>) -> String {
        let mut m = IIRModule::new("Main", "nib");
        m.functions.push(IIRFunction::new("main", vec![], "i32", instrs));
        m.entry_point = Some("main".into());
        emit_il(&m, &IIRClrConfig::new("Main")).unwrap()
    }

    fn lbl(n: &str) -> IIRInstr {
        IIRInstr::new("label", None, vec![Operand::Var(n.into())], "void")
    }
    fn konst(d: &str, v: i64) -> IIRInstr {
        IIRInstr::new("const", Some(d.into()), vec![Operand::Int(v)], "i32")
    }
    fn ret(v: &str) -> IIRInstr {
        IIRInstr::new("ret", None, vec![Operand::Var(v.into())], "i32")
    }

    #[test]
    fn code_after_ret_is_not_emitted() {
        // `return 1; let d = 2;` — the dead `const d` must vanish and the
        // method must end exactly at its `ret`.
        let il = il_of(vec![konst("r", 1), ret("r"), konst("d", 2)]);
        let body = entry_body(&il);
        assert_eq!(body.last().map(String::as_str), Some("ret"), "body:\n{body:?}");
        assert_eq!(body.iter().filter(|l| *l == "ret").count(), 1, "body:\n{body:?}");
        assert!(!body.iter().any(|l| l.starts_with("ldc.i4.2")), "dead const emitted: {body:?}");
    }

    #[test]
    fn code_after_ret_void_and_jmp_is_not_emitted() {
        let il = il_of(vec![
            IIRInstr::new("jmp", None, vec![Operand::Var("L_end".into())], "void"),
            konst("dead", 77),
            lbl("L_end"),
            konst("r", 5),
            ret("r"),
            IIRInstr::new("ret_void", None, vec![], "void"),
        ]);
        let body = entry_body(&il);
        assert!(!body.iter().any(|l| l.contains("77")), "dead const emitted: {body:?}");
        assert_eq!(body.last().map(String::as_str), Some("ret"), "{body:?}");
        assert_eq!(body.iter().filter(|l| *l == "ret").count(), 1, "{body:?}");
        assert!(body.iter().any(|l| l == "'L_end':"), "live label kept: {body:?}");
    }

    #[test]
    fn return_in_if_arm_keeps_the_else_label_and_drops_the_dead_jump() {
        // if (c) { return 1; <dead: br END> } else-label: return 2; END:
        let il = il_of(vec![
            konst("c", 1),
            IIRInstr::new("jmp_if_false", None,
                vec![Operand::Var("c".into()), Operand::Var("L_else".into())], "void"),
            konst("a", 1),
            ret("a"),
            IIRInstr::new("jmp", None, vec![Operand::Var("L_end".into())], "void"),
            lbl("L_else"),
            konst("b", 2),
            ret("b"),
            lbl("L_end"),
            konst("z", 9),
            ret("z"),
        ]);
        let body = entry_body(&il);
        assert!(body.iter().any(|l| l == "'L_else':"), "else label is a live target: {body:?}");
        // The `br L_end` after the arm's `ret` was dead, so `L_end` and the
        // `const 9; ret` block it heads are unreachable and dropped.
        assert!(!body.iter().any(|l| l.contains("L_end")), "{body:?}");
        assert!(!body.iter().any(|l| l.contains(" 9")), "{body:?}");
        assert_eq!(body.iter().filter(|l| *l == "ret").count(), 2, "{body:?}");
    }

    #[test]
    fn loop_exit_keeps_labels_reached_by_live_branches() {
        // L_top: if !c goto L_done; ...; jmp L_top; (dead const) L_done: ret
        let il = il_of(vec![
            konst("c", 1),
            lbl("L_top"),
            IIRInstr::new("jmp_if_false", None,
                vec![Operand::Var("c".into()), Operand::Var("L_done".into())], "void"),
            IIRInstr::new("jmp", None, vec![Operand::Var("L_top".into())], "void"),
            konst("dead", 66),
            lbl("L_done"),
            ret("c"),
        ]);
        let body = entry_body(&il);
        assert!(body.iter().any(|l| l == "'L_top':") && body.iter().any(|l| l == "'L_done':"), "{body:?}");
        assert!(!body.iter().any(|l| l.contains("66")), "{body:?}");
        assert_eq!(body.last().map(String::as_str), Some("ret"));
    }

    #[test]
    fn a_label_referenced_only_from_dead_code_is_dropped() {
        let il = il_of(vec![
            konst("r", 1),
            ret("r"),
            IIRInstr::new("jmp", None, vec![Operand::Var("L_x".into())], "void"),
            lbl("L_x"),
            konst("d", 55),
            ret("d"),
        ]);
        let body = entry_body(&il);
        assert!(!body.iter().any(|l| l.contains("L_x") || l.contains("55")), "{body:?}");
        assert_eq!(body.iter().filter(|l| *l == "ret").count(), 1, "{body:?}");
    }

    #[test]
    fn code_after_trap_is_not_emitted() {
        let il = il_of(vec![
            IIRInstr::new("trap", None,
                vec![Operand::Str(interpreter_ir::exception_kind::TRAP_DIV_ZERO.into())], "void"),
            konst("d", 33),
        ]);
        let body = entry_body(&il);
        assert_eq!(body.last().map(String::as_str), Some("throw"), "{body:?}");
    }
}
