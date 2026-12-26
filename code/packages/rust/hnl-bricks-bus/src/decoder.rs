//! `port-decoder` and `mmio-decoder`: which device does this address belong to? (ING05 4.1, B5)
//!
//! A processor puts an address on the bus.  Several devices listen (a ROM, a RAM, a UART, a timer)
//! and exactly one of them, or none, must answer.  The decoder is the doorman: it reads the
//! address and raises one "you" line.
//!
//! ```text
//!   table            base    size    select        addr ──►┌─────────┐──► sel[0]  (ROM)
//!     ROM           0x0000  0x8000     0                   │ decoder │──► sel[1]  (RAM)
//!     RAM           0x8000  0x2000     1             en ──►│         │──► sel[2]  (UART)
//!     UART          0xF000  0x0008     2                   └─────────┘──► hit    (any sel)
//! ```
//!
//! ## Why the ranges must be aligned powers of two
//!
//! A range of `size = 2^k` starting at a multiple of `size` is exactly the set of addresses whose
//! upper bits equal the upper bits of `base`: the low `k` bits are free, the rest are fixed.
//!
//! ```text
//!   addr_w = 8, base = 0x40, size = 16  ->  0100 xxxx        match: addr[7:4] == 0100
//!                                           fixed free
//! ```
//!
//! So a match is one AND gate over the fixed bits and `en`, with no comparator and no subtraction.
//! A range that is misaligned or of another size would need both, and it is refused here instead.
//!
//! ## `sel[i]` and the `select` field
//!
//! `sel[i]` belongs to the record whose `select` is `i`, **not** to the i-th record as typed: the
//! order of a table has no meaning (the digest sorts by `base`), so the output lines are numbered
//! by the field.  The `select` values of a table of `n` records must be exactly `0 .. n-1`, one
//! record per line.
//!
//! ## The two bricks
//!
//! Both are the same circuit.  `port-decoder` is the small case: every record is **one port**
//! (`size = 1`) in a port space of at most `2^8` addresses, the shape of an 8-bit `IN`/`OUT`.
//! `mmio-decoder` allows any aligned power-of-two range in up to `2^16` addresses.
//!
//! ## The table digest is in the module name
//!
//! `NetlistBuilder` shares a module by name, so two tables must never get one name.  The name
//! carries the first 12 hex digits of the table's SHA-256 (ING05 2.3), in the encoding
//! `brick-kit` uses for the `table=` parameter: records sorted by `base`, each as `base`, `size`,
//! `select` in little-endian `u64`, after the words `brick-blob 1\ntable\n`.  Builder crates may
//! not depend on `brick-kit`, so it is computed here, and a test in `brick-proofs` requires the two
//! to agree.
//!
//! Ports.  Inputs, in order: `addr[addr_w]`, `en`.  Outputs: `sel[n]`, `hit`.

use coding_adventures_sha256::sha256_hex;
use hnl_builder::{BuildError, Bus, NetlistBuilder, Sig};
use std::fmt;

/// The widest address of an `mmio-decoder`.
pub const MMIO_MAX_ADDR_W: usize = 16;
/// The widest address of a `port-decoder`.
pub const PORT_MAX_ADDR_W: usize = 8;
/// The most records of one table (one `sel` line each).
pub const DECODER_MAX_ENTRIES: usize = 256;

/// Which of the two bricks a configuration is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecoderKind {
    /// One port per record, `addr_w <= 8`.
    Port,
    /// Aligned power-of-two ranges, `addr_w <= 16`.
    Mmio,
}

impl DecoderKind {
    /// The word that starts the module name.
    pub fn word(self) -> &'static str {
        match self {
            DecoderKind::Port => "port_decoder",
            DecoderKind::Mmio => "mmio_decoder",
        }
    }

    /// The widest address this brick accepts.
    pub fn max_addr_w(self) -> usize {
        match self {
            DecoderKind::Port => PORT_MAX_ADDR_W,
            DecoderKind::Mmio => MMIO_MAX_ADDR_W,
        }
    }
}

/// One record: the addresses `base .. base + size` raise `sel[select]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecodeEntry {
    /// The first address; a multiple of `size`.
    pub base: u64,
    /// How many addresses; a power of two.
    pub size: u64,
    /// The number of the output line.
    pub select: u64,
}

/// The parameters of one decoder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecoderCfg {
    /// Port or MMIO.
    pub kind: DecoderKind,
    /// Address bits, 1 to [`DecoderKind::max_addr_w`].
    pub addr_w: usize,
    /// The records, in any order.
    pub table: Vec<DecodeEntry>,
}

/// Why a configuration is refused.  The numbers are indices into the table **as given**.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DecoderError {
    /// `addr_w` is 0 or wider than the brick allows.
    AddrWidth {
        /// The widest allowed.
        max: usize,
    },
    /// No record: there would be no `sel` line.
    Empty,
    /// More than [`DECODER_MAX_ENTRIES`] records.
    TooManyEntries,
    /// `size` is zero or not a power of two.
    SizeNotPowerOfTwo(usize),
    /// `base` is not a multiple of `size`.
    Misaligned(usize),
    /// The range does not fit in the `2^addr_w` addresses.
    OutOfRange(usize),
    /// A `port-decoder` record is not exactly one port.
    PortSize(usize),
    /// Two records cover a common address.
    Overlap(usize, usize),
    /// `select` is not below the number of records.
    SelectOutOfRange(usize),
    /// Two records name one `sel` line.
    DuplicateSelect(usize, usize),
}

impl fmt::Display for DecoderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use DecoderError::*;
        match self {
            AddrWidth { max } => write!(f, "addr_w must be 1 to {max}"),
            Empty => write!(f, "the table is empty"),
            TooManyEntries => write!(f, "the table has more than {DECODER_MAX_ENTRIES} records"),
            SizeNotPowerOfTwo(i) => write!(f, "record {i}: the size is not a power of two"),
            Misaligned(i) => write!(f, "record {i}: the base is not a multiple of the size"),
            OutOfRange(i) => write!(f, "record {i}: the range leaves the address space"),
            PortSize(i) => write!(f, "record {i}: a port is one address (size 1)"),
            Overlap(a, b) => write!(f, "records {a} and {b} overlap"),
            SelectOutOfRange(i) => {
                write!(f, "record {i}: select must be below the number of records")
            }
            DuplicateSelect(a, b) => write!(f, "records {a} and {b} have one select line"),
        }
    }
}

impl std::error::Error for DecoderError {}

impl DecoderCfg {
    /// Whether the table is good, or the first reason it is not.  Total: no input panics, and the
    /// work is bounded before anything is sorted.
    pub fn check(&self) -> Result<(), DecoderError> {
        let max = self.kind.max_addr_w();
        if !(1..=max).contains(&self.addr_w) {
            return Err(DecoderError::AddrWidth { max });
        }
        if self.table.is_empty() {
            return Err(DecoderError::Empty);
        }
        if self.table.len() > DECODER_MAX_ENTRIES {
            return Err(DecoderError::TooManyEntries);
        }
        let space = 1u64 << self.addr_w;
        for (i, e) in self.table.iter().enumerate() {
            if !e.size.is_power_of_two() {
                return Err(DecoderError::SizeNotPowerOfTwo(i));
            }
            if e.base % e.size != 0 {
                return Err(DecoderError::Misaligned(i));
            }
            if e.base.checked_add(e.size).is_none_or(|end| end > space) {
                return Err(DecoderError::OutOfRange(i));
            }
            if self.kind == DecoderKind::Port && e.size != 1 {
                return Err(DecoderError::PortSize(i));
            }
            if e.select >= self.table.len() as u64 {
                return Err(DecoderError::SelectOutOfRange(i));
            }
        }
        // Aligned power-of-two ranges either nest or are disjoint, so after sorting by base it is
        // enough to compare each range's end with the next one's start.
        let order = self.by_base();
        for pair in order.windows(2) {
            let (lo, hi) = (&self.table[pair[0]], &self.table[pair[1]]);
            if lo.base + lo.size > hi.base {
                return Err(DecoderError::Overlap(pair[0], pair[1]));
            }
        }
        let mut owner: Vec<Option<usize>> = vec![None; self.table.len()];
        for (i, e) in self.table.iter().enumerate() {
            let slot = &mut owner[e.select as usize];
            if let Some(first) = *slot {
                return Err(DecoderError::DuplicateSelect(first, i));
            }
            *slot = Some(i);
        }
        Ok(())
    }

    /// The record indices, by `base` (ties by size, then by position).
    fn by_base(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.table.len()).collect();
        order.sort_by_key(|&i| (self.table[i].base, self.table[i].size, i));
        order
    }

    /// The 64 hex digits of the table digest (the `table=sha256:...` parameter).
    pub fn table_digest(&self) -> Result<String, DecoderError> {
        self.check()?;
        let mut pre = b"brick-blob 1\ntable\n".to_vec();
        for i in self.by_base() {
            let e = &self.table[i];
            for v in [e.base, e.size, e.select] {
                pre.extend_from_slice(&v.to_le_bytes());
            }
        }
        Ok(sha256_hex(&pre))
    }

    /// The module name, `<kind>_a<addr_w>_n<records>_<12 hex>`.
    pub fn module_name(&self) -> Result<String, DecoderError> {
        let digest = self.table_digest()?;
        Ok(format!(
            "{}_a{}_n{}_{}",
            self.kind.word(),
            self.addr_w,
            self.table.len(),
            &digest[..12]
        ))
    }
}

/// The outputs of a decoder.
#[derive(Clone, Debug)]
pub struct DecoderOut {
    /// One line per record, `sel[select]`.
    pub sel: Bus,
    /// The OR of `sel`.
    pub hit: Sig,
}

/// Record a refusal on the builder.
fn refuse(b: &mut NetlistBuilder, why: impl fmt::Display) {
    b.fail(BuildError::BadParameter(format!("addr_decoder: {why}")));
}

/// Build the decoder inline.  `None`, with the reason recorded on `b`, if the table is refused or
/// `addr` is not `addr_w` bits.
pub fn addr_decoder(
    b: &mut NetlistBuilder,
    cfg: &DecoderCfg,
    addr: &Bus,
    en: Sig,
) -> Option<DecoderOut> {
    if let Err(why) = cfg.check() {
        refuse(b, why);
        return None;
    }
    if addr.len() != cfg.addr_w {
        refuse(
            b,
            format!("addr is {} bits, not {}", addr.len(), cfg.addr_w),
        );
        return None;
    }
    // Records in output-line order.
    let mut order: Vec<&DecodeEntry> = cfg.table.iter().collect();
    order.sort_by_key(|e| e.select);
    // Each address bit is inverted at most once, when a record first wants a 0 there.
    let mut inverted: Vec<Option<Sig>> = vec![None; cfg.addr_w];
    let mut sel: Bus = Vec::with_capacity(order.len());
    for e in order {
        if !b.is_ok() {
            return None;
        }
        // The low log2(size) bits are free; the rest must equal the bits of `base`.
        let free = e.size.trailing_zeros() as usize;
        let mut terms = vec![en];
        for k in free..cfg.addr_w {
            let want_one = (e.base >> k) & 1 == 1;
            let term = if want_one {
                addr[k]
            } else {
                *inverted[k].get_or_insert_with(|| b.not(addr[k]))
            };
            terms.push(term);
        }
        sel.push(b.and_n(&terms));
    }
    let hit = b.or_n(&sel);
    Some(DecoderOut { sel, hit })
}

/// Defines the module for `cfg` (once) and returns its name.  A refused `cfg` records a failure on
/// `b` and returns an empty name.
pub fn addr_decoder_module(b: &mut NetlistBuilder, cfg: &DecoderCfg) -> String {
    let name = match cfg.module_name() {
        Ok(n) => n,
        Err(why) => {
            refuse(b, why);
            return String::new();
        }
    };
    b.define_once(&name, |b| {
        let cfg = cfg.clone();
        b.define_module(&name, move |m| {
            let addr = m.input("addr", cfg.addr_w);
            let en = m.input_bit("en");
            if let Some(out) = addr_decoder(m, &cfg, &addr, en) {
                m.output_bus("sel", &out.sel);
                m.output_sig("hit", out.hit);
            }
        });
    });
    name
}

/// Instance form of [`addr_decoder`].
pub fn addr_decoder_inst(
    b: &mut NetlistBuilder,
    inst: &str,
    cfg: &DecoderCfg,
    addr: &Bus,
    en: Sig,
) -> Option<DecoderOut> {
    let m = addr_decoder_module(b, cfg);
    if !b.is_ok() {
        return None;
    }
    let en = vec![en];
    let o = b.instance(inst, &m, &[("addr", addr), ("en", &en)]);
    let sel = b.out_bus(&o, "sel");
    let hit = b.out_sig(&o, "hit");
    b.is_ok().then_some(DecoderOut { sel, hit })
}
