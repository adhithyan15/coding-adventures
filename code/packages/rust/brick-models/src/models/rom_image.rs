//! # The reference models of `rom-image`
//!
//! The oracle of a ROM brick is the image itself: `data = image[addr]`, and 0 past it.  The image
//! is the brick's parameter, so it is handed to the model as data; nothing here looks at the gates.
//!
//! ## Two views, two styles
//!
//! | name | form | style | used for |
//! |---|---|---|---|
//! | [`RomImageModel`] | `Spec` over `BvDomain` | a sum of products: one address comparator per word | the SAT miter and replay |
//! | [`native`] | plain `u64` | an array read through [`RomModel`] | enumeration |
//!
//! The builder shares multiplexers along the address bits; the `BvDomain` form instead asks, for
//! each non-zero word, "is this the address?" and ORs the answers together:
//!
//! ```text
//!   data = OR over a of ( (addr == a) ? image[a] : 0 )
//! ```
//!
//! [`Fault`] names the three deliberately wrong models (ING05 4.1 sabotage): one word changed, the
//! top address bit ignored, and unprogrammed words reading 1.  "Two images that differ in one word
//! get different module names" is not a model; it is a test.
//!
//! Ports, in order.  Input: `addr[a]`.  Output: `data[d]`.  No state.

/// The image as a function: what this model is a model of.  Re-exported so that the brick's
/// builder file needs to import from this module only.
pub use super::rom_model::RomModel;
use hw_proof::{BvDomain, NativeIo, NativeOut, Spec, SpecIo, SpecOut};

/// This model file and every other model file it imports, as `(name, text)`.
pub const FILES: &[(&str, &str)] = &[
    ("rom_image.rs", include_str!("rom_image.rs")),
    super::rom_model::FILES[0],
];

/// How one wrong model differs from the right one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The right model.
    None,
    /// The word in the middle of the programmed part has its lowest bit flipped.
    OneWordChanged,
    /// The highest address bit is not decoded: the upper half mirrors the lower.
    TopAddressBitIgnored,
    /// Every address past the programmed part reads 1 instead of 0.
    UnlistedReadsOne,
}

/// What a (possibly wrong) model answers at `addr`.
fn answer(rom: &RomModel, fault: Fault, addr: u64) -> u64 {
    match fault {
        Fault::None => rom.read(addr),
        Fault::OneWordChanged => rom.read(addr) ^ u64::from(addr == rom.programmed() / 2),
        Fault::TopAddressBitIgnored => rom.read(addr & ((1u64 << (rom.addr_w() - 1)) - 1)),
        Fault::UnlistedReadsOne => {
            if addr >= rom.programmed() {
                1
            } else {
                rom.read(addr)
            }
        }
    }
}

/// The whole table of a (possibly wrong) model, one word per address.
fn table(rom: &RomModel, fault: Fault) -> Vec<u64> {
    (0..1u64 << rom.addr_w())
        .map(|a| answer(rom, fault, a))
        .collect()
}

/// The `BvDomain` model.
#[derive(Clone, Debug)]
pub struct RomImageModel {
    addr_w: usize,
    data_w: usize,
    table: Vec<u64>,
}

impl RomImageModel {
    /// The right model of `rom`.
    pub fn new(rom: &RomModel) -> RomImageModel {
        RomImageModel::wrong(rom, Fault::None)
    }

    /// A deliberately wrong model.
    pub fn wrong(rom: &RomModel, fault: Fault) -> RomImageModel {
        RomImageModel {
            addr_w: rom.addr_w() as usize,
            data_w: rom.data_w() as usize,
            table: table(rom, fault),
        }
    }
}

impl Spec for RomImageModel {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let addr = &io.inputs[0];
        let zero = d.constant(self.data_w, 0);
        let mut data = zero.clone();
        for (a, &w) in self.table.iter().enumerate() {
            if w == 0 {
                continue;
            }
            let here = d.constant(self.addr_w, a as u128);
            let hit = d.eq(addr, &here);
            let word = d.constant(self.data_w, u128::from(w));
            let term = d.mux(&hit, &word, &zero);
            data = d.or(&data, &term);
        }
        SpecOut {
            outputs: vec![data],
            next: None,
        }
    }
}

/// The plain-integer form (`inputs = [addr]`, no state).
pub fn native(rom: &RomModel) -> impl Fn(&NativeIo) -> NativeOut {
    let rom = rom.clone();
    move |io: &NativeIo| {
        let addr = io.inputs.first().copied().unwrap_or(0);
        NativeOut {
            outputs: vec![rom.read(addr)],
            next: 0,
        }
    }
}
