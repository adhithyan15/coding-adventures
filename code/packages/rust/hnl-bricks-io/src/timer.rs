//! `timer`: count clocks so a program does not have to count instructions.
//!
//! ```text
//!   wr_ctl, ctl_d ──► [port-latch: enable, reload mode]
//!                              │
//!   en ───────────────────► AND ──► run ──► [prescaler up-counter, pre_w bits] ──carry──► tick
//!                                                                                          │
//!   wr_cnt, wdata ──load──► [up-counter cnt, cnt_w bits] ◄──────────────────── enable ─────┘
//!                              │                 │
//!                              │ carry           │ cnt == cmp
//!                              ▼                 ▼
//!                           overflow           match ──► (reload mode) load 0
//!                              └───── OR ────────┘
//!                                      │ set
//!                       flag' = set OR (flag AND NOT clear_flag)        set wins over clear
//! ```
//!
//! ## One clock, as a table
//!
//! | rst | wr_cnt | tick | cnt = cmp, reload mode | next cnt | overflow | match |
//! |-----|--------|------|------------------------|----------|----------|-------|
//! |  1  |   x    |  x   |           x            | 0, at once |   0    |   0   |
//! |  0  |   1    |  x   |           x            | wdata      |   0    |   0   |
//! |  0  |   0    |  1   |          yes           | 0          | cnt=max |  1   |
//! |  0  |   0    |  1   |          no            | cnt+1 (wraps) | cnt=max | cnt=cmp |
//! |  0  |   0    |  0   |           x            | cnt        |   0    |   0   |
//!
//! `overflow` and `match` are one-clock strobes in the clock of the increment they describe;
//! `flag` shows them from the next clock and stays until `clear_flag`.  When a set event and
//! `clear_flag` arrive together, the event wins: nothing is lost.
//!
//! ## Worked example: `pre_w = 0`, reload mode, `cmp = 2`
//!
//! ```text
//!   clock  :  0  1  2  3  4  5  6  7
//!   cnt    :  0  1  2  0  1  2  0  1       period (cmp + 1) x 2^pre_w = 3 clocks
//!   match  :  0  0  1  0  0  1  0  0
//!   flag   :  0  0  0  1  1  1  1  1       until clear_flag
//! ```
//!
//! The prescaler is cleared by `rst` only: writing the counter or stopping the timer does not
//! restart it.
//!
//! ## What it is built from
//!
//! The control register is `port-latch` and both counters are `hnl_bricks_mem::up_counter`, each
//! as an instance: the netlist's module hierarchy shows what the timer contains.
//!
//! Ports.  Inputs, in order: `clk`, `rst`, `en`, `wr_ctl`, `ctl_d` (bit 0 enable, bit 1 reload
//! mode when `reload`), `wr_cnt`, `wdata[cnt_w]`, `cmp[cnt_w]` (when `compare`), `clear_flag`.
//! Outputs: `cnt[cnt_w]`, `overflow`, `match` (when `compare`), `flag`.

use crate::{port_latch_inst, port_latch_module, refuse_foreign_modules, PortLatchCfg};
use hnl_bricks_comb::equal;
use hnl_bricks_mem::{up_counter_inst, up_counter_module};
use hnl_builder::{BuildError, Bus, NetlistBuilder, Sig};

/// The widest counter.
pub const TIMER_MAX_CNT_W: usize = 16;

/// The widest prescaler.
pub const TIMER_MAX_PRE_W: usize = 16;

/// The parameters of one `timer`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimerCfg {
    /// Bits of the counter, 1 to [`TIMER_MAX_CNT_W`].
    pub cnt_w: usize,
    /// Bits of the prescaler, 0 to [`TIMER_MAX_PRE_W`]: one tick per `2^pre_w` running clocks.
    pub pre_w: usize,
    /// Whether there is a `cmp` input and a `match` output.
    pub compare: bool,
    /// Whether the control register has a reload-mode bit.  Needs `compare`.
    pub reload: bool,
}

impl TimerCfg {
    /// Whether the widths are in range and `reload` has a compare to reload at.
    pub fn is_valid(&self) -> bool {
        (1..=TIMER_MAX_CNT_W).contains(&self.cnt_w)
            && self.pre_w <= TIMER_MAX_PRE_W
            && (self.compare || !self.reload)
    }

    /// Bits of the control register: the enable, and the reload mode when there is one.
    pub fn ctl_bits(&self) -> usize {
        1 + usize::from(self.reload)
    }
}

/// The inputs of a `timer` besides `clk` and `rst`.
#[derive(Clone, Debug)]
pub struct TimerIn {
    /// External enable, ANDed with the control register's enable bit.
    pub en: Sig,
    /// Write the control register.
    pub wr_ctl: Sig,
    /// The control value, [`TimerCfg::ctl_bits`] wide.
    pub ctl_d: Bus,
    /// Write the counter.
    pub wr_cnt: Sig,
    /// The counter value to write.
    pub wdata: Bus,
    /// The compare value; `Some` exactly when `compare`.
    pub cmp: Option<Bus>,
    /// Clear the flag.
    pub clear_flag: Sig,
}

/// The handles of a built `timer`.
#[derive(Clone, Debug)]
pub struct TimerOut {
    /// The counter.
    pub cnt: Bus,
    /// The counter wraps in this clock.
    pub overflow: Sig,
    /// The counter leaves `cmp` in this clock (`compare` only).
    pub matched: Option<Sig>,
    /// Sticky: something happened since the last clear.
    pub flag: Sig,
}

fn module_name(cfg: &TimerCfg) -> String {
    format!(
        "timer_w{}_p{}_c{}_r{}",
        cfg.cnt_w,
        cfg.pre_w,
        u8::from(cfg.compare),
        u8::from(cfg.reload)
    )
}

/// Record a typed error on `b` when `cfg` is out of range.  Returns whether the builder may go on.
fn check(b: &mut NetlistBuilder, cfg: &TimerCfg) -> bool {
    if cfg.is_valid() {
        true
    } else {
        b.fail(BuildError::BadParameter(format!(
            "timer: cnt_w must be 1 to {TIMER_MAX_CNT_W}, pre_w at most {TIMER_MAX_PRE_W}, and reload needs compare"
        )));
        false
    }
}

/// Whether every bus of `io` has the width `cfg` asks for.
fn check_ports(b: &mut NetlistBuilder, cfg: &TimerCfg, io: &TimerIn) -> bool {
    let cmp_ok = match &io.cmp {
        Some(c) => cfg.compare && c.len() == cfg.cnt_w,
        None => !cfg.compare,
    };
    if io.ctl_d.len() == cfg.ctl_bits() && io.wdata.len() == cfg.cnt_w && cmp_ok {
        true
    } else {
        b.fail(BuildError::BadParameter(
            "timer: ctl_d, wdata or cmp does not match the configuration".to_string(),
        ));
        false
    }
}

/// Build `timer` inline into `b` (its register and counters are instances).  `None`, with the
/// reason recorded on `b`, if the parameters or a bus width are wrong.
pub fn timer(
    b: &mut NetlistBuilder,
    cfg: &TimerCfg,
    io: &TimerIn,
    clk: Sig,
    rst: Sig,
) -> Option<TimerOut> {
    if !check(b, cfg) || !check_ports(b, cfg, io) {
        return None;
    }
    // The instance names are numbered so that the flattened flop order is control, prescaler,
    // counter, flag (flops are ranked by flattened name).
    let latch = PortLatchCfg {
        width: cfg.ctl_bits(),
        readback: false,
    };
    // The timer can be built inline, so the guard on the modules it instantiates is here and not
    // only in `timer_module`.
    refuse_foreign_modules(b, |r| {
        port_latch_module(r, &latch);
        if cfg.pre_w > 0 {
            up_counter_module(r, cfg.pre_w);
        }
        up_counter_module(r, cfg.cnt_w);
    });
    if !b.is_ok() {
        return None;
    }
    let ctl = port_latch_inst(b, "u0_ctl", &latch, &io.ctl_d, io.wr_ctl, clk, rst)?.q;
    let run = b.and(*ctl.first()?, io.en);
    let tick = if cfg.pre_w == 0 {
        run
    } else {
        let zero = b.konst_bus(0, cfg.pre_w);
        let never = b.konst(false);
        let (_, carry) = up_counter_inst(b, "u1_pre", &zero, never, run, clk, rst);
        carry
    };

    // The counter's load flag depends on the counter's own value (the compare), so it is a wire
    // that is driven after the counter is placed.
    let load = b.wire("load");
    let gate: Bus = vec![io.wr_cnt; cfg.cnt_w];
    let load_val = b.and_bus(&io.wdata, &gate);
    let (cnt, carry) = up_counter_inst(b, "u2_cnt", &load_val, load, tick, clk, rst);

    let not_wr = b.not(io.wr_cnt);
    let overflow = b.and(carry, not_wr);
    let matched = io.cmp.as_ref().map(|cmp| {
        let same = equal(b, &cnt, cmp);
        let real = b.and(tick, not_wr);
        b.and(real, same)
    });
    let reload_now = match (matched, ctl.get(1)) {
        (Some(m), Some(&mode)) => {
            let back = b.and(m, mode);
            b.or(io.wr_cnt, back)
        }
        _ => io.wr_cnt,
    };
    b.cell_into("BUF", &[reload_now], load);

    let flag = b.wire("u3_flag");
    let set = match matched {
        Some(m) => b.or(overflow, m),
        None => overflow,
    };
    let not_clear = b.not(io.clear_flag);
    let kept = b.and(flag, not_clear);
    let next = b.or(set, kept);
    b.dff_r_into(next, clk, rst, flag);

    Some(TimerOut {
        cnt,
        overflow,
        matched,
        flag,
    })
}

/// Define this brick's module (and the modules it instantiates) for `cfg`.
fn define(b: &mut NetlistBuilder, cfg: TimerCfg) {
    b.define_module(&module_name(&cfg), move |m| {
        let clk = m.input_bit("clk");
        let rst = m.input_bit("rst");
        let io = TimerIn {
            en: m.input_bit("en"),
            wr_ctl: m.input_bit("wr_ctl"),
            ctl_d: m.input("ctl_d", cfg.ctl_bits()),
            wr_cnt: m.input_bit("wr_cnt"),
            wdata: m.input("wdata", cfg.cnt_w),
            cmp: cfg.compare.then(|| m.input("cmp", cfg.cnt_w)),
            clear_flag: m.input_bit("clear_flag"),
        };
        if let Some(o) = timer(m, &cfg, &io, clk, rst) {
            m.output_bus("cnt", &o.cnt);
            m.output_sig("overflow", o.overflow);
            if let Some(x) = o.matched {
                m.output_sig("match", x);
            }
            m.output_sig("flag", o.flag);
        }
    });
}

/// Defines the module for `cfg` (once) and returns its name.  An invalid `cfg` records a failure
/// on `b` and still returns the name.  A module already under this name, or under the name of a
/// module the timer instantiates, is reused only if it is the circuit the timer would have built;
/// anything else records [`BuildError::ModuleExists`].
pub fn timer_module(b: &mut NetlistBuilder, cfg: &TimerCfg) -> String {
    let name = module_name(cfg);
    if check(b, cfg) {
        // before defining: a child name taken by another circuit must not be instantiated
        refuse_foreign_modules(b, |r| define(r, *cfg));
        if b.is_ok() && !b.has_module(&name) {
            define(b, *cfg);
        }
    }
    name
}

/// Instance form of [`timer`].
pub fn timer_inst(
    b: &mut NetlistBuilder,
    inst: &str,
    cfg: &TimerCfg,
    io: &TimerIn,
    clk: Sig,
    rst: Sig,
) -> Option<TimerOut> {
    let m = timer_module(b, cfg);
    if !b.is_ok() || !check_ports(b, cfg, io) {
        return None;
    }
    let one = |s: Sig| vec![s];
    let mut conns: Vec<(&str, Bus)> = vec![
        ("clk", one(clk)),
        ("rst", one(rst)),
        ("en", one(io.en)),
        ("wr_ctl", one(io.wr_ctl)),
        ("ctl_d", io.ctl_d.clone()),
        ("wr_cnt", one(io.wr_cnt)),
        ("wdata", io.wdata.clone()),
        ("clear_flag", one(io.clear_flag)),
    ];
    if let Some(c) = &io.cmp {
        conns.push(("cmp", c.clone()));
    }
    let refs: Vec<(&str, &Bus)> = conns.iter().map(|(n, v)| (*n, v)).collect();
    let o = b.instance(inst, &m, &refs);
    Some(TimerOut {
        cnt: b.out_bus(&o, "cnt"),
        overflow: b.out_sig(&o, "overflow"),
        matched: cfg.compare.then(|| b.out_sig(&o, "match")),
        flag: b.out_sig(&o, "flag"),
    })
}
