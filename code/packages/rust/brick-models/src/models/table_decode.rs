//! # The reference model of the address decoders (`port-decoder`, `mmio-decoder`)
//!
//! What a decoder must do is one sentence of interval arithmetic: **line `i` is high exactly when
//! the decoder is enabled and the address lies in range `i`**, and `hit` says whether any line is.
//!
//! ```text
//!   ranges by line:  0: 0x0000..=0x7FFF    1: 0x8000..=0x9FFF    2: 0xF000..=0xF007
//!
//!   addr = 0x8123, en = 1   ->   sel = 0b010, hit = 1
//!   addr = 0xA000, en = 1   ->   sel = 0b000, hit = 0        (a hole in the map)
//!   addr = 0x8123, en = 0   ->   sel = 0b000, hit = 0
//! ```
//!
//! The builder never compares numbers: it ANDs address bits, because every range is an aligned
//! power of two.  This model does not know that.  It compares `first <= addr <= last`.
//!
//! ## Three claims, three ways to say it
//!
//! ING05 asks for three properties, each its own claim over the same netlist.  An equivalence
//! claim compares every output, so each property is stated as a model **in which the property
//! holds by construction**: a netlist equal to that model on every address has the property.
//!
//! | [`Property`] | the model is built so that | obviously true of it |
//! |---|---|---|
//! | `Exact` | each line compares the address with its own range; `hit` is "some range holds" | the map is the table's |
//! | `AtMostOne` | a priority chain picks **one** line number, and line `i` is "that number is `i`" | at most one line is high |
//! | `HitIsOr` | the lines as in `Exact`; `hit` is literally the OR of the line bits | `hit == OR(sel)` |
//!
//! ## The plain-integer form
//!
//! [`native`] sorts the ranges once and finds the one that can contain the address by binary
//! search (a sorted-interval lookup), in `u64`, never touching `BvDomain`.
//!
//! ## The deliberately wrong models
//!
//! [`Fault`] breaks the model the way a decoder is usually broken.  Every fault is rejected by
//! every one of the three claims: the engine must find an address where the netlist disagrees.
//!
//! Ports, in order.  Inputs: `addr[a]`, `en`.  Outputs: `sel[n]`, `hit`.  No state.

use hw_proof::{BvDomain, NativeIo, NativeOut, Spec, SpecIo, SpecOut};

/// This model file and every other model file it imports, as `(name, text)`.
pub const FILES: &[(&str, &str)] = &[("table_decode.rs", include_str!("table_decode.rs"))];

/// The widest address.
pub const MAX_ADDR_W: usize = 16;
/// The most lines a model can state: a port value is a `u64` in the plain-integer form.
pub const MAX_LINES: usize = 64;

/// Which property the model is built around (the table above).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Property {
    /// Every line is exactly its range.
    Exact,
    /// At most one line is high.
    AtMostOne,
    /// `hit == OR(sel)`.
    HitIsOr,
}

/// How a deliberately wrong model differs from the right one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The right model.
    None,
    /// The range of line 0 ends one address early.
    RangeEndOffByOne,
    /// `en` is not looked at.
    EnableIgnored,
    /// `hit` forgets the last line.
    HitFromWrongSubset,
    /// Line 1 also answers for line 0's addresses: two devices share a decode.
    SharedDecode,
}

/// The table as a model sees it: the first and last address of each line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodeTable {
    addr_w: usize,
    lines: Vec<(u64, u64)>,
}

impl DecodeTable {
    /// The table from `(base, size, line)` records.  Total: a record that is empty, outside the
    /// address space, overlapping another, or whose line is out of range or repeated is an `Err`.
    pub fn new(addr_w: usize, records: &[(u64, u64, u64)]) -> Result<DecodeTable, String> {
        if !(1..=MAX_ADDR_W).contains(&addr_w) {
            return Err(format!("addr_w is 1 to {MAX_ADDR_W}"));
        }
        if records.is_empty() || records.len() > MAX_LINES {
            return Err(format!("a table has 1 to {MAX_LINES} records"));
        }
        let mut lines: Vec<Option<(u64, u64)>> = vec![None; records.len()];
        for &(base, size, line) in records {
            let last = size
                .checked_sub(1)
                .and_then(|s| base.checked_add(s))
                .filter(|&l| l < (1u64 << addr_w))
                .ok_or("a range is empty or leaves the address space")?;
            let slot = usize::try_from(line)
                .ok()
                .and_then(|i| lines.get_mut(i))
                .ok_or("a line number is out of range")?;
            if slot.replace((base, last)).is_some() {
                return Err("a line number is used twice".to_string());
            }
        }
        // As many records as lines and no repeat: every line is filled.
        let lines: Vec<(u64, u64)> = lines.into_iter().flatten().collect();
        let mut sorted = lines.clone();
        sorted.sort_unstable();
        if sorted.windows(2).any(|w| w[0].1 >= w[1].0) {
            return Err("two ranges share an address".to_string());
        }
        Ok(DecodeTable { addr_w, lines })
    }

    /// How many lines.
    pub fn lines(&self) -> usize {
        self.lines.len()
    }

    /// Address bits.
    pub fn addr_w(&self) -> usize {
        self.addr_w
    }

    /// The line of `addr`, if any: the last range that starts at or before `addr`, if it still
    /// covers it.  `sorted` is `(first, last, line)` by `first`.
    fn lookup(sorted: &[(u64, u64, usize)], addr: u64) -> Option<usize> {
        let after = sorted.partition_point(|r| r.0 <= addr);
        let (_, last, line) = *sorted.get(after.checked_sub(1)?)?;
        (addr <= last).then_some(line)
    }

    fn sorted(&self) -> Vec<(u64, u64, usize)> {
        let mut v: Vec<(u64, u64, usize)> = self
            .lines
            .iter()
            .enumerate()
            .map(|(i, &(f, l))| (f, l, i))
            .collect();
        v.sort_unstable();
        v
    }
}

/// The `BvDomain` model of one property.
#[derive(Clone, Debug)]
pub struct DecodeModel {
    table: DecodeTable,
    property: Property,
    fault: Fault,
}

impl DecodeModel {
    /// The right model of `property`.
    pub fn new(table: &DecodeTable, property: Property) -> DecodeModel {
        DecodeModel::wrong(table, property, Fault::None)
    }

    /// A deliberately wrong model.
    pub fn wrong(table: &DecodeTable, property: Property, fault: Fault) -> DecodeModel {
        DecodeModel {
            table: table.clone(),
            property,
            fault,
        }
    }
}

impl Spec for DecodeModel {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let addr = &io.inputs[0];
        let w = self.table.addr_w;
        let n = self.table.lines.len();
        let zero = d.constant(1, 0);
        let en = if self.fault == Fault::EnableIgnored {
            d.constant(1, 1)
        } else {
            io.inputs[1].clone()
        };
        // Is the address in range `i`?  `first <= addr` is "not addr < first".
        let mut inside = Vec::with_capacity(n);
        for (i, &(first, last)) in self.table.lines.iter().enumerate() {
            let last = if self.fault == Fault::RangeEndOffByOne && i == 0 {
                // `last - 1`; a one-address range becomes empty (never true).
                last.checked_sub(1).filter(|&l| l >= first)
            } else {
                Some(last)
            };
            let Some(last) = last else {
                inside.push(zero.clone());
                continue;
            };
            let f = d.constant(w, u128::from(first));
            let l = d.constant(w, u128::from(last));
            let below = d.ult(addr, &f);
            let above = d.ult(&l, addr);
            let outside = d.or(&below, &above);
            inside.push(d.not(&outside));
        }
        // The line number the priority chain picks, for `AtMostOne`.
        let idx_w = (usize::BITS - (n - 1).leading_zeros()).max(1) as usize;
        let mut idx = d.constant(idx_w, 0);
        let mut valid = zero.clone();
        for (i, here) in inside.iter().enumerate() {
            let number = d.constant(idx_w, i as u128);
            idx = d.mux(here, &number, &idx);
            valid = d.or(&valid, here);
        }
        let mut sel = Vec::with_capacity(n);
        for (i, here) in inside.iter().enumerate() {
            let raw = if self.property == Property::AtMostOne {
                let number = d.constant(idx_w, i as u128);
                let chosen = d.eq(&idx, &number);
                d.and(&valid, &chosen)
            } else {
                here.clone()
            };
            sel.push(d.and(&en, &raw));
        }
        if self.fault == Fault::SharedDecode && n > 1 {
            let first = sel[0].clone();
            sel[1] = d.or(&sel[1], &first);
        }
        let counted = if self.fault == Fault::HitFromWrongSubset {
            n - 1
        } else {
            n
        };
        let hit = match self.property {
            Property::HitIsOr => {
                let mut any = zero.clone();
                for s in &sel[..counted] {
                    any = d.or(&any, s);
                }
                any
            }
            Property::Exact => {
                let mut any = zero.clone();
                for here in &inside[..counted] {
                    any = d.or(&any, here);
                }
                d.and(&en, &any)
            }
            Property::AtMostOne => {
                let mut v = valid.clone();
                if counted < n {
                    let number = d.constant(idx_w, counted as u128);
                    let dropped = d.eq(&idx, &number);
                    let keep = d.not(&dropped);
                    v = d.and(&v, &keep);
                }
                d.and(&en, &v)
            }
        };
        // Pack the lines into one value, line 0 in bit 0.
        let mut bus = sel[0].clone();
        for s in &sel[1..] {
            bus = d.concat(s, &bus);
        }
        SpecOut {
            outputs: vec![bus, hit],
            next: None,
        }
    }
}

/// The plain-integer oracle (`inputs = [addr, en]`, no state): a sorted-interval lookup.
pub fn native(table: &DecodeTable) -> impl Fn(&NativeIo) -> NativeOut {
    let sorted = table.sorted();
    move |io: &NativeIo| {
        let addr = io.inputs.first().copied().unwrap_or(0);
        let en = io.inputs.get(1).copied().unwrap_or(0) & 1 == 1;
        let line = DecodeTable::lookup(&sorted, addr).filter(|_| en);
        NativeOut {
            outputs: vec![line.map_or(0, |i| 1u64 << i), u64::from(line.is_some())],
            next: 0,
        }
    }
}
