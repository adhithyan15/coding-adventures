//! `gpio`: general-purpose input/output, the port a microcontroller program sees.
//!
//! A GPIO pin can be an output (the program drives it) or an input (the program reads it).  The
//! brick is three small things behind a tiny register map:
//!
//! ```text
//!                      ┌──────────── OUT  (port-latch) ───────────────► pin_out[w]
//!   wdata ────────────►┤
//!                      └──────────── DIR  (port-latch) ───────────────► pin_oe[w]
//!   pin_in[w] ─► input-sync (2 flops) ─► IN
//!   reg_addr ─► read mux over OUT / DIR / IN ──► rdata[w]
//! ```
//!
//! ## Register map (`reg_addr`, 2 bits)
//!
//! | reg_addr | register | write (`sel & we`)          | `rdata`                        |
//! |----------|----------|-----------------------------|--------------------------------|
//! | 0        | OUT      | OUT := `wdata`              | OUT (the latch, not the pin)   |
//! | 1        | DIR      | DIR := `wdata` (`dir` only) | DIR (0 when `dir = false`)     |
//! | 2        | IN       | ignored                     | `pin_in` two clocks ago        |
//! | 3        | reserved | ignored                     | 0                              |
//!
//! `rdata` depends on `reg_addr` only; `sel` qualifies **writes**.  (A chip that shares a read
//! bus between devices muxes on its own address decode, ING05 `port-decoder`.)
//!
//! ## Direction
//!
//! Per pin, `pin_oe[i] = DIR[i]`: **0 means input** (`oe` low, the pin is released) and 1 means
//! output.  Reset leaves every pin an input, so a chip never drives a wire before the program
//! says so.  With `dir = false` there is no direction register and `pin_oe` is all ones (a port
//! whose direction is fixed outside).
//!
//! `IN` always reads the synchronised pin, whatever the direction, so a program can read back the
//! real level of a pin it drives.
//!
//! ## Timing
//!
//! ```text
//!   write OUT at edge k  ──► pin_out changes after edge k
//!   pin_in changes       ──► IN shows it after the second edge that follows
//! ```
//!
//! Ports.  Inputs, in order: `clk`, `rst`, `sel`, `we`, `reg_addr[2]`, `wdata[w]`, `pin_in[w]`.
//! Outputs: `rdata[w]`, `pin_out[w]`, `pin_oe[w]`.

use crate::{
    check_width_in_range, input_sync, port_latch, InputSyncCfg, PortLatchCfg, PORT_MAX_WIDTH,
};
use hnl_builder::{BuildError, Bus, NetlistBuilder, Sig};

/// The parameters of one `gpio`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GpioCfg {
    /// Pins of the port, 1 to [`PORT_MAX_WIDTH`].
    pub width: usize,
    /// Whether there is a per-pin direction register.
    pub dir: bool,
}

impl GpioCfg {
    /// Whether the width is in range.
    pub fn is_valid(&self) -> bool {
        (1..=PORT_MAX_WIDTH).contains(&self.width)
    }
}

/// The handles of a built `gpio`.
#[derive(Clone, Debug)]
pub struct GpioOut {
    /// The addressed register.
    pub rdata: Bus,
    /// What the pins drive when enabled.
    pub pin_out: Bus,
    /// Per-pin output enable (0 means input).
    pub pin_oe: Bus,
}

/// The bus-side inputs of a `gpio`.
#[derive(Clone, Debug)]
pub struct GpioIn {
    /// This device is addressed (qualifies writes).
    pub sel: Sig,
    /// The access is a write.
    pub we: Sig,
    /// Register number, 2 bits.
    pub reg_addr: Bus,
    /// Write data.
    pub wdata: Bus,
    /// The raw pins.
    pub pin_in: Bus,
}

fn module_name(cfg: &GpioCfg) -> String {
    format!("gpio_w{}_d{}", cfg.width, u8::from(cfg.dir))
}

/// Build `gpio` inline into `b`.  `None`, with the reason recorded on `b`, if a parameter or a
/// bus width is wrong.
pub fn gpio(
    b: &mut NetlistBuilder,
    cfg: &GpioCfg,
    io: &GpioIn,
    clk: Sig,
    rst: Sig,
) -> Option<GpioOut> {
    if !check_width_in_range(b, "gpio", cfg.width) {
        return None;
    }
    let w = cfg.width;
    if io.reg_addr.len() != 2 || io.wdata.len() != w || io.pin_in.len() != w {
        b.fail(BuildError::BadParameter(format!(
            "gpio: reg_addr is 2 bits and wdata and pin_in are {w} bits"
        )));
        return None;
    }
    // Address decode.  `a0`/`a1` are the two bits of `reg_addr`.
    let (a0, a1) = (io.reg_addr[0], io.reg_addr[1]);
    let not_a0 = b.not(a0);
    let not_a1 = b.not(a1);
    let write = b.and(io.sel, io.we);
    let low = b.and(write, not_a1);
    let we_out = b.and(low, not_a0);

    let latch = PortLatchCfg {
        width: w,
        readback: false,
    };
    let out = port_latch(b, &latch, &io.wdata, we_out, clk, rst)?.q;
    let zero = b.konst_bus(0, w);
    // DIR, or (no direction register) every pin an output and DIR reads 0.
    let (oe, dir_read) = if cfg.dir {
        let we_dir = b.and(low, a0);
        let d = port_latch(b, &latch, &io.wdata, we_dir, clk, rst)?.q;
        (d.clone(), d)
    } else {
        (b.konst_bus(u64::MAX >> (64 - w), w), zero.clone())
    };
    let pins = input_sync(b, &InputSyncCfg { width: w }, &io.pin_in, clk, rst)?;
    // rdata = [OUT, DIR, IN, 0][reg_addr]: two levels of 2:1 muxes.
    let lo = b.mux_bus(&out, &dir_read, a0);
    let hi = b.mux_bus(&pins, &zero, a0);
    let rdata = b.mux_bus(&lo, &hi, a1);
    Some(GpioOut {
        rdata,
        pin_out: out,
        pin_oe: oe,
    })
}

/// Defines the module for `cfg` (once) and returns its name.
pub fn gpio_module(b: &mut NetlistBuilder, cfg: &GpioCfg) -> String {
    let name = module_name(cfg);
    b.define_once(&name, |b| {
        if check_width_in_range(b, "gpio", cfg.width) {
            let cfg = *cfg;
            b.define_module(&name, move |m| {
                let clk = m.input_bit("clk");
                let rst = m.input_bit("rst");
                let io = GpioIn {
                    sel: m.input_bit("sel"),
                    we: m.input_bit("we"),
                    reg_addr: m.input("reg_addr", 2),
                    wdata: m.input("wdata", cfg.width),
                    pin_in: m.input("pin_in", cfg.width),
                };
                if let Some(o) = gpio(m, &cfg, &io, clk, rst) {
                    m.output_bus("rdata", &o.rdata);
                    m.output_bus("pin_out", &o.pin_out);
                    m.output_bus("pin_oe", &o.pin_oe);
                }
            });
        }
    });
    name
}

/// Instance form of [`gpio`].
pub fn gpio_inst(
    b: &mut NetlistBuilder,
    inst: &str,
    cfg: &GpioCfg,
    io: &GpioIn,
    clk: Sig,
    rst: Sig,
) -> Option<GpioOut> {
    let m = gpio_module(b, cfg);
    if !b.is_ok() {
        return None;
    }
    let (clk, rst, sel, we) = (vec![clk], vec![rst], vec![io.sel], vec![io.we]);
    let o = b.instance(
        inst,
        &m,
        &[
            ("clk", &clk),
            ("rst", &rst),
            ("sel", &sel),
            ("we", &we),
            ("reg_addr", &io.reg_addr),
            ("wdata", &io.wdata),
            ("pin_in", &io.pin_in),
        ],
    );
    Some(GpioOut {
        rdata: b.out_bus(&o, "rdata"),
        pin_out: b.out_bus(&o, "pin_out"),
        pin_oe: b.out_bus(&o, "pin_oe"),
    })
}
