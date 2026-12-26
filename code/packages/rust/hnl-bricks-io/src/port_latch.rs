//! `port-latch`: an output port, the register a program writes to drive pins.
//!
//! When a processor executes "write this to the port" the value must stay on the pins after the
//! instruction has gone by.  A port latch is that memory: a `width`-bit register with a write
//! enable, cleared by reset.  On the MCS-4 family it is the ROM output port (`WRR`) and the RAM
//! output port (`WMP`).
//!
//! ```text
//!        d[w] ──► ┌──────────────┐
//!        we ────► │  register w  ├──┬──► q[w]     (drives the pins)
//!        clk ───► │  (DFF_R)     │  │
//!        rst ───► └──────────────┘  └──► rd[w]    (only when `readback`: the CPU reads it back)
//! ```
//!
//! ## Truth table (one rising edge of `clk`)
//!
//! | rst | we | next q          |
//! |-----|----|-----------------|
//! |  1  |  x | 0, at once      |
//! |  0  |  0 | q (holds)       |
//! |  0  |  1 | d               |
//!
//! ## Timing
//!
//! ```text
//!   clk  _|‾|_|‾|_|‾|_|‾|_
//!   we   _______|‾‾‾|______
//!   d    -----< 5 >--------
//!   q    0 0 0 0 0 0 5 5 5 5      (the new value appears after the edge that saw we = 1)
//! ```
//!
//! ## Readback reads the latch, never the pin
//!
//! `rd` is the same wires as `q`.  A port that read the *pin* would report what some outside
//! driver is doing, which is a different instruction on a different brick (`gpio`'s `IN`
//! register).  With `readback = false` there is no `rd` port at all.
//!
//! Ports.  Inputs, in order: `clk`, `rst`, `we`, `d[w]`.  Outputs: `q[w]`, then `rd[w]` when
//! `readback`.

use crate::{check_width_in_range, PORT_MAX_WIDTH};
use hnl_bricks_mem::register;
use hnl_builder::{Bus, NetlistBuilder, Sig};

/// The parameters of one `port-latch`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PortLatchCfg {
    /// Bits of the port, 1 to [`PORT_MAX_WIDTH`].
    pub width: usize,
    /// Whether the latched value has its own read port `rd`.
    pub readback: bool,
}

impl PortLatchCfg {
    /// Whether the width is in range.
    pub fn is_valid(&self) -> bool {
        (1..=PORT_MAX_WIDTH).contains(&self.width)
    }
}

/// The handles of a built `port-latch`.
#[derive(Clone, Debug)]
pub struct PortLatchOut {
    /// The latched value.
    pub q: Bus,
    /// The same value on the read port, when the configuration has one.
    pub rd: Option<Bus>,
}

fn module_name(cfg: &PortLatchCfg) -> String {
    format!("port_latch_w{}_r{}", cfg.width, u8::from(cfg.readback))
}

/// Build `port-latch` inline into `b`.  `None`, with the reason recorded on `b`, if the width is
/// out of range or `d` is not `width` bits.
pub fn port_latch(
    b: &mut NetlistBuilder,
    cfg: &PortLatchCfg,
    d: &Bus,
    we: Sig,
    clk: Sig,
    rst: Sig,
) -> Option<PortLatchOut> {
    if !check_width_in_range(b, "port_latch", cfg.width) || !b.check_width("port_latch d", d.len())
    {
        return None;
    }
    if d.len() != cfg.width {
        b.fail(hnl_builder::BuildError::BadParameter(format!(
            "port_latch: d is {} bits, the port is {}",
            d.len(),
            cfg.width
        )));
        return None;
    }
    let q = register(b, d, we, clk, rst);
    let rd = cfg.readback.then(|| q.clone());
    Some(PortLatchOut { q, rd })
}

/// Defines the module for `cfg` (once) and returns its name.  An invalid `cfg` records a failure
/// on `b` and still returns the name.
pub fn port_latch_module(b: &mut NetlistBuilder, cfg: &PortLatchCfg) -> String {
    let name = module_name(cfg);
    b.define_once(&name, |b| {
        if check_width_in_range(b, "port_latch", cfg.width) {
            let cfg = *cfg;
            b.define_module(&name, move |m| {
                let clk = m.input_bit("clk");
                let rst = m.input_bit("rst");
                let we = m.input_bit("we");
                let d = m.input("d", cfg.width);
                if let Some(o) = port_latch(m, &cfg, &d, we, clk, rst) {
                    m.output_bus("q", &o.q);
                    if let Some(rd) = &o.rd {
                        m.output_bus("rd", rd);
                    }
                }
            });
        }
    });
    name
}

/// Instance form of [`port_latch`].
pub fn port_latch_inst(
    b: &mut NetlistBuilder,
    inst: &str,
    cfg: &PortLatchCfg,
    d: &Bus,
    we: Sig,
    clk: Sig,
    rst: Sig,
) -> Option<PortLatchOut> {
    let m = port_latch_module(b, cfg);
    if !b.is_ok() {
        return None;
    }
    let (clk, rst, we) = (vec![clk], vec![rst], vec![we]);
    let o = b.instance(
        inst,
        &m,
        &[("clk", &clk), ("rst", &rst), ("we", &we), ("d", d)],
    );
    let q = b.out_bus(&o, "q");
    let rd = cfg.readback.then(|| b.out_bus(&o, "rd"));
    Some(PortLatchOut { q, rd })
}
