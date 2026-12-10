//! # The value model (spec 1.1, 1.2, 1.8) and the limits (spec 3.1)
//!
//! ## The id space, in one picture
//!
//! A design is one flat synchronous circuit. Every signal is a small integer
//! **id**, assigned in a fixed order. With `IB` input bits, `F` flops and `C`
//! cells:
//!
//! ```text
//!   id:   0     1     2 .. Q0-1        Q0 .. C0-1      C0 .. T-1
//!        +-----+-----+---------------+---------------+----------------+
//!        | 0   | 1   | input bits    | flop outputs  | cell outputs   |
//!        |     |     | (IB of them)  | Q (F of them) | Y (C of them)  |
//!        +-----+-----+---------------+---------------+----------------+
//!   Q0 = 2 + IB      C0 = Q0 + F      T = C0 + C   (T = number of ids)
//! ```
//!
//! Because every id *is* its own definition (the id says what drives it), a
//! signal cannot have two drivers and a read cannot be undriven. Because a
//! cell may only read ids smaller than its own output id, the cells are in
//! topological order and a combinational loop cannot be written down.
//!
//! ## Why plain `u32` ids
//!
//! At the hard ceilings `T < 2^23`, so a `u32` is ample. The *file* is lexed
//! into `u64` (at most 10 digits, so below 2^34) and compared to `T` before
//! any narrowing, so a hostile integer can never wrap into range.

use crate::error::{ErrorKind, HnlfError};

/// The longest line a header can be: `hnlf 1 ` (7 bytes), a 256-byte name,
/// seven 10-digit integers (PI IB PO OB F C N) each preceded by a space
/// (77 bytes), and `\n`. 7 + 256 + 77 + 1 = 341.
pub const MAX_HEADER_LEN: usize = 341;

/// Combinational cell kinds (spec 1.1), in the order the spec lists them.
///
/// `CONST_0`/`CONST_1` are not cells (read id 0 or 1 instead), and `DLATCH`,
/// `TBUF` and `inout` do not exist in v1: a latch is a combinational loop in
/// disguise and a tri-state has no single driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CellKind {
    Buf,
    Not,
    And2,
    And3,
    And4,
    Or2,
    Or3,
    Or4,
    Nand2,
    Nand3,
    Nand4,
    Nor2,
    Nor3,
    Nor4,
    Xor2,
    Xor3,
    Xnor2,
    Xnor3,
    Mux2,
}

impl CellKind {
    /// Every kind, for iteration in tests and tables.
    pub const ALL: [CellKind; 19] = [
        CellKind::Buf,
        CellKind::Not,
        CellKind::And2,
        CellKind::And3,
        CellKind::And4,
        CellKind::Or2,
        CellKind::Or3,
        CellKind::Or4,
        CellKind::Nand2,
        CellKind::Nand3,
        CellKind::Nand4,
        CellKind::Nor2,
        CellKind::Nor3,
        CellKind::Nor4,
        CellKind::Xor2,
        CellKind::Xor3,
        CellKind::Xnor2,
        CellKind::Xnor3,
        CellKind::Mux2,
    ];

    /// The exact (upper-case) spelling used in the file.
    pub fn name(self) -> &'static str {
        match self {
            CellKind::Buf => "BUF",
            CellKind::Not => "NOT",
            CellKind::And2 => "AND2",
            CellKind::And3 => "AND3",
            CellKind::And4 => "AND4",
            CellKind::Or2 => "OR2",
            CellKind::Or3 => "OR3",
            CellKind::Or4 => "OR4",
            CellKind::Nand2 => "NAND2",
            CellKind::Nand3 => "NAND3",
            CellKind::Nand4 => "NAND4",
            CellKind::Nor2 => "NOR2",
            CellKind::Nor3 => "NOR3",
            CellKind::Nor4 => "NOR4",
            CellKind::Xor2 => "XOR2",
            CellKind::Xor3 => "XOR3",
            CellKind::Xnor2 => "XNOR2",
            CellKind::Xnor3 => "XNOR3",
            CellKind::Mux2 => "MUX2",
        }
    }

    /// Parse the exact spelling. Anything else (lower case, a typo, a
    /// `CONST_0`, a `DLATCH`) is `None`.
    pub fn from_name(token: &[u8]) -> Option<CellKind> {
        CellKind::ALL
            .iter()
            .copied()
            .find(|k| k.name().as_bytes() == token)
    }

    /// The number of input ids on the `c` line. The kind fixes it; the file
    /// has no optional tokens.
    pub fn arity(self) -> usize {
        match self {
            CellKind::Buf | CellKind::Not => 1,
            CellKind::And2
            | CellKind::Or2
            | CellKind::Nand2
            | CellKind::Nor2
            | CellKind::Xor2
            | CellKind::Xnor2 => 2,
            CellKind::And3
            | CellKind::Or3
            | CellKind::Nand3
            | CellKind::Nor3
            | CellKind::Xor3
            | CellKind::Xnor3
            | CellKind::Mux2 => 3,
            CellKind::And4 | CellKind::Or4 | CellKind::Nand4 | CellKind::Nor4 => 4,
        }
    }

    /// The kind's function (spec 1.1). `MUX2` pins are `A B S` and
    /// `Y = S ? B : A`.
    ///
    /// Total: it returns `None` when `ins.len() != self.arity()` instead of
    /// indexing out of range. A public function that panics on a caller's
    /// slice length is a denial of service waiting for a consumer that
    /// forgot to check; `None` forces the caller to decide what a wrong
    /// arity means (the validated reader and `Machine` can never produce
    /// one).
    pub fn eval(self, ins: &[bool]) -> Option<bool> {
        if ins.len() != self.arity() {
            return None;
        }
        let and = || ins.iter().all(|&b| b);
        let or = || ins.iter().any(|&b| b);
        let xor = || ins.iter().fold(false, |a, &b| a ^ b);
        Some(match self {
            CellKind::Buf => ins[0],
            CellKind::Not => !ins[0],
            CellKind::And2 | CellKind::And3 | CellKind::And4 => and(),
            CellKind::Or2 | CellKind::Or3 | CellKind::Or4 => or(),
            CellKind::Nand2 | CellKind::Nand3 | CellKind::Nand4 => !and(),
            CellKind::Nor2 | CellKind::Nor3 | CellKind::Nor4 => !or(),
            CellKind::Xor2 | CellKind::Xor3 => xor(),
            CellKind::Xnor2 | CellKind::Xnor3 => !xor(),
            CellKind::Mux2 => {
                if ins[2] {
                    ins[1]
                } else {
                    ins[0]
                }
            }
        })
    }
}

/// Flip-flop kinds (spec 1.2). Pins, in file order: `D CLK [R] [S]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FlopKind {
    /// `D CLK`
    Dff,
    /// `D CLK R` (asynchronous reset)
    DffR,
    /// `D CLK S` (asynchronous set)
    DffS,
    /// `D CLK R S` (reset beats set)
    DffRs,
}

impl FlopKind {
    /// Every kind.
    pub const ALL: [FlopKind; 4] = [
        FlopKind::Dff,
        FlopKind::DffR,
        FlopKind::DffS,
        FlopKind::DffRs,
    ];

    /// The exact spelling used in the file.
    pub fn name(self) -> &'static str {
        match self {
            FlopKind::Dff => "DFF",
            FlopKind::DffR => "DFF_R",
            FlopKind::DffS => "DFF_S",
            FlopKind::DffRs => "DFF_RS",
        }
    }

    /// Parse the exact spelling.
    pub fn from_name(token: &[u8]) -> Option<FlopKind> {
        FlopKind::ALL
            .iter()
            .copied()
            .find(|k| k.name().as_bytes() == token)
    }

    /// Does the kind carry an `R` pin?
    pub fn has_r(self) -> bool {
        matches!(self, FlopKind::DffR | FlopKind::DffRs)
    }

    /// Does the kind carry an `S` pin?
    pub fn has_s(self) -> bool {
        matches!(self, FlopKind::DffS | FlopKind::DffRs)
    }

    /// Number of ids on the `f` line: 2 + `has_r` + `has_s`.
    pub fn arity(self) -> usize {
        2 + usize::from(self.has_r()) + usize::from(self.has_s())
    }
}

/// An input port: a name and a width of at least 1. Its bits take
/// consecutive ids, least significant bit first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputPort {
    pub name: String,
    pub width: u32,
}

/// An output port: a name and one id per bit, LSB first. The width is
/// `bits.len()`. An output may read any id except the clock id, including a
/// constant or an input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputPort {
    pub name: String,
    pub bits: Vec<u32>,
}

/// A flip-flop. `r` is `Some` exactly for `DFF_R` and `DFF_RS`; `s` exactly
/// for `DFF_S` and `DFF_RS`. `d` may be any id but the clock (it may point
/// *forward* to a cell; that is how state feeds back). `clk` is the clock id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Flop {
    pub kind: FlopKind,
    pub d: u32,
    pub clk: u32,
    pub r: Option<u32>,
    pub s: Option<u32>,
}

/// A combinational cell. `ins.len()` must equal `kind.arity()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub kind: CellKind,
    pub ins: Vec<u32>,
}

/// A symbol: bit `bit` of the signal called `name` is the flop or cell with
/// id `id`. Symbol names are a separate namespace from port names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Symbol {
    pub id: u32,
    pub name: String,
    pub bit: u32,
}

/// The value the reader produces and the writer consumes (spec 1.8).
///
/// Two values are equal when every field is equal, element by element
/// (`derive(PartialEq, Eq)` is exactly that). `IB`, `OB`, `F`, `C` and `N`
/// are derived from the list lengths. A value is *valid* when it passes
/// [`FlatNetlist::validate`].
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct FlatNetlist {
    /// Design name.
    pub top: String,
    /// Input ports, in id order.
    pub inputs: Vec<InputPort>,
    /// Output ports.
    pub outputs: Vec<OutputPort>,
    /// Flops; flop `k` drives id `Q0 + k`.
    pub flops: Vec<Flop>,
    /// Cells; cell `j` drives id `C0 + j`.
    pub cells: Vec<Cell>,
    /// Symbols, in strictly increasing id order.
    pub symbols: Vec<Symbol>,
}

impl FlatNetlist {
    /// `IB`: total input bits.
    pub fn input_bits(&self) -> u64 {
        self.inputs.iter().map(|p| u64::from(p.width)).sum()
    }

    /// `OB`: total output bits.
    pub fn output_bits(&self) -> u64 {
        self.outputs.iter().map(|p| p.bits.len() as u64).sum()
    }

    /// `Q0 = 2 + IB`, the id of the first flop output.
    pub fn first_flop_id(&self) -> u64 {
        2 + self.input_bits()
    }

    /// `C0 = Q0 + F`, the id of the first cell output.
    pub fn first_cell_id(&self) -> u64 {
        self.first_flop_id() + self.flops.len() as u64
    }

    /// `T = C0 + C`, the number of ids.
    pub fn id_count(&self) -> u64 {
        self.first_cell_id() + self.cells.len() as u64
    }

    /// The clock id (the `clk` of flop 0), or `None` when `F = 0`.
    pub fn clock_id(&self) -> Option<u32> {
        self.flops.first().map(|f| f.clk)
    }
}

/// The counts of a design and the arithmetic on them that both the reader
/// and the writer need: where each section starts and which line it is on.
///
/// All values are `u64` so that nothing here can overflow: every count is
/// first bounded by a limit (so below 2^23 at the ceilings), and the
/// fields are at most about 2^23 even for a hostile header that was only
/// partly checked.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Layout {
    pub pi: u64,
    pub po: u64,
    pub ib: u64,
    pub f: u64,
    pub c: u64,
}

impl Layout {
    pub fn q0(&self) -> u64 {
        2 + self.ib
    }
    pub fn c0(&self) -> u64 {
        self.q0() + self.f
    }
    pub fn t(&self) -> u64 {
        self.c0() + self.c
    }
    /// Line number (1-based) of input port `i`; line 1 is the header.
    pub fn line_input(&self, i: u64) -> usize {
        (2 + i) as usize
    }
    pub fn line_output(&self, j: u64) -> usize {
        (2 + self.pi + j) as usize
    }
    pub fn line_flop(&self, k: u64) -> usize {
        (2 + self.pi + self.po + k) as usize
    }
    pub fn line_cell(&self, j: u64) -> usize {
        (2 + self.pi + self.po + self.f + j) as usize
    }
    pub fn line_symbol(&self, s: u64) -> usize {
        (2 + self.pi + self.po + self.f + self.c + s) as usize
    }
}

/// Is `id` state-independent (spec 1.4)? The constants and every input
/// except the clock are; a flop output is not; a cell is when all its inputs
/// are, which the caller has recorded in `cell_indep` as cells were visited.
///
/// `id` must be below `c0 + cell_indep.len()`.
pub(crate) fn is_state_independent(
    id: u32,
    q0: u32,
    c0: u32,
    clock: Option<u32>,
    cell_indep: &[bool],
) -> bool {
    if id < q0 {
        Some(id) != clock
    } else if id < c0 {
        false
    } else {
        cell_indep[(id - c0) as usize]
    }
}

/// Is `name` a legal name (spec 2)? `[A-Za-z_][A-Za-z0-9_.$]*`, 1 to
/// `max_len` bytes. Returns the failing kind.
///
/// The length is tested first, so a 10 MB "name" costs one comparison, not a
/// scan. The scan itself is at most `max_len` (256) steps.
pub(crate) fn check_name(name: &[u8], max_len: u64) -> Result<(), ErrorKind> {
    if name.len() as u64 > max_len {
        return Err(ErrorKind::NameTooLong);
    }
    let first_ok = matches!(name.first(), Some(b) if b.is_ascii_alphabetic() || *b == b'_');
    let rest_ok = name
        .iter()
        .skip(1)
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'$'));
    if first_ok && rest_ok {
        Ok(())
    } else {
        Err(ErrorKind::BadName)
    }
}

/// The limits a reader (or the writer's validator) enforces (spec 3.1).
///
/// * [`Limits::default`] is the **reader policy**: about 10x the largest
///   planned chip. It is what you should use on untrusted bytes.
/// * [`Limits::CEILING`] is the **format**: a file above a hard ceiling is
///   not an HNLF v1 file, and `write` refuses such a value.
///
/// A caller may raise a limit up to its ceiling and no further:
/// [`Limits::validate`] (called by `read` and `write`) refuses anything
/// above. Raising a limit widens the attack surface, because every bound in
/// the README's audit tables scales with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Largest input, in bytes.
    pub max_bytes: u64,
    /// Largest number of ports, in each direction.
    pub max_ports: u64,
    /// Largest width of one port; also the exclusive bound on a symbol bit.
    pub max_port_width: u64,
    /// Largest `IB`, and largest `OB`.
    pub max_bits: u64,
    /// Largest `F`.
    pub max_flops: u64,
    /// Largest `C`.
    pub max_cells: u64,
    /// Largest `N`.
    pub max_symbols: u64,
    /// Longest name, in bytes.
    pub max_name_len: u64,
}

impl Limits {
    /// The hard ceilings: part of the format.
    pub const CEILING: Limits = Limits {
        max_bytes: 64 << 20,
        max_ports: 65_536,
        max_port_width: 65_536,
        max_bits: 1 << 20,
        max_flops: 1 << 20,
        max_cells: 4 << 20,
        max_symbols: (1 << 20) + (4 << 20),
        max_name_len: 256,
    };

    /// Build a `Limits`, refusing any field above its ceiling.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        max_bytes: u64,
        max_ports: u64,
        max_port_width: u64,
        max_bits: u64,
        max_flops: u64,
        max_cells: u64,
        max_symbols: u64,
        max_name_len: u64,
    ) -> Result<Limits, HnlfError> {
        let l = Limits {
            max_bytes,
            max_ports,
            max_port_width,
            max_bits,
            max_flops,
            max_cells,
            max_symbols,
            max_name_len,
        };
        l.validate()?;
        Ok(l)
    }

    /// Refuse a `Limits` with any field above its hard ceiling. The error's
    /// token names the field.
    pub fn validate(&self) -> Result<(), HnlfError> {
        let c = Limits::CEILING;
        let fields: [(&str, u64, u64); 8] = [
            ("max_bytes", self.max_bytes, c.max_bytes),
            ("max_ports", self.max_ports, c.max_ports),
            ("max_port_width", self.max_port_width, c.max_port_width),
            ("max_bits", self.max_bits, c.max_bits),
            ("max_flops", self.max_flops, c.max_flops),
            ("max_cells", self.max_cells, c.max_cells),
            ("max_symbols", self.max_symbols, c.max_symbols),
            ("max_name_len", self.max_name_len, c.max_name_len),
        ];
        for (name, value, ceiling) in fields {
            if value > ceiling {
                return Err(HnlfError::at(
                    ErrorKind::LimitAboveCeiling,
                    0,
                    0,
                    name.as_bytes(),
                ));
            }
        }
        Ok(())
    }
}

impl Default for Limits {
    /// The default column of spec 3.1.
    fn default() -> Self {
        Limits {
            max_bytes: 4 << 20,
            max_ports: 1_024,
            max_port_width: 4_096,
            max_bits: 65_536,
            max_flops: 100_000,
            max_cells: 100_000,
            max_symbols: 200_000,
            max_name_len: 256,
        }
    }
}
