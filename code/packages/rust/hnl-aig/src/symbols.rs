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
//! No string is copied. The view is a `Vec<(u64, u32)>` of
//! `(fingerprint, symbol index)`, 16 bytes per symbol (at most `max_symbols`).
//! The fingerprint is a word-at-a-time multiplicative hash of `(name, bit)`,
//! computed in the same single pass that checks the name grammar.
//!
//! * The sort key is the fingerprint, so sorting compares two `u64`s, never
//!   name bytes (the standard unstable sort: in place, bounded recursion
//!   depth, `O(N log N)`).
//! * Only *equal-fingerprint runs* are then sorted by the full borrowed
//!   `(name, bit)`, and duplicates are detected by full byte comparison
//!   inside a run. A fingerprint is never trusted: two different symbols with
//!   the same fingerprint are told apart by their bytes, and two equal
//!   symbols are always in the same run (equal bytes, equal fingerprint).
//! * An adversary who finds fingerprint collisions can only push the cost
//!   back to a full-comparison sort of the colliding run: `O(N log N)`
//!   comparisons of at most `max_name_len` bytes, still bounded.
//! * A lookup hashes the query, binary-searches the fingerprints and then the
//!   (usually length-1) run by full compare: `O(log N)`.
//!
//! Counts and name lengths are checked before the sort.
//!
//! ## Metering the work
//!
//! The bounds above are claims about *how much work* building a view does, so
//! they can be checked by counting that work, not by timing it (a stopwatch on
//! a shared machine measures the machine). [`StateSymbols::new_metered`] takes
//! a [`SymbolMeter`] and reports every unit as it is spent:
//!
//! | unit | where it is spent | bound for `N` symbols with `B` name bytes |
//! |---|---|---|
//! | name bytes read | the grammar scan and the fingerprint, one read each | exactly `2 B` |
//! | key comparisons | the fingerprint sort, then the scan for equal runs | `N - 1` for the scan plus the sort's `O(N log N)` |
//! | full-name comparisons | sorting and duplicate-checking equal-fingerprint runs only | `0` while no two fingerprints collide |
//!
//! [`StateSymbols::new`] passes `()`, whose methods are empty: the calls are
//! inlined away (valgrind counts the same instructions for the view with the
//! meter calls in place and with them deleted). A test passes a
//! [`SymbolCost`] and asserts the bounds; the numbers are the same on every
//! machine and every run, because the sort is deterministic and the library
//! reads no clock.

use crate::error::ImportError;
use crate::limits::ImportLimits;
use hnl_flat::{escape_token, FlatNetlist};

/// Where [`StateSymbols::new_metered`] reports the work it does, unit by
/// unit (see "Metering the work" in the module documentation).
///
/// Every method has an empty default body, so a meter overrides only what
/// it wants to count, and `()` (what [`StateSymbols::new`] passes) counts
/// nothing at no cost: the compiler sees an empty call and removes it.
///
/// The meter only observes. It cannot change the result, refuse a symbol or
/// stop the build of the view.
pub trait SymbolMeter {
    /// `bytes` name bytes were read (by the grammar scan or by the
    /// fingerprint).
    fn name_bytes(&mut self, bytes: u64) {
        let _ = bytes;
    }
    /// Two `(fingerprint, index)` keys were compared: a step of the sort, or
    /// of the scan for runs of equal fingerprints.
    fn key_compare(&mut self) {}
    /// Two symbols were compared by their full `(name, bit)`: only inside a
    /// run of equal fingerprints.
    fn name_compare(&mut self) {}
}

/// Counts nothing: what [`StateSymbols::new`] uses.
impl SymbolMeter for () {}

/// A [`SymbolMeter`] that adds every unit up. Plain counters, no clock.
///
/// ```
/// use hnl_aig::{ImportLimits, StateSymbols, SymbolCost};
/// use hnl_flat::{FlatNetlist, Flop, FlopKind, InputPort, Symbol};
///
/// let net = FlatNetlist {
///     top: "t".into(),
///     inputs: vec![InputPort { name: "clk".into(), width: 1 }],
///     flops: vec![Flop { kind: FlopKind::Dff, d: 3, clk: 2, r: None, s: None }],
///     symbols: vec![Symbol { id: 3, name: "acc".into(), bit: 0 }],
///     ..FlatNetlist::default()
/// };
/// let mut cost = SymbolCost::default();
/// let view = StateSymbols::new_metered(&net, &ImportLimits::default(), &mut cost).unwrap();
/// assert_eq!(view.get("acc", 0), Ok(0));
/// // "acc" read twice (grammar, fingerprint); one symbol needs no comparison
/// assert_eq!(cost, SymbolCost { name_bytes: 6, key_compares: 0, name_compares: 0 });
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SymbolCost {
    /// Name bytes read.
    pub name_bytes: u64,
    /// Fingerprint-key comparisons.
    pub key_compares: u64,
    /// Full `(name, bit)` comparisons.
    pub name_compares: u64,
}

impl SymbolMeter for SymbolCost {
    fn name_bytes(&mut self, bytes: u64) {
        self.name_bytes += bytes;
    }
    fn key_compare(&mut self) {
        self.key_compares += 1;
    }
    fn name_compare(&mut self) {
        self.name_compares += 1;
    }
}

/// A checked, borrowed view of the symbols of one netlist. Build it once,
/// look up many times.
#[derive(Debug)]
pub struct StateSymbols<'a> {
    net: &'a FlatNetlist,
    /// `(fingerprint, symbol index)`, sorted by fingerprint, and inside a run
    /// of equal fingerprints by the full `(name, bit)`.
    order: Vec<(u64, u32)>,
    q0: u64,
    c0: u64,
}

/// Bytes allowed in a name after the first: `[A-Za-z0-9_.$]`.
const REST_OK: [bool; 256] = {
    let mut t = [false; 256];
    let mut i = 0;
    while i < 256 {
        let b = i as u8;
        t[i] = b.is_ascii_alphanumeric() || b == b'_' || b == b'.' || b == b'$';
        i += 1;
    }
    t
};

/// Is `name` a legal HNLF name, `[A-Za-z_][A-Za-z0-9_.$]*` (not empty)? One
/// scan of exactly `name.len()` bytes; callers check the length first.
///
/// The scan has no early exit: every byte is looked up and the answers are
/// ANDed. An early exit (`all`) saves nothing on a legal name, which is
/// read to its end either way, and its loop needs a branch per byte whose
/// machine code depended on where the function was inlined: with the table
/// address kept in a register it was 5 instructions a byte, with it reloaded
/// 6. Without the branch the compiler unrolls the loop, and building the
/// symbol view takes about a third fewer instructions than with `all`
/// (valgrind, 200,000 names of 256 bytes: 427 million down to 291 million).
pub(crate) fn legal_name(name: &[u8]) -> bool {
    let first = matches!(name.first(), Some(b) if b.is_ascii_alphabetic() || *b == b'_');
    first
        && name[1..]
            .iter()
            .fold(true, |ok, &b| ok & REST_OK[b as usize])
}

/// A 64-bit fingerprint of `(name, bit)`, eight bytes per step. It is a sort
/// key and a hash, never a proof of equality.
fn fingerprint(name: &[u8], bit: u32) -> u64 {
    const K: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut h = 0xCBF2_9CE4_8422_2325u64 ^ u64::from(bit).wrapping_mul(K);
    // `as_chunks::<8>` splits `name` into whole 8-byte words and a tail of
    // fewer than eight bytes, with the word size checked by the compiler.
    let (words, rest) = name.as_chunks::<8>();
    for word in words {
        let w = u64::from_le_bytes(*word);
        h = (h ^ w).wrapping_mul(K);
        h ^= h >> 29;
    }
    // The tail (under eight bytes) and the length, so "a" and "a\0..." differ.
    let tail = rest
        .iter()
        .fold(name.len() as u64, |w, &b| (w << 8) | u64::from(b));
    h = (h ^ tail).wrapping_mul(K);
    h ^ (h >> 32)
}

impl<'a> StateSymbols<'a> {
    /// Check every symbol of `net` against HNLF 1.7 and `limits`.
    pub fn new(net: &'a FlatNetlist, limits: &ImportLimits) -> Result<Self, ImportError> {
        Self::new_metered(net, limits, &mut ())
    }

    /// [`new`](Self::new), reporting the work it does to `meter` (see
    /// [`SymbolMeter`]). Same checks, same result, same order of refusals.
    pub fn new_metered<M: SymbolMeter + ?Sized>(
        net: &'a FlatNetlist,
        limits: &ImportLimits,
        meter: &mut M,
    ) -> Result<Self, ImportError> {
        let (mut order, name_bytes) = checked_fingerprints(net, limits)?;
        // Every accepted name was read twice, to its end: by the grammar
        // scan and by the fingerprint. (Reported as totals, so that the
        // per-symbol loop stays out of the generic code: one copy of it,
        // whatever the meter.)
        meter.name_bytes(name_bytes);
        meter.name_bytes(name_bytes);
        // The same algorithm as `sort_unstable()` (which compares with `<`
        // too), with each comparison counted.
        order.sort_unstable_by(|a, b| {
            meter.key_compare();
            a.cmp(b)
        });
        // Equal fingerprints: order the run by the real bytes, then look for
        // equal neighbours. (Equal symbols always share a run.)
        let key = |k: u32| {
            let s = &net.symbols[k as usize];
            (s.name.as_str(), s.bit)
        };
        let mut start = 0;
        while start < order.len() {
            let mut end = start + 1;
            while end < order.len() && {
                meter.key_compare();
                order[end].0 == order[start].0
            } {
                end += 1;
            }
            if end - start > 1 {
                order[start..end].sort_by(|a, b| {
                    meter.name_compare();
                    key(a.1).cmp(&key(b.1))
                });
                if let Some(w) = order[start..end].windows(2).find(|w| {
                    meter.name_compare();
                    key(w[0].1) == key(w[1].1)
                }) {
                    let s = &net.symbols[w[0].1 as usize];
                    return Err(ImportError::DuplicateSymbol {
                        name: escape_token(s.name.as_bytes()),
                        bit: s.bit,
                    });
                }
            }
            start = end;
        }
        // `checked_fingerprints` has bounded the ports: no overflow here.
        let (q0, c0) = (net.first_flop_id(), net.first_cell_id());
        Ok(StateSymbols { net, order, q0, c0 })
    }

    /// Number of flops of the netlist this view was built from.
    pub(crate) fn flop_count(&self) -> usize {
        self.net.flops.len()
    }

    /// The flop index (position in `s` and `d` of the cut) of the symbol
    /// `(name, bit)`. Fails if the pair does not exist or names a cell.
    pub fn get(&self, name: &str, bit: u32) -> Result<usize, ImportError> {
        let fp = fingerprint(name.as_bytes(), bit);
        let lo = self.order.partition_point(|e| e.0 < fp);
        let hi = lo + self.order[lo..].partition_point(|e| e.0 == fp);
        let run = &self.order[lo..hi];
        let at = run.binary_search_by(|&(_, k)| {
            let s = &self.net.symbols[k as usize];
            (s.name.as_str(), s.bit).cmp(&(name, bit))
        });
        let Ok(at) = at else {
            return Err(ImportError::SymbolNotFound {
                name: escape_token(name.as_bytes()),
                bit,
            });
        };
        let id = self.net.symbols[run[at].1 as usize].id;
        if u64::from(id) >= self.c0 {
            return Err(ImportError::SymbolNotState { id });
        }
        Ok((u64::from(id) - self.q0) as usize)
    }
}

/// Every check of HNLF 1.7 that needs no sort, in symbol order, and the
/// unsorted `(fingerprint, index)` keys of the symbols that pass them, with
/// the total bytes of their names. Not generic: the meter only sees the
/// total (see [`StateSymbols::new_metered`]).
fn checked_fingerprints(
    net: &FlatNetlist,
    limits: &ImportLimits,
) -> Result<(Vec<(u64, u32)>, u64), ImportError> {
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
    let t = net.id_count();
    let mut prev: Option<u32> = None;
    let mut name_bytes = 0u64;
    // Allocated once, when the first symbol has passed every check.
    let mut order: Vec<(u64, u32)> = Vec::new();
    for (k, sym) in net.symbols.iter().enumerate() {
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
        if order.is_empty() {
            order.reserve_exact(net.symbols.len());
        }
        order.push((fingerprint(sym.name.as_bytes(), sym.bit), k as u32));
        name_bytes += sym.name.len() as u64;
    }
    Ok((order, name_bytes))
}

/// One-shot lookup with the default limits: [`StateSymbols::new`] then
/// [`StateSymbols::get`]. For many lookups build a [`StateSymbols`] once.
pub fn state_index(net: &FlatNetlist, name: &str, bit: u32) -> Result<usize, ImportError> {
    StateSymbols::new(net, &ImportLimits::default())?.get(name, bit)
}
