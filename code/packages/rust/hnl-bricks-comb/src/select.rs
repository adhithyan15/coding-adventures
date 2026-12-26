//! Selection blocks: mux trees (many-to-one) and decoders (one-to-many).
//!
//! A **multiplexer** picks one of several inputs by number; a **decoder** does
//! the reverse, turning a number into a single raised ("one-hot") wire.  Read
//! ports of register files are mux trees; write-enables are decoder outputs.

use crate::{clog2, MAX_DECODER_BITS};
use hnl_builder::{Bus, NetlistBuilder, Sig};

fn one(s: Sig) -> Bus {
    vec![s]
}

// -------------------------------------------------------------------------
// Mux tree
// -------------------------------------------------------------------------

/// N-way, W-bit multiplexer built as a binary tree of `MUX2` cells.
///
/// `sel` has exactly `clog2(N)` bits; `sel[0]` picks within each adjacent
/// pair at the leaves, `sel[1]` picks between pairs of pairs, and so on:
///
/// ```text
///   N = 4, 1 bit wide:
///
///   d0 ─┐
///       MUX2(sel0) ─┐
///   d1 ─┘           │
///                   MUX2(sel1) ── y        sel = 0 -> d0   1 -> d1
///   d2 ─┐           │                      2 -> d2   3 -> d3
///       MUX2(sel0) ─┘
///   d3 ─┘
/// ```
///
/// When `N` is not a power of two an odd leftover input passes through to
/// the next level unchanged, so a select value `>= N` returns the **last**
/// input (it clamps to `N - 1`).  `(N - 1) * W` cells; no cells for `N = 1`.
pub fn mux_tree(b: &mut NetlistBuilder, inputs: &[Bus], sel: &Bus) -> Bus {
    let n = inputs.len();
    let w = inputs.first().map_or(0, |i| i.len());
    if !b.check_width("mux_tree inputs", n) || !b.check_width("mux_tree width", w) {
        return Vec::new();
    }
    if inputs.iter().any(|i| i.len() != w) {
        b.check_eq("mux_tree input width", w, 0);
        return Vec::new();
    }
    if !b.check_eq("mux_tree select bits", clog2(n), sel.len()) || !b.budget((n - 1).checked_mul(w))
    {
        return Vec::new();
    }
    let mut level: Vec<Bus> = inputs.to_vec();
    for &s in sel {
        let mut next = Vec::with_capacity(level.len().div_ceil(2));
        for pair in level.chunks(2) {
            next.push(match pair {
                [x, y] => b.mux_bus(x, y, s),
                [x] => x.clone(),
                _ => Vec::new(),
            });
        }
        level = next;
    }
    level.into_iter().next().unwrap_or_default()
}

/// Defines module `mux_tree_n{n}_w{w}`: inputs `d0 .. d{n-1}` (width `w`),
/// `sel` (`clog2(n)` bits, absent for `n = 1`), output `y`.
pub fn mux_tree_module(b: &mut NetlistBuilder, n: usize, w: usize) -> String {
    let name = format!("mux_tree_n{n}_w{w}");
    b.define_once(&name, |b| {
        if !b.check_width("mux_tree inputs", n)
            || !b.check_width("mux_tree width", w)
            || !b.budget((n - 1).checked_mul(w))
        {
            return;
        }
        b.define_module(&name, |m| {
            let ins: Vec<Bus> = (0..n).map(|i| m.input(&format!("d{i}"), w)).collect();
            let k = clog2(n);
            let sel = if k > 0 { m.input("sel", k) } else { Vec::new() };
            let y = mux_tree(m, &ins, &sel);
            m.output_bus("y", &y);
        });
    });
    name
}

/// Instance form of [`mux_tree`].
pub fn mux_tree_inst(b: &mut NetlistBuilder, inst: &str, inputs: &[Bus], sel: &Bus) -> Bus {
    let m = mux_tree_module(b, inputs.len(), inputs.first().map_or(0, |i| i.len()));
    // A refused shape (or an already failed builder) allocates nothing for
    // the per-input names: every limit is checked before the work it bounds.
    if !b.is_ok() {
        return Vec::new();
    }
    let names: Vec<String> = (0..inputs.len()).map(|i| format!("d{i}")).collect();
    let mut conns: Vec<(&str, &Bus)> = names.iter().map(String::as_str).zip(inputs).collect();
    if !sel.is_empty() {
        conns.push(("sel", sel));
    }
    let o = b.instance(inst, &m, &conns);
    b.out_bus(&o, "y")
}

// -------------------------------------------------------------------------
// Decoder
// -------------------------------------------------------------------------

/// Binary decoder with enable: output `i` is 1 exactly when `en` and
/// `sel == i`.  Outputs `0 .. n` (`n <= 2^len(sel)`).
///
/// ```text
///   sel(2 bits) en │ y3 y2 y1 y0
///   ───────────────┼──────────────
///        xx     0  │  0  0  0  0
///        00     1  │  0  0  0  1
///        01     1  │  0  0  1  0
///        10     1  │  0  1  0  0
///        11     1  │  1  0  0  0
/// ```
///
/// Each output is an AND of the select bits (true or inverted, matching the
/// output's number) and `en`.  Inverters are shared between outputs.
pub fn decoder_n(b: &mut NetlistBuilder, sel: &Bus, en: Option<Sig>, n: usize) -> Vec<Sig> {
    let bits = sel.len();
    if !b.check_width("decoder select", bits) {
        return Vec::new();
    }
    if bits > MAX_DECODER_BITS {
        b.fail(hnl_builder::BuildError::WidthTooLarge {
            what: "decoder select".into(),
            width: bits,
            max: MAX_DECODER_BITS,
        });
        return Vec::new();
    }
    if n == 0 || n > 1usize << bits {
        b.fail(hnl_builder::BuildError::BadParameter(format!(
            "decoder outputs {n} for {bits} select bits"
        )));
        return Vec::new();
    }
    if !b.budget(n.checked_mul(bits + 1)) {
        return Vec::new();
    }
    let inv: Vec<Sig> = sel.iter().map(|&s| b.not(s)).collect();
    (0..n)
        .map(|i| {
            let mut lits: Vec<Sig> = sel
                .iter()
                .zip(&inv)
                .enumerate()
                .map(|(k, (&t, &f))| if (i >> k) & 1 == 1 { t } else { f })
                .collect();
            if let Some(e) = en {
                lits.push(e);
            }
            b.and_n(&lits)
        })
        .collect()
}

/// Full decoder: `2^len(sel)` outputs.  See [`decoder_n`].
pub fn decoder(b: &mut NetlistBuilder, sel: &Bus, en: Option<Sig>) -> Vec<Sig> {
    // `1 << len` is only evaluated for a sane length: `decoder_n` rejects
    // anything above MAX_DECODER_BITS, so clamp the shift first.
    let n = 1usize << sel.len().min(MAX_DECODER_BITS + 1);
    decoder_n(b, sel, en, n)
}

/// Defines module `decoder_s{bits}` (ports `sel`, `en`; output `y` of
/// `2^bits` bits, bit `i` = "selected `i`").
pub fn decoder_module(b: &mut NetlistBuilder, bits: usize) -> String {
    let name = format!("decoder_s{bits}");
    b.define_once(&name, |b| {
        b.define_module(&name, |m| {
            let sel = m.input("sel", bits);
            let en = m.input_bit("en");
            let y = decoder(m, &sel, Some(en));
            m.output_bus("y", &y);
        });
    });
    name
}

/// Instance form of [`decoder`] (`en = None` ties the enable to 1).
pub fn decoder_inst(b: &mut NetlistBuilder, inst: &str, sel: &Bus, en: Option<Sig>) -> Vec<Sig> {
    let m = decoder_module(b, sel.len());
    let e = match en {
        Some(e) => e,
        None => b.konst(true),
    };
    let o = b.instance(inst, &m, &[("sel", sel), ("en", &one(e))]);
    b.out_bus(&o, "y")
}
