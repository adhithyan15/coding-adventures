//! `cbus4` monitor: a referee that watches the bus and remembers every foul.
//!
//! `cbus4` (ING04 section 5.2) is the small bus between the Ingot-4X core (the **master**) and
//! its memory and port bricks (the **slaves**).  The core says what it wants in one clock and a
//! slave answers in the *same* clock on `rdata`.  A monitor does not take part.  It looks at the
//! wires and raises a flag when the protocol is broken, the way a referee watches a game.
//!
//! ## The six rules
//!
//! `read` means "this clock is one in which a slave is allowed to answer":
//!
//! ```text
//!   read = exec AND NOT src_strobe AND
//!          ( (cm_ram != 0 AND opa in {8,9,B,C,D,E,F})     SBM RDM ADM RD0..RD3
//!          OR (cm_rom AND opa = A) )                       RDR
//! ```
//!
//! Rules are numbered by their bit in `bad` and `seen`, from 0.
//!
//! | bit | name | broken when (and `rst` is 0) | from ING04 section 5.2 |
//! |---:|---|---|---|
//! | 0 | `idle-rdata` | `rdata != 0` and not `read` | an unselected slave drives 0; nothing is read during `SRC` or without `exec` |
//! | 1 | `src-rom` | `src_strobe` and `cm_rom` | what holds during `SRC` |
//! | 2 | `src-no-ram` | `src_strobe` and `cm_ram = 0` | what holds during `SRC` |
//! | 3 | `no-exec` | any of `src_strobe`, `cm_rom`, `cm_ram` while `exec = 0` | `exec` qualifies the command lines |
//! | 4 | `both-lines` | `cm_rom` and `cm_ram != 0` | one instruction class at a time (the signal table) |
//! | 5 | `opa-class` | not `src_strobe`, and `cm_rom` with `opa` not `2`/`A`, or `cm_ram != 0` with `opa` `2`/`3`/`A` | the signal table |
//!
//! Bits 4 and 5 are read off the signal table ("`cm_rom`: a ROM-port instruction (`WRR`,
//! `RDR`)"); `cm_ram` may be **multi-hot** (the `published` profile), which is legal.
//!
//! What the monitor **cannot** see: a slave's state.  A slave that writes during `SRC` but
//! drives nothing is only caught when a later read returns the wrong value, which needs a
//! reference (the simulator replay in this crate's tests), not a monitor.
//!
//! ## Outputs
//!
//! `bad[6]` is the fouls of **this clock**, combinational.  `seen[6]` is a sticky register: a
//! foul stays set from the next clock until `rst`.  A proof property says `seen = 0`.
//!
//! ```text
//!   clk ─┐
//!   rst ─┼─► flops seen[i] <- seen[i] OR bad[i]        bad[i] = NOT rst AND rule i
//!   bus ─┘
//! ```
//!
//! Ports.  Inputs, in order: `clk`, `rst`, `src_strobe`, `src[2*data_w]`, `cm_rom`,
//! `cm_ram[banks]`, `opa[4]`, `wdata[data_w]`, `rdata[data_w]`, `exec`.  Outputs: `bad[6]`,
//! `seen[6]`.  `src` and `wdata` are observed but no rule reads them (ING04 section 5.2: data
//! that nothing qualifies is don't-care).

use hnl_builder::{BuildError, NetlistBuilder, Sig};

/// The number of rules.
pub const CBUS4_RULES: usize = 6;

/// The names of the rules, bit 0 first.
pub const CBUS4_RULE_NAMES: [&str; CBUS4_RULES] = [
    "idle-rdata",
    "src-rom",
    "src-no-ram",
    "no-exec",
    "both-lines",
    "opa-class",
];

/// The most command lines (`cm_ram` is 4 bits on `cbus4`).
pub const CBUS4_MAX_BANKS: usize = 4;

/// The widest data path (`wdata`, `rdata` are 4 bits; `src` is twice that).
pub const CBUS4_MAX_DATA_W: usize = 4;

/// The size of one monitor.  The real bus is `banks = 4, data_w = 4`; smaller ones exist so
/// that the monitor can be checked over every state and input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cbus4Cfg {
    /// Width of `cm_ram`, 1 to [`CBUS4_MAX_BANKS`].
    pub banks: usize,
    /// Width of `wdata` and `rdata`, 1 to [`CBUS4_MAX_DATA_W`]; `src` is twice it.
    pub data_w: usize,
}

impl Cbus4Cfg {
    /// The bus of ING04 section 5.2.
    pub const REAL: Cbus4Cfg = Cbus4Cfg {
        banks: CBUS4_MAX_BANKS,
        data_w: CBUS4_MAX_DATA_W,
    };

    /// Whether both widths are in range.
    pub fn is_valid(&self) -> bool {
        (1..=CBUS4_MAX_BANKS).contains(&self.banks) && (1..=CBUS4_MAX_DATA_W).contains(&self.data_w)
    }
}

/// The signals of one clock, as the monitor reads them.
#[derive(Clone, Copy, Debug)]
pub struct Cbus4Sigs<'a> {
    /// The clock.
    pub clk: Sig,
    /// Reset of the monitor (not of the bus).
    pub rst: Sig,
    /// One-clock pulse that latches `src`.
    pub src_strobe: Sig,
    /// A ROM-port instruction.
    pub cm_rom: Sig,
    /// The RAM command lines.
    pub cm_ram: &'a [Sig],
    /// Low nibble of the I/O instruction.
    pub opa: &'a [Sig],
    /// The read data, the OR of the slaves.
    pub rdata: &'a [Sig],
    /// An instruction executes this clock.
    pub exec: Sig,
}

/// The two outputs of one monitor.
#[derive(Clone, Debug)]
pub struct Cbus4Out {
    /// The fouls of this clock.
    pub bad: Vec<Sig>,
    /// The sticky flags.
    pub seen: Vec<Sig>,
}

/// Record a typed error on `b` when `cfg` is out of range.  Returns whether the builder may go on.
fn check(b: &mut NetlistBuilder, cfg: &Cbus4Cfg) -> bool {
    if cfg.is_valid() {
        true
    } else {
        b.fail(BuildError::BadParameter(format!(
            "cbus4_monitor: banks 1 to {CBUS4_MAX_BANKS}, data_w 1 to {CBUS4_MAX_DATA_W}"
        )));
        false
    }
}

/// Build the monitor inline into `b`.  `None` if `cfg` or the widths of the signals are wrong.
pub fn cbus4_monitor(
    b: &mut NetlistBuilder,
    cfg: &Cbus4Cfg,
    s: &Cbus4Sigs<'_>,
) -> Option<Cbus4Out> {
    if !check(b, cfg)
        || !b.check_eq("cbus4_monitor cm_ram", cfg.banks, s.cm_ram.len())
        || !b.check_eq("cbus4_monitor opa", 4, s.opa.len())
        || !b.check_eq("cbus4_monitor rdata", cfg.data_w, s.rdata.len())
    {
        return None;
    }
    let any_ram = b.or_n(s.cm_ram);
    let any_rdata = b.or_n(s.rdata);
    let (o0, o1, o2, o3) = (s.opa[0], s.opa[1], s.opa[2], s.opa[3]);
    let (n0, n2, n3) = (b.not(o0), b.not(o2), b.not(o3));
    // opa = 2 (WRR) is 0010, opa = 3 (WPM) is 0011, opa = A (RDR) is 1010.
    let high_zero = b.and(n3, n2);
    let is_2_or_3 = b.and(high_zero, o1);
    let is_2 = b.and(is_2_or_3, n0);
    let a_high = b.and(o3, n2);
    let a_low = b.and(o1, n0);
    let is_a = b.and(a_high, a_low);
    let not_a = b.not(is_a);
    let ram_read_opa = b.and(o3, not_a);
    let ram_read = b.and(any_ram, ram_read_opa);
    let rom_read = b.and(s.cm_rom, is_a);
    let a_read = b.or(ram_read, rom_read);
    let not_src = b.not(s.src_strobe);
    let exec_quiet = b.and(s.exec, not_src);
    let read = b.and(exec_quiet, a_read);

    let not_read = b.not(read);
    let idle_rdata = b.and(any_rdata, not_read);
    let src_rom = b.and(s.src_strobe, s.cm_rom);
    let no_ram = b.not(any_ram);
    let src_no_ram = b.and(s.src_strobe, no_ram);
    let strobes = b.or_n(&[s.src_strobe, s.cm_rom, any_ram]);
    let not_exec = b.not(s.exec);
    let no_exec = b.and(strobes, not_exec);
    let both = b.and(s.cm_rom, any_ram);
    let rom_opa = b.or(is_2, is_a);
    let not_rom_opa = b.not(rom_opa);
    let rom_bad = b.and(s.cm_rom, not_rom_opa);
    let rom_only_opa = b.or(is_2_or_3, is_a);
    let ram_bad = b.and(any_ram, rom_only_opa);
    let either = b.or(rom_bad, ram_bad);
    let opa_class = b.and(not_src, either);

    let live = b.not(s.rst);
    let raw = [idle_rdata, src_rom, src_no_ram, no_exec, both, opa_class];
    let bad: Vec<Sig> = raw.iter().map(|&r| b.and(r, live)).collect();
    let q = b.wires("seen", CBUS4_RULES);
    for (&f, &stage) in bad.iter().zip(q.iter()) {
        let d = b.or(stage, f);
        b.dff_r_into(d, s.clk, s.rst, stage);
    }
    Some(Cbus4Out { bad, seen: q })
}

fn module_name(cfg: &Cbus4Cfg) -> String {
    format!("cbus4_mon_b{}_d{}", cfg.banks, cfg.data_w)
}

/// Define this brick's module for `cfg` under `name`.
fn define(b: &mut NetlistBuilder, name: &str, cfg: Cbus4Cfg) {
    b.define_module(name, move |m| {
        let clk = m.input_bit("clk");
        let rst = m.input_bit("rst");
        let src_strobe = m.input_bit("src_strobe");
        let _src = m.input("src", 2 * cfg.data_w);
        let cm_rom = m.input_bit("cm_rom");
        let cm_ram = m.input("cm_ram", cfg.banks);
        let opa = m.input("opa", 4);
        let _wdata = m.input("wdata", cfg.data_w);
        let rdata = m.input("rdata", cfg.data_w);
        let exec = m.input_bit("exec");
        let sigs = Cbus4Sigs {
            clk,
            rst,
            src_strobe,
            cm_rom,
            cm_ram: &cm_ram,
            opa: &opa,
            rdata: &rdata,
            exec,
        };
        if let Some(out) = cbus4_monitor(m, &cfg, &sigs) {
            m.output_bus("bad", &out.bad);
            m.output_bus("seen", &out.seen);
        }
    });
}

/// Defines the module for `cfg` (once) and returns its name.
///
/// A module already defined under that name is reused only if it is this monitor; anything else
/// records [`BuildError::ModuleExists`] on `b`.
pub fn cbus4_monitor_module(b: &mut NetlistBuilder, cfg: &Cbus4Cfg) -> String {
    let name = module_name(cfg);
    if check(b, cfg) {
        b.define_once(&name, |b| define(b, &name, *cfg));
    }
    name
}

/// The buses of an instance of the monitor, in port order.
#[derive(Clone, Copy, Debug)]
pub struct Cbus4Buses<'a> {
    /// The clock.
    pub clk: Sig,
    /// The monitor's reset.
    pub rst: Sig,
    /// `src_strobe`.
    pub src_strobe: Sig,
    /// `src`, `2*data_w` bits.
    pub src: &'a [Sig],
    /// `cm_rom`.
    pub cm_rom: Sig,
    /// `cm_ram`.
    pub cm_ram: &'a [Sig],
    /// `opa`.
    pub opa: &'a [Sig],
    /// `wdata`.
    pub wdata: &'a [Sig],
    /// `rdata`.
    pub rdata: &'a [Sig],
    /// `exec`.
    pub exec: Sig,
}

/// Instance form of [`cbus4_monitor`]: the form a chip cites.  `None` if `cfg`, the instance name
/// or the widths of the buses are wrong; the error is recorded on `b`.
pub fn cbus4_monitor_inst(
    b: &mut NetlistBuilder,
    inst: &str,
    cfg: &Cbus4Cfg,
    s: &Cbus4Buses<'_>,
) -> Option<Cbus4Out> {
    let module = cbus4_monitor_module(b, cfg);
    if !b.is_ok() {
        return None;
    }
    let one = |x: Sig| vec![x];
    let o = b.instance(
        inst,
        &module,
        &[
            ("clk", &one(s.clk)),
            ("rst", &one(s.rst)),
            ("src_strobe", &one(s.src_strobe)),
            ("src", &s.src.to_vec()),
            ("cm_rom", &one(s.cm_rom)),
            ("cm_ram", &s.cm_ram.to_vec()),
            ("opa", &s.opa.to_vec()),
            ("wdata", &s.wdata.to_vec()),
            ("rdata", &s.rdata.to_vec()),
            ("exec", &one(s.exec)),
        ],
    );
    if !b.is_ok() {
        return None;
    }
    Some(Cbus4Out {
        bad: b.out_bus(&o, "bad"),
        seen: b.out_bus(&o, "seen"),
    })
}
