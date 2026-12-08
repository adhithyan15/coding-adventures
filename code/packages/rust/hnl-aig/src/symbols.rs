//! # Resolving state through symbols, failing closed
//!
//! A proof's abstraction function names architectural state by symbol
//! (`("acc", 2)` is bit 2 of the accumulator) and needs the flop index that
//! symbol stands for. HNLF section 1.7 says what a *valid* symbol table is;
//! this module resolves a name only against a table that really is valid, and
//! it checks that itself (it does not trust the reader or `validate`).
//!
//! ```text
//!   FlatNetlist.symbols  --StateSymbols::new-->  checked, sorted view (borrowed)
//!                                                     |
//!                                  get("acc", 2) -----+--> Ok(flop index) | Err(..)
//! ```
//!
//! What is refused (one [`ImportError`] variant each):
//!
//! | rule (HNLF 1.7) | variant |
//! |---|---|
//! | symbol id in `[Q0, T)` | `SymbolIdOutOfRange` |
//! | ids strictly increasing (so at most one symbol per id) | `SymbolOrder` |
//! | name `[A-Za-z_][A-Za-z0-9_.$]*`, at most `max_name_len` bytes | `BadSymbolName`, `SymbolNameTooLong` |
//! | bit below `max_port_width` | `SymbolBitOutOfRange` |
//! | `(name, bit)` unique | `DuplicateSymbol` |
//! | the resolved id is a flop `[Q0, C0)`, not a cell | `SymbolNotState` |
//! | the pair exists | `SymbolNotFound` |
//!
//! ## Bounds
//!
//! No string is copied: the view is a `Vec<u32>` of symbol indices (at most
//! `max_symbols`, 4 bytes each) sorted by the *borrowed* `(name, bit)` with
//! the standard stable sort (non-recursive, `O(N log N)` comparisons of at
//! most `max_name_len` bytes). Counts and name lengths are checked before the
//! sort. A lookup is a binary search: `O(log N)`.

use crate::error::ImportError;
use crate::limits::ImportLimits;
use hnl_flat::{escape_token, FlatNetlist};

/// A checked, borrowed view of the symbols of one netlist. Build it once,
/// look up many times.
#[derive(Debug)]
pub struct StateSymbols<'a> {
    net: &'a FlatNetlist,
    /// Symbol indices sorted by `(name, bit)`.
    order: Vec<u32>,
    q0: u64,
    c0: u64,
}

fn legal_name(name: &[u8]) -> bool {
    let first = matches!(name.first(), Some(b) if b.is_ascii_alphabetic() || *b == b'_');
    first
        && name
            .iter()
            .skip(1)
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'$'))
}

impl<'a> StateSymbols<'a> {
    /// Check every symbol of `net` against HNLF 1.7 and `limits`.
    pub fn new(net: &'a FlatNetlist, limits: &ImportLimits) -> Result<Self, ImportError> {
        limits.validate()?;
        let too = |what: &'static str, got: u64, max: u64| ImportError::TooLarge { what, got, max };
        let (pi, n) = (net.inputs.len() as u64, net.symbols.len() as u64);
        if pi > limits.max_ports {
            return Err(too("input ports", pi, limits.max_ports));
        }
        if n > limits.max_symbols {
            return Err(too("symbols", n, limits.max_symbols));
        }
        // Widths are u32 and there are at most `max_ports` ports: no overflow.
        let q0 = net.first_flop_id();
        let c0 = net.first_cell_id();
        let t = net.id_count();
        let mut prev: Option<u32> = None;
        for sym in &net.symbols {
            if u64::from(sym.id) < q0 || u64::from(sym.id) >= t {
                return Err(ImportError::SymbolIdOutOfRange { id: sym.id });
            }
            if prev.is_some_and(|p| sym.id <= p) {
                return Err(ImportError::SymbolOrder { id: sym.id });
            }
            prev = Some(sym.id);
            if sym.name.len() as u64 > limits.max_name_len {
                return Err(ImportError::SymbolNameTooLong { id: sym.id });
            }
            if !legal_name(sym.name.as_bytes()) {
                return Err(ImportError::BadSymbolName { id: sym.id });
            }
            if u64::from(sym.bit) >= limits.max_port_width {
                return Err(ImportError::SymbolBitOutOfRange {
                    id: sym.id,
                    bit: sym.bit,
                });
            }
        }
        let key = |k: u32| {
            let s = &net.symbols[k as usize];
            (s.name.as_str(), s.bit)
        };
        let mut order: Vec<u32> = (0..net.symbols.len() as u32).collect();
        order.sort_by(|&a, &b| key(a).cmp(&key(b)));
        if let Some(w) = order.windows(2).find(|w| key(w[0]) == key(w[1])) {
            let s = &net.symbols[w[0] as usize];
            return Err(ImportError::DuplicateSymbol {
                name: escape_token(s.name.as_bytes()),
                bit: s.bit,
            });
        }
        Ok(StateSymbols { net, order, q0, c0 })
    }

    /// The flop index (position in `s` and `d` of the cut) of the symbol
    /// `(name, bit)`. Fails if the pair does not exist or names a cell.
    pub fn get(&self, name: &str, bit: u32) -> Result<usize, ImportError> {
        let at = self.order.binary_search_by(|&k| {
            let s = &self.net.symbols[k as usize];
            (s.name.as_str(), s.bit).cmp(&(name, bit))
        });
        let Ok(at) = at else {
            return Err(ImportError::SymbolNotFound {
                name: escape_token(name.as_bytes()),
                bit,
            });
        };
        let id = self.net.symbols[self.order[at] as usize].id;
        if u64::from(id) >= self.c0 {
            return Err(ImportError::SymbolNotState { id });
        }
        Ok((u64::from(id) - self.q0) as usize)
    }
}

/// One-shot lookup with the default limits: [`StateSymbols::new`] then
/// [`StateSymbols::get`]. For many lookups build a [`StateSymbols`] once.
pub fn state_index(net: &FlatNetlist, name: &str, bit: u32) -> Result<usize, ImportError> {
    StateSymbols::new(net, &ImportLimits::default())?.get(name, bit)
}
