//! # Names: what may be written, and the five spellings (spec section 3)
//!
//! Every identifier in the output is a Verilog **escaped identifier**: a
//! backslash, then the characters, then one whitespace byte.
//!
//! ```text
//!    \rom_data@3 ;          the escape runs to the next whitespace byte,
//!    ^^^^^^^^^^^ ^          so  @  #  .  $  [  ]  ;  need no quoting inside
//!    the identifier          it; the terminator is what ends it
//! ```
//!
//! ## The five spellings
//!
//! `P` is a name from the HNLF grammar `[A-Za-z_][A-Za-z0-9_.$]*`; `n` is a
//! decimal number. The HNLF grammar contains neither `#` nor `@`, so:
//!
//! | Spelling | Names | First `#` or `@` is at |
//! |---|---|---|
//! | `P` | a port, or the module | (there is none) |
//! | `P@n` | bit `n` of a vector input port | `@`, after byte 0 |
//! | `P#n` | the flop or cell with symbol `(P, n)` | `#`, after byte 0 |
//! | `#n` | a flop or cell with no symbol; the tied-off pins `#0`, `#1` | `#`, at byte 0 |
//! | `#ns` | the set strobe of a `DFF_RS` flop with Q id `n` | `#`, at byte 0 |
//!
//! Two different things can therefore never share a spelling, whatever the
//! HNLF names are: a port called `n12`, `wire` or `hnlf_12` is a `P`, and no
//! generated spelling is a `P`.

use hnl_flat::{FlatNetlist, InputPort, Symbol};

use crate::error::VerilogError;

/// Is `name` a legal HNLF name of at most `max_len` bytes?
/// `[A-Za-z_][A-Za-z0-9_.$]*` (hnl-flat spec 2). Used for the module-name
/// override; names inside a netlist are checked by `validate_with`.
pub(crate) fn is_hnlf_name(name: &str, max_len: u64) -> bool {
    let b = name.as_bytes();
    if b.is_empty() || b.len() as u64 > max_len {
        return false;
    }
    let first_ok = b[0].is_ascii_alphabetic() || b[0] == b'_';
    first_ok
        && b[1..]
            .iter()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'$'))
}

/// Can `name` be written as an escaped identifier without it ending early or
/// being corrupted? Every byte must be printable ASCII and not whitespace
/// (0x21 to 0x7E), there must be at least one byte, and the byte must not be
/// a backslash.
///
/// A backslash inside an escaped identifier is legal Verilog, but it is the
/// character that *starts* one; every reader that scans for escapes (and
/// every human) is safer if it never appears inside one, and the HNLF name
/// grammar cannot spell it anyway. Refusing it here makes spec 8 true of the
/// writer alone, not only of `validate_with`.
///
/// This is deliberately **not** the HNLF grammar: it is the *Verilog* side of
/// the question. Whitespace ends an escaped identifier, so one inside a name
/// would end it early (a name `a b` would become the identifier `a` followed
/// by stray text); a newline or a NUL could do worse; a byte above 0x7E is not
/// allowed in an escaped identifier by IEEE 1364. `validate_with` already
/// refuses all of these, and this check is the writer's own, so neither
/// check's weakening can silently open the other.
pub(crate) fn is_escapable(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|c| (0x21..=0x7E).contains(&c) && c != b'\\')
}

/// Check every name the writer will print (spec section 3.1): the top, the
/// module, the ports, then the symbols. `O(total name bytes)`.
pub(crate) fn check_all_escapable(net: &FlatNetlist, module: &str) -> Result<(), VerilogError> {
    if !is_escapable(&net.top) {
        return Err(VerilogError::not_escapable("top", &net.top));
    }
    if !is_escapable(module) {
        return Err(VerilogError::not_escapable("module", module));
    }
    let port_names = net
        .inputs
        .iter()
        .map(|p| &p.name)
        .chain(net.outputs.iter().map(|p| &p.name));
    for name in port_names {
        if !is_escapable(name) {
            return Err(VerilogError::not_escapable("port", name));
        }
    }
    for s in &net.symbols {
        if !is_escapable(&s.name) {
            return Err(VerilogError::not_escapable("symbol", &s.name));
        }
    }
    Ok(())
}

/// One identifier of the output, as data. The emitter turns it into bytes;
/// keeping it a value makes the five spellings a single `match`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ident<'a> {
    /// `P`: a port or the module.
    Plain(&'a str),
    /// `P@n`: input bit `n` of the vector port `P`.
    InputBit(&'a str, u32),
    /// `P#n`: the flop or cell with HNLF symbol `(P, n)`.
    Symbol(&'a str, u32),
    /// `#n`: the flop or cell with id `n` and no symbol; also `#0`, `#1`.
    Generated(u32),
    /// `#ns`: the set strobe of the `DFF_RS` flop whose Q id is `n`.
    Strobe(u32),
}

/// Where each id lives, precomputed once so that spelling an id is a lookup.
///
/// ```text
///   id:        0 1 | 2 .. Q0-1        | Q0 .. C0-1 | C0 .. T-1
///   spelling:  literals | P or P@k    | P#n or #id | P#n or #id
/// ```
pub(crate) struct Resolver<'a> {
    inputs: &'a [InputPort],
    /// For each input bit (index `id - 2`): its port's index.
    bit_port: Vec<u32>,
    /// For each input port: the id of its bit 0.
    port_start: Vec<u32>,
    /// `Q0`: the first flop id.
    q0: u32,
    /// For each flop/cell id (index `id - Q0`): the index of its symbol in
    /// `symbols`, or `NO_SYMBOL`.
    symbol_of: Vec<u32>,
    symbols: &'a [Symbol],
}

const NO_SYMBOL: u32 = u32::MAX;

impl<'a> Resolver<'a> {
    /// Build the tables. The caller has validated `net`, so every width fits
    /// `u32` and every symbol id is in `[Q0, T)`; the sizes are bounded by
    /// the limits (`IB`, `F + C`), so memory is `O(IB + F + C)`.
    pub(crate) fn new(net: &'a FlatNetlist) -> Self {
        let q0 = net.first_flop_id() as u32;
        let mut bit_port: Vec<u32> = Vec::with_capacity(net.input_bits() as usize);
        let mut port_start = Vec::with_capacity(net.inputs.len());
        let mut next = 2u32;
        for (i, p) in net.inputs.iter().enumerate() {
            port_start.push(next);
            bit_port.resize(bit_port.len() + p.width as usize, i as u32);
            next += p.width;
        }
        let state_ids = (net.id_count() - u64::from(q0)) as usize;
        let mut symbol_of = vec![NO_SYMBOL; state_ids];
        for (i, s) in net.symbols.iter().enumerate() {
            // `validate_with` guarantees `s.id` is in `[Q0, T)`.
            if let Some(slot) = symbol_of.get_mut((s.id - q0) as usize) {
                *slot = i as u32;
            }
        }
        Resolver {
            inputs: &net.inputs,
            bit_port,
            port_start,
            q0,
            symbol_of,
            symbols: &net.symbols,
        }
    }

    /// The spelling of the *signal* with id `id`: an input bit, a flop or a
    /// cell. `None` for ids 0 and 1, which are literals in data positions.
    /// The caller has validated that `id < T`.
    pub(crate) fn ident(&self, id: u32) -> Option<Ident<'a>> {
        if id < 2 {
            return None;
        }
        if id < self.q0 {
            let port = self.bit_port[(id - 2) as usize] as usize;
            let p = &self.inputs[port];
            return Some(if p.width == 1 {
                Ident::Plain(&p.name)
            } else {
                Ident::InputBit(&p.name, id - self.port_start[port])
            });
        }
        let sym = self.symbol_of[(id - self.q0) as usize];
        Some(if sym == NO_SYMBOL {
            Ident::Generated(id)
        } else {
            let s = &self.symbols[sym as usize];
            Ident::Symbol(&s.name, s.bit)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hnl_flat::{InputPort, OutputPort};

    fn net_with(top: &str, input: &str, output: &str, symbol: &str) -> FlatNetlist {
        FlatNetlist {
            top: top.into(),
            inputs: vec![InputPort {
                name: input.into(),
                width: 1,
            }],
            outputs: vec![OutputPort {
                name: output.into(),
                bits: vec![2],
            }],
            flops: vec![hnl_flat::Flop {
                kind: hnl_flat::FlopKind::Dff,
                d: 2,
                clk: 2,
                r: None,
                s: None,
            }],
            cells: vec![],
            symbols: vec![Symbol {
                id: 3,
                name: symbol.into(),
                bit: 0,
            }],
        }
    }

    #[test]
    fn escapable_is_printable_ascii_without_whitespace() {
        for ok in ["a", "a.b$c", "#1", "a@b", "~", "!", "wire"] {
            assert!(is_escapable(ok), "{ok:?}");
        }
        for bad in [
            "", " ", "\\", "a\\b", "a b", "a\tb", "a\nb", "a\rb", "\u{0}", "\u{1f}", "\u{7f}", "é",
            "a\u{a0}",
        ] {
            assert!(!is_escapable(bad), "{bad:?}");
        }
    }

    #[test]
    fn the_name_grammar_matches_hnlf() {
        for ok in ["a", "_", "A1", "a.b", "a$", "_$.", "tt_um_x"] {
            assert!(is_hnlf_name(ok, 256), "{ok:?}");
        }
        for bad in ["", "1a", "$a", ".a", "a b", "a#", "a@", "é", "a-b"] {
            assert!(!is_hnlf_name(bad, 256), "{bad:?}");
        }
        assert!(is_hnlf_name(&"a".repeat(256), 256));
        assert!(!is_hnlf_name(&"a".repeat(257), 256));
        assert!(!is_hnlf_name("abcd", 3));
    }

    #[test]
    fn every_name_class_is_checked_and_labelled() {
        // The HNLF validator refuses these first in `write_verilog`, so the
        // writer's own check is exercised directly here.
        let good = net_with("t", "a", "o", "s");
        assert_eq!(check_all_escapable(&good, "m"), Ok(()));
        let cases = [
            (net_with("t b", "a", "o", "s"), "m", "top"),
            (net_with("t", "a", "o", "s"), "m m", "module"),
            (net_with("t", "a b", "o", "s"), "m", "port"),
            (net_with("t", "a", "o b", "s"), "m", "port"),
            (net_with("t", "a", "o", "s b"), "m", "symbol"),
        ];
        for (net, module, what) in cases {
            match check_all_escapable(&net, module) {
                Err(VerilogError::NameNotEscapable { what: w, .. }) => assert_eq!(w, what),
                other => panic!("{what}: {other:?}"),
            }
        }
    }

    #[test]
    fn the_resolver_spells_ids_by_range() {
        let mut net = net_with("t", "a", "o", "s");
        net.inputs.push(InputPort {
            name: "v".into(),
            width: 3,
        });
        // ids: 0 1 | 2 = a | 3,4,5 = v@0..2 | 6 = flop | symbol on the flop.
        net.flops[0].d = 3;
        net.symbols[0].id = 6;
        net.outputs[0].bits = vec![6];
        let r = Resolver::new(&net);
        assert_eq!(r.ident(0), None);
        assert_eq!(r.ident(1), None);
        assert_eq!(r.ident(2), Some(Ident::Plain("a")));
        assert_eq!(r.ident(4), Some(Ident::InputBit("v", 1)));
        assert_eq!(r.ident(6), Some(Ident::Symbol("s", 0)));
        net.symbols.clear();
        let r = Resolver::new(&net);
        assert_eq!(r.ident(6), Some(Ident::Generated(6)));
    }
}
