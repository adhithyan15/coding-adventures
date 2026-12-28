//! # The Ingot-8 `isa-table`, as a typed value
//!
//! `ING07` section 5 says that three artefacts state what each of the 256 first bytes means, and
//! that they are written differently on purpose:
//!
//! 1. the step function's own `match` (slice I8-04a, not written yet),
//! 2. **the `isa-table` data**, which will feed the decoder generator (slice I8-14), and
//! 3. the two oracles, `intel8008-simulator` and `intel8008-gatelevel`.
//!
//! This crate is slice **I8-03**'s half of item 2. It does two jobs and nothing else:
//!
//! * the **library** parses `code/specs/data/ingot8/isa-table.tsv` into [`Row`]s, refuses a
//!   malformed table with a typed [`TableError`], and computes the table's [`digest`], the
//!   value `ING05` section 2.3 puts in a module name;
//! * the **tests** (`tests/oracles.rs`, `tests/encoders.rs`) compare every row with both oracles,
//!   the assembler and the encoder. The oracles are dev-dependencies: the library itself never
//!   executes an instruction.
//!
//! ## Why a TSV file, not a Rust `const` table
//!
//! `ingot4-isa` and `ingotg1-isa` keep their opcode tables in Rust modules. Ingot-8's table is
//! *generated into a decoder* (I8-14, `decode-pla`) and its digest goes into a module name, so it
//! must be a file that a generator can read without compiling anything, and that a person can
//! diff. Tab-separated text needs no parser dependency (the workspace is not allowed a new
//! third-party crate for this), has one row per line, and `git diff` shows exactly which byte
//! changed. The format is documented in the file's own header and in
//! `code/specs/ISA-ingot8-step-model.md` section 7.
//!
//! ## What a row says
//!
//! ```text
//! byte  defined length mnemonic  class dst src cond sense port mem cycles bus
//! 0x86  1       1      ADD M     ALU   A   M   -    -     -    R   2      IF,MR
//! 0x4C  1       3      JTZ       JCC   -   -   Z    T     -    -   3      IF,IF,IF
//! 0x04  0       1      -         UNDEF -   -   -    -     -    -   1      IF
//! ```
//!
//! Almost every field is a *fact the oracles can be asked about*: the tests derive it by running
//! an oracle, never by reading this file. Three groups are pinned another way, and the README
//! and the contract say so: the bus-cycle list (no oracle counts bus cycles; it is a function of
//! facts the oracles do show: length, memory access, port); the register letters of rows whose
//! effect is invisible (`MOV E,E`, `ANA A`, `ORA A`, `OUT 25`/`OUT 29`'s source), which the
//! parser pins by rebuilding the mnemonic from them; and the mnemonic text itself, a
//! transcription that the oracle's own mnemonic head is compared against.

#![forbid(unsafe_code)]

/// The sealed capability witness generated from `required_capabilities.json` (no
/// capabilities: the library is pure). The effect certificate needs it.
pub mod capabilities;

use coding_adventures_sha256::sha256_hex;

/// The committed table, embedded so that the tests and any tool built on this crate read exactly
/// the bytes that are in the repository (no run-time file access; the crate needs no capability).
pub const TABLE_TSV: &str = include_str!("../../../../specs/data/ingot8/isa-table.tsv");

/// The column header line, exactly as it must appear in the file.
pub const HEADER: &str =
    "byte\tdefined\tlength\tmnemonic\tclass\tdst\tsrc\tcond\tsense\tport\tmem\tcycles\tbus";

/// The register letters of the 3-bit register field, in code order (`B=0 ... M=6, A=7`).
pub const REGISTER_LETTERS: [char; 8] = ['B', 'C', 'D', 'E', 'H', 'L', 'M', 'A'];

/// The four flags a condition field can name, in `ccc` order.
pub const FLAG_LETTERS: [char; 4] = ['C', 'Z', 'S', 'P'];

/// Why a table text was refused. Every variant carries the 1-based line number where useful.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableError {
    /// The first non-comment line is not [`HEADER`].
    BadHeader,
    /// A row does not have exactly 13 tab-separated columns.
    ColumnCount { line: usize, found: usize },
    /// A field is not one of the values its column allows.
    BadField {
        line: usize,
        column: &'static str,
        value: String,
    },
    /// Rows are not exactly `0x00..=0xFF` in ascending order.
    OutOfOrder { line: usize },
    /// The table does not hold 256 rows.
    RowCount { found: usize },
    /// A row contradicts itself (for example `cycles` differs from the length of `bus`).
    Inconsistent { line: usize, why: &'static str },
}

impl std::fmt::Display for TableError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TableError::BadHeader => write!(f, "the column header line is wrong or missing"),
            TableError::ColumnCount { line, found } => {
                write!(f, "line {line}: expected 13 columns, found {found}")
            }
            TableError::BadField {
                line,
                column,
                value,
            } => write!(f, "line {line}: column {column} cannot be {value:?}"),
            TableError::OutOfOrder { line } => {
                write!(f, "line {line}: rows must be 0x00..=0xFF in order")
            }
            TableError::RowCount { found } => write!(f, "expected 256 rows, found {found}"),
            TableError::Inconsistent { line, why } => write!(f, "line {line}: {why}"),
        }
    }
}

impl std::error::Error for TableError {}

/// How an instruction touches the byte `M` at `{H[5:0], L}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemAccess {
    /// No data-memory access.
    None,
    /// One read (`MOV r,M`, `ADD M`, ...).
    Read,
    /// One write (`MOV M,r`, `MVI M`).
    Write,
    /// A read then a write (`INR M`, `DCR M`).
    ReadWrite,
}

impl MemAccess {
    /// Does the instruction read `M`?
    pub fn reads(self) -> bool {
        matches!(self, MemAccess::Read | MemAccess::ReadWrite)
    }

    /// Does the instruction write `M`?
    pub fn writes(self) -> bool {
        matches!(self, MemAccess::Write | MemAccess::ReadWrite)
    }
}

/// One row of the table: everything the decoder needs to know about a first byte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The first byte this row describes.
    pub byte: u8,
    /// `true` if the oracles execute it; `false` if they refuse it (and the model faults).
    pub defined: bool,
    /// Instruction length in bytes (1 for an undefined byte).
    pub length: usize,
    /// The mnemonic with operand data removed (`"-"` for an undefined byte).
    pub mnemonic: String,
    /// The class name (`MOV`, `ALU`, `JCC`, ..., `UNDEF`).
    pub class: String,
    /// Register written, as a letter of [`REGISTER_LETTERS`].
    pub dst: Option<char>,
    /// Register read as the explicit operand.
    pub src: Option<char>,
    /// Flag tested, a letter of [`FLAG_LETTERS`].
    pub cond: Option<char>,
    /// `'T'` (taken when the flag is set) or `'F'` (taken when it is clear).
    pub sense: Option<char>,
    /// The port number for `IN` (0..=7) and the 5-bit field for `OUT`.
    pub port: Option<u8>,
    /// Access to `M`.
    pub mem: MemAccess,
    /// Bus cycles, three clocks each.
    pub cycles: usize,
    /// The bus cycle types in order: `IF`, `MR`, `MW`, `IO`.
    pub bus: Vec<String>,
}

/// The 256 rows, indexed by first byte.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IsaTable {
    rows: Vec<Row>,
}

impl IsaTable {
    /// The row of a first byte.
    pub fn row(&self, byte: u8) -> &Row {
        &self.rows[byte as usize]
    }

    /// All 256 rows in byte order.
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// The defined rows (193 in the committed table).
    pub fn defined(&self) -> impl Iterator<Item = &Row> {
        self.rows.iter().filter(|r| r.defined)
    }
}

/// The committed table, parsed. Panics only if the committed file is broken, which the tests
/// would report first; use [`parse`] for text that comes from anywhere else.
pub fn committed() -> IsaTable {
    parse(TABLE_TSV).expect("the committed isa-table.tsv must parse")
}

/// ## The digest
///
/// `ING05` section 2.3 wants "the blob digest prefix (12 hex digits) in the module name" of a
/// brick built from a table, so that two different tables can never share a module. The digest
/// is SHA-256 over
///
/// ```text
/// "ingot8-isa-table 1\n"  then every non-comment, non-empty line of the file, each + "\n"
/// ```
///
/// Comments are left out on purpose: re-wording a header must not change a module name, while
/// any change to a row or to the column header does. The leading words separate this domain from
/// every other SHA-256 in the repository.
pub fn digest(text: &str) -> String {
    let mut canonical = String::from("ingot8-isa-table 1\n");
    for line in text.lines() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        canonical.push_str(line);
        canonical.push('\n');
    }
    sha256_hex(canonical.as_bytes())
}

/// The first 12 hex digits of [`digest`], the form a module name carries.
pub fn digest_prefix(text: &str) -> String {
    digest(text)[..12].to_string()
}

/// A column value that is a letter from `allowed`, or `-` for "none".
fn letter(
    line: usize,
    column: &'static str,
    value: &str,
    allowed: &[char],
) -> Result<Option<char>, TableError> {
    if value == "-" {
        return Ok(None);
    }
    let mut chars = value.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if allowed.contains(&c) => Ok(Some(c)),
        _ => Err(TableError::BadField {
            line,
            column,
            value: value.to_string(),
        }),
    }
}

fn bad(line: usize, column: &'static str, value: &str) -> TableError {
    TableError::BadField {
        line,
        column,
        value: value.to_string(),
    }
}

/// Parse a table text. The text is untrusted: every field is range-checked, nothing panics.
pub fn parse(text: &str) -> Result<IsaTable, TableError> {
    let mut rows: Vec<Row> = Vec::with_capacity(256);
    let mut seen_header = false;
    for (index, raw) in text.lines().enumerate() {
        let line = index + 1;
        if raw.starts_with('#') || raw.is_empty() {
            continue;
        }
        if !seen_header {
            if raw != HEADER {
                return Err(TableError::BadHeader);
            }
            seen_header = true;
            continue;
        }
        let cols: Vec<&str> = raw.split('\t').collect();
        if cols.len() != 13 {
            return Err(TableError::ColumnCount {
                line,
                found: cols.len(),
            });
        }
        let byte = cols[0]
            .strip_prefix("0x")
            .filter(|h| h.len() == 2)
            .and_then(|h| u8::from_str_radix(h, 16).ok())
            // Canonical text only: `0x0a`, `0x+1` and the like are not the byte's spelling.
            .filter(|b| format!("0x{b:02X}") == cols[0])
            .ok_or_else(|| bad(line, "byte", cols[0]))?;
        if byte as usize != rows.len() {
            return Err(TableError::OutOfOrder { line });
        }
        let defined = match cols[1] {
            "1" => true,
            "0" => false,
            other => return Err(bad(line, "defined", other)),
        };
        let length = match cols[2] {
            "1" => 1,
            "2" => 2,
            "3" => 3,
            other => return Err(bad(line, "length", other)),
        };
        let class = cols[4];
        const CLASSES: [&str; 18] = [
            "MOV", "MVI", "INR", "DCR", "ALU", "ALUI", "ROT", "IN", "OUT", "JMP", "JCC", "CAL",
            "CCC", "RET", "RCC", "RST", "HLT", "UNDEF",
        ];
        if !CLASSES.contains(&class) {
            return Err(bad(line, "class", class));
        }
        let port = match cols[9] {
            "-" => None,
            p => Some(
                p.parse::<u8>()
                    .ok()
                    // `+17` and `017` parse as 17 but are not its canonical spelling.
                    .filter(|n| *n < 32 && n.to_string() == p)
                    .ok_or_else(|| bad(line, "port", p))?,
            ),
        };
        let mem = match cols[10] {
            "-" => MemAccess::None,
            "R" => MemAccess::Read,
            "W" => MemAccess::Write,
            "RW" => MemAccess::ReadWrite,
            other => return Err(bad(line, "mem", other)),
        };
        let cycles: usize = cols[11]
            .parse()
            .ok()
            .filter(|n: &usize| (1..=3).contains(n) && n.to_string() == cols[11])
            .ok_or_else(|| bad(line, "cycles", cols[11]))?;
        let bus: Vec<String> = cols[12].split(',').map(str::to_string).collect();
        if bus
            .iter()
            .any(|b| !["IF", "MR", "MW", "IO"].contains(&b.as_str()))
        {
            return Err(bad(line, "bus", cols[12]));
        }
        let row = Row {
            byte,
            defined,
            length,
            mnemonic: cols[3].to_string(),
            class: class.to_string(),
            dst: letter(line, "dst", cols[5], &REGISTER_LETTERS)?,
            src: letter(line, "src", cols[6], &REGISTER_LETTERS)?,
            cond: letter(line, "cond", cols[7], &FLAG_LETTERS)?,
            sense: letter(line, "sense", cols[8], &['T', 'F'])?,
            port,
            mem,
            cycles,
            bus,
        };
        if row.bus.len() != row.cycles {
            return Err(TableError::Inconsistent {
                line,
                why: "cycles is not the number of bus cycle types",
            });
        }
        if row.defined == (row.class == "UNDEF") {
            return Err(TableError::Inconsistent {
                line,
                why: "defined and class UNDEF disagree",
            });
        }
        if !row.defined && (row.length != 1 || row.cycles != 1 || row.mnemonic != "-") {
            return Err(TableError::Inconsistent {
                line,
                why: "an undefined byte is one byte, one fetch cycle, no mnemonic",
            });
        }
        if row.cond.is_some() != row.sense.is_some() {
            return Err(TableError::Inconsistent {
                line,
                why: "cond and sense come together",
            });
        }
        check_shape(line, &row)?;
        rows.push(row);
    }
    if !seen_header {
        return Err(TableError::BadHeader);
    }
    if rows.len() != 256 {
        return Err(TableError::RowCount { found: rows.len() });
    }
    Ok(IsaTable { rows })
}

/// The eight ALU operation names, in `ooo` order, and the eight immediate forms.
const ALU_NAMES: [&str; 8] = ["ADD", "ADC", "SUB", "SBB", "ANA", "XRA", "ORA", "CMP"];
const ALUI_NAMES: [&str; 8] = ["ADI", "ACI", "SUI", "SBI", "ANI", "XRI", "ORI", "CPI"];
const ROT_NAMES: [&str; 4] = ["RLC", "RRC", "RAL", "RAR"];
/// `IN` reaches ports 0..=7 and `OUT` ports 8..=31; the table lists the four OUT ports that
/// exist as first bytes (`0x22`, `0x2A`, `0x32`, `0x3A`).
const IN_PORTS: [u8; 8] = [0, 1, 2, 3, 4, 5, 6, 7];
const OUT_PORTS: [u8; 4] = [17, 21, 25, 29];

/// ## The mnemonic is rebuilt from the other columns
///
/// For every class that names registers, the mnemonic text must equal the text rebuilt from
/// `class`, `dst`, `src`, `cond`, `sense` and `port`. That pins the letters of rows whose effect
/// no oracle can show (`MOV E,E`, `ANA A`, `ORA A`: the register ends up unchanged however the
/// letters are read), and ties `dst` and `src` to the mnemonic everywhere else. It also makes
/// `dst` *required* where it exists: `MOV`, `MVI`, `INR`, `DCR`, `ROT` and `IN` always have one;
/// an `ALU`/`ALUI` row has `A`, except a compare (`CMP`, `CPI`) which has none.
fn check_registers_and_mnemonic(line: usize, row: &Row) -> Result<(), TableError> {
    let err = |why| Err(TableError::Inconsistent { line, why });
    let m = row.mnemonic.as_str();
    let (dst, src) = (row.dst, row.src);
    let reg = |c: Option<char>| c.map(String::from).unwrap_or_default();
    let ok = match row.class.as_str() {
        "MOV" => dst.is_some() && m == format!("MOV {},{}", reg(dst), reg(src)),
        "MVI" => dst.is_some() && m == format!("MVI {}", reg(dst)),
        "INR" | "DCR" => dst.is_some() && dst == src && m == format!("{} {}", row.class, reg(dst)),
        "ROT" => dst == Some('A') && src == Some('A') && ROT_NAMES.contains(&m),
        "IN" => dst == Some('A') && Some(m.to_string()) == row.port.map(|p| format!("IN {p}")),
        "OUT" => src == Some('A') && Some(m.to_string()) == row.port.map(|p| format!("OUT {p}")),
        "ALU" => {
            let op = m.split(' ').next().unwrap_or("");
            ALU_NAMES.contains(&op)
                && m == format!("{op} {}", reg(src))
                && dst == if op == "CMP" { None } else { Some('A') }
        }
        "ALUI" => ALUI_NAMES.contains(&m) && dst == if m == "CPI" { None } else { Some('A') },
        "JCC" | "CCC" | "RCC" => {
            let lead = &row.class[..1];
            match (row.sense, row.cond) {
                (Some(s), Some(c)) => m == format!("{lead}{s}{c}"),
                _ => false,
            }
        }
        "RST" => m
            .strip_prefix("RST ")
            .is_some_and(|n| n.len() == 1 && matches!(n.as_bytes()[0], b'0'..=b'7')),
        // JMP, CAL, RET and HLT carry no register letters: the mnemonic is the class name.
        _ => m == row.class,
    };
    if ok {
        Ok(())
    } else {
        err("the mnemonic must equal the text rebuilt from class, dst, src, cond, sense and port")
    }
}

/// ## The shape rules: which columns may be filled for which class
///
/// "Not applicable" is a fact too, and a column filled where it does not apply is an error the
/// oracle comparison could never see. So the parser enforces, per class:
///
/// | column | present when |
/// |---|---|
/// | `cond`, `sense` | class is `JCC`, `CCC` or `RCC` (and only then) |
/// | `port` | class is `IN` (0..=7) or `OUT` (17, 21, 25, 29), and only then |
/// | `src` | class is `MOV`, `ALU`, `INR`, `DCR`, `ROT` or `OUT` |
/// | `dst` | class is `MOV`, `MVI`, `INR`, `DCR`, `ALU`, `ALUI`, `ROT` or `IN` (a compare has none); required where it exists, see [`check_registers_and_mnemonic`] |
/// | `mem` | not `-` only for `MOV`, `MVI`, `INR`, `DCR`, `ALU` |
///
/// and `dst = M` means the instruction writes `M`, `src = M` that it reads `M`, and an undefined
/// row has no mnemonic, no field and a single `IF` cycle.
fn check_shape(line: usize, row: &Row) -> Result<(), TableError> {
    let err = |why| Err(TableError::Inconsistent { line, why });
    let class = row.class.as_str();
    if !row.defined {
        let blank = row.dst.is_none()
            && row.src.is_none()
            && row.cond.is_none()
            && row.port.is_none()
            && row.mem == MemAccess::None
            && row.bus == ["IF"];
        return if blank {
            Ok(())
        } else {
            err("an undefined row has every field '-' and the single cycle IF")
        };
    }
    if row.cond.is_some() != matches!(class, "JCC" | "CCC" | "RCC") {
        return err("cond and sense belong to JCC, CCC and RCC only");
    }
    if row.port.is_some() != matches!(class, "IN" | "OUT") {
        return err("port belongs to IN and OUT only");
    }
    if let Some(p) = row.port {
        let allowed: &[u8] = if class == "IN" { &IN_PORTS } else { &OUT_PORTS };
        if !allowed.contains(&p) {
            return Err(bad(line, "port", &p.to_string()));
        }
    }
    if row.src.is_some() != matches!(class, "MOV" | "ALU" | "INR" | "DCR" | "ROT" | "OUT") {
        return err("src belongs to MOV, ALU, INR, DCR, ROT and OUT only");
    }
    let has_dst = matches!(
        class,
        "MOV" | "MVI" | "INR" | "DCR" | "ALU" | "ALUI" | "ROT" | "IN"
    );
    if row.dst.is_some() && !has_dst {
        return err("this class has no destination register");
    }
    check_registers_and_mnemonic(line, row)?;
    if row.mem != MemAccess::None && !matches!(class, "MOV" | "MVI" | "INR" | "DCR" | "ALU") {
        return err("this class never touches M");
    }
    if (row.dst == Some('M')) != row.mem.writes() {
        return err("dst = M exactly when mem writes");
    }
    if row.src == Some('M') && !row.mem.reads() {
        return err("src = M requires mem to read");
    }
    if row.mem.reads() && row.src != Some('M') {
        return err("a mem read needs src = M");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A copy of the committed text with one line replaced, for the rejection tests.
    fn with_line(prefix: &str, replacement: &str) -> String {
        TABLE_TSV
            .lines()
            .map(|l| {
                if l.starts_with(prefix) {
                    replacement.to_string()
                } else {
                    l.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
            + "\n"
    }

    #[test]
    fn the_committed_table_parses_and_has_the_counts_of_ing07() {
        let t = committed();
        assert_eq!(t.rows().len(), 256);
        assert_eq!(t.defined().count(), 193);
        assert_eq!(t.rows().iter().filter(|r| !r.defined).count(), 63);
        let count = |c: &str| t.rows().iter().filter(|r| r.class == c).count();
        // ING07 3.6, "Implemented" table, one class at a time (a row moved between two classes
        // of equal total would otherwise go unseen).
        for (class, n) in [
            ("MOV", 37),
            ("MVI", 8),
            ("INR", 8),
            ("DCR", 8),
            ("ALU", 64),
            ("ALUI", 8),
            ("ROT", 4),
            ("IN", 8),
            ("OUT", 4),
            ("JMP", 1),
            ("JCC", 8),
            ("CAL", 1),
            ("CCC", 8),
            ("RET", 1),
            ("RCC", 15),
            ("RST", 8),
            ("HLT", 2),
            ("UNDEF", 63),
        ] {
            assert_eq!(count(class), n, "{class}");
        }
    }

    #[test]
    fn the_digest_is_pinned_and_ignores_comments() {
        // Changing any row or the column header changes this value, and with it every module
        // name that carries the prefix. Update it only together with the table.
        assert_eq!(
            digest(TABLE_TSV),
            "4f66cd787524fd3f7bc11e348682f7a7a52e8b0e15b522403ba741fc0ad86667"
        );
        let reworded = format!("# one more comment line\n{TABLE_TSV}");
        assert_eq!(digest(&reworded), digest(TABLE_TSV));
        assert_eq!(digest_prefix(TABLE_TSV), digest(TABLE_TSV)[..12]);
        let changed = with_line("0x00\t", "0x00\t1\t1\tINR C\tINR\tC\tC\t-\t-\t-\t-\t1\tIF");
        assert_ne!(digest(&changed), digest(TABLE_TSV));
    }

    #[test]
    fn hostile_text_is_a_typed_error_never_a_panic() {
        assert_eq!(parse(""), Err(TableError::BadHeader));
        assert_eq!(parse("# only a comment\n"), Err(TableError::BadHeader));
        assert_eq!(parse("byte\tdefined\n"), Err(TableError::BadHeader));
        let header_only = format!("{HEADER}\n");
        assert_eq!(parse(&header_only), Err(TableError::RowCount { found: 0 }));
        let short = format!("{HEADER}\n0x00\t1\n");
        assert_eq!(
            parse(&short),
            Err(TableError::ColumnCount { line: 2, found: 2 })
        );
        for (prefix, row) in [
            ("0x01\t", "0xZZ\t1\t1\tDCR B\tDCR\tB\tB\t-\t-\t-\t-\t1\tIF"),
            ("0x01\t", "0x01\t2\t1\tDCR B\tDCR\tB\tB\t-\t-\t-\t-\t1\tIF"),
            ("0x01\t", "0x01\t1\t9\tDCR B\tDCR\tB\tB\t-\t-\t-\t-\t1\tIF"),
            ("0x01\t", "0x01\t1\t1\tDCR B\tFROB\tB\tB\t-\t-\t-\t-\t1\tIF"),
            ("0x01\t", "0x01\t1\t1\tDCR B\tDCR\tQ\tB\t-\t-\t-\t-\t1\tIF"),
            ("0x01\t", "0x01\t1\t1\tDCR B\tDCR\tB\tB\t-\t-\t99\t-\t1\tIF"),
            ("0x01\t", "0x01\t1\t1\tDCR B\tDCR\tB\tB\t-\t-\t-\tX\t1\tIF"),
            ("0x01\t", "0x01\t1\t1\tDCR B\tDCR\tB\tB\t-\t-\t-\t-\t7\tIF"),
            ("0x01\t", "0x01\t1\t1\tDCR B\tDCR\tB\tB\t-\t-\t-\t-\t1\tXX"),
        ] {
            assert!(
                matches!(
                    parse(&with_line(prefix, row)),
                    Err(TableError::BadField { .. })
                ),
                "{row}"
            );
        }
        // Rows out of order, self-contradicting rows.
        assert_eq!(
            parse(&with_line(
                "0x01\t",
                "0x02\t1\t1\tDCR B\tDCR\tB\tB\t-\t-\t-\t-\t1\tIF"
            )),
            Err(TableError::OutOfOrder {
                line: comment_lines() + 3
            })
        );
        for row in [
            "0x01\t1\t1\tDCR B\tDCR\tB\tB\t-\t-\t-\t-\t2\tIF",
            "0x01\t1\t1\tDCR B\tUNDEF\tB\tB\t-\t-\t-\t-\t1\tIF",
            "0x01\t0\t2\t-\tUNDEF\t-\t-\t-\t-\t-\t-\t1\tIF",
            "0x01\t1\t1\tDCR B\tDCR\tB\tB\tZ\t-\t-\t-\t1\tIF",
        ] {
            assert!(
                matches!(
                    parse(&with_line("0x01\t", row)),
                    Err(TableError::Inconsistent { .. })
                ),
                "{row}"
            );
        }
        // Dropping the last row.
        let mut lines: Vec<&str> = TABLE_TSV.lines().collect();
        lines.pop();
        let missing = lines.join("\n");
        assert_eq!(parse(&missing), Err(TableError::RowCount { found: 255 }));
    }

    fn comment_lines() -> usize {
        TABLE_TSV.lines().take_while(|l| l.starts_with('#')).count()
    }

    #[test]
    fn shape_rules_reject_a_column_filled_where_it_does_not_apply() {
        // Each row is a committed row with exactly one column spoiled.
        for (prefix, row) in [
            // src on MVI, on a jump; dst on a jump; cond on an ALU row; port on an ALU row
            (
                "0x0E\t",
                "0x0E\t1\t2\tMVI C\tMVI\tC\tB\t-\t-\t-\t-\t2\tIF,IF",
            ),
            (
                "0x40\t",
                "0x40\t1\t3\tJFC\tJCC\t-\tA\tC\tF\t-\t-\t3\tIF,IF,IF",
            ),
            (
                "0x7C\t",
                "0x7C\t1\t3\tJMP\tJMP\tM\t-\t-\t-\t-\t-\t3\tIF,IF,IF",
            ),
            ("0x90\t", "0x90\t1\t1\tSUB B\tALU\tA\tB\tZ\tT\t-\t-\t1\tIF"),
            ("0x91\t", "0x91\t1\t1\tSUB C\tALU\tA\tC\t-\t-\t5\t-\t1\tIF"),
            // dst = M without a write; src = M without a read; a read without src = M
            ("0x80\t", "0x80\t1\t1\tADD B\tALU\tM\tB\t-\t-\t-\t-\t1\tIF"),
            ("0x80\t", "0x80\t1\t1\tADD B\tALU\tA\tM\t-\t-\t-\t-\t1\tIF"),
            (
                "0x80\t",
                "0x80\t1\t1\tADD B\tALU\tA\tB\t-\t-\t-\tR\t2\tIF,MR",
            ),
            // an undefined row with a field filled, or a second cycle
            ("0x04\t", "0x04\t0\t1\t-\tUNDEF\t-\t-\t-\t-\t-\t-\t1\tIO"),
            ("0x04\t", "0x04\t0\t1\t-\tUNDEF\tA\t-\t-\t-\t-\t-\t1\tIF"),
            // an IN or OUT whose mnemonic does not carry its port
            (
                "0x32\t",
                "0x32\t1\t1\tOUT 29\tOUT\t-\tA\t-\t-\t25\t-\t2\tIF,IO",
            ),
        ] {
            assert!(
                matches!(
                    parse(&with_line(prefix, row)),
                    Err(TableError::Inconsistent { .. })
                ),
                "{row}"
            );
        }
    }

    #[test]
    fn numbers_must_be_in_canonical_spelling() {
        let rejected = |prefix: &str, row: &str| {
            assert!(
                matches!(
                    parse(&with_line(prefix, row)),
                    Err(TableError::BadField { .. })
                ),
                "{row}"
            );
        };
        // byte: lower case, plus sign
        rejected("0x0A\t", "0x0a\t1\t1\tRRC\tROT\tA\tA\t-\t-\t-\t-\t1\tIF");
        rejected("0x0A\t", "0x+A\t1\t1\tRRC\tROT\tA\tA\t-\t-\t-\t-\t1\tIF");
        // port: plus sign, leading zero
        rejected(
            "0x22\t",
            "0x22\t1\t1\tOUT 17\tOUT\t-\tA\t-\t-\t+17\t-\t2\tIF,IO",
        );
        rejected(
            "0x22\t",
            "0x22\t1\t1\tOUT 17\tOUT\t-\tA\t-\t-\t017\t-\t2\tIF,IO",
        );
        rejected(
            "0x41\t",
            "0x41\t1\t1\tIN 0\tIN\tA\t-\t-\t-\t00\t-\t2\tIF,IO",
        );
        // cycles and length: plus sign, leading zero
        rejected(
            "0x06\t",
            "0x06\t1\t2\tMVI B\tMVI\tB\t-\t-\t-\t-\t-\t+2\tIF,IF",
        );
        rejected(
            "0x06\t",
            "0x06\t1\t2\tMVI B\tMVI\tB\t-\t-\t-\t-\t-\t02\tIF,IF",
        );
        rejected(
            "0x06\t",
            "0x06\t1\t02\tMVI B\tMVI\tB\t-\t-\t-\t-\t-\t2\tIF,IF",
        );
        rejected(
            "0x06\t",
            "0x06\t1\t+2\tMVI B\tMVI\tB\t-\t-\t-\t-\t-\t2\tIF,IF",
        );
    }

    #[test]
    fn ports_are_in_range_for_their_class() {
        // IN reaches ports 0..=7: a port of 8 or more would index past the input-port array.
        for port in [8, 9, 31] {
            let row = format!("0x41\t1\t1\tIN {port}\tIN\tA\t-\t-\t-\t{port}\t-\t2\tIF,IO");
            assert!(
                matches!(
                    parse(&with_line("0x41\t", &row)),
                    Err(TableError::BadField { column: "port", .. })
                ),
                "{row}"
            );
        }
        // OUT has exactly the four ports that are first bytes.
        for port in [8, 16, 18, 31] {
            let row = format!("0x22\t1\t1\tOUT {port}\tOUT\t-\tA\t-\t-\t{port}\t-\t2\tIF,IO");
            assert!(
                matches!(
                    parse(&with_line("0x22\t", &row)),
                    Err(TableError::BadField { column: "port", .. })
                ),
                "{row}"
            );
        }
    }

    #[test]
    fn the_mnemonic_must_equal_the_text_rebuilt_from_the_columns() {
        // Each row: a committed row with letters that disagree with the mnemonic, or a dst/src
        // that no oracle could contradict (the register ends up unchanged however it is read).
        for (prefix, row) in [
            // self-moves with a wrong matching pair; MOV M,L with src H
            (
                "0x5B\t",
                "0x5B\t1\t1\tMOV E,E\tMOV\tD\tD\t-\t-\t-\t-\t1\tIF",
            ),
            (
                "0x75\t",
                "0x75\t1\t1\tMOV M,L\tMOV\tM\tH\t-\t-\t-\tW\t2\tIF,MW",
            ),
            // ANA A and ORA A need dst A, a compare has none
            ("0xA7\t", "0xA7\t1\t1\tANA A\tALU\t-\tA\t-\t-\t-\t-\t1\tIF"),
            ("0xB7\t", "0xB7\t1\t1\tORA A\tALU\tB\tA\t-\t-\t-\t-\t1\tIF"),
            ("0xB8\t", "0xB8\t1\t1\tCMP B\tALU\tA\tB\t-\t-\t-\t-\t1\tIF"),
            (
                "0xFC\t",
                "0xFC\t1\t2\tCPI\tALUI\tA\t-\t-\t-\t-\t-\t2\tIF,IF",
            ),
            (
                "0xC4\t",
                "0xC4\t1\t2\tADI\tALUI\t-\t-\t-\t-\t-\t-\t2\tIF,IF",
            ),
            // OUT's source is A; IN's destination is A; ROT works on A
            (
                "0x32\t",
                "0x32\t1\t1\tOUT 25\tOUT\t-\tB\t-\t-\t25\t-\t2\tIF,IO",
            ),
            ("0x41\t", "0x41\t1\t1\tIN 0\tIN\tB\t-\t-\t-\t0\t-\t2\tIF,IO"),
            ("0x02\t", "0x02\t1\t1\tRLC\tROT\tA\tB\t-\t-\t-\t-\t1\tIF"),
            // INR/DCR: dst and src are the same register
            ("0x00\t", "0x00\t1\t1\tINR B\tINR\tB\tC\t-\t-\t-\t-\t1\tIF"),
            // dst missing where one is required
            (
                "0x06\t",
                "0x06\t1\t2\tMVI B\tMVI\t-\t-\t-\t-\t-\t-\t2\tIF,IF",
            ),
            // a conditional whose letters disagree with its mnemonic; a stray name on a jump
            (
                "0x40\t",
                "0x40\t1\t3\tJFC\tJCC\t-\t-\tZ\tF\t-\t-\t3\tIF,IF,IF",
            ),
            (
                "0x7C\t",
                "0x7C\t1\t3\tJMP B\tJMP\t-\t-\t-\t-\t-\t-\t3\tIF,IF,IF",
            ),
            ("0x05\t", "0x05\t1\t1\tRST 8\tRST\t-\t-\t-\t-\t-\t-\t1\tIF"),
        ] {
            assert!(
                matches!(
                    parse(&with_line(prefix, row)),
                    Err(TableError::Inconsistent { .. })
                ),
                "{row}"
            );
        }
    }

    /// `include_str!` of the contract, so a stale digest paragraph fails here (and the build tool
    /// schedules this crate when either file changes).
    const CONTRACT: &str = include_str!("../../../../specs/ISA-ingot8-step-model.md");

    #[test]
    fn the_contract_states_the_current_digest() {
        let full = digest(TABLE_TSV);
        assert!(
            CONTRACT.contains(&full),
            "ISA-ingot8-step-model.md section 7 must show the digest {full}"
        );
        assert!(CONTRACT.contains(&digest_prefix(TABLE_TSV)));
    }

    #[test]
    fn errors_have_readable_messages() {
        for e in [
            TableError::BadHeader,
            TableError::ColumnCount { line: 3, found: 2 },
            TableError::BadField {
                line: 4,
                column: "mem",
                value: "X".into(),
            },
            TableError::OutOfOrder { line: 5 },
            TableError::RowCount { found: 7 },
            TableError::Inconsistent { line: 6, why: "w" },
        ] {
            assert!(!e.to_string().is_empty());
        }
    }

    #[test]
    fn mem_access_predicates() {
        assert!(MemAccess::Read.reads() && !MemAccess::Read.writes());
        assert!(!MemAccess::Write.reads() && MemAccess::Write.writes());
        assert!(MemAccess::ReadWrite.reads() && MemAccess::ReadWrite.writes());
        assert!(!MemAccess::None.reads() && !MemAccess::None.writes());
    }
}
