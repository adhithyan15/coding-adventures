//! Independent bit-level statement registered by SAFEX09 as
//! `safex-scalar-range-bits-v1` version 1.
//!
//! This model describes the result code directly from unsigned input bits; it
//! does not parse or reuse the production helper's AST/WIR.

use bit_blaster::aig::Aig;
use bit_blaster::bv::{self, BitVec};
use coding_adventures_warrant_ir::sym::{SymVal, SymbolicError};

pub(super) fn scalar_range_model(aig: &mut Aig, args: &[SymVal]) -> Result<SymVal, SymbolicError> {
    let value = args[0].to_bits()?;
    let start = args[1].to_bits()?;
    let end = args[2].to_bits()?;

    let below = bv::ult(aig, &value, &start);
    let above = bv::ugt(aig, &value, &end);
    let inside = !aig.or(below, above);
    let above_selected = aig.and(!below, above);
    let mut result = vec![inside, above_selected];
    result.resize(8, bit_blaster::aig::Edge::FALSE);
    Ok(SymVal::Bits(BitVec { bits: result }))
}
