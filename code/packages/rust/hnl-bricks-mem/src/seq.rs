//! Sequential (state-holding) blocks: registers, register files, counters
//! and stacks.
//!
//! All use `DFF_R` flip-flops (asynchronous active-high reset to 0) clocked
//! by a single `clk` input and **update on the rising edge**.  Combinational
//! outputs (a register file's read data, a stack's top) show the state
//! *before* the next edge.

use hnl_bricks_comb::{
    clog2, decoder_n, decrementer, equals_const, incrementer, mux_tree, MAX_PORTS,
};
use hnl_builder::{BuildError, Bus, NetlistBuilder, Sig};

fn one(s: Sig) -> Bus {
    vec![s]
}

// -------------------------------------------------------------------------
// Register with write enable
// -------------------------------------------------------------------------

/// W-bit register with write enable and async reset.
///
/// ```text
///   rst we │ next q
///   ───────┼─────────────────
///    1  x  │ 0 (immediately)
///    0  0  │ q  (hold)
///    0  1  │ d  (on the rising edge)
/// ```
///
/// The enable is a `MUX2` in front of each flop that either recirculates `q`
/// or admits `d`: `2 * W` cells.  Returns `q`.
pub fn register(b: &mut NetlistBuilder, d: &Bus, we: Sig, clk: Sig, rst: Sig) -> Bus {
    b.reg_we(d, we, clk, rst)
}

/// Defines module `register_w{w}` (ports `d`, `we`, `clk`, `rst`; output `q`).
pub fn register_module(b: &mut NetlistBuilder, w: usize) -> String {
    let name = format!("register_w{w}");
    b.define_once(&name, |b| {
        b.define_module(&name, |m| {
            let d = m.input("d", w);
            let we = m.input_bit("we");
            let clk = m.input_bit("clk");
            let rst = m.input_bit("rst");
            let q = register(m, &d, we, clk, rst);
            m.output_bus("q", &q);
        });
    });
    name
}

/// Instance form of [`register`].
pub fn register_inst(
    b: &mut NetlistBuilder,
    inst: &str,
    d: &Bus,
    we: Sig,
    clk: Sig,
    rst: Sig,
) -> Bus {
    let m = register_module(b, d.len());
    let o = b.instance(
        inst,
        &m,
        &[
            ("d", d),
            ("we", &one(we)),
            ("clk", &one(clk)),
            ("rst", &one(rst)),
        ],
    );
    b.out_bus(&o, "q")
}

// -------------------------------------------------------------------------
// Register file
// -------------------------------------------------------------------------

/// Shape of a register file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegFileCfg {
    /// Number of registers (>= 2; need not be a power of two).
    pub regs: usize,
    /// Bits per register.
    pub width: usize,
    /// Number of combinational read ports (>= 1).
    pub read_ports: usize,
    /// Number of write ports (>= 1).
    pub write_ports: usize,
}

/// One write port: when `we` is 1, `data` is stored into register `addr` on
/// the next rising edge.
#[derive(Clone, Debug)]
pub struct WritePort {
    pub we: Sig,
    pub addr: Bus,
    pub data: Bus,
}

/// Register file: `regs` registers of `width` bits, several read ports
/// (each a mux tree over all registers) and several write ports (each a
/// decoder gating a per-register enable).
///
/// ```text
///   waddr,we ─► decoder ─► en[0..N) ─┐
///   wdata ───────────────────────────┼─► reg0 reg1 ... regN-1 ─┬─► mux tree ─► rdata0
///                                    │                         └─► mux tree ─► rdata1
///                                    └ (one MUX2+DFF_R per bit)      ▲ raddr0/1
/// ```
///
/// * Read of an address `>= regs` returns the last register (mux clamp).
/// * Write to an address `>= regs` is ignored (no decoder output).
/// * With several write ports, if two write the same register on the same
///   edge the **higher-numbered port wins**.
/// * Reset clears every register to 0.
///
/// Takes the clock/reset and the port signals; returns one `Bus` per read
/// port.  The address width of every port must be `clog2(regs)`.
pub fn regfile(
    b: &mut NetlistBuilder,
    cfg: RegFileCfg,
    clk: Sig,
    rst: Sig,
    writes: &[WritePort],
    reads: &[Bus],
) -> Vec<Bus> {
    if !regfile_check(b, &cfg)
        || !b.check_eq("regfile write ports", cfg.write_ports, writes.len())
        || !b.check_eq("regfile read ports", cfg.read_ports, reads.len())
    {
        return Vec::new();
    }
    let aw = clog2(cfg.regs);
    for p in writes {
        if !b.check_eq("regfile write address", aw, p.addr.len())
            || !b.check_eq("regfile write data", cfg.width, p.data.len())
        {
            return Vec::new();
        }
    }
    for addr in reads {
        if !b.check_eq("regfile read address", aw, addr.len()) {
            return Vec::new();
        }
    }
    let hits: Vec<Vec<Sig>> = writes
        .iter()
        .map(|p| decoder_n(b, &p.addr, Some(p.we), cfg.regs))
        .collect();
    let Some(first) = writes.first() else {
        return Vec::new();
    };

    let ph = b.placeholder();
    let mut regs: Vec<Bus> = Vec::with_capacity(cfg.regs);
    for r in 0..cfg.regs {
        let hit = |p: usize| hits.get(p).and_then(|h| h.get(r)).copied().unwrap_or(ph);
        let mut data = first.data.clone();
        for (p, port) in writes.iter().enumerate().skip(1) {
            let h = hit(p);
            data = b.mux_bus(&data, &port.data, h);
        }
        let en = if writes.len() == 1 {
            hit(0)
        } else {
            let hs: Vec<Sig> = (0..writes.len()).map(hit).collect();
            b.or_n(&hs)
        };
        let q = b.wires(&format!("r{r}_q"), cfg.width);
        b.reg_we_into(&data, en, clk, rst, &q);
        regs.push(q);
    }
    reads.iter().map(|addr| mux_tree(b, &regs, addr)).collect()
}

/// Validate a register-file shape and reserve its cell budget, all with
/// checked arithmetic and before any allocation.
fn regfile_check(b: &mut NetlistBuilder, cfg: &RegFileCfg) -> bool {
    if !b.check_width("regfile registers", cfg.regs)
        || !b.check_width("regfile width", cfg.width)
        || !b.check_width("regfile read ports", cfg.read_ports)
        || !b.check_width("regfile write ports", cfg.write_ports)
    {
        return false;
    }
    if cfg.regs < 2 || cfg.read_ports > MAX_PORTS || cfg.write_ports > MAX_PORTS {
        b.fail(BuildError::BadParameter(format!(
            "regfile needs 2..={} regs and 1..={MAX_PORTS} ports each way",
            b.limits().max_width
        )));
        return false;
    }
    // storage: regs*width*(mux + dff + write-data muxes); read: ports*(regs-1)*width;
    // decode: write_ports * regs * (addr bits + 1).
    let aw = clog2(cfg.regs);
    let cells = (|| {
        let store = cfg
            .regs
            .checked_mul(cfg.width)?
            .checked_mul(2usize.checked_add(cfg.write_ports)?)?;
        let read = cfg
            .read_ports
            .checked_mul(cfg.regs)?
            .checked_mul(cfg.width)?;
        let dec = cfg.write_ports.checked_mul(cfg.regs)?.checked_mul(aw + 2)?;
        store.checked_add(read)?.checked_add(dec)
    })();
    b.budget(cells)
}

fn regfile_name(cfg: &RegFileCfg) -> String {
    format!(
        "regfile_{}x{}_r{}w{}",
        cfg.regs, cfg.width, cfg.read_ports, cfg.write_ports
    )
}

/// Defines the register-file module.  Ports: `clk`, `rst`; per write port
/// `p`: `we{p}`, `waddr{p}`, `wdata{p}`; per read port `p`: `raddr{p}`;
/// outputs `rdata{p}`.
pub fn regfile_module(b: &mut NetlistBuilder, cfg: RegFileCfg) -> String {
    let name = regfile_name(&cfg);
    b.define_once(&name, |b| {
        if regfile_check(b, &cfg) {
            b.define_module(&name, |m| {
                let aw = clog2(cfg.regs);
                let clk = m.input_bit("clk");
                let rst = m.input_bit("rst");
                let writes: Vec<WritePort> = (0..cfg.write_ports)
                    .map(|p| WritePort {
                        we: m.input_bit(&format!("we{p}")),
                        addr: m.input(&format!("waddr{p}"), aw),
                        data: m.input(&format!("wdata{p}"), cfg.width),
                    })
                    .collect();
                let reads: Vec<Bus> = (0..cfg.read_ports)
                    .map(|p| m.input(&format!("raddr{p}"), aw))
                    .collect();
                let outs = regfile(m, cfg, clk, rst, &writes, &reads);
                for (p, o) in outs.iter().enumerate() {
                    m.output_bus(&format!("rdata{p}"), o);
                }
            });
        }
    });
    name
}

/// Instance form of [`regfile`]; returns the read data buses.
pub fn regfile_inst(
    b: &mut NetlistBuilder,
    inst: &str,
    cfg: RegFileCfg,
    clk: Sig,
    rst: Sig,
    writes: &[WritePort],
    reads: &[Bus],
) -> Vec<Bus> {
    // The port counts are bounded here, whatever `regfile_module` does:
    // `regfile_check` is skipped when a module of the derived name already
    // exists (a caller may define one first), so `is_ok()` below alone does
    // not prove the counts were checked.  The loops below run up to
    // `cfg.read_ports`, so it must be at most `MAX_PORTS` before them.
    if cfg.read_ports > MAX_PORTS || cfg.write_ports > MAX_PORTS {
        b.fail(BuildError::BadParameter(format!(
            "regfile needs 1..={MAX_PORTS} ports each way"
        )));
        return Vec::new();
    }
    let m = regfile_module(b, cfg);
    // A shape `regfile_check` refused, or a builder that had already failed,
    // gives no outputs (as `out_bus` does) *before* any loop: the loops below
    // run over the caller's `writes`, `reads` and `cfg.read_ports`, and a
    // refused `read_ports` (up to `usize::MAX`) must cost nothing.
    if !b.is_ok() {
        return Vec::new();
    }
    let (clk, rst) = (one(clk), one(rst));
    let mut names: Vec<(String, Bus)> = vec![("clk".into(), clk), ("rst".into(), rst)];
    for (p, w) in writes.iter().enumerate() {
        names.push((format!("we{p}"), one(w.we)));
        names.push((format!("waddr{p}"), w.addr.clone()));
        names.push((format!("wdata{p}"), w.data.clone()));
    }
    for (p, r) in reads.iter().enumerate() {
        names.push((format!("raddr{p}"), r.clone()));
    }
    let conns: Vec<(&str, &Bus)> = names.iter().map(|(n, v)| (n.as_str(), v)).collect();
    let o = b.instance(inst, &m, &conns);
    (0..cfg.read_ports)
        .map(|p| b.out_bus(&o, &format!("rdata{p}")))
        .collect()
}

// -------------------------------------------------------------------------
// Up-counter (program counter)
// -------------------------------------------------------------------------

/// Up-counter with parallel load, count enable and async reset: the
/// skeleton of a program counter.
///
/// ```text
///   rst load en │ next q
///   ────────────┼────────────────────────
///    1   x   x  │ 0 (immediately)
///    0   1   x  │ load_val          (load beats count)
///    0   0   1  │ q + 1 (mod 2^W)
///    0   0   0  │ q                 (hold)
/// ```
///
/// Holding is free: the incrementer's carry-in **is** `en`, so `q + en` is
/// already `q` when `en = 0` and no hold mux is needed.  The width is
/// `load_val.len()`.  Returns `(q, carry)`; `carry` is 1 when `en` is 1 and
/// `q` is all ones (about to wrap).  `4 * W` cells including the flops.
pub fn up_counter(
    b: &mut NetlistBuilder,
    load_val: &Bus,
    load: Sig,
    en: Sig,
    clk: Sig,
    rst: Sig,
) -> (Bus, Sig) {
    let q = b.wires("q", load_val.len());
    let (inc, carry) = incrementer(b, &q, en);
    let next = b.mux_bus(&inc, load_val, load);
    b.dff_r_bus_into(&next, clk, rst, &q);
    (q, carry)
}

/// Defines module `up_counter_w{w}`: ports `load_val`, `load`, `en`, `clk`,
/// `rst`; outputs `q`, `carry`.
pub fn up_counter_module(b: &mut NetlistBuilder, w: usize) -> String {
    let name = format!("up_counter_w{w}");
    b.define_once(&name, |b| {
        if b.check_width("up_counter width", w) {
            b.define_module(&name, |m| {
                let lv = m.input("load_val", w);
                let load = m.input_bit("load");
                let en = m.input_bit("en");
                let clk = m.input_bit("clk");
                let rst = m.input_bit("rst");
                let (q, c) = up_counter(m, &lv, load, en, clk, rst);
                m.output_bus("q", &q);
                m.output_sig("carry", c);
            });
        }
    });
    name
}

/// Instance form of [`up_counter`].
pub fn up_counter_inst(
    b: &mut NetlistBuilder,
    inst: &str,
    load_val: &Bus,
    load: Sig,
    en: Sig,
    clk: Sig,
    rst: Sig,
) -> (Bus, Sig) {
    let m = up_counter_module(b, load_val.len());
    let o = b.instance(
        inst,
        &m,
        &[
            ("load_val", load_val),
            ("load", &one(load)),
            ("en", &one(en)),
            ("clk", &one(clk)),
            ("rst", &one(rst)),
        ],
    );
    (b.out_bus(&o, "q"), b.out_sig(&o, "carry"))
}

// -------------------------------------------------------------------------
// LIFO stack
// -------------------------------------------------------------------------

/// Shape of a stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StackCfg {
    /// Number of entries (>= 1).  The pointer wraps modulo `depth`, which
    /// need not be a power of two (the Intel 4004 has 3).
    pub depth: usize,
    /// Bits per entry.
    pub width: usize,
}

/// Handles to a built stack's outputs.
#[derive(Clone, Debug)]
pub struct StackOut {
    /// The entry at the pointer (the top of stack), combinational.
    pub top: Bus,
    /// The pointer, `max(1, clog2(depth))` bits.
    pub ptr: Bus,
}

/// LIFO stack: a ring of `depth` registers and a pointer.
///
/// `ptr` names the **top** entry.  On a push the pointer moves up (mod
/// `depth`) and `data_in` is written to the new top; on a pop the pointer
/// moves down (mod `depth`) and the entry below becomes the top.
///
/// ```text
///   depth = 3, entries e0 e1 e2, ptr shown by ^
///
///   reset:    [0][0][0]  ptr=0 ^
///   push 7:   [0][7][0]  ptr=1    (written at ptr+1)
///   push 8:   [0][7][8]  ptr=2
///   push 9:   [9][7][8]  ptr=0    <- wraps: the OLDEST entry (e0) is overwritten
///   pop:      [9][7][8]  ptr=2    top = 8
/// ```
///
/// There is **no full/empty tracking**: pushing onto a full stack overwrites
/// the oldest entry and popping an empty stack just wraps the pointer, which
/// is exactly how the 4004's 3-deep call stack behaves.  If both `push` and
/// `pop` are 1, **push wins**.  Reset clears all entries and sets `ptr = 0`.
///
/// For a power-of-two depth the pointer wraps naturally in binary; otherwise
/// explicit compare-and-correct logic wraps it at `depth - 1` / 0.
pub fn stack(
    b: &mut NetlistBuilder,
    cfg: StackCfg,
    push: Sig,
    pop: Sig,
    data_in: &Bus,
    clk: Sig,
    rst: Sig,
) -> StackOut {
    if !stack_check(b, &cfg) || !b.check_eq("stack data", cfg.width, data_in.len()) {
        return StackOut {
            top: Vec::new(),
            ptr: Vec::new(),
        };
    }
    let pw = clog2(cfg.depth).max(1);
    let natural = cfg.depth >= 2 && cfg.depth.is_power_of_two();

    let ptr = b.wires("sp", pw);
    let one_c = b.konst(true);
    let zero_c = b.konst(false);

    // ptr + 1 (mod depth)
    let (plus, _) = incrementer(b, &ptr, one_c);
    let inc = if natural {
        plus
    } else {
        let at_last = equals_const(b, &ptr, (cfg.depth - 1) as u64);
        let not_last = b.not(at_last);
        plus.iter().map(|&s| b.and(s, not_last)).collect()
    };
    // ptr - 1 (mod depth)
    let (minus, _) = decrementer(b, &ptr, one_c);
    let dec = if natural {
        minus
    } else {
        let at_zero = equals_const(b, &ptr, 0);
        let wrap_val: Bus = (0..pw)
            .map(|i| {
                if ((cfg.depth - 1) >> i) & 1 == 1 {
                    one_c
                } else {
                    zero_c
                }
            })
            .collect();
        b.mux_bus(&minus, &wrap_val, at_zero)
    };
    // next pointer: push beats pop beats hold
    let after_pop = b.mux_bus(&ptr, &dec, pop);
    let next = b.mux_bus(&after_pop, &inc, push);
    b.dff_r_bus_into(&next, clk, rst, &ptr);

    // Entry `i` is written when pushing and the *new* pointer is `i`.
    let sel_bits: Bus = inc.clone();
    let en = decoder_n(b, &sel_bits, Some(push), cfg.depth);
    let ph = b.placeholder();
    let entries: Vec<Bus> = (0..cfg.depth)
        .map(|i| {
            let q = b.wires(&format!("e{i}_q"), cfg.width);
            let we = en.get(i).copied().unwrap_or(ph);
            b.reg_we_into(data_in, we, clk, rst, &q);
            q
        })
        .collect();
    let low: Bus = ptr.iter().copied().take(clog2(cfg.depth)).collect();
    let top = mux_tree(b, &entries, &low);
    StackOut { top, ptr }
}

/// Validate a stack shape and reserve its cell budget (checked arithmetic,
/// before any allocation).
fn stack_check(b: &mut NetlistBuilder, cfg: &StackCfg) -> bool {
    if !b.check_width("stack depth", cfg.depth) || !b.check_width("stack width", cfg.width) {
        return false;
    }
    let pw = clog2(cfg.depth).max(1);
    // entries: depth*width*(mux+dff) + read mux (depth-1)*width; control: ~10*pw
    // plus a decoder of depth outputs (pw+1 literals each).
    let cells = (|| {
        let store = cfg.depth.checked_mul(cfg.width)?.checked_mul(3)?;
        let dec = cfg.depth.checked_mul(pw + 2)?;
        store
            .checked_add(dec)?
            .checked_add(pw.checked_mul(12)?)?
            .checked_add(8)
    })();
    b.budget(cells)
}

/// Defines module `stack_d{depth}_w{width}`: ports `push`, `pop`, `din`,
/// `clk`, `rst`; outputs `top`, `ptr`.
pub fn stack_module(b: &mut NetlistBuilder, cfg: StackCfg) -> String {
    let name = format!("stack_d{}_w{}", cfg.depth, cfg.width);
    b.define_once(&name, |b| {
        if stack_check(b, &cfg) {
            b.define_module(&name, |m| {
                let push = m.input_bit("push");
                let pop = m.input_bit("pop");
                let din = m.input("din", cfg.width);
                let clk = m.input_bit("clk");
                let rst = m.input_bit("rst");
                let o = stack(m, cfg, push, pop, &din, clk, rst);
                m.output_bus("top", &o.top);
                m.output_bus("ptr", &o.ptr);
            });
        }
    });
    name
}

/// Instance form of [`stack`].
#[allow(clippy::too_many_arguments)]
pub fn stack_inst(
    b: &mut NetlistBuilder,
    inst: &str,
    cfg: StackCfg,
    push: Sig,
    pop: Sig,
    data_in: &Bus,
    clk: Sig,
    rst: Sig,
) -> StackOut {
    let m = stack_module(b, cfg);
    let o = b.instance(
        inst,
        &m,
        &[
            ("push", &one(push)),
            ("pop", &one(pop)),
            ("din", data_in),
            ("clk", &one(clk)),
            ("rst", &one(rst)),
        ],
    );
    StackOut {
        top: b.out_bus(&o, "top"),
        ptr: b.out_bus(&o, "ptr"),
    }
}
