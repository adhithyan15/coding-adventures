//! `cbus4` slaves built as netlists: two correct ones (a ROM port and a RAM bank) and planted
//! wrong ones.  They are test equipment, not bricks: `rom-port-chip` and `ram-reg-chip` are
//! slice B11.
//!
//! ```text
//!   bus inputs ──► decode (exec, src_strobe, cm, opa) ──► write enables / read gates ──► rdata
//!                                                              │
//!                                                        storage flops
//! ```

use hnl_builder::{Bus, NetlistBuilder, Sig};

/// How a slave differs from a correct one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Plant {
    /// Correct.
    None,
    /// The card's first plant: `rdata` comes out of a register.
    RegisteredRdata,
    /// The card's second plant: the slave drives a strobe (`cm_rom`) and its `rdata` depends on
    /// it (ROM port slave only).
    DrivesAStrobe,
    /// Decodes `opa` during `SRC` (RAM slave only).
    DecodesOpaDuringSrc,
    /// Drives its stored value whether or not it is addressed (RAM slave only).
    DrivesUnselected,
    /// Answers for every bank (RAM slave only): invisible to a monitor.
    IgnoresBank,
    /// A read returns this clock's `wdata` instead of the stored character (RAM slave only):
    /// legal on the wires, so invisible to a monitor.
    ReadsWdata,
    /// The answer is gated by a flip-flop whose asynchronous **reset** is driven by `wdata` (RAM
    /// slave only): the same-clock path goes through no gate after the flop's pin.
    WdataThroughReset,
    /// The same through the asynchronous **set** pin (`DFF_S`).
    WdataThroughSet,
    /// The same through both pins of a `DFF_RS`.
    WdataThroughSetReset,
}

struct Io {
    clk: Sig,
    rst: Sig,
    exec: Sig,
    src_strobe: Sig,
    src: Bus,
    cm_rom: Sig,
    cm_ram: Bus,
    opa: Bus,
    wdata: Bus,
}

/// `own_strobe` leaves out the `cm_rom` input of a slave that drives that wire itself (a module
/// may not have a port of one name in two directions).
fn inputs(m: &mut NetlistBuilder, own_strobe: bool) -> Io {
    Io {
        clk: m.input_bit("clk"),
        rst: m.input_bit("rst"),
        exec: m.input_bit("exec"),
        src_strobe: m.input_bit("src_strobe"),
        src: m.input("src", 8),
        cm_rom: if own_strobe {
            m.konst(false)
        } else {
            m.input_bit("cm_rom")
        },
        cm_ram: m.input("cm_ram", 4),
        opa: m.input("opa", 4),
        wdata: m.input("wdata", 4),
    }
}

/// `a == value` over `a`.
fn eq(m: &mut NetlistBuilder, a: &[Sig], value: u64) -> Sig {
    let bits: Vec<Sig> = a
        .iter()
        .enumerate()
        .map(|(k, &x)| if (value >> k) & 1 == 1 { x } else { m.not(x) })
        .collect();
    m.and_n(&bits)
}

/// `sel & data`, bit by bit.
fn gate(m: &mut NetlistBuilder, sel: Sig, data: &[Sig]) -> Bus {
    data.iter().map(|&d| m.and(sel, d)).collect()
}

/// The OR of several gated words.
fn or_words(m: &mut NetlistBuilder, words: &[Bus]) -> Bus {
    (0..4)
        .map(|k| {
            let bits: Vec<Sig> = words.iter().map(|w| w[k]).collect();
            m.or_n(&bits)
        })
        .collect()
}

/// A 4-bit register written when `we` is high.
fn latch(m: &mut NetlistBuilder, hint: &str, we: Sig, d: &[Sig], clk: Sig, rst: Sig) -> Bus {
    let q = m.wires(hint, d.len());
    let next: Bus = d
        .iter()
        .zip(q.iter())
        .map(|(&d, &q)| m.mux(q, d, we))
        .collect();
    m.dff_r_bus_into(&next, clk, rst, &q);
    q
}

/// `rdata & q`, where `q` is a flop that stores a constant but has `wdata` on an asynchronous
/// pin.  On the wires `q` follows `wdata` within the clock, so a read answers wrongly.  With
/// other plants `rdata` is returned as it is.
fn gate_with_async_pins(m: &mut NetlistBuilder, plant: Plant, io: &Io, rdata: Bus) -> Bus {
    let q = match plant {
        Plant::WdataThroughReset => {
            let one = m.konst(true);
            let any = m.or_n(&io.wdata);
            m.dff_r(one, io.clk, any)
        }
        Plant::WdataThroughSet => {
            let zero = m.konst(false);
            let any = m.or_n(&io.wdata);
            m.cell("DFF_S", &[zero, io.clk, any])
        }
        Plant::WdataThroughSetReset => {
            let zero = m.konst(false);
            m.cell("DFF_RS", &[zero, io.clk, io.wdata[0], io.wdata[1]])
        }
        _ => return rdata,
    };
    gate(m, q, &rdata)
}

/// `rdata`, through one register when planted so.
fn answer(m: &mut NetlistBuilder, plant: Plant, io: &Io, rdata: Bus) {
    let rdata = if plant == Plant::RegisteredRdata {
        let one = m.konst(true);
        latch(m, "late", one, &rdata, io.clk, io.rst)
    } else {
        rdata
    };
    m.output_bus("rdata", &rdata);
}

/// A 4-bit ROM port: `WRR` writes it, `RDR` reads it (loop-back).
pub fn rom_port(b: &mut NetlistBuilder, plant: Plant) -> String {
    let name = format!("test_rom_port_{plant:?}");
    b.define_module(&name, |m| {
        let own = plant == Plant::DrivesAStrobe;
        let io = inputs(m, own);
        let not_src = m.not(io.src_strobe);
        let rdr = eq(m, &io.opa, 0xA);
        let wrr = eq(m, &io.opa, 2);
        let live = m.and(io.exec, not_src);
        let mine = m.and(live, io.cm_rom);
        let we = if own {
            m.and(live, wrr)
        } else {
            m.and(mine, wrr)
        };
        let q = latch(m, "port", we, &io.wdata, io.clk, io.rst);
        let sel = if own {
            // "I have data": the slave raises `cm_rom` itself and answers on it.
            let has = m.or_n(&q);
            m.output_sig("cm_rom", has);
            let asked = m.and(io.exec, has);
            m.and(asked, rdr)
        } else {
            m.and(mine, rdr)
        };
        let rdata = gate(m, sel, &q);
        answer(m, plant, &io, rdata);
        m.output_bus("port", &q);
    });
    name
}

/// One RAM bank: 4 registers of 16 characters and 4 status characters, plus the output port.
/// `src` is latched on every `src_strobe` (`Broadcast`, the oracle behaviour).
pub fn ram_bank(b: &mut NetlistBuilder, bank: usize, plant: Plant) -> String {
    let name = format!("test_ram_bank{bank}_{plant:?}");
    b.define_module(&name, |m| {
        let io = inputs(m, false);
        let addr = latch(m, "addr", io.src_strobe, &io.src[..6], io.clk, io.rst);
        let not_src = m.not(io.src_strobe);
        let live = if plant == Plant::DecodesOpaDuringSrc {
            io.exec
        } else {
            m.and(io.exec, not_src)
        };
        let line = if plant == Plant::IgnoresBank {
            m.or_n(&io.cm_ram)
        } else {
            io.cm_ram[bank]
        };
        let mine = m.and(live, line);

        // Writes.
        let wrm = eq(m, &io.opa, 0);
        let wrm = m.and(mine, wrm);
        let wmp = eq(m, &io.opa, 1);
        let wmp = m.and(mine, wmp);
        let status_write = eq(m, &io.opa[2..], 1);
        let status_write = m.and(mine, status_write);
        let port = latch(m, "port", wmp, &io.wdata, io.clk, io.rst);

        // Main characters and status characters.
        let mut main_words = Vec::new();
        for c in 0..64u64 {
            let sel = eq(m, &addr, c);
            let we = m.and(wrm, sel);
            let q = latch(m, &format!("m{c:02}"), we, &io.wdata, io.clk, io.rst);
            main_words.push(gate(m, sel, &q));
        }
        let mut status_words = Vec::new();
        for r in 0..4u64 {
            let row = eq(m, &addr[4..6], r);
            for s in 0..4u64 {
                let which = eq(m, &io.opa[..2], s);
                let sel = m.and(row, which);
                let we = m.and(status_write, sel);
                let q = latch(m, &format!("s{r}{s}"), we, &io.wdata, io.clk, io.rst);
                status_words.push(gate(m, sel, &q));
            }
        }
        let main = or_words(m, &main_words);
        let status = or_words(m, &status_words);

        // Reads: opa 8, 9, B (SBM RDM ADM) and C..F (RD0..RD3).
        let is_a = eq(m, &io.opa, 0xA);
        let not_a = m.not(is_a);
        let high = io.opa[3];
        let c_or_d = io.opa[2];
        let low = m.not(c_or_d);
        let main_read = m.and(high, low);
        let main_read = m.and(main_read, not_a);
        let status_read = m.and(high, c_or_d);
        let main_sel = m.and(mine, main_read);
        let status_sel = m.and(mine, status_read);
        let a = gate(m, main_sel, &main);
        let s = gate(m, status_sel, &status);
        let rdata = if plant == Plant::DrivesUnselected {
            main.clone()
        } else if plant == Plant::ReadsWdata {
            // The right clocks, the wrong value.
            let asked = m.or(main_sel, status_sel);
            gate(m, asked, &io.wdata)
        } else {
            or_words(m, &[a, s])
        };
        let rdata = gate_with_async_pins(m, plant, &io, rdata);
        answer(m, plant, &io, rdata);
        m.output_bus("port", &port);
    });
    name
}
