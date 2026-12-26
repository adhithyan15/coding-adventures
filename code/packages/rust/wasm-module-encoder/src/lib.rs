//! Encode `wasm-types::WasmModule` into raw WebAssembly bytes.
//!
//! This encoder supports both **WASM 1.0** (pure numeric types) and the
//! **WasmGC** extension (struct types, anyref, i31ref, StructRef).
//!
//! ## WasmGC type section
//!
//! When [`WasmModule::struct_types`] is non-empty, the type section is
//! extended.  Function types are emitted first (tagged `0x60`), then struct
//! types.  Each struct type is wrapped in a *sub-type descriptor*:
//!
//! ```text
//! 0x50        ;; sub-type marker (open recursion group entry)
//! 0x00        ;; no supertypes (0-length vector)
//! 0x5F        ;; struct type marker
//! <n: u32 LEB128>   ;; number of fields
//! for each field:
//!   <val_type bytes>       ;; ValueType::encode()
//!   <mutability: 0x00|0x01>
//! ```
//!
//! This format follows the WasmGC binary encoding spec
//! (https://github.com/WebAssembly/gc/blob/main/proposals/gc/MVP.md#types).
//!
//! ## GC instruction helpers
//!
//! [`GcInstruction`] and [`encode_gc_instruction`] provide typed helpers for
//! emitting WasmGC opcodes into a function body's code buffer.  All GC
//! instructions use the `0xFB` prefix byte.

use std::fmt;

use wasm_leb128::encode_unsigned;
use wasm_types::{
    CustomSection, DataSegment, Element, Export, ExternalKind, FieldType, FuncType, FunctionBody,
    Global, GlobalType, Import, ImportTypeInfo, Limits, MemoryType, StructType, TableType,
    ValueType, WasmModule,
};
use wasm_types::{AbstractHeapType, HeapType};

pub const WASM_MAGIC: [u8; 4] = [0x00, 0x61, 0x73, 0x6D];
pub const WASM_VERSION: [u8; 4] = [0x01, 0x00, 0x00, 0x00];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WasmEncodeError {
    pub message: String,
}

impl WasmEncodeError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for WasmEncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for WasmEncodeError {}

pub fn encode_module(module: &WasmModule) -> Result<Vec<u8>, WasmEncodeError> {
    let mut sections = Vec::new();

    for custom in &module.customs {
        sections.extend(encode_section(0, encode_custom(custom)));
    }
    // ── Type section: function types + WasmGC struct types ──────────────────
    //
    // The type section carries both function types and GC struct types.
    // Function types come first (tagged 0x60), then struct types (each
    // wrapped in a sub-type descriptor starting with 0x50).
    //
    // We only emit the section if at least one type is present.
    let has_types = !module.types.is_empty() || !module.struct_types.is_empty();
    if has_types {
        let total_count = module.types.len() + module.struct_types.len();
        let mut type_section = encode_u32(total_count as u32);
        for ft in &module.types {
            type_section.extend(encode_func_type(ft));
        }
        for st in &module.struct_types {
            type_section.extend(encode_struct_type(st));
        }
        sections.extend(encode_section(1, type_section));
    }
    if !module.imports.is_empty() {
        sections.extend(encode_section(2, encode_imports(&module.imports)?));
    }
    if !module.functions.is_empty() {
        sections.extend(encode_section(
            3,
            encode_vector(&module.functions, |index| encode_u32(*index)),
        ));
    }
    if !module.tables.is_empty() {
        sections.extend(encode_section(
            4,
            encode_vector(&module.tables, encode_table_type),
        ));
    }
    if !module.memories.is_empty() {
        sections.extend(encode_section(
            5,
            encode_vector(&module.memories, encode_memory_type),
        ));
    }
    if !module.globals.is_empty() {
        sections.extend(encode_section(
            6,
            encode_vector(&module.globals, encode_global),
        ));
    }
    if !module.exports.is_empty() {
        sections.extend(encode_section(
            7,
            encode_vector(&module.exports, encode_export),
        ));
    }
    if let Some(start) = module.start {
        sections.extend(encode_section(8, encode_u32(start)));
    }
    if !module.elements.is_empty() {
        sections.extend(encode_section(
            9,
            encode_vector(&module.elements, encode_element),
        ));
    }
    if !module.code.is_empty() {
        sections.extend(encode_section(10, encode_function_bodies(&module.code)));
    }
    if !module.data.is_empty() {
        sections.extend(encode_section(
            11,
            encode_vector(&module.data, encode_data_segment),
        ));
    }

    let mut bytes = Vec::new();
    bytes.extend_from_slice(&WASM_MAGIC);
    bytes.extend_from_slice(&WASM_VERSION);
    bytes.extend(sections);
    Ok(bytes)
}

fn encode_section(section_id: u8, payload: Vec<u8>) -> Vec<u8> {
    let mut bytes = vec![section_id];
    bytes.extend(encode_u32(payload.len() as u32));
    bytes.extend(payload);
    bytes
}

fn encode_u32(value: u32) -> Vec<u8> {
    encode_unsigned(value as u64)
}

/// As [`encode_u32`], for a 64-bit memory's limits (W25 / memory64
/// proposal) -- a real `min`/`max` can be as large as `2^48`, past `u32`.
fn encode_u64(value: u64) -> Vec<u8> {
    encode_unsigned(value)
}

fn encode_name(text: &str) -> Vec<u8> {
    let mut bytes = encode_u32(text.len() as u32);
    bytes.extend_from_slice(text.as_bytes());
    bytes
}

fn encode_vector<T>(values: &[T], mut encode: impl FnMut(&T) -> Vec<u8>) -> Vec<u8> {
    let mut bytes = encode_u32(values.len() as u32);
    for value in values {
        bytes.extend(encode(value));
    }
    bytes
}

/// Encode a vector of `ValueType` values with a LEB128 count prefix.
///
/// In WASM 1.0, every value type was a single byte; the entire params/results
/// vector was just `[count, byte, byte, ...]`.  With WasmGC, reference types
/// like `StructRef(n)` take two or more bytes, so we flatten by extending with
/// each type's `encode()` result rather than casting to `u8`.
///
/// ```text
/// [I32, I32]  →  [0x02, 0x7F, 0x7F]
/// [Anyref]    →  [0x01, 0x6E]
/// [StructRef(1)] → [0x01, 0x63, 0x01]
/// ```
fn encode_value_types(types: &[ValueType]) -> Vec<u8> {
    let mut bytes = encode_u32(types.len() as u32);
    for vt in types {
        bytes.extend(vt.encode());
    }
    bytes
}

fn encode_func_type(func_type: &FuncType) -> Vec<u8> {
    let mut bytes = vec![0x60];
    bytes.extend(encode_value_types(&func_type.params));
    bytes.extend(encode_value_types(&func_type.results));
    bytes
}

/// Encodes a TABLE's limits when `is64` is `false` (the overwhelmingly
/// common case) -- `min`/`max` narrowed to `u32`. `encode_table_type` below
/// dispatches to this only for a 32-bit table; an `is64` table (table64
/// proposal, W26) uses its own `u64leb`-encoding path instead, mirroring
/// `encode_memory_type`'s own `is64` branch.
fn encode_limits(limits: &Limits) -> Vec<u8> {
    let mut bytes = Vec::new();
    match limits.max {
        Some(max) => {
            bytes.push(0x01);
            bytes.extend(encode_u32(limits.min as u32));
            bytes.extend(encode_u32(max as u32));
        }
        None => {
            bytes.push(0x00);
            bytes.extend(encode_u32(limits.min as u32));
        }
    }
    bytes
}

/// Mirrors `wasm-module-parser`'s `parse_limits` decode exactly: bit 0 of
/// the flags byte is "max present" (shared with `encode_limits`), bit 1 is
/// "shared" (threads proposal, memory only -- WASM18), bit 2 is "64-bit
/// index" (memory64 proposal, W25) -- `min`/`max` are encoded as `u64leb`
/// instead of `u32leb` when bit 2 is set. `encode_limits` alone can't
/// express the shared/is64 bits, so memory needs its own encoder rather
/// than reusing it.
fn encode_memory_type(memory_type: &MemoryType) -> Vec<u8> {
    const IS64_FLAG: u8 = 0x04;
    let mut bytes = Vec::new();
    let has_max = memory_type.limits.max.is_some();
    let flags = (has_max as u8) | ((memory_type.shared as u8) << 1) | ((memory_type.is64 as u8) * IS64_FLAG);
    bytes.push(flags);
    if memory_type.is64 {
        bytes.extend(encode_u64(memory_type.limits.min));
        if let Some(max) = memory_type.limits.max {
            bytes.extend(encode_u64(max));
        }
    } else {
        bytes.extend(encode_u32(memory_type.limits.min as u32));
        if let Some(max) = memory_type.limits.max {
            bytes.extend(encode_u32(max as u32));
        }
    }
    bytes
}

/// Mirrors `encode_memory_type`'s own `is64` branch (W25), minus the
/// `shared` bit (tables never carry one, WASM18's threads proposal has no
/// shared-table concept) -- table64 proposal, W26: `flags` bit 2 (`0x04`)
/// set means `min`/`max` are `u64leb` instead of `u32leb`.
fn encode_table_type(table_type: &TableType) -> Vec<u8> {
    const IS64_FLAG: u8 = 0x04;
    let mut bytes = vec![table_type.element_type];
    if table_type.is64 {
        let has_max = table_type.limits.max.is_some();
        bytes.push((has_max as u8) | IS64_FLAG);
        bytes.extend(encode_u64(table_type.limits.min));
        if let Some(max) = table_type.limits.max {
            bytes.extend(encode_u64(max));
        }
    } else {
        bytes.extend(encode_limits(&table_type.limits));
    }
    bytes
}

fn encode_global_type(global_type: &GlobalType) -> Vec<u8> {
    // GlobalType holds a ValueType which may now be multi-byte (WasmGC).
    let mut bytes = global_type.value_type.encode();
    bytes.push(if global_type.mutable { 0x01 } else { 0x00 });
    bytes
}

fn encode_imports(imports: &[Import]) -> Result<Vec<u8>, WasmEncodeError> {
    let mut bytes = encode_u32(imports.len() as u32);
    for import in imports {
        bytes.extend(encode_import(import)?);
    }
    Ok(bytes)
}

fn encode_import(import: &Import) -> Result<Vec<u8>, WasmEncodeError> {
    let mut bytes = Vec::new();
    bytes.extend(encode_name(&import.module_name));
    bytes.extend(encode_name(&import.name));
    bytes.push(import.kind as u8);

    match (&import.kind, &import.type_info) {
        (ExternalKind::Function, ImportTypeInfo::Function(type_index)) => {
            bytes.extend(encode_u32(*type_index));
        }
        (ExternalKind::Table, ImportTypeInfo::Table(table_type)) => {
            bytes.extend(encode_table_type(table_type));
        }
        (ExternalKind::Memory, ImportTypeInfo::Memory(memory_type)) => {
            bytes.extend(encode_memory_type(memory_type));
        }
        (ExternalKind::Global, ImportTypeInfo::Global(global_type)) => {
            bytes.extend(encode_global_type(global_type));
        }
        // W21 (exceptions proposal): a tag's own "type" immediate IS just a
        // type-section index, encoded identically to a function import's
        // (`encode_u32`, no wrapper type) -- see `encode_import`'s own
        // `ImportTypeInfo::Tag` doc comment for why this crate isn't
        // actually exercised by this repo's `wasm-wast-parser`-driven
        // corpus pipeline; this arm exists so the workspace keeps
        // compiling now that `ExternalKind`/`ImportTypeInfo` both gained a
        // `Tag` variant, per this repo's own "run `cargo build
        // --workspace`" lesson.
        (ExternalKind::Tag, ImportTypeInfo::Tag(type_index)) => {
            bytes.extend(encode_u32(*type_index));
        }
        (ExternalKind::Function, _) => {
            return Err(WasmEncodeError::new(
                "function imports require a function type index",
            ));
        }
        (ExternalKind::Table, _) => {
            return Err(WasmEncodeError::new(
                "table imports require TableType metadata",
            ));
        }
        (ExternalKind::Memory, _) => {
            return Err(WasmEncodeError::new(
                "memory imports require MemoryType metadata",
            ));
        }
        (ExternalKind::Global, _) => {
            return Err(WasmEncodeError::new(
                "global imports require GlobalType metadata",
            ));
        }
        (ExternalKind::Tag, _) => {
            return Err(WasmEncodeError::new(
                "tag imports require a type index (ImportTypeInfo::Tag)",
            ));
        }
    }

    Ok(bytes)
}

fn encode_export(export: &Export) -> Vec<u8> {
    let mut bytes = encode_name(&export.name);
    bytes.push(export.kind as u8);
    bytes.extend(encode_u32(export.index));
    bytes
}

fn encode_global(global: &Global) -> Vec<u8> {
    let mut bytes = encode_global_type(&global.global_type);
    bytes.extend_from_slice(&global.init_expr);
    bytes
}

/// Encodes one of the four binary element-segment modes this repo
/// supports (task #97, `code/specs/W17-wasm-bulk-table-ops.md`): 0
/// (active, implicit table 0, funcidx-list), 1 (passive, funcidx-list),
/// 2 (active, explicit table, funcidx-list), 5 (passive, exprs-list --
/// the only exprs mode this repo produces, and only ever `funcref`).
/// Modes 3/4/6/7 (declarative, or an ACTIVE segment carrying exprs) are
/// never encoded here: `function_indices` can only contain a real `None`
/// (a `ref.null` entry, requiring an exprs-list mode) for an ACTIVE
/// segment too, mirroring the mode-1-vs-5 split already used for a
/// PASSIVE one immediately below (gap 1 of the `elem.wast`/`table.wast`
/// investigation pass, see `code/specs/W07-wasm-post-mvp-epics.md`'s
/// addendum): `wasm-wast-parser`'s own text parser used to reject any
/// ACTIVE segment using the exprs-list form outright specifically
/// BECAUSE this function's active branch used to unconditionally emit
/// mode 0/2 (funcidx-list only) and `unwrap_or(0)`, which would have
/// silently turned a real `(ref.null extern)`/`(ref.null func)` entry
/// into a live reference to function 0 on encode -- a real, reachable
/// data-corruption bug, not a hypothetical one: `elem.wast`'s own
/// "Initializing a table with an externref-type element segment" test
/// (the corpus census that justified the old rejection turned out to be
/// wrong) needs exactly this shape in the TEXT format. Fixing the root
/// cause HERE, instead of just relaxing the parser's rejection, is what
/// makes lifting that rejection safe: any OTHER future producer of an
/// `Element` with `is_passive: false` and a `None` entry (not just
/// `wasm-wast-parser`) now encodes correctly instead of silently
/// corrupting, the same "fix the backend, not just the one caller"
/// discipline this repo applies elsewhere (see `feedback_verify_backend_
/// totality_across_producers` in project lessons).
fn encode_element(element: &Element) -> Vec<u8> {
    let has_null_entry = element.function_indices.iter().any(|f| f.is_none());
    if element.is_passive {
        if !has_null_entry {
            // Mode 1: passive, funcidx-list.
            let mut bytes = encode_u32(1);
            bytes.push(0x00); // elemkind: funcref
            bytes.extend(encode_u32(element.function_indices.len() as u32));
            for func_index in &element.function_indices {
                bytes.extend(encode_u32(func_index.unwrap_or(0)));
            }
            bytes
        } else {
            // Mode 5: passive, exprs-list (funcref only).
            let mut bytes = encode_u32(5);
            bytes.push(0x70); // reftype: funcref
            bytes.extend(encode_u32(element.function_indices.len() as u32));
            for func_index in &element.function_indices {
                match func_index {
                    Some(idx) => {
                        bytes.push(0xD2); // ref.func
                        bytes.extend(encode_u32(*idx));
                        bytes.push(0x0B); // end
                    }
                    None => {
                        bytes.push(0xD0); // ref.null
                        bytes.push(0x70); // heaptype: func
                        bytes.push(0x0B); // end
                    }
                }
            }
            bytes
        }
    } else if !has_null_entry {
        // Mode 0 / 2: active, funcidx-list -- unchanged from before this
        // fix, still the common case (every entry a real function index).
        let mut bytes = if element.table_index == 0 {
            encode_u32(0) // Mode 0: active, implicit table 0.
        } else {
            let mut b = encode_u32(2); // Mode 2: active, explicit table.
            b.extend(encode_u32(element.table_index));
            b
        };
        bytes.extend_from_slice(&element.offset_expr);
        bytes.extend(encode_u32(element.function_indices.len() as u32));
        for func_index in &element.function_indices {
            bytes.extend(encode_u32(func_index.unwrap_or(0)));
        }
        bytes
    } else {
        // Mode 4 / 6: active, exprs-list -- the new case this fix adds,
        // needed whenever a `None` (`ref.null`) entry is present (a
        // funcidx-list has no way to represent null at all). Byte layout
        // per the real spec's binary format (`binary/modules.rst`'s
        // `elem` production): mode 4 is `e:expr el*:vec(expr)` -- table
        // index is always implicit 0, and there is NO reftype byte at all
        // (always funcref); mode 6 is `x:tableidx e:expr et:reftype
        // el*:vec(expr)` -- explicit table index BEFORE the offset expr,
        // and a real reftype byte AFTER it. The two modes are laid out
        // differently enough (not just a shared prefix like 0-vs-2) that
        // they're built as two separate byte sequences rather than one
        // shared skeleton with conditional pieces spliced in.
        let mut bytes = if element.table_index == 0 {
            encode_u32(4) // Mode 4: active, implicit table 0, exprs.
        } else {
            let mut b = encode_u32(6); // Mode 6: active, explicit table, exprs.
            b.extend(encode_u32(element.table_index));
            b
        };
        bytes.extend_from_slice(&element.offset_expr);
        if element.table_index != 0 {
            bytes.push(0x70); // reftype: funcref (mode 6 only -- mode 4 has none).
        }
        bytes.extend(encode_u32(element.function_indices.len() as u32));
        for func_index in &element.function_indices {
            match func_index {
                Some(idx) => {
                    bytes.push(0xD2); // ref.func
                    bytes.extend(encode_u32(*idx));
                    bytes.push(0x0B); // end
                }
                None => {
                    bytes.push(0xD0); // ref.null
                    bytes.push(0x70); // heaptype: func
                    bytes.push(0x0B); // end
                }
            }
        }
        bytes
    }
}

fn encode_data_segment(segment: &DataSegment) -> Vec<u8> {
    // Segment-mode flag (task #95): mode 1 (passive) has no memory index or
    // offset expression at all; mode 0 (active, implicit memory 0) is the
    // only active shape this encoder produces (this repo's own segments are
    // never emitted with a nonzero `memory_index`, so mode 2 -- active with
    // an explicit index -- is never needed here).
    let mut bytes = if segment.is_passive {
        encode_u32(1)
    } else {
        let mut b = encode_u32(0);
        b.extend_from_slice(&segment.offset_expr);
        b
    };
    bytes.extend(encode_u32(segment.data.len() as u32));
    bytes.extend_from_slice(&segment.data);
    bytes
}

fn encode_function_bodies(bodies: &[FunctionBody]) -> Vec<u8> {
    let mut bytes = encode_u32(bodies.len() as u32);
    for body in bodies {
        bytes.extend(encode_function_body(body));
    }
    bytes
}

fn encode_function_body(body: &FunctionBody) -> Vec<u8> {
    let groups = group_locals(&body.locals);
    let mut payload = encode_u32(groups.len() as u32);
    for (count, value_type) in groups {
        payload.extend(encode_u32(count));
        // In WASM 1.0, every ValueType was a single byte and the group just
        // stored that byte.  With WasmGC, reference types may be multi-byte.
        // We still use run-length groups (same count+type encoding) — the
        // type is encoded via ValueType::encode() which may produce 1+ bytes.
        payload.extend(value_type.encode());
    }
    payload.extend_from_slice(&body.code);

    let mut bytes = encode_u32(payload.len() as u32);
    bytes.extend(payload);
    bytes
}

/// Run-length encode a list of local variable types.
///
/// WASM's code section declares locals in *groups*: `(count, type)` pairs.
/// Runs of the same type are merged into a single group, reducing code size.
///
/// With WasmGC, `ValueType` is no longer `Copy` (because `StructRef` holds a
/// `u32` payload), so we clone when recording the current group type.
///
/// ```text
/// [I32, I32, I32, F64, F64]  →  [(3, I32), (2, F64)]
/// [Anyref, Anyref]            →  [(2, Anyref)]
/// ```
fn group_locals(locals: &[ValueType]) -> Vec<(u32, ValueType)> {
    if locals.is_empty() {
        return Vec::new();
    }

    let mut groups = Vec::new();
    let mut current = locals[0];
    let mut count = 1u32;
    for value_type in &locals[1..] {
        if *value_type == current {
            count += 1;
        } else {
            groups.push((count, current));
            current = *value_type;
            count = 1;
        }
    }
    groups.push((count, current));
    groups
}

fn encode_custom(custom: &CustomSection) -> Vec<u8> {
    let mut bytes = encode_name(&custom.name);
    bytes.extend_from_slice(&custom.data);
    bytes
}

// ──────────────────────────────────────────────────────────────────────────────
// WasmGC struct type encoding
// ──────────────────────────────────────────────────────────────────────────────

/// Encode a single WasmGC struct type for the type section.
///
/// In the WasmGC binary format, a struct type entry in the type section is
/// wrapped in a *sub-type descriptor*.  The layout is:
///
/// ```text
/// 0x50              ;; sub-type open entry (allows recursive types)
/// 0x00              ;; zero supertypes (no explicit supertype chain)
/// 0x5F              ;; struct marker
/// <n: u32 LEB>      ;; number of fields
/// for each field:
///   <val_type bytes>   ;; ValueType encoding (1 or more bytes)
///   0x00 or 0x01       ;; mutability flag (0 = immutable, 1 = mutable)
/// ```
///
/// For `$LispyPair` with two mutable `anyref` fields:
/// ```text
/// 0x50 0x00 0x5F 0x02       ;; sub-type, 0 supers, struct, 2 fields
/// 0x6E 0x01                 ;; field 0: anyref, mutable
/// 0x6E 0x01                 ;; field 1: anyref, mutable
/// ```
fn encode_struct_type(st: &StructType) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.push(0x50); // sub-type open marker
    bytes.push(0x00); // zero supertypes
    bytes.push(0x5F); // struct marker
    // Number of fields.
    bytes.extend(encode_u32(st.fields.len() as u32));
    for field in &st.fields {
        bytes.extend(encode_field_type(field));
    }
    bytes
}

/// Encode one field of a WasmGC struct type.
///
/// ```text
/// <storage_type encoding>   ;; StorageType::Val(_) -> ValueType::encode(); I8/I16 -> one packed-type byte
/// <mutability: 0x00 = immutable, 0x01 = mutable>
/// ```
///
/// W33 fourth slice: `FieldType.val_type: ValueType` widened to `FieldType.
/// storage: StorageType` so packed `i8`/`i16` fields (real WasmGC vocabulary,
/// previously unrepresentable in this crate at all) have a byte encoding.
/// `0x78`/`0x77` are this repo's own internal choice for the two packed-type
/// tags -- this crate's TEXT-format pipeline (`wasm-wast-parser` ->
/// `WasmModule` -> `wasm-execution`) never round-trips a struct/array type
/// through this BINARY encoder at all (see `wasm-conformance`'s own pipeline
/// doc comment), so no vendored corpus module exercises this byte value; it
/// is documented here for whichever future slice adds real binary-format
/// struct/array support, not exercised by this slice's own scope.
fn encode_field_type(ft: &FieldType) -> Vec<u8> {
    let mut bytes = match ft.storage {
        wasm_types::StorageType::Val(vt) => vt.encode(),
        wasm_types::StorageType::I8 => vec![0x78],
        wasm_types::StorageType::I16 => vec![0x77],
    };
    bytes.push(if ft.mutable { 0x01 } else { 0x00 });
    bytes
}

// ──────────────────────────────────────────────────────────────────────────────
// WasmGC instruction encoding
// ──────────────────────────────────────────────────────────────────────────────

/// A WasmGC instruction that can be emitted into a function body.
///
/// All WasmGC instructions use the **`0xFB` prefix** followed by a secondary
/// opcode byte (and optional LEB128 immediates).  This enum provides a typed
/// view of the instructions our GC backend emits.
///
/// ## Reference
///
/// WasmGC binary encoding:
/// https://github.com/WebAssembly/gc/blob/main/proposals/gc/MVP.md#instructions
///
/// ## Usage
///
/// ```rust
/// use wasm_module_encoder::{GcInstruction, encode_gc_instruction};
///
/// let mut code: Vec<u8> = Vec::new();
/// encode_gc_instruction(&mut code, &GcInstruction::StructNew(0));
/// // code is now [0xFB, 0x00, 0x00]
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GcInstruction {
    /// `struct.new $type_idx` — allocate a new struct, filling fields from
    /// the stack in declaration order (field 0 is deepest, last field on top).
    ///
    /// Encoding: `0xFB 0x00 <type_idx: LEB128>`
    ///
    /// Stack effect: `[field_0_type, ..., field_n_type] → [(ref $T)]`
    ///
    /// For a two-field `$LispyPair`:
    /// ```text
    /// ;; stack before: [head: anyref, tail: anyref]  (head deepest)
    /// struct.new $LispyPair
    /// ;; stack after: [(ref $LispyPair)]
    /// ```
    StructNew(u32),

    /// `struct.get $type $field_idx` — load the value of field `field_idx`
    /// from a struct reference.
    ///
    /// Encoding: `0xFB 0x02 <type_idx: LEB128> <field_idx: LEB128>`
    ///
    /// Stack effect: `[(ref null $T)] → [field_type]`
    ///
    /// This is how we implement `car` (field 0) and `cdr` (field 1) on a pair.
    StructGet(u32, u32),

    /// `struct.set $type $field_idx` — store a value into field `field_idx`
    /// of a struct reference (field must be mutable).
    ///
    /// Encoding: `0xFB 0x05 <type_idx: LEB128> <field_idx: LEB128>`
    ///
    /// The GC proposal's binary grammar numbers the struct accessors
    /// `struct.get` 0x02, `struct.get_s` 0x03, `struct.get_u` 0x04 and
    /// `struct.set` 0x05. This crate once emitted 0x04 here, which every
    /// in-repo decoder agreed with but V8 read as `struct.get_u`.
    ///
    /// Stack effect: `[(ref null $T), field_type] → []`
    StructSet(u32, u32),

    /// `ref.null none` — push a typed null reference.
    ///
    /// Encoding: `0xD0 0x71`
    ///
    /// The `none` heap type (`0x71`, Core Specification 3.0, Binary Format,
    /// "Heap Types") is the bottom type of the GC reference
    /// hierarchy — it is a subtype of all reference types, so `ref.null none`
    /// is assignment-compatible with any nullable reference type including
    /// `anyref`, `(ref null $LispyPair)`, etc.
    ///
    /// This is the canonical way to produce `nil` / `null` in a Lisp runtime
    /// when the target type is a GC reference.
    RefNull,

    /// `ref.is_null` — test whether a reference is null.
    ///
    /// Encoding: `0xD1`
    ///
    /// Stack effect: `[anyref] → [i32]`  (1 if null, 0 if not)
    ///
    /// This is used to implement `(null? x)` in Scheme or `NIL` detection
    /// in Common Lisp.
    RefIsNull,

    /// `i31.new` — box an `i32` value as an `i31ref` (GC integer reference).
    ///
    /// Encoding: `0xFB 0x1C`
    ///
    /// Stack effect: `[i32] → [i31ref]`
    ///
    /// The runtime stores the 31-bit integer directly in the reference word
    /// (no heap allocation).  The top bit of the i32 is dropped (values must
    /// fit in 31 signed bits).
    I31New,

    /// `i31.get_s` — unbox an `i31ref` to a sign-extended `i32`.
    ///
    /// Encoding: `0xFB 0x1D`
    ///
    /// Stack effect: `[i31ref] → [i32]`
    I31GetS,

    /// `ref.test (ref $t)` — test whether a reference is an instance of the
    /// (non-null) concrete type `$t`, pushing an `i32` boolean.
    ///
    /// Encoding: `0xFB 0x14 <heaptype: s33>`
    ///
    /// Stack effect: `[anyref] → [i32]`
    ///
    /// This is what McCarthy `pair?` lowers to: `ref.test (ref $LispyPair)` —
    /// "is this lisp value a cons cell?". A boxed integer (`i31ref`) or the null
    /// reference yields `0`; a `$LispyPair` struct reference yields `1`.
    RefTest(u32),

    /// `ref.test (ref null $t)` — the **nullable** variant: like [`Self::RefTest`]
    /// but the null reference also matches.
    ///
    /// Encoding: `0xFB 0x15 <heaptype: s33>`
    ///
    /// Stack effect: `[anyref] → [i32]`
    RefTestNull(u32),

    /// `ref.cast (ref null ht)` — narrow a reference to the heap type `ht`,
    /// trapping if it is an instance of something else. Null passes.
    ///
    /// Encoding: `0xFB 0x17 <heaptype: s33>`
    ///
    /// Stack effect: `[(ref null top)] → [(ref null ht)]`, where `top` is the
    /// top of `ht`'s hierarchy (`any` for the GC types).
    ///
    /// Needed wherever a value held as `anyref` is used as something
    /// narrower: `struct.get` wants `(ref null $t)` and `i31.get_s` wants
    /// `(ref null i31)`, and `anyref` is neither.
    RefCastNull(HeapType),

    /// `any.convert_extern` — convert an `externref` to `anyref`.
    ///
    /// Encoding: `0xFB 0x1A`
    ///
    /// Used to bring JavaScript objects through the `externref`/`anyref`
    /// boundary when interoperating with the host.
    AnyConvertExtern,
}

/// Emit WasmGC instructions as byte sequences into a function body's code buf.
///
/// All GC instructions in the `0xFB` family are emitted here.  The two
/// exceptions — `ref.null` and `ref.is_null` — live in the base opcode
/// space (`0xD0` and `0xD1`) but are included for completeness.
///
/// # Example
///
/// ```rust
/// use wasm_module_encoder::{GcInstruction, encode_gc_instruction};
///
/// let mut code = Vec::new();
/// encode_gc_instruction(&mut code, &GcInstruction::StructNew(0));
/// assert_eq!(code, vec![0xFB, 0x00, 0x00]);
///
/// code.clear();
/// encode_gc_instruction(&mut code, &GcInstruction::RefNull);
/// assert_eq!(code, vec![0xD0, 0x71]);
///
/// code.clear();
/// encode_gc_instruction(&mut code, &GcInstruction::RefIsNull);
/// assert_eq!(code, vec![0xD1]);
/// ```
pub fn encode_gc_instruction(code: &mut Vec<u8>, instr: &GcInstruction) {
    match instr {
        // ── struct.new $type_idx ─────────────────────────────────────────────
        //
        // 0xFB 0x00 <type_idx: LEB128>
        //
        // Pops all fields from the stack in declaration order (field 0 deepest,
        // last field on top) and constructs a new struct on the GC heap.
        GcInstruction::StructNew(type_idx) => {
            code.push(0xFB);
            code.push(0x00);
            code.extend(encode_unsigned(*type_idx as u64));
        }

        // ── struct.get $type $field ──────────────────────────────────────────
        //
        // 0xFB 0x02 <type_idx: LEB128> <field_idx: LEB128>
        //
        // Pops a struct reference, pushes the value of field `field_idx`.
        GcInstruction::StructGet(type_idx, field_idx) => {
            code.push(0xFB);
            code.push(0x02);
            code.extend(encode_unsigned(*type_idx as u64));
            code.extend(encode_unsigned(*field_idx as u64));
        }

        // ── struct.set $type $field ──────────────────────────────────────────
        //
        // 0xFB 0x05 <type_idx: LEB128> <field_idx: LEB128>
        //
        // Pops a value and a struct reference, stores value at field `field_idx`.
        // 0x05 is the spec's number; 0x04 is `struct.get_u`.
        GcInstruction::StructSet(type_idx, field_idx) => {
            code.push(0xFB);
            code.push(0x05);
            code.extend(encode_unsigned(*type_idx as u64));
            code.extend(encode_unsigned(*field_idx as u64));
        }

        // ── ref.null none ────────────────────────────────────────────────────
        //
        // 0xD0 0x71
        //
        // Push a typed null.  Heap type `none` (0x71) is a subtype of all
        // nullable reference types; assigning `ref.null none` to any
        // `(ref null X)` local is always valid.
        GcInstruction::RefNull => {
            code.push(0xD0);
            code.extend(HeapType::Abstract(AbstractHeapType::None).encode());
        }

        // ── ref.is_null ──────────────────────────────────────────────────────
        //
        // 0xD1
        //
        // Test nullability; pushes i32 (1 = null, 0 = non-null).
        GcInstruction::RefIsNull => {
            code.push(0xD1);
        }

        // ── i31.new ──────────────────────────────────────────────────────────
        //
        // 0xFB 0x1C
        //
        // Box an i32 as an i31ref (no allocation).
        GcInstruction::I31New => {
            code.push(0xFB);
            code.push(0x1C);
        }

        // ── ref.cast null ht ─────────────────────────────────────────────────
        //
        // 0xFB 0x17 <heaptype>
        GcInstruction::RefCastNull(heap) => {
            code.push(0xFB);
            code.push(0x17);
            code.extend(heap.encode());
        }

        // ── i31.get_s ────────────────────────────────────────────────────────
        //
        // 0xFB 0x1D
        //
        // Unbox an i31ref to a sign-extended i32.
        GcInstruction::I31GetS => {
            code.push(0xFB);
            code.push(0x1D);
        }

        // ── ref.test (ref $t) ────────────────────────────────────────────────
        //
        // 0xFB 0x14 <heaptype: s33>
        //
        // Test whether a reference is a (non-null) instance of concrete type $t.
        GcInstruction::RefTest(type_idx) => {
            code.push(0xFB);
            code.push(0x14);
            code.extend(HeapType::Concrete(*type_idx).encode());
        }

        // ── ref.test (ref null $t) ───────────────────────────────────────────
        //
        // 0xFB 0x15 <heaptype: s33>
        //
        // As above, but the null reference also matches.
        GcInstruction::RefTestNull(type_idx) => {
            code.push(0xFB);
            code.push(0x15);
            code.extend(HeapType::Concrete(*type_idx).encode());
        }

        // ── any.convert_extern ───────────────────────────────────────────────
        //
        // 0xFB 0x1A
        //
        // Convert an externref (host object) to anyref (GC-managed).
        GcInstruction::AnyConvertExtern => {
            code.push(0xFB);
            code.push(0x1A);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasm_module_parser::WasmModuleParser;
    use wasm_types::WasmModule;

    fn minimal_module() -> WasmModule {
        WasmModule {
            types: vec![FuncType {
                params: vec![ValueType::I32],
                results: vec![ValueType::I32],
            }],
            functions: vec![0],
            exports: vec![Export {
                name: "identity".to_string(),
                kind: ExternalKind::Function,
                index: 0,
            }],
            code: vec![FunctionBody {
                locals: vec![],
                code: vec![0x20, 0x00, 0x0B],
            }],
            ..Default::default()
        }
    }

    #[test]
    fn ref_test_writes_its_heap_type_as_s33() {
        // Index 64 is `C0 00`: a lone `0x40` would be s33 -64.
        let mut code = Vec::new();
        encode_gc_instruction(&mut code, &GcInstruction::RefTest(64));
        encode_gc_instruction(&mut code, &GcInstruction::RefTestNull(110));
        assert_eq!(code, vec![0xFB, 0x14, 0xC0, 0x00, 0xFB, 0x15, 0xEE, 0x00]);
    }

    #[test]
    fn encodes_minimal_module_round_trip() {
        let module = minimal_module();
        let encoded = encode_module(&module).unwrap();
        let parsed = WasmModuleParser::parse(&encoded).unwrap();

        assert!(encoded.starts_with(&[WASM_MAGIC, WASM_VERSION].concat()));
        assert_eq!(parsed.types, module.types);
        assert_eq!(parsed.functions, module.functions);
        assert_eq!(parsed.exports, module.exports);
        assert_eq!(parsed.code, module.code);
    }

    #[test]
    fn encodes_memory_data_global_and_start() {
        let module = WasmModule {
            types: vec![FuncType {
                params: vec![],
                results: vec![ValueType::I32],
            }],
            functions: vec![0],
            memories: vec![MemoryType {
                limits: Limits {
                    min: 1,
                    max: Some(2),
                },
                shared: false,
                is64: false,
            }],
            globals: vec![Global {
                global_type: GlobalType {
                    value_type: ValueType::I32,
                    mutable: false,
                },
                init_expr: vec![0x41, 0x2A, 0x0B],
            }],
            exports: vec![
                Export {
                    name: "main".to_string(),
                    kind: ExternalKind::Function,
                    index: 0,
                },
                Export {
                    name: "memory".to_string(),
                    kind: ExternalKind::Memory,
                    index: 0,
                },
            ],
            start: Some(0),
            code: vec![FunctionBody {
                locals: vec![ValueType::I32],
                code: vec![0x41, 0x07, 0x0B],
            }],
            data: vec![DataSegment {
                memory_index: 0,
                offset_expr: vec![0x41, 0x00, 0x0B],
                data: b"Nib".to_vec(),
                is_passive: false,
            }],
            ..Default::default()
        };

        let parsed = WasmModuleParser::parse(&encode_module(&module).unwrap()).unwrap();
        assert_eq!(parsed.memories, module.memories);
        assert_eq!(parsed.globals, module.globals);
        assert_eq!(parsed.start, module.start);
        assert_eq!(parsed.data, module.data);
    }

    #[test]
    fn encodes_shared_memory_flag_round_trip() {
        // WASM18: the `shared` bit (threads proposal, flags bit 1) is
        // orthogonal to `shared: false`'s round trip above -- with
        // `shared: false` the bug this guards against (never emitting bit
        // 1 at all) is invisible, since "never set" and "always false"
        // produce the same bytes. Only a `shared: true` memory actually
        // exercises the encoder's bit-1 write.
        let module = WasmModule {
            memories: vec![MemoryType {
                limits: Limits { min: 1, max: Some(4) },
                shared: true,
                is64: false,
            }],
            ..Default::default()
        };
        let encoded = encode_module(&module).unwrap();
        let parsed = WasmModuleParser::parse(&encoded).unwrap();
        assert_eq!(parsed.memories, module.memories);
        assert!(parsed.memories[0].shared);
    }

    #[test]
    fn encodes_memory64_flag_and_wide_limits_round_trip() {
        // W25 (memory64 proposal): the `is64` bit (flags bit 2), plus a
        // `min`/`max` value genuinely past `u32::MAX` -- a real, spec-valid
        // 64-bit memory's own ceiling is `2^48` pages (see `code/specs/
        // W25-wasm-memory64-first-slice.md`), and this round-trip uses a
        // value comfortably past `u32::MAX` (but well under `2^48`) to
        // prove the `u64leb` encode/decode path is genuinely exercised,
        // not just accidentally correct for small numbers.
        let big: u64 = (u32::MAX as u64) + 1000;
        let module = WasmModule {
            memories: vec![MemoryType {
                limits: Limits { min: big, max: Some(big + 5) },
                shared: false,
                is64: true,
            }],
            ..Default::default()
        };
        let encoded = encode_module(&module).unwrap();
        let parsed = WasmModuleParser::parse(&encoded).unwrap();
        assert_eq!(parsed.memories, module.memories);
        assert!(parsed.memories[0].is64);
        assert_eq!(parsed.memories[0].limits.min, big);
        assert_eq!(parsed.memories[0].limits.max, Some(big + 5));
    }

    #[test]
    fn encodes_table64_flag_and_wide_limits_round_trip() {
        // W26 (table64 proposal): the `is64` bit (flags bit 2) on a TABLE
        // this time, plus a `min`/`max` value genuinely past `u32::MAX` --
        // a real, spec-valid 64-bit table's own ceiling is `u64::MAX` (see
        // `code/specs/W26-wasm-table64-first-slice.md`), unlike memory64's
        // much smaller `2^48`-page ceiling.
        let big: u64 = (u32::MAX as u64) + 1000;
        let module = WasmModule {
            tables: vec![TableType {
                element_type: 0x70,
                limits: Limits { min: big, max: Some(big + 5) },
                is64: true,
            }],
            ..Default::default()
        };
        let encoded = encode_module(&module).unwrap();
        let parsed = WasmModuleParser::parse(&encoded).unwrap();
        assert_eq!(parsed.tables, module.tables);
        assert!(parsed.tables[0].is64);
        assert_eq!(parsed.tables[0].limits.min, big);
        assert_eq!(parsed.tables[0].limits.max, Some(big + 5));
    }

    #[test]
    fn encodes_table64_import_flag_round_trip() {
        let module = WasmModule {
            imports: vec![Import {
                module_name: "env".to_string(),
                name: "table64".to_string(),
                kind: ExternalKind::Table,
                type_info: ImportTypeInfo::Table(TableType {
                    element_type: 0x70,
                    limits: Limits { min: 1, max: Some(4) },
                    is64: true,
                }),
            }],
            ..Default::default()
        };
        let encoded = encode_module(&module).unwrap();
        let parsed = WasmModuleParser::parse(&encoded).unwrap();
        assert_eq!(parsed.imports, module.imports);
    }

    #[test]
    fn encodes_shared_memory_import_flag_round_trip() {
        let module = WasmModule {
            imports: vec![Import {
                module_name: "env".to_string(),
                name: "mem".to_string(),
                kind: ExternalKind::Memory,
                type_info: ImportTypeInfo::Memory(MemoryType {
                    limits: Limits { min: 1, max: Some(4) },
                    shared: true,
                    is64: false,
                }),
            }],
            ..Default::default()
        };
        let encoded = encode_module(&module).unwrap();
        let parsed = WasmModuleParser::parse(&encoded).unwrap();
        match &parsed.imports[0].type_info {
            ImportTypeInfo::Memory(mt) => assert!(mt.shared),
            other => panic!("expected Memory import type_info, got {other:?}"),
        }
    }

    #[test]
    fn encodes_imports_table_and_custom_section() {
        let module = WasmModule {
            types: vec![FuncType {
                params: vec![],
                results: vec![],
            }],
            imports: vec![
                Import {
                    module_name: "env".to_string(),
                    name: "f".to_string(),
                    kind: ExternalKind::Function,
                    type_info: ImportTypeInfo::Function(0),
                },
                Import {
                    module_name: "env".to_string(),
                    name: "table".to_string(),
                    kind: ExternalKind::Table,
                    type_info: ImportTypeInfo::Table(TableType {
                        element_type: 0x70,
                        limits: Limits {
                            min: 1,
                            max: Some(4),
                        },
                        is64: false,
                    }),
                },
                Import {
                    module_name: "env".to_string(),
                    name: "memory".to_string(),
                    kind: ExternalKind::Memory,
                    type_info: ImportTypeInfo::Memory(MemoryType {
                        limits: Limits { min: 1, max: None },
                        shared: false,
                        is64: false,
                    }),
                },
                Import {
                    module_name: "env".to_string(),
                    name: "glob".to_string(),
                    kind: ExternalKind::Global,
                    type_info: ImportTypeInfo::Global(GlobalType {
                        value_type: ValueType::I32,
                        mutable: true,
                    }),
                },
            ],
            customs: vec![CustomSection {
                name: "name".to_string(),
                data: vec![0x01, 0x02],
            }],
            ..Default::default()
        };

        let parsed = WasmModuleParser::parse(&encode_module(&module).unwrap()).unwrap();
        assert_eq!(parsed.imports, module.imports);
        assert_eq!(parsed.customs, module.customs);
    }

    #[test]
    fn rejects_invalid_function_import_type() {
        let module = WasmModule {
            imports: vec![Import {
                module_name: "env".to_string(),
                name: "f".to_string(),
                kind: ExternalKind::Function,
                type_info: ImportTypeInfo::Memory(MemoryType {
                    limits: Limits { min: 1, max: None },
                    shared: false,
                    is64: false,
                }),
            }],
            ..Default::default()
        };

        let err = encode_module(&module).unwrap_err();
        assert!(err.message.contains("function imports require"));
    }

    // ── WasmGC instruction encoding tests ─────────────────────────────────────

    // GC Test 1: struct.new type_idx=0
    #[test]
    fn encode_gc_struct_new_type_0() {
        let mut code = Vec::new();
        encode_gc_instruction(&mut code, &GcInstruction::StructNew(0));
        // 0xFB 0x00 + LEB128(0) = [0xFB, 0x00, 0x00]
        assert_eq!(code, vec![0xFB, 0x00, 0x00]);
    }

    // GC Test 1b: ref.test / ref.test null (LANG77 L3b-3a-4)
    #[test]
    fn encode_gc_ref_test() {
        let mut code = Vec::new();
        encode_gc_instruction(&mut code, &GcInstruction::RefTest(1));
        // 0xFB 0x14 + LEB128(1)
        assert_eq!(code, vec![0xFB, 0x14, 0x01]);

        let mut code = Vec::new();
        encode_gc_instruction(&mut code, &GcInstruction::RefTestNull(1));
        assert_eq!(code, vec![0xFB, 0x15, 0x01]);
    }

    // GC Test 2: struct.get type=0, field=0
    #[test]
    fn encode_gc_struct_get_0_0() {
        let mut code = Vec::new();
        encode_gc_instruction(&mut code, &GcInstruction::StructGet(0, 0));
        // 0xFB 0x02 + LEB128(0) + LEB128(0) = [0xFB, 0x02, 0x00, 0x00]
        assert_eq!(code, vec![0xFB, 0x02, 0x00, 0x00]);
    }

    // GC Test 3: struct.get type=0, field=1 (cdr / tail)
    #[test]
    fn encode_gc_struct_get_0_1() {
        let mut code = Vec::new();
        encode_gc_instruction(&mut code, &GcInstruction::StructGet(0, 1));
        // [0xFB, 0x02, 0x00, 0x01]
        assert_eq!(code, vec![0xFB, 0x02, 0x00, 0x01]);
    }

    // GC Test 4: struct.set type=0, field=0
    #[test]
    fn encode_gc_struct_set_0_0() {
        let mut code = Vec::new();
        encode_gc_instruction(&mut code, &GcInstruction::StructSet(0, 0));
        // 0xFB 0x05 + LEB128(0) + LEB128(0) = [0xFB, 0x05, 0x00, 0x00]
        assert_eq!(code, vec![0xFB, 0x05, 0x00, 0x00]);
    }

    // GC Test 5: ref.null none
    #[test]
    fn encode_gc_ref_null() {
        let mut code = Vec::new();
        encode_gc_instruction(&mut code, &GcInstruction::RefNull);
        // 0xD0 0x71
        assert_eq!(code, vec![0xD0, 0x71]);
    }

    // GC Test 6: ref.is_null
    #[test]
    fn encode_gc_ref_is_null() {
        let mut code = Vec::new();
        encode_gc_instruction(&mut code, &GcInstruction::RefIsNull);
        // 0xD1
        assert_eq!(code, vec![0xD1]);
    }

    // GC Test 7: i31.new
    #[test]
    fn encode_gc_i31_new() {
        let mut code = Vec::new();
        encode_gc_instruction(&mut code, &GcInstruction::I31New);
        // 0xFB 0x1C
        assert_eq!(code, vec![0xFB, 0x1C]);
    }

    // GC Test 8: i31.get_s
    #[test]
    fn encode_gc_i31_get_s() {
        let mut code = Vec::new();
        encode_gc_instruction(&mut code, &GcInstruction::I31GetS);
        // 0xFB 0x1D
        assert_eq!(code, vec![0xFB, 0x1D]);
    }

    // GC Test 9: any.convert_extern
    #[test]
    fn encode_gc_any_convert_extern() {
        let mut code = Vec::new();
        encode_gc_instruction(&mut code, &GcInstruction::AnyConvertExtern);
        // 0xFB 0x1A
        assert_eq!(code, vec![0xFB, 0x1A]);
    }

    // GC Test 10: struct.new with larger type index
    #[test]
    fn encode_gc_struct_new_type_5() {
        let mut code = Vec::new();
        encode_gc_instruction(&mut code, &GcInstruction::StructNew(5));
        // 0xFB 0x00 + LEB128(5)
        assert_eq!(code, vec![0xFB, 0x00, 0x05]);
    }

    // GC Test 11: WasmModule with struct_types encodes a type section
    // that contains both func types and struct types.
    #[test]
    fn module_with_struct_types_has_extended_type_section() {
        use wasm_types::{FieldType, StructType};
        let module = WasmModule {
            types: vec![FuncType {
                params: vec![],
                results: vec![],
            }],
            struct_types: vec![StructType {
                fields: vec![
                    FieldType::plain(ValueType::Anyref, true),
                    FieldType::plain(ValueType::Anyref, true),
                ],
            }],
            functions: vec![0],
            exports: vec![Export {
                name: "main".to_string(),
                kind: ExternalKind::Function,
                index: 0,
            }],
            code: vec![FunctionBody {
                locals: vec![],
                code: vec![0x0B],
            }],
            ..Default::default()
        };

        let bytes = encode_module(&module).expect("encoding failed");
        // Should start with WASM magic.
        assert!(bytes.starts_with(&[0x00, 0x61, 0x73, 0x6D]));

        // Find the type section (section ID = 1).
        // The type section count byte should be 2 (1 func type + 1 struct type).
        // Layout: [magic(4)] [version(4)] [§1: id=0x01, size, count=2, ...]
        // Skip magic+version = 8 bytes, then check section ID.
        let mut pos = 8;
        // Find section 1.
        while pos < bytes.len() {
            let section_id = bytes[pos];
            pos += 1;
            // Decode LEB128 section size.
            let (size, sz_len) = decode_leb128(&bytes[pos..]);
            pos += sz_len;
            if section_id == 1 {
                // First byte of section payload is the type count.
                assert_eq!(bytes[pos], 2, "type section should have count=2 (1 func + 1 struct)");
                break;
            }
            pos += size;
        }
    }

    // GC Test 12: group_locals works with Anyref (non-Copy type)
    #[test]
    fn group_locals_with_anyref() {
        let locals = vec![ValueType::Anyref, ValueType::Anyref, ValueType::I32];
        let groups = group_locals(&locals);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].0, 2); // 2 x Anyref
        assert_eq!(groups[0].1, ValueType::Anyref);
        assert_eq!(groups[1].0, 1); // 1 x I32
        assert_eq!(groups[1].1, ValueType::I32);
    }

    // ── W32 first slice: the four bottom reference types round-trip through
    //    a REAL binary encode/decode ──────────────────────────────────────
    //
    // `code/specs/W32-wasm-non-null-concrete-reference-types.md` -- unlike
    // `ref_null.wast` itself (a TEXT-format corpus file, which never goes
    // through this crate at all -- see `wasm-conformance::build_module`),
    // this exercises the REAL `(module binary ...)` path: a function type
    // whose params/results use all four new `ValueType` variants, encoded
    // by this crate and decoded back by `wasm-module-parser`, byte-for-byte.

    #[test]
    fn encodes_bottom_ref_types_in_a_func_signature_round_trip() {
        let module = WasmModule {
            types: vec![FuncType {
                params: vec![ValueType::NullFuncref, ValueType::NullExternref],
                results: vec![ValueType::NullExnref, ValueType::NullRef],
            }],
            functions: vec![0],
            code: vec![FunctionBody {
                locals: vec![ValueType::NullRef],
                code: vec![0xD0, 0x74, 0x1A, 0xD0, 0x71, 0x0B], // ref.null noexn; drop; ref.null none; end
            }],
            ..Default::default()
        };
        let encoded = encode_module(&module).unwrap();
        let parsed = WasmModuleParser::parse(&encoded).unwrap();
        assert_eq!(parsed.types, module.types);
        assert_eq!(parsed.code, module.code);
    }

    // ── W32 second slice: `NonNullStructRef`/`NonNullConcreteFuncRef`
    //    round-trip through a REAL binary encode/decode ────────────────────
    //
    // Unlike the four bottom types just above (all single-byte, so they
    // round-trip fine through a func signature's params/results too), the
    // new `0x64`-tagged variants are MULTI-byte -- same as their nullable
    // `StructRef`/`ConcreteFuncRef` counterparts, this crate's own
    // `decode_value_type` (used for func params/results/locals/globals)
    // cannot decode them; only `read_value_type` (struct FIELD context)
    // can. This test therefore round-trips through a struct type's field
    // list, mirroring `module_with_struct_types_has_extended_type_section`
    // above -- confirming the encoder needed NO code change (it already
    // calls `ValueType::encode()` universally) and the decoder's new
    // `REF_NON_NULL_CONCRETE_TAG` arm agrees byte-for-byte.
    #[test]
    fn encodes_non_null_structref_field_round_trip() {
        use wasm_types::{FieldType, StructType};
        let module = WasmModule {
            struct_types: vec![StructType {
                fields: vec![
                    FieldType::plain(ValueType::NonNullStructRef(0), false),
                    FieldType::plain(ValueType::StructRef(0), true),
                ],
            }],
            ..Default::default()
        };
        let encoded = encode_module(&module).unwrap();
        assert!(encoded.windows(2).any(|w| w == [0x64, 0x00]), "expected a 0x64 0x00 (non-null) field encoding");
        assert!(encoded.windows(2).any(|w| w == [0x63, 0x00]), "expected a 0x63 0x00 (nullable) field encoding");
        let parsed = WasmModuleParser::parse(&encoded).unwrap();
        assert_eq!(parsed.struct_types, module.struct_types);
    }

    /// Gap 1 of the W-next `elem.wast`/`table.wast` investigation pass
    /// (`code/specs/W07-wasm-post-mvp-epics.md`'s addendum): `encode_
    /// element`'s new active-exprs-list branch (mode 4, implicit table
    /// 0) -- exercised directly at the byte level, not via a `WasmModule
    /// Parser::parse` round trip, because that binary DECODER still only
    /// handles modes 0/1/2/5 (a real, separate, deliberately deferred
    /// gap -- see `wasm-wast-parser::module::build_elem`'s own doc
    /// comment). Checked against the real spec's own binary layout for
    /// mode 4 (`binary/modules.rst`'s `elem` production): `e:expr
    /// el*:vec(expr)` -- flag byte, offset expr, vec of
    /// `ref.func`/`ref.null` expressions, NO reftype byte at all (always
    /// implicit funcref).
    #[test]
    fn encode_element_active_exprs_list_mode4_implicit_table() {
        let element = Element {
            table_index: 0,
            offset_expr: vec![0x41, 0x00, 0x0B], // i32.const 0; end
            function_indices: vec![Some(0), None],
            is_passive: false,
            is_declarative: false,
            item_exprs: vec![],
            declared_type: ValueType::Funcref,
        };
        let bytes = encode_element(&element);
        assert_eq!(
            bytes,
            vec![
                0x04, // mode 4: active, implicit table 0, exprs
                0x41, 0x00, 0x0B, // offset expr: i32.const 0; end
                0x02, // vec length: 2 entries
                0xD2, 0x00, 0x0B, // ref.func 0; end
                0xD0, 0x70, 0x0B, // ref.null func; end
            ]
        );
    }

    /// The externref-null-only shape `elem.wast`'s own real corpus case
    /// uses verbatim (`(elem (i32.const 0) externref (ref.null extern))`)
    /// -- a single null entry, no non-null entries at all. Confirms mode
    /// 4 is chosen (not accidentally falling back to mode 0's funcidx-
    /// list, which has no way to represent a null entry) purely because
    /// of the null entry, independent of externref vs. funcref (this
    /// repo's `WasmValue::Ref(None)` doesn't distinguish the two -- see
    /// `resolve_elem_expr_entry`'s own doc comment in `wasm-wast-parser`).
    #[test]
    fn encode_element_active_exprs_list_single_null_entry() {
        let element = Element {
            table_index: 0,
            offset_expr: vec![0x41, 0x00, 0x0B],
            function_indices: vec![None],
            is_passive: false,
            is_declarative: false,
            item_exprs: vec![],
            declared_type: ValueType::Funcref,
        };
        let bytes = encode_element(&element);
        assert_eq!(
            bytes,
            vec![
                0x04, // mode 4
                0x41, 0x00, 0x0B, // offset expr
                0x01, // vec length: 1 entry
                0xD0, 0x70, 0x0B, // ref.null func; end
            ]
        );
    }

    /// Mode 6 (explicit table index, exprs-list) -- the same null-entry
    /// trigger as mode 4 above, but for a non-zero table index. Byte
    /// layout per the real spec: `x:tableidx e:expr et:reftype
    /// el*:vec(expr)` -- table index comes BEFORE the offset expr (same
    /// order mode 2's existing funcidx-list branch already uses), and
    /// (unlike mode 4) a real reftype byte follows the offset expr.
    #[test]
    fn encode_element_active_exprs_list_mode6_explicit_table() {
        let element = Element {
            table_index: 3,
            offset_expr: vec![0x41, 0x05, 0x0B], // i32.const 5; end
            function_indices: vec![None, Some(7)],
            is_passive: false,
            is_declarative: false,
            item_exprs: vec![],
            declared_type: ValueType::Funcref,
        };
        let bytes = encode_element(&element);
        assert_eq!(
            bytes,
            vec![
                0x06, // mode 6: active, explicit table, exprs
                0x03, // table index: 3
                0x41, 0x05, 0x0B, // offset expr: i32.const 5; end
                0x70, // reftype: funcref
                0x02, // vec length: 2 entries
                0xD0, 0x70, 0x0B, // ref.null func; end
                0xD2, 0x07, 0x0B, // ref.func 7; end
            ]
        );
    }

    /// Existing mode 0/2 behavior (no null entry present) must stay
    /// byte-for-byte unchanged by this fix -- the `has_null_entry` check
    /// added ahead of the active branch must not perturb the common
    /// case at all.
    #[test]
    fn encode_element_active_funcidx_list_unaffected_by_null_entry_fix() {
        let element = Element {
            table_index: 0,
            offset_expr: vec![0x41, 0x00, 0x0B],
            function_indices: vec![Some(3), Some(1), Some(4)],
            is_passive: false,
            is_declarative: false,
            item_exprs: vec![],
            declared_type: ValueType::Funcref,
        };
        let bytes = encode_element(&element);
        assert_eq!(
            bytes,
            vec![
                0x00, // mode 0: active, implicit table 0, funcidx-list
                0x41, 0x00, 0x0B, // offset expr
                0x03, // vec length: 3 entries
                0x03, 0x01, 0x04, // funcidx list: 3, 1, 4
            ]
        );
    }

    /// Minimal LEB128 decoder for test assertions — decode one unsigned value.
    fn decode_leb128(bytes: &[u8]) -> (usize, usize) {
        let mut result = 0usize;
        let mut shift = 0;
        let mut len = 0;
        for &b in bytes {
            len += 1;
            result |= ((b & 0x7F) as usize) << shift;
            shift += 7;
            if b & 0x80 == 0 {
                break;
            }
        }
        (result, len)
    }
}
