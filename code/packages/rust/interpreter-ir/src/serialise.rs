//! Binary serialisation for [`IIRModule`].
//!
//! # Wire format (little-endian throughout)
//!
//! ## Version 1.3 (LANG83 PR5b — raw-byte string literals)
//!
//! Version 1.2 plus one operand kind, written **only** when some instruction
//! carries an [`Operand::Bytes`] literal:
//!
//! ```text
//!     5 = Bytes  → 4 bytes u32 length, then that many raw bytes
//! ```
//!
//! A `Bytes` literal is a byte string that need not be UTF-8 (Perl's
//! `"\xff"`), so it cannot ride in kind 4, whose payload the reader decodes
//! as UTF-8. In 1.3 the string-ceiling section is **always written**, with a
//! presence byte, and it ends the stream:
//!
//! ```text
//!     1 byte   tag         0x12 = string-ceiling section
//!     1 byte   present     0 = str_max_bytes is None, 1 = Some
//!     4 bytes  str_max_bytes  (u32; only when present = 1)
//! ```
//!
//! Always writing it means a 1.3 stream cut anywhere is an error, as a 1.2 one
//! is. (A first draft made the section "present iff bytes remain", so a stream
//! cut just before it read back with no ceiling — a module compiled under a
//! ceiling of 5 silently ran under the registry's. PR5b security review, L1.)
//! A presence byte other than 0 or 1, anything after the section, and kind 5
//! in a 1.0, 1.1 or 1.2 stream are errors too. The full table of what the
//! writer picks:
//!
//! | module                                   | version written | trailing sections                 |
//! |------------------------------------------|-----------------|-----------------------------------|
//! | no `Bytes`, `str_max_bytes = None`       | 1.1             | exports, imports                  |
//! | no `Bytes`, `str_max_bytes = Some(n)`    | 1.2             | exports, imports, ceiling `n`     |
//! | some `Bytes`, `str_max_bytes = None`     | 1.3             | exports, imports, `0x12 00`       |
//! | some `Bytes`, `str_max_bytes = Some(n)`  | 1.3             | exports, imports, `0x12 01` + `n` |
//!
//! So a module without a raw-byte literal is written exactly as before, and
//! no digest of an existing module moves.
//!
//! ## Version 1.2 (LANG83 PR5a follow-up, #18800 — a lowered string ceiling)
//!
//! Version 1.1 followed by one more section, written **only** when the
//! module sets `str_max_bytes`:
//!
//! ```text
//!     1 byte   tag         0x12 = string-ceiling section
//!     4 bytes  str_max_bytes  (u32)
//! ```
//!
//! A module whose `str_max_bytes` is `None` (the registry ceiling — every
//! module a frontend emits today) is written as **1.1, byte for byte as
//! before**. That keeps every existing serialised module, and every digest of
//! one (LANG84's `release_classes.csv` hashes serialised IIR), unchanged. The
//! writer picks the oldest version that can say what the module says:
//!
//! | `str_max_bytes` | version written | trailing sections            |
//! |-----------------|-----------------|------------------------------|
//! | `None`          | 1.1             | exports, imports             |
//! | `Some(n)`       | 1.2             | exports, imports, ceiling `n` |
//!
//! Why the ceiling must be on the wire at all: it is part of the program's
//! meaning. A module compiled under a ceiling of 16 traps `Trap.Overflow` on
//! a 17-byte `str_concat`; dropping the field on a round trip (as 1.1 did)
//! silently raised it to `STR_MAX_BYTES`.
//!
//! ## Version 1.1 (LANG33)
//!
//! ```text
//! Header (magic + version):
//!     4 bytes  magic       0x49 0x49 0x52 0x00  (b"IIR\0")
//!     1 byte   version_major   (1)
//!     1 byte   version_minor   (1)
//!     4 bytes  fn_count    number of IIRFunction records
//!     str      module name (4-byte length prefix + UTF-8)
//!     str      language
//!     str      entry_point (empty string = no entry point)
//!
//!     For each IIRFunction: (same as version 1.0)
//!
//! LANG33 extension (appended after all functions):
//!     1 byte   tag         0x10 = exports section
//!     4 bytes  export_count
//!     For each IIRExport:
//!         str  function_name
//!         str  alias  (empty string = no alias / use function_name)
//!
//!     1 byte   tag         0x11 = imports section
//!     4 bytes  import_count
//!     For each IIRImport:
//!         str  module_name
//!         str  function_name
//!         str  local_alias  (empty = no alias)
//!         4 bytes  param_count
//!         For each param type: str  type_string
//!         str  return_type
//! ```
//!
//! ## Version 1.0 (legacy — no exports/imports)
//!
//! Identical to 1.1 but without the LANG33 extension.  The deserialiser
//! accepts 1.0 and returns an `IIRModule` with empty `exports`/`imports`.
//!
//! ## Operand kind bytes
//!
//! ```text
//!     0 = Var    → str (variable name)
//!     1 = Int    → 8 bytes i64
//!     2 = Float  → 8 bytes f64
//!     3 = Bool   → 1 byte (0=false, 1=true)
//!     4 = Str    → str (compile-time string literal, e.g. global variable name)
//!     5 = Bytes  → u32 length + raw bytes (version 1.3 only; LANG83 PR5b)
//! ```
//!
//! ## Hostile input (#22856, LANG107 §2.13 and §5)
//!
//! [`deserialise`] may be handed any bytes at all: a truncated download, a
//! file with a flipped bit, or one written to attack the reader. For every
//! input it returns a module or a typed [`DecodeError`]; it never panics. Three
//! rules make that true:
//!
//! 1. **Look before reading.** Every read checks what is left first.
//! 2. **Look before reserving.** A count is compared with the number of
//!    entries that could possibly fit in the remaining bytes *before* any
//!    memory is set aside for it, and every reservation is fallible
//!    (`try_reserve`), so running out of memory is an error, not an abort.
//! 3. **Only what the writer writes is read.** A flag byte of 2 is damage, not
//!    a second way to say "yes".
//!
//! A module that decodes is well *formed*, not necessarily well *behaved*:
//! labels, ops and callees are not checked here. That is the verifier's job,
//! and wiring it in is #22829, which waits for #22812. Two lenient cases are
//! tracked separately in #22837: a `register_count` above 65,536 is lowered to
//! it, and versions 1.0 to 1.2 accept trailing bytes.
//!
//! [`serialise`] is the other direction: every length on the wire is a `u32`,
//! and a module that does not fit is refused with a typed [`EncodeError`].
//!
//! **Note:** Runtime profiling fields (`observed_type`, `observation_count`,
//! `observed_slot`, `deopt_anchor`) are NOT serialised — they are transient
//! state that accumulates fresh on each run.
//!
//! # Example
//!
//! ```
//! use interpreter_ir::module::IIRModule;
//! use interpreter_ir::serialise::{serialise, deserialise};
//!
//! let mut module = IIRModule::new("test", "basic");
//! module.entry_point = None;
//! let bytes = serialise(&module).unwrap();
//! let recovered = deserialise(&bytes).unwrap();
//! assert_eq!(recovered.name, "test");
//! assert_eq!(recovered.language, "basic");
//! assert_eq!(recovered.entry_point, None);
//! ```

pub use crate::error::{DecodeError, EncodeError};
use crate::error::{Field, Location, Section};
use crate::function::{FunctionTypeStatus, IIRFunction};
use crate::instr::{IIRInstr, Operand};
use crate::module::IIRModule;
use crate::module_exports::{IIRExport, IIRImport};

const MAGIC: &[u8; 4] = b"IIR\0";
const VERSION_MAJOR: u8 = 1;
/// LANG33 bumped the minor version from 0 to 1 to add exports/imports sections.
/// The deserialiser accepts both 1.0 (legacy) and 1.1 (current).
const VERSION_MINOR: u8 = 1;
/// The version written for a module with a lowered string ceiling (#18800).
/// The deserialiser accepts 1.0, 1.1 and 1.2.
const VERSION_MINOR_STR_CEILING: u8 = 2;

/// The version written for a module with a raw-byte literal (LANG83 PR5b).
/// The deserialiser accepts 1.0 to 1.3.
const VERSION_MINOR_BYTES: u8 = 3;

/// Operand kind byte of a raw-byte literal (version 1.3).
const KIND_BYTES: u8 = 5;

/// Tag byte marking the start of the exports section (LANG33).
const TAG_EXPORTS: u8 = 0x10;
/// Tag byte marking the start of the imports section (LANG33).
const TAG_IMPORTS: u8 = 0x11;
/// Tag byte marking the string-ceiling section (LANG83 PR5a, version 1.2).
const TAG_STR_CEILING: u8 = 0x12;

/// Maximum number of functions/instructions to pre-allocate during
/// deserialisation.  The actual count comes from the untrusted wire; capping
/// pre-allocation prevents a crafted header from triggering a heap-exhaustion
/// DoS (e.g. `fn_count = 4_294_967_295` → ~34 GB allocation attempt).
///
/// If a module legitimately has more items than this, `Vec` will grow
/// incrementally as items are pushed — the cap only limits the initial
/// reservation, not the final size.
const MAX_SAFE_PREALLOC: usize = 65_536;

// ---------------------------------------------------------------------------
// Writer helpers
// ---------------------------------------------------------------------------

fn write_u8(buf: &mut Vec<u8>, v: u8) {
    buf.push(v);
}

fn write_u32_le(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn write_i64_le(buf: &mut Vec<u8>, v: i64) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn write_f64_le(buf: &mut Vec<u8>, v: f64) {
    buf.extend_from_slice(&v.to_le_bytes());
}

/// Every length and count on the wire is a `u32`. These two helpers are the
/// only places a `usize` becomes one, so nothing can be truncated silently.
fn length_u32(len: usize, field: Field) -> Result<u32, EncodeError> {
    u32::try_from(len).map_err(|_| EncodeError::StringTooLong { at: None, field, len, max: u32::MAX })
}

fn count_u32(count: usize, field: Field) -> Result<u32, EncodeError> {
    u32::try_from(count).map_err(|_| EncodeError::CountTooLarge { at: None, field, count, max: u32::MAX })
}

fn write_count(buf: &mut Vec<u8>, count: usize, field: Field) -> Result<(), EncodeError> {
    write_u32_le(buf, count_u32(count, field)?);
    Ok(())
}

fn write_str(buf: &mut Vec<u8>, s: &str, field: Field) -> Result<(), EncodeError> {
    write_bytes(buf, s.as_bytes(), field)
}

/// A `u32` length prefix and the bytes: the encoding of every `str` field, and
/// of a raw-byte literal (kind 5).
fn write_bytes(buf: &mut Vec<u8>, encoded: &[u8], field: Field) -> Result<(), EncodeError> {
    write_u32_le(buf, length_u32(encoded.len(), field)?);
    buf.extend_from_slice(encoded);
    Ok(())
}

// ---------------------------------------------------------------------------
// Serialise
// ---------------------------------------------------------------------------

/// Serialise an `IIRModule` to a compact binary representation.
///
/// # Errors
///
/// [`EncodeError`] when a string, a list or a `register_count` does not fit
/// the format's `u32` fields. No module a front end can reasonably build does.
pub fn serialise(module: &IIRModule) -> Result<Vec<u8>, EncodeError> {
    let mut buf = Vec::new();
    buf.extend_from_slice(MAGIC);
    write_u8(&mut buf, VERSION_MAJOR);
    // The oldest version that can say what the module says: 1.3 when a
    // raw-byte literal needs operand kind 5, else 1.2 when there is a ceiling
    // to record, otherwise exactly 1.1.
    let has_bytes = module
        .functions
        .iter()
        .flat_map(|f| f.instructions.iter())
        .flat_map(|i| i.srcs.iter())
        .any(|op| matches!(op, Operand::Bytes(_)));
    let minor = if has_bytes {
        VERSION_MINOR_BYTES
    } else if module.str_max_bytes.is_some() {
        VERSION_MINOR_STR_CEILING
    } else {
        VERSION_MINOR
    };
    write_u8(&mut buf, minor);
    write_count(&mut buf, module.functions.len(), Field::Functions)?;
    write_str(&mut buf, &module.name, Field::ModuleName)?;
    write_str(&mut buf, &module.language, Field::Language)?;
    write_str(&mut buf, module.entry_point.as_deref().unwrap_or(""), Field::EntryPoint)?;

    for fn_ in &module.functions {
        serialise_function(&mut buf, fn_).map_err(|e| e.locate(|| Location::function(&fn_.name)))?;
    }

    // ── LANG33: exports section ──────────────────────────────────────────────
    // Tag 0x10 followed by u32 count and one record per export.
    // Always written (count = 0 for modules with no exports) so the format is
    // symmetric with the imports section and simpler to parse.
    write_u8(&mut buf, TAG_EXPORTS);
    write_count(&mut buf, module.exports.len(), Field::Exports)?;
    for export in &module.exports {
        serialise_export(&mut buf, export)?;
    }

    // ── LANG33: imports section ──────────────────────────────────────────────
    write_u8(&mut buf, TAG_IMPORTS);
    write_count(&mut buf, module.imports.len(), Field::Imports)?;
    for import in &module.imports {
        serialise_import(&mut buf, import)?;
    }

    // ── LANG83 PR5a: string-ceiling section ─────────────────────────────────
    // The raw field, not `str_ceiling()`: a malformed value above
    // `STR_MAX_BYTES` round-trips as itself, so the reader's `validate` (and
    // every column's ceiling check) still sees and refuses it.
    //
    // | version | section                                              |
    // |---------|------------------------------------------------------|
    // | 1.1     | none                                                 |
    // | 1.2     | tag, u32                                             |
    // | 1.3     | tag, presence byte, u32 when present — always written |
    if minor == VERSION_MINOR_BYTES {
        write_u8(&mut buf, TAG_STR_CEILING);
        write_u8(&mut buf, u8::from(module.str_max_bytes.is_some()));
        if let Some(max) = module.str_max_bytes {
            write_u32_le(&mut buf, max);
        }
    } else if let Some(max) = module.str_max_bytes {
        write_u8(&mut buf, TAG_STR_CEILING);
        write_u32_le(&mut buf, max);
    }

    Ok(buf)
}

fn serialise_export(buf: &mut Vec<u8>, export: &IIRExport) -> Result<(), EncodeError> {
    write_str(buf, &export.function_name, Field::ExportName)?;
    // Empty string encodes `alias = None` (no alias).
    write_str(buf, export.alias.as_deref().unwrap_or(""), Field::ExportAlias)
}

fn serialise_import(buf: &mut Vec<u8>, import: &IIRImport) -> Result<(), EncodeError> {
    write_str(buf, &import.module_name, Field::ImportModule)?;
    write_str(buf, &import.function_name, Field::ImportName)?;
    // Empty string encodes `local_alias = None`.
    write_str(buf, import.local_alias.as_deref().unwrap_or(""), Field::ImportAlias)?;
    write_count(buf, import.param_types.len(), Field::ImportParameterTypes)?;
    for pt in &import.param_types {
        write_str(buf, pt, Field::ImportParameterType)?;
    }
    write_str(buf, &import.return_type, Field::ImportReturnType)
}

fn serialise_function(buf: &mut Vec<u8>, fn_: &IIRFunction) -> Result<(), EncodeError> {
    write_str(buf, &fn_.name, Field::FunctionName)?;
    write_str(buf, &fn_.return_type, Field::ReturnType)?;
    // Use u32 (not u8) for all counts — u8 silently truncates above 255,
    // causing stream desync when the deserialiser reads too few/many records.
    write_count(buf, fn_.params.len(), Field::Parameters)?;
    for (param_name, param_type) in &fn_.params {
        write_str(buf, param_name, Field::ParameterName)?;
        write_str(buf, param_type, Field::ParameterType)?;
    }
    write_count(buf, fn_.instructions.len(), Field::Instructions)?;
    // `register_count` is a `usize` in memory, so on a 64-bit host it can name
    // a frame the format cannot: refused, never written modulo 2^32.
    write_count(buf, fn_.register_count, Field::RegisterCount)?;
    write_u8(buf, type_status_to_byte(&fn_.type_status));
    for (index, instr) in fn_.instructions.iter().enumerate() {
        serialise_instr(buf, instr)
            .map_err(|e| e.locate(|| Location::instruction(&fn_.name, index, Some(&instr.op))))?;
    }
    Ok(())
}

fn serialise_instr(buf: &mut Vec<u8>, instr: &IIRInstr) -> Result<(), EncodeError> {
    write_str(buf, &instr.op, Field::Op)?;
    match &instr.dest {
        Some(dest) => {
            write_u8(buf, 1);
            write_str(buf, dest, Field::Destination)?;
        }
        None => write_u8(buf, 0),
    }
    write_str(buf, &instr.type_hint, Field::TypeHint)?;
    write_count(buf, instr.srcs.len(), Field::Operands)?;
    for src in &instr.srcs {
        match src {
            Operand::Var(s) => {
                write_u8(buf, 0);
                write_str(buf, s, Field::VariableOperand)?;
            }
            Operand::Int(n) => {
                write_u8(buf, 1);
                write_i64_le(buf, *n);
            }
            Operand::Float(f) => {
                write_u8(buf, 2);
                write_f64_le(buf, *f);
            }
            Operand::Bool(b) => {
                write_u8(buf, 3);
                write_u8(buf, *b as u8);
            }
            // LANG32: compile-time string literal (e.g. global variable name).
            // Kind byte 4 — same length-prefixed string encoding as Var (kind 0).
            Operand::Str(s) => {
                write_u8(buf, 4);
                write_str(buf, s, Field::StringOperand)?;
            }
            // LANG83 PR5b: a raw-byte literal (kind 5, version 1.3). The same
            // u32 length prefix as a `str`, but the payload is raw bytes the
            // reader does not decode.
            Operand::Bytes(b) => {
                write_u8(buf, KIND_BYTES);
                write_bytes(buf, b, Field::BytesOperand)?;
            }
        }
    }
    Ok(())
}

fn type_status_to_byte(status: &FunctionTypeStatus) -> u8 {
    match status {
        FunctionTypeStatus::Untyped => 0,
        FunctionTypeStatus::PartiallyTyped => 1,
        FunctionTypeStatus::FullyTyped => 2,
    }
}

// ---------------------------------------------------------------------------
// Deserialise
// ---------------------------------------------------------------------------

/// The fewest bytes one entry of each list can take on the wire. A count is
/// believed only if `count * minimum` fits in what remains.
const MIN_FUNCTION_BYTES: usize = 21; // two strings, two counts, registers, status
const MIN_PARAM_BYTES: usize = 8; // two strings
const MIN_INSTR_BYTES: usize = 13; // op, destination flag, type hint, operand count
const MIN_OPERAND_BYTES: usize = 2; // kind and a boolean
const MIN_EXPORT_BYTES: usize = 8; // two strings
const MIN_IMPORT_BYTES: usize = 20; // four strings and a parameter count
const MIN_TYPE_BYTES: usize = 4; // one string

// Reader helper — a simple cursor wrapper over a byte slice.
struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Reader { data, pos: 0 }
    }

    fn remaining(&self) -> usize {
        // `pos` never passes `data.len()`: only `read_exact` moves it.
        self.data.len() - self.pos
    }

    fn read_exact(&mut self, n: usize) -> Result<&'a [u8], DecodeError> {
        // Compare `n` with what is left instead of computing `pos + n`, which
        // could wrap around on a 32-bit target when `n` is hostile.
        if n > self.remaining() {
            return Err(DecodeError::Truncated { at: None, offset: self.pos, need: n, have: self.remaining() });
        }
        let data: &'a [u8] = self.data;
        let chunk = &data[self.pos..self.pos + n];
        self.pos += n;
        Ok(chunk)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], DecodeError> {
        let mut out = [0; N];
        out.copy_from_slice(self.read_exact(N)?);
        Ok(out)
    }

    fn u8(&mut self) -> Result<u8, DecodeError> {
        Ok(self.array::<1>()?[0])
    }

    fn u32_le(&mut self) -> Result<u32, DecodeError> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    fn i64_le(&mut self) -> Result<i64, DecodeError> {
        Ok(i64::from_le_bytes(self.array()?))
    }

    fn f64_le(&mut self) -> Result<f64, DecodeError> {
        Ok(f64::from_le_bytes(self.array()?))
    }

    /// A byte that must be 0 (no) or 1 (yes).
    fn flag(&mut self, field: Field) -> Result<bool, DecodeError> {
        let offset = self.pos;
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            got => Err(DecodeError::BadFlag { at: None, offset, field, got }),
        }
    }

    /// A `u32`-length-prefixed run of bytes. The length is checked against the
    /// input by `read_exact` before anything is copied.
    fn slice(&mut self) -> Result<&'a [u8], DecodeError> {
        let len = self.u32_le()? as usize;
        self.read_exact(len)
    }

    /// An owned copy of a run of bytes (a kind-5 literal's payload).
    fn bytes_(&mut self) -> Result<Vec<u8>, DecodeError> {
        let bytes = self.slice()?;
        let mut out = Vec::new();
        out.try_reserve_exact(bytes.len())
            .map_err(|_| DecodeError::OutOfMemory { at: None, offset: self.pos, requested: bytes.len() })?;
        out.extend_from_slice(bytes);
        Ok(out)
    }

    fn str_(&mut self, field: Field) -> Result<String, DecodeError> {
        let bytes = self.slice()?;
        let offset = self.pos - bytes.len();
        let text = std::str::from_utf8(bytes)
            .map_err(|_| DecodeError::InvalidUtf8 { at: None, offset, field })?;
        let mut out = String::new();
        out.try_reserve_exact(text.len())
            .map_err(|_| DecodeError::OutOfMemory { at: None, offset, requested: text.len() })?;
        out.push_str(text);
        Ok(out)
    }

    /// An empty string on the wire means "none".
    fn optional_str(&mut self, field: Field) -> Result<Option<String>, DecodeError> {
        let s = self.str_(field)?;
        Ok(if s.is_empty() { None } else { Some(s) })
    }

    /// Accept `count` only if that many entries of at least `min_bytes` each
    /// could still follow. Division, not multiplication, so nothing overflows.
    fn check_count(&self, count: usize, min_bytes: usize, field: Field) -> Result<(), DecodeError> {
        if count > self.remaining() / min_bytes {
            return Err(DecodeError::CountExceedsInput {
                at: None,
                offset: self.pos,
                field,
                count,
                remaining: self.remaining(),
            });
        }
        Ok(())
    }

    /// Read `count` entries with `entry`. The count is checked first, the
    /// initial reservation is capped, and every growth is fallible.
    fn list<T>(
        &mut self,
        count: usize,
        min_bytes: usize,
        field: Field,
        mut entry: impl FnMut(&mut Self, usize) -> Result<T, DecodeError>,
    ) -> Result<Vec<T>, DecodeError> {
        self.check_count(count, min_bytes, field)?;
        let mut items: Vec<T> = Vec::new();
        self.reserve(&mut items, count.min(MAX_SAFE_PREALLOC))?;
        for index in 0..count {
            let item = entry(self, index)?;
            self.reserve(&mut items, 1)?;
            items.push(item);
        }
        Ok(items)
    }

    fn reserve<T>(&self, items: &mut Vec<T>, more: usize) -> Result<(), DecodeError> {
        items
            .try_reserve(more)
            .map_err(|_| DecodeError::OutOfMemory { at: None, offset: self.pos, requested: more })
    }

    /// The tag byte that opens a section.
    fn section(&mut self, section: Section, tag: u8) -> Result<(), DecodeError> {
        let offset = self.pos;
        let got = self.u8()?;
        if got != tag {
            return Err(DecodeError::WrongSectionTag { offset, section, got });
        }
        Ok(())
    }
}

/// Deserialise bytes produced by [`serialise`] back to an `IIRModule`.
///
/// Safe to call on untrusted bytes; see "Hostile input" in the module docs.
/// The result is decoded, not verified (#22829).
///
/// # Errors
///
/// A [`DecodeError`] saying what is wrong with the stream and where.
pub fn deserialise(data: &[u8]) -> Result<IIRModule, DecodeError> {
    let mut r = Reader::new(data);

    let magic: [u8; 4] = r.array()?;
    if &magic != MAGIC {
        return Err(DecodeError::BadMagic { found: magic });
    }

    let major = r.u8()?;
    let minor = r.u8()?;
    // Accept 1.0 (legacy — no exports/imports), 1.1 (LANG33 — with
    // exports/imports), 1.2 (1.1 plus the string ceiling, #18800) and 1.3
    // (raw-byte literals, and a mandatory ceiling section with a presence byte; LANG83 PR5b).
    // Any other version is rejected.
    if major != VERSION_MAJOR || minor > VERSION_MINOR_BYTES {
        return Err(DecodeError::UnsupportedVersion { major, minor });
    }
    let has_lang33 = minor >= 1;
    let has_bytes = minor >= VERSION_MINOR_BYTES;

    let fn_count = r.u32_le()? as usize;
    let name = r.str_(Field::ModuleName)?;
    let language = r.str_(Field::Language)?;
    let entry_point = r.optional_str(Field::EntryPoint)?;

    let functions = r.list(fn_count, MIN_FUNCTION_BYTES, Field::Functions, |r, _| {
        deserialise_function(r, has_bytes)
    })?;

    // ── LANG33: read exports and imports (version 1.1+) ─────────────────────
    let (exports, imports) = if has_lang33 {
        let exports = deserialise_exports(&mut r)?;
        let imports = deserialise_imports(&mut r)?;
        (exports, imports)
    } else {
        (Vec::new(), Vec::new())
    };

    // ── LANG83 PR5a: the string ceiling (version 1.2 and 1.3) ───────────────
    // Both versions *must* carry the section, so a truncated stream is an
    // error, never a module silently back on the registry ceiling. 1.3 says
    // with a presence byte whether there is a ceiling, and nothing may
    // follow the section (PR5b; see the module docs for why it is mandatory).
    let str_max_bytes = match minor {
        VERSION_MINOR_STR_CEILING => {
            r.section(Section::StringCeiling, TAG_STR_CEILING)?;
            Some(r.u32_le()?)
        }
        VERSION_MINOR_BYTES => {
            r.section(Section::StringCeiling, TAG_STR_CEILING)?;
            let max = if r.flag(Field::StringCeilingPresence)? { Some(r.u32_le()?) } else { None };
            if r.remaining() != 0 {
                return Err(DecodeError::TrailingBytes { offset: r.pos, count: r.remaining() });
            }
            max
        }
        _ => None,
    };

    Ok(IIRModule {
        name,
        functions,
        entry_point,
        language,
        exports,
        imports,
        // The release ID is not on the wire (see `IIRModule::release`).
        release: None,
        // The string ceiling is, from 1.2 (#18800); before, `None` = the
        // registry's.
        str_max_bytes,
    })
}

/// `has_bytes`: the stream is version 1.3, so operand kind 5 is legal.
fn deserialise_function(r: &mut Reader<'_>, has_bytes: bool) -> Result<IIRFunction, DecodeError> {
    let name = r.str_(Field::FunctionName)?;
    // Everything after the name can be reported against the function.
    deserialise_function_body(r, &name, has_bytes)
        .map_err(|e| e.locate(|| Location::function(&name)))
        .map(|body| IIRFunction { name, ..body })
}

/// The function record after its name (the caller fills `name` in).
fn deserialise_function_body(
    r: &mut Reader<'_>,
    name: &str,
    has_bytes: bool,
) -> Result<IIRFunction, DecodeError> {
    let return_type = r.str_(Field::ReturnType)?;
    let param_count = r.u32_le()? as usize;
    let params = r.list(param_count, MIN_PARAM_BYTES, Field::Parameters, |r, _| {
        Ok((r.str_(Field::ParameterName)?, r.str_(Field::ParameterType)?))
    })?;
    let instr_count = r.u32_le()? as usize;
    // Cap register_count: an uncapped value from a crafted binary can reach
    // u32::MAX, causing VMFrame::new to attempt a ~34 GB allocation via
    // vec![Value::Null; register_count]. Refusing instead of lowering is
    // #22837.
    let register_count = (r.u32_le()? as usize).min(MAX_SAFE_PREALLOC);
    let status_offset = r.pos;
    let status = r.u8()?;
    let type_status = byte_to_type_status(status).ok_or(DecodeError::UnknownTypeStatus {
        at: None,
        offset: status_offset,
        got: status,
    })?;

    let instructions = r.list(instr_count, MIN_INSTR_BYTES, Field::Instructions, |r, index| {
        deserialise_instr(r, name, index, has_bytes)
    })?;

    Ok(IIRFunction {
        name: String::new(),
        params,
        return_type,
        instructions,
        register_count,
        type_status,
        call_count: 0,
        feedback_slots: std::collections::HashMap::new(),
        source_map: Vec::new(),
        param_refinements: Vec::new(),
        return_refinement: None,
    })
}

fn deserialise_exports(r: &mut Reader<'_>) -> Result<Vec<IIRExport>, DecodeError> {
    r.section(Section::Exports, TAG_EXPORTS)?;
    let count = r.u32_le()? as usize;
    r.list(count, MIN_EXPORT_BYTES, Field::Exports, |r, _| {
        Ok(IIRExport {
            function_name: r.str_(Field::ExportName)?,
            alias: r.optional_str(Field::ExportAlias)?,
        })
    })
}

fn deserialise_imports(r: &mut Reader<'_>) -> Result<Vec<IIRImport>, DecodeError> {
    r.section(Section::Imports, TAG_IMPORTS)?;
    let count = r.u32_le()? as usize;
    r.list(count, MIN_IMPORT_BYTES, Field::Imports, |r, _| {
        let module_name = r.str_(Field::ImportModule)?;
        let function_name = r.str_(Field::ImportName)?;
        let local_alias = r.optional_str(Field::ImportAlias)?;
        let param_count = r.u32_le()? as usize;
        let param_types = r.list(param_count, MIN_TYPE_BYTES, Field::ImportParameterTypes, |r, _| {
            r.str_(Field::ImportParameterType)
        })?;
        let return_type = r.str_(Field::ImportReturnType)?;
        Ok(IIRImport { module_name, function_name, local_alias, param_types, return_type })
    })
}

fn deserialise_instr(
    r: &mut Reader<'_>,
    function: &str,
    index: usize,
    has_bytes: bool,
) -> Result<IIRInstr, DecodeError> {
    let op = r
        .str_(Field::Op)
        .map_err(|e| e.locate(|| Location::instruction(function, index, None)))?;
    deserialise_instr_body(r, has_bytes)
        .map_err(|e| e.locate(|| Location::instruction(function, index, Some(&op))))
        .map(|(dest, srcs, type_hint)| IIRInstr::new(op, dest, srcs, type_hint))
}

type InstrBody = (Option<String>, Vec<Operand>, String);

fn deserialise_instr_body(r: &mut Reader<'_>, has_bytes: bool) -> Result<InstrBody, DecodeError> {
    let dest = if r.flag(Field::HasDestination)? { Some(r.str_(Field::Destination)?) } else { None };
    let type_hint = r.str_(Field::TypeHint)?;
    let src_count = r.u32_le()? as usize;

    let srcs = r.list(src_count, MIN_OPERAND_BYTES, Field::Operands, |r, _| {
        let offset = r.pos;
        Ok(match r.u8()? {
            0 => Operand::Var(r.str_(Field::VariableOperand)?),
            1 => Operand::Int(r.i64_le()?),
            2 => Operand::Float(r.f64_le()?),
            3 => Operand::Bool(r.flag(Field::BoolOperand)?),
            // LANG32: compile-time string literal (kind 4).
            4 => Operand::Str(r.str_(Field::StringOperand)?),
            // LANG83 PR5b: a raw-byte literal (kind 5) — version 1.3 only, so
            // an older stream that has one is corrupt, not silently upgraded.
            KIND_BYTES if has_bytes => Operand::Bytes(r.bytes_()?),
            got => return Err(DecodeError::UnknownOperandKind { at: None, offset, got }),
        })
    })?;

    Ok((dest, srcs, type_hint))
}

fn byte_to_type_status(b: u8) -> Option<FunctionTypeStatus> {
    match b {
        0 => Some(FunctionTypeStatus::Untyped),
        1 => Some(FunctionTypeStatus::PartiallyTyped),
        2 => Some(FunctionTypeStatus::FullyTyped),
        _ => None,
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::instr::Operand;
    use crate::function::FunctionTypeStatus;

    fn make_module() -> IIRModule {
        let fn_ = IIRFunction::new(
            "add",
            vec![("a".into(), "u8".into()), ("b".into(), "u8".into())],
            "u8",
            vec![
                IIRInstr::new("add", Some("v0".into()),
                    vec![Operand::Var("a".into()), Operand::Var("b".into())], "u8"),
                IIRInstr::new("ret", None, vec![Operand::Var("v0".into())], "u8"),
            ],
        );
        let mut module = IIRModule::new("test.bas", "basic");
        module.add_or_replace(fn_);
        module
    }

    #[test]
    fn release_is_not_on_the_wire() {
        // `IIRModule::release` is in-memory provenance only (LANG84 C4.1);
        // the 1.1 format is unchanged, so a round trip yields `None`.
        let mut m = make_module();
        let without = serialise(&m).unwrap();
        m.release = Some("5.38.0".into());
        let with = serialise(&m).unwrap();
        assert_eq!(with, without);
        assert_eq!(deserialise(&with).unwrap().release, None);
    }

    /// #18800 item 2: the string ceiling round-trips. Before, `deserialise`
    /// always returned `None`, so a module compiled under a ceiling of 16 came
    /// back under the registry's 2³⁰ − 64. A malformed value above
    /// `STR_MAX_BYTES` round-trips as itself, so the reader still refuses it.
    #[test]
    fn str_max_bytes_round_trips_as_version_1_2() {
        for max in [0, 16, crate::STR_MAX_BYTES, crate::STR_MAX_BYTES + 1, u32::MAX] {
            let mut m = make_module();
            m.str_max_bytes = Some(max);
            let bytes = serialise(&m).unwrap();
            assert_eq!((bytes[4], bytes[5]), (1, 2), "a ceiling is written as 1.2");
            // The section is the last thing written: tag 0x12, then the u32.
            let tail = &bytes[bytes.len() - 5..];
            assert_eq!(tail[0], TAG_STR_CEILING);
            assert_eq!(u32::from_le_bytes(tail[1..].try_into().unwrap()), max);
            let back = deserialise(&bytes).unwrap();
            assert_eq!(back.str_max_bytes, Some(max));
            assert_eq!(back.str_ceiling(), m.str_ceiling());
        }
    }

    /// Without a ceiling the bytes are exactly the 1.1 format, so every
    /// existing serialised module, and every digest of one (LANG84's
    /// `release_classes.csv`), is unchanged.
    #[test]
    fn no_ceiling_is_written_byte_for_byte_as_version_1_1() {
        let m = make_module();
        let bytes = serialise(&m).unwrap();
        assert_eq!((bytes[4], bytes[5]), (1, 1));
        // Ends with the two LANG33 sections, both empty: no ceiling section.
        assert_eq!(&bytes[bytes.len() - 10..], &[TAG_EXPORTS, 0, 0, 0, 0, TAG_IMPORTS, 0, 0, 0, 0]);
        assert_eq!(deserialise(&bytes).unwrap().str_max_bytes, None);
        // The ceiling adds exactly its section and the version byte.
        let mut with = m.clone();
        with.str_max_bytes = Some(16);
        let with = serialise(&with).unwrap();
        assert_eq!(with.len(), bytes.len() + 5);
        assert_eq!(&with[6..bytes.len()], &bytes[6..]);
    }

    /// A 1.2 stream must carry the section: one cut short, or with another
    /// tag where the section belongs, is an error — never a module quietly
    /// back on the registry ceiling.
    #[test]
    fn a_version_1_2_stream_without_its_ceiling_is_an_error() {
        let mut m = make_module();
        m.str_max_bytes = Some(16);
        let bytes = serialise(&m).unwrap();
        let cut = &bytes[..bytes.len() - 5];
        assert_eq!(deserialise(cut).unwrap_err().code().0, "IIR-D001");
        let mut wrong_tag = bytes.clone();
        let at = wrong_tag.len() - 5;
        wrong_tag[at] = 0x13;
        assert_eq!(deserialise(&wrong_tag).unwrap_err().code().0, "IIR-D009");
        let short = &bytes[..bytes.len() - 2];
        assert!(deserialise(short).is_err());
        // A 1.1 header on the same bytes reads the module without a ceiling.
        let mut as_1_1 = cut.to_vec();
        as_1_1[5] = 1;
        assert_eq!(deserialise(&as_1_1).unwrap().str_max_bytes, None);
    }

    /// `make_module` plus a function whose `str_const` carries the raw bytes
    /// `00 0A 80 FF`, which no `Str` (kind 4, read back as UTF-8) can hold.
    fn module_with_raw_bytes() -> IIRModule {
        let mut m = make_module();
        m.add_or_replace(IIRFunction::new("bytes", vec![], "str", vec![
            IIRInstr::new("str_const", Some("s".into()), vec![Operand::Bytes(vec![0x00, 0x0A, 0x80, 0xFF])], "str"),
            IIRInstr::new("ret", None, vec![Operand::Var("s".into())], "str"),
        ]));
        m
    }

    /// LANG83 PR5b: a raw-byte literal round-trips as version 1.3, byte for
    /// byte, with and without a ceiling. Before 1.3 there was no way to write
    /// one: kind 4 is UTF-8 on the wire.
    #[test]
    fn a_raw_byte_literal_round_trips_as_version_1_3() {
        for max in [None, Some(16), Some(u32::MAX)] {
            let mut m = module_with_raw_bytes();
            m.str_max_bytes = max;
            let bytes = serialise(&m).unwrap();
            assert_eq!((bytes[4], bytes[5]), (1, 3), "a raw-byte literal is written as 1.3");
            let back = deserialise(&bytes).unwrap();
            assert_eq!(back.str_max_bytes, max);
            let instr = &back.get_function("bytes").unwrap().instructions[0];
            assert_eq!(instr.srcs, vec![Operand::Bytes(vec![0x00, 0x0A, 0x80, 0xFF])]);
            assert_eq!(serialise(&back).unwrap(), bytes, "a second round trip is byte-identical");
        }
        // The empty byte string is a literal too.
        let mut m = module_with_raw_bytes();
        m.get_function_mut("bytes").unwrap().instructions[0].srcs[0] = Operand::Bytes(vec![]);
        let back = deserialise(&serialise(&m).unwrap()).unwrap();
        assert_eq!(back.get_function("bytes").unwrap().instructions[0].srcs[0], Operand::Bytes(vec![]));
    }

    /// A module without a raw-byte literal is still written as 1.1 or 1.2
    /// exactly as before, so no existing digest moves.
    #[test]
    fn version_1_3_is_written_only_for_a_raw_byte_literal() {
        let mut m = make_module();
        m.add_or_replace(IIRFunction::new("s", vec![], "void", vec![
            IIRInstr::new("str_const", Some("s".into()), vec![Operand::Str("é".into())], "str"),
        ]));
        assert_eq!(serialise(&m).unwrap()[5], 1);
        m.str_max_bytes = Some(16);
        assert_eq!(serialise(&m).unwrap()[5], 2);
    }

    /// PR5b security review (L1): no proper prefix of a 1.3 stream is a
    /// module. When the ceiling section was "present iff bytes remain", a
    /// stream cut just before it read back with `str_max_bytes = None`,
    /// silently lifting a ceiling of 5 to the registry's. The section is now
    /// always written (tag, presence byte, ceiling when present), so every cut
    /// is an error, as in 1.2.
    #[test]
    fn no_truncation_of_a_version_1_3_stream_reads_as_a_module() {
        for max in [None, Some(5)] {
            let mut m = module_with_raw_bytes();
            m.str_max_bytes = max;
            let bytes = serialise(&m).unwrap();
            assert_eq!(deserialise(&bytes).unwrap().str_max_bytes, max);
            for cut in 0..bytes.len() {
                assert!(deserialise(&bytes[..cut]).is_err(), "{max:?}: a stream cut to {cut} of {} bytes", bytes.len());
            }
        }
    }

    /// Kind 5 is a 1.3 operand: in a 1.1 or 1.2 stream it is corruption, and a
    /// 1.3 stream may not carry anything after its ceiling section.
    #[test]
    fn a_raw_byte_operand_needs_version_1_3_and_nothing_trails_it() {
        for max in [None, Some(16)] {
            let mut m = module_with_raw_bytes();
            m.str_max_bytes = max;
            let bytes = serialise(&m).unwrap();
            for older in [0u8, 1, 2] {
                let mut patched = bytes.clone();
                patched[5] = older;
                let err = deserialise(&patched).unwrap_err();
                assert!(matches!(err, DecodeError::UnknownOperandKind { got: 5, .. }), "1.{older}: {err}");
            }
            let mut trailing = bytes.clone();
            trailing.push(0);
            assert!(deserialise(&trailing).is_err(), "a trailing byte after a 1.3 module");
        }
        // Where the ceiling section belongs, only its tag is accepted, and
        // its presence byte is 0 or 1.
        let bytes = serialise(&module_with_raw_bytes()).unwrap();
        let mut wrong = bytes.clone();
        let at = wrong.len() - 2;
        wrong[at] = 0x13;
        assert_eq!(deserialise(&wrong).unwrap_err().code().0, "IIR-D009");
        let mut wrong = bytes.clone();
        *wrong.last_mut().unwrap() = 2;
        assert_eq!(deserialise(&wrong).unwrap_err().code().0, "IIR-D008");
        // A cut-short raw-byte payload is an error, not a shorter literal.
        let bytes = serialise(&module_with_raw_bytes()).unwrap();
        let at = bytes.windows(4).position(|w| w == [0x00, 0x0A, 0x80, 0xFF]).unwrap();
        assert!(deserialise(&bytes[..at + 2]).is_err());
    }

    #[test]
    fn round_trip_module_name_and_language() {
        let module = make_module();
        let bytes = serialise(&module).unwrap();
        let recovered = deserialise(&bytes).unwrap();
        assert_eq!(recovered.name, "test.bas");
        assert_eq!(recovered.language, "basic");
    }

    #[test]
    fn round_trip_entry_point_some() {
        let mut module = make_module();
        module.entry_point = Some("main".into());
        let bytes = serialise(&module).unwrap();
        let recovered = deserialise(&bytes).unwrap();
        assert_eq!(recovered.entry_point, Some("main".to_string()));
    }

    #[test]
    fn round_trip_entry_point_none() {
        let mut module = make_module();
        module.entry_point = None;
        let bytes = serialise(&module).unwrap();
        let recovered = deserialise(&bytes).unwrap();
        assert_eq!(recovered.entry_point, None);
    }

    #[test]
    fn round_trip_function_structure() {
        let module = make_module();
        let bytes = serialise(&module).unwrap();
        let recovered = deserialise(&bytes).unwrap();
        let fn_ = recovered.get_function("add").unwrap();
        assert_eq!(fn_.params, vec![("a".into(), "u8".into()), ("b".into(), "u8".into())]);
        assert_eq!(fn_.return_type, "u8");
        assert_eq!(fn_.instructions.len(), 2);
        assert_eq!(fn_.type_status, FunctionTypeStatus::FullyTyped);
    }

    #[test]
    fn round_trip_int_operand() {
        let mut module = IIRModule::new("t", "x");
        module.entry_point = None;
        let fn_ = IIRFunction::new(
            "const_fn",
            vec![],
            "i32",
            vec![IIRInstr::new("const", Some("v".into()), vec![Operand::Int(-42)], "i32")],
        );
        module.add_or_replace(fn_);
        let bytes = serialise(&module).unwrap();
        let recovered = deserialise(&bytes).unwrap();
        let instr = &recovered.get_function("const_fn").unwrap().instructions[0];
        assert_eq!(instr.srcs[0], Operand::Int(-42));
    }

    // `3.14` is an arbitrary float payload for round-tripping, not PI.
    #[allow(clippy::approx_constant)]
    #[test]
    fn round_trip_float_operand() {
        let mut module = IIRModule::new("t", "x");
        module.entry_point = None;
        let fn_ = IIRFunction::new(
            "f",
            vec![],
            "f64",
            vec![IIRInstr::new("const", Some("v".into()), vec![Operand::Float(3.14)], "f64")],
        );
        module.add_or_replace(fn_);
        let bytes = serialise(&module).unwrap();
        let recovered = deserialise(&bytes).unwrap();
        let instr = &recovered.get_function("f").unwrap().instructions[0];
        assert!(matches!(instr.srcs[0], Operand::Float(v) if (v - 3.14).abs() < 1e-10));
    }

    #[test]
    fn round_trip_bool_operand() {
        let mut module = IIRModule::new("t", "x");
        module.entry_point = None;
        let fn_ = IIRFunction::new(
            "f",
            vec![],
            "bool",
            vec![IIRInstr::new("const", Some("v".into()), vec![Operand::Bool(true)], "bool")],
        );
        module.add_or_replace(fn_);
        let bytes = serialise(&module).unwrap();
        let recovered = deserialise(&bytes).unwrap();
        let instr = &recovered.get_function("f").unwrap().instructions[0];
        assert_eq!(instr.srcs[0], Operand::Bool(true));
    }

    #[test]
    fn invalid_magic_returns_error() {
        let bad = b"BAD\0xxxx";
        let err = deserialise(bad).unwrap_err();
        assert_eq!(err.code().0, "IIR-D003");
    }

    #[test]
    fn profiling_fields_are_reset_on_round_trip() {
        let mut module = make_module();
        // Simulate some profiling state on the instruction.
        let fn_ = module.get_function_mut("add").unwrap();
        fn_.instructions[0].record_observation("u8");
        assert_eq!(fn_.instructions[0].observation_count, 1);

        // After serialise/deserialise, profiling state is gone.
        let bytes = serialise(&module).unwrap();
        let recovered = deserialise(&bytes).unwrap();
        assert_eq!(
            recovered.get_function("add").unwrap().instructions[0].observation_count,
            0
        );
    }

    // ── LANG33: exports/imports serialisation ─────────────────────────────────

    #[test]
    fn round_trip_export_no_alias() {
        use crate::module_exports::IIRExport;
        let mut module = make_module();
        module.entry_point = None;
        module.exports.push(IIRExport::new("add"));
        let bytes = serialise(&module).unwrap();
        let recovered = deserialise(&bytes).unwrap();
        assert_eq!(recovered.exports.len(), 1);
        assert_eq!(recovered.exports[0].function_name, "add");
        assert_eq!(recovered.exports[0].alias, None);
        assert_eq!(recovered.exports[0].public_name(), "add");
    }

    #[test]
    fn round_trip_export_with_alias() {
        use crate::module_exports::IIRExport;
        let mut module = make_module();
        module.entry_point = None;
        module.exports.push(IIRExport::new("add").with_alias("public_add"));
        let bytes = serialise(&module).unwrap();
        let recovered = deserialise(&bytes).unwrap();
        assert_eq!(recovered.exports.len(), 1);
        assert_eq!(recovered.exports[0].function_name, "add");
        assert_eq!(recovered.exports[0].alias, Some("public_add".to_string()));
        assert_eq!(recovered.exports[0].public_name(), "public_add");
    }

    #[test]
    fn round_trip_multiple_exports() {
        use crate::module_exports::IIRExport;
        let mut module = IIRModule::new("t", "x");
        module.entry_point = None;
        for name in &["foo", "bar", "baz"] {
            module.add_or_replace(IIRFunction::new(
                *name, vec![], "void",
                vec![IIRInstr::new("ret_void", None, vec![], "void")],
            ));
            module.exports.push(IIRExport::new(*name));
        }
        let bytes = serialise(&module).unwrap();
        let recovered = deserialise(&bytes).unwrap();
        assert_eq!(recovered.exports.len(), 3);
        let names: Vec<&str> = recovered.exports.iter().map(|e| e.public_name()).collect();
        assert_eq!(names, vec!["foo", "bar", "baz"]);
    }

    #[test]
    fn round_trip_import_no_alias_no_params() {
        use crate::module_exports::IIRImport;
        let mut module = IIRModule::new("main", "twig");
        module.entry_point = None;
        module.imports.push(IIRImport::new("math", "sqrt", "f64"));
        let bytes = serialise(&module).unwrap();
        let recovered = deserialise(&bytes).unwrap();
        assert_eq!(recovered.imports.len(), 1);
        let imp = &recovered.imports[0];
        assert_eq!(imp.module_name, "math");
        assert_eq!(imp.function_name, "sqrt");
        assert_eq!(imp.local_alias, None);
        assert_eq!(imp.param_types, Vec::<String>::new());
        assert_eq!(imp.return_type, "f64");
        assert_eq!(imp.local_name(), "sqrt");
    }

    #[test]
    fn round_trip_import_with_alias_and_params() {
        use crate::module_exports::IIRImport;
        let mut module = IIRModule::new("main", "twig");
        module.entry_point = None;
        module.imports.push(
            IIRImport::new("math", "add", "i64")
                .with_local_alias("math_add")
                .with_params(vec!["i64".into(), "i64".into()]),
        );
        let bytes = serialise(&module).unwrap();
        let recovered = deserialise(&bytes).unwrap();
        let imp = &recovered.imports[0];
        assert_eq!(imp.local_alias, Some("math_add".to_string()));
        assert_eq!(imp.param_types, vec!["i64", "i64"]);
        assert_eq!(imp.return_type, "i64");
        assert_eq!(imp.local_name(), "math_add");
    }

    #[test]
    fn round_trip_module_with_both_exports_and_imports() {
        use crate::module_exports::{IIRExport, IIRImport};
        let mut module = IIRModule::new("app", "twig");
        module.add_or_replace(IIRFunction::new(
            "main", vec![], "void",
            vec![IIRInstr::new("ret_void", None, vec![], "void")],
        ));
        module.exports.push(IIRExport::new("main").with_alias("start"));
        module.imports.push(IIRImport::new("io", "print", "void").with_params(vec!["str".into()]));
        let bytes = serialise(&module).unwrap();
        let recovered = deserialise(&bytes).unwrap();
        assert_eq!(recovered.exports.len(), 1);
        assert_eq!(recovered.exports[0].public_name(), "start");
        assert_eq!(recovered.imports.len(), 1);
        assert_eq!(recovered.imports[0].function_name, "print");
    }

    #[test]
    fn round_trip_empty_exports_and_imports() {
        // A module with no exports/imports (the common case for programs).
        let mut module = make_module();
        module.entry_point = None;
        assert!(module.exports.is_empty());
        assert!(module.imports.is_empty());
        let bytes = serialise(&module).unwrap();
        let recovered = deserialise(&bytes).unwrap();
        assert!(recovered.exports.is_empty());
        assert!(recovered.imports.is_empty());
    }

    #[test]
    fn str_operand_round_trips() {
        // Operand::Str is used by global_store/global_load (LANG32).
        let mut module = IIRModule::new("t", "x");
        module.entry_point = None;
        let fn_ = IIRFunction::new(
            "f",
            vec![("v".into(), "i64".into())],
            "void",
            vec![IIRInstr::new(
                "global_store",
                None,
                vec![Operand::Str("counter".into()), Operand::Var("v".into())],
                "void",
            )],
        );
        module.add_or_replace(fn_);
        let bytes = serialise(&module).unwrap();
        let recovered = deserialise(&bytes).unwrap();
        let srcs = &recovered.get_function("f").unwrap().instructions[0].srcs;
        assert_eq!(srcs[0], Operand::Str("counter".into()));
        assert_eq!(srcs[1], Operand::Var("v".into()));
    }

    #[test]
    fn version_10_accepted_with_empty_exports_imports() {
        // Manually craft a version 1.0 header (no exports/imports section).
        // Ensure the deserialiser accepts it and returns empty exports/imports.
        let mut module = IIRModule::new("legacy", "basic");
        module.entry_point = None;
        let mut bytes = serialise(&module).unwrap();
        // Patch version_minor byte (index 5) from 1 to 0.
        bytes[5] = 0;
        // Strip the exports+imports suffix (the last 10 bytes written by v1.1):
        // TAG_EXPORTS(1) + count(4) + TAG_IMPORTS(1) + count(4) = 10 bytes.
        let new_len = bytes.len() - 10;
        bytes.truncate(new_len);
        let recovered = deserialise(&bytes).unwrap();
        assert_eq!(recovered.name, "legacy");
        assert!(recovered.exports.is_empty());
        assert!(recovered.imports.is_empty());
    }

    #[test]
    fn unsupported_version_returns_error() {
        let mut module = IIRModule::new("t", "x");
        module.entry_point = None;
        let mut bytes = serialise(&module).unwrap();
        // Patch version_minor to a future unknown version (9).
        bytes[5] = 9;
        let err = deserialise(&bytes).unwrap_err();
        assert_eq!(err, DecodeError::UnsupportedVersion { major: 1, minor: 9 });
        // 1.4 is not known either (1.3 is, since LANG83 PR5b).
        bytes[5] = 4;
        assert_eq!(deserialise(&bytes).unwrap_err().code().0, "IIR-D004");
    }

    /// The 4 GiB cases cannot be built in a test, so the two conversions every
    /// length and count goes through are checked directly.
    #[cfg(target_pointer_width = "64")]
    #[test]
    fn a_length_or_count_past_u32_is_an_error_not_a_truncation() {
        for n in [u32::MAX as usize + 1, usize::MAX] {
            let length = length_u32(n, Field::Op).unwrap_err();
            assert_eq!(length, EncodeError::StringTooLong { at: None, field: Field::Op, len: n, max: u32::MAX });
            let count = count_u32(n, Field::Instructions).unwrap_err();
            assert_eq!(
                count,
                EncodeError::CountTooLarge { at: None, field: Field::Instructions, count: n, max: u32::MAX }
            );
        }
        assert_eq!(count_u32(u32::MAX as usize, Field::Operands), Ok(u32::MAX));
    }

    /// A length of `usize::MAX` after some bytes have been read must not wrap
    /// the bounds check around.
    #[test]
    fn a_usize_max_read_is_truncation() {
        let mut r = Reader::new(b"abcdef");
        r.read_exact(2).unwrap();
        assert_eq!(
            r.read_exact(usize::MAX),
            Err(DecodeError::Truncated { at: None, offset: 2, need: usize::MAX, have: 4 })
        );
        assert!(matches!(
            r.check_count(usize::MAX, 13, Field::Instructions),
            Err(DecodeError::CountExceedsInput { .. })
        ));
    }
}
