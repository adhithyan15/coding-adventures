//! `rom-image`: a ROM built from our own gates, its contents a parameter (ING05 4.1, slice B2).
//!
//! A ROM is a function written down as a table: give it an address, it answers with the word that
//! was stored there.  When the table is small we do not need a memory macro at all: the table *is*
//! a piece of combinational logic.  This brick turns a list of words into that logic.
//!
//! ```text
//!   addr[a] ──► ┌──────────────┐ ──► data[d]           read = async
//!               │  case table  │
//!
//!   addr[a] ──► [read-reg] ──► ┌──────────────┐ ──► data[d]     read = sync1
//!   en, clk, rst ──┘           │  case table  │
//! ```
//!
//! An address past the end of the image reads **0**, so trailing zero words need not be written.
//!
//! ## From a table to multiplexers
//!
//! Take one output bit.  Its column of the table is a string of `2^a` ones and zeros.  Split on
//! the address bits from bit 0 upward, halving the column each time: a pair of equal halves needs
//! no logic (the bit does not matter), a pair `(0, 1)` is the address bit itself, `(1, 0)` is its
//! inverse, and anything else is one `MUX2`.  Identical pairs are built once and shared, between
//! bits too.  This is a shared decision diagram:
//!
//! ```text
//!   column (a = 2):  addr   00 01 10 11          level 0 (addr[0]):  (0,1)=addr0   (1,1)=1
//!                    bit     0  1  1  1          level 1 (addr[1]):  MUX(addr0, 1, addr1)
//! ```
//!
//! It is built **bottom up with a loop**, never by recursion, in time linear in `data_w * 2^a`.
//! A table that needs more than [`ROM_MAX_NODES`] distinct nodes is refused with a typed error:
//! a ROM that large belongs behind the `rom-cut`, not in gates.
//!
//! ## The image digest is in the module name
//!
//! `NetlistBuilder` shares a module by *name*, so two different images must never get one name.
//! The name carries the first 12 hex digits of the image's SHA-256 (ING05 2.3):
//! `rom_image_a8_d8_async_<12 hex>`.  The encoding is the one `brick-kit` uses for the `image=`
//! parameter; builder crates may not depend on `brick-kit`, so it is computed here and a test in
//! `brick-proofs` requires the two to agree.
//!
//! Ports.  `async`: input `addr[a]`, output `data[d]`.  `sync1`: inputs, in order, `clk`, `rst`,
//! `en`, `addr[a]`; output `data[d]`.  In `sync1` the **address** is registered, so `data` is the
//! word at the address captured by the last enabled edge, and after reset it is the word at 0.

use crate::read_reg;
use coding_adventures_sha256::sha256_hex;
use hnl_builder::{BuildError, Bus, NetlistBuilder, Sig};
use std::collections::HashMap;

/// The widest address (64 Ki words).
pub const ROM_MAX_ADDR_W: usize = 16;
/// The widest word.
pub const ROM_MAX_DATA_W: usize = 16;
/// The most distinct decision-diagram nodes (each one cell) a table may need.
pub const ROM_MAX_NODES: usize = 32_768;

/// How the ROM is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RomRead {
    /// Combinational: `data = image[addr]`.
    Async,
    /// The address is registered first: `data = image[address of the last enabled edge]`.
    Sync1,
}

impl RomRead {
    /// The word used in params and module names.
    pub fn word(self) -> &'static str {
        match self {
            RomRead::Async => "async",
            RomRead::Sync1 => "sync1",
        }
    }
}

/// The parameters of one `rom-image`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RomImageCfg {
    /// Address bits, 1 to [`ROM_MAX_ADDR_W`].
    pub addr_w: usize,
    /// Word bits, 1 to [`ROM_MAX_DATA_W`].
    pub data_w: usize,
    /// The words in address order; at most `2^addr_w`, each below `2^data_w`.
    pub image: Vec<u64>,
    /// Combinational or registered address.
    pub read: RomRead,
}

/// The control signals of a `sync1` read.
#[derive(Clone, Copy, Debug)]
pub struct RomClock {
    /// Capture the address at the next edge.
    pub en: Sig,
    /// The clock.
    pub clk: Sig,
    /// Asynchronous reset of the address register.
    pub rst: Sig,
}

impl RomImageCfg {
    /// Whether every parameter is in range, or why not.  Total: no input panics.
    pub fn check(&self) -> Result<(), String> {
        if !(1..=ROM_MAX_ADDR_W).contains(&self.addr_w) {
            return Err(format!("addr_w must be 1 to {ROM_MAX_ADDR_W}"));
        }
        if !(1..=ROM_MAX_DATA_W).contains(&self.data_w) {
            return Err(format!("data_w must be 1 to {ROM_MAX_DATA_W}"));
        }
        if self.image.len() > (1usize << self.addr_w) {
            return Err(format!(
                "the image has more than 2^{} words; nothing is silently dropped",
                self.addr_w
            ));
        }
        if self.image.iter().any(|&w| (w >> self.data_w) != 0) {
            return Err(format!("a word does not fit {} bits", self.data_w));
        }
        Ok(())
    }

    /// The 64 hex digits of the image's digest (the `image=sha256:...` parameter), or why the
    /// parameters are refused.
    ///
    /// The bytes are `brick-blob 1\nimage <bytes per word>\n` then each word little-endian in
    /// `ceil(data_w / 8)` bytes, with the trailing zero words trimmed.
    pub fn image_digest(&self) -> Result<String, String> {
        self.check()?;
        let per = self.data_w.div_ceil(8);
        let kept = self.image.len() - self.image.iter().rev().take_while(|&&w| w == 0).count();
        let mut pre = format!("brick-blob 1\nimage {per}\n").into_bytes();
        for w in &self.image[..kept] {
            pre.extend_from_slice(&w.to_le_bytes()[..per]);
        }
        Ok(sha256_hex(&pre))
    }

    /// The module name, `rom_image_a<a>_d<d>_<read>_<12 hex>`, or why the parameters are
    /// refused.
    pub fn module_name(&self) -> Result<String, String> {
        let digest = self.image_digest()?;
        Ok(format!(
            "rom_image_a{}_d{}_{}_{}",
            self.addr_w,
            self.data_w,
            self.read.word(),
            &digest[..12]
        ))
    }
}

/// One node of the decision diagram: "if `addr[level]` then `hi` else `lo`".  Ids 0 and 1 are the
/// constants, `2 + k` is the `k`-th node.
struct Node {
    level: usize,
    lo: u32,
    hi: u32,
}

/// The diagram of a whole table: the nodes, in an order where each uses only earlier ones, and
/// the root of every output bit.
struct Diagram {
    nodes: Vec<Node>,
    roots: Vec<u32>,
}

/// Build the diagram, or refuse a table that needs more than [`ROM_MAX_NODES`] nodes.  `cfg` has
/// passed [`RomImageCfg::check`].
fn diagram(cfg: &RomImageCfg) -> Result<Diagram, String> {
    let mut nodes: Vec<Node> = Vec::new();
    let mut memo: HashMap<(usize, u32, u32), u32> = HashMap::new();
    let mut roots = Vec::with_capacity(cfg.data_w);
    for bit in 0..cfg.data_w {
        // The column of this bit, padded with zeros to the whole address space.
        let mut row: Vec<u32> = (0..1usize << cfg.addr_w)
            .map(|a| cfg.image.get(a).map_or(0, |w| ((w >> bit) & 1) as u32))
            .collect();
        for level in 0..cfg.addr_w {
            let mut up = Vec::with_capacity(row.len() / 2);
            for pair in row.chunks(2) {
                let (lo, hi) = (pair[0], pair[1]);
                if lo == hi {
                    up.push(lo);
                    continue;
                }
                let next = u32::try_from(nodes.len() + 2).map_err(|_| "too many nodes")?;
                let id = *memo.entry((level, lo, hi)).or_insert(next);
                if id == next {
                    if nodes.len() == ROM_MAX_NODES {
                        return Err(format!(
                            "the table needs more than {ROM_MAX_NODES} cells; use rom-cut"
                        ));
                    }
                    nodes.push(Node { level, lo, hi });
                }
                up.push(id);
            }
            row = up;
        }
        roots.push(row[0]);
    }
    Ok(Diagram { nodes, roots })
}

/// The signal of a diagram id.
fn signal(b: &mut NetlistBuilder, built: &[Sig], id: u32) -> Sig {
    match id {
        0 => b.konst(false),
        1 => b.konst(true),
        n => built[n as usize - 2],
    }
}

/// The combinational table on `addr` (no register, whatever `cfg.read` says).  `None`, with the
/// reason recorded on `b`, if the parameters are refused or `addr` is not `addr_w` bits.
pub fn rom_table(b: &mut NetlistBuilder, cfg: &RomImageCfg, addr: &Bus) -> Option<Bus> {
    let planned = cfg.check().and_then(|()| {
        if addr.len() == cfg.addr_w {
            diagram(cfg)
        } else {
            Err(format!(
                "addr is {} bits, the ROM has {}",
                addr.len(),
                cfg.addr_w
            ))
        }
    });
    let plan = match planned {
        Ok(p) => p,
        Err(why) => {
            b.fail(BuildError::BadParameter(format!("rom_image: {why}")));
            return None;
        }
    };
    let mut built: Vec<Sig> = Vec::with_capacity(plan.nodes.len());
    for n in &plan.nodes {
        if !b.is_ok() {
            return None;
        }
        let select = addr[n.level];
        let s = match (n.lo, n.hi) {
            (0, 1) => select,
            (1, 0) => b.not(select),
            (lo, hi) => {
                let lo = signal(b, &built, lo);
                let hi = signal(b, &built, hi);
                b.mux(lo, hi, select)
            }
        };
        built.push(s);
    }
    Some(plan.roots.iter().map(|&r| signal(b, &built, r)).collect())
}

/// Build `rom-image` inline.  `clock` is required exactly when `cfg.read` is
/// [`RomRead::Sync1`].
pub fn rom_image(
    b: &mut NetlistBuilder,
    cfg: &RomImageCfg,
    addr: &Bus,
    clock: Option<RomClock>,
) -> Option<Bus> {
    match (cfg.read, clock) {
        (RomRead::Async, None) => rom_table(b, cfg, addr),
        (RomRead::Sync1, Some(c)) => {
            let held = read_reg(b, addr, c.en, c.clk, c.rst)?;
            rom_table(b, cfg, &held)
        }
        _ => {
            b.fail(BuildError::BadParameter(
                "rom_image: a clock is given exactly for read = sync1".to_string(),
            ));
            None
        }
    }
}

/// Defines the module for `cfg` (once) and returns its name.  A refused `cfg` records a failure
/// on `b` and returns an empty name.
pub fn rom_image_module(b: &mut NetlistBuilder, cfg: &RomImageCfg) -> String {
    let name = match cfg.module_name() {
        Ok(n) => n,
        Err(why) => {
            b.fail(BuildError::BadParameter(format!("rom_image: {why}")));
            return String::new();
        }
    };
    b.define_once(&name, |b| {
        let cfg = cfg.clone();
        b.define_module(&name, move |m| {
            let clock = (cfg.read == RomRead::Sync1).then(|| {
                let clk = m.input_bit("clk");
                let rst = m.input_bit("rst");
                let en = m.input_bit("en");
                RomClock { en, clk, rst }
            });
            let addr = m.input("addr", cfg.addr_w);
            if let Some(data) = rom_image(m, &cfg, &addr, clock) {
                m.output_bus("data", &data);
            }
        });
    });
    name
}

/// Instance form of [`rom_image`].
pub fn rom_image_inst(
    b: &mut NetlistBuilder,
    inst: &str,
    cfg: &RomImageCfg,
    addr: &Bus,
    clock: Option<RomClock>,
) -> Option<Bus> {
    let m = rom_image_module(b, cfg);
    if !b.is_ok() {
        return None;
    }
    if (cfg.read == RomRead::Sync1) != clock.is_some() {
        b.fail(BuildError::BadParameter(
            "rom_image: a clock is given exactly for read = sync1".to_string(),
        ));
        return None;
    }
    let o = match clock {
        Some(c) => {
            let (clk, rst, en) = (vec![c.clk], vec![c.rst], vec![c.en]);
            b.instance(
                inst,
                &m,
                &[("clk", &clk), ("rst", &rst), ("en", &en), ("addr", addr)],
            )
        }
        None => b.instance(inst, &m, &[("addr", addr)]),
    };
    Some(b.out_bus(&o, "data"))
}
