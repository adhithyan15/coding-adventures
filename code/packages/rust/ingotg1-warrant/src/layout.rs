//! # How the machine's records become bits
//!
//! The machine's state and input are records. A circuit has only bits, so the fields are laid
//! out one after another, least significant bit first, in the order of the record:
//!
//! ```text
//!   state (46 bits)   r0 0..8   r1 8..16   r2 16..24   r3 24..32
//!                     moff 32   c 33..39   d 39..45    done 45
//!   input (36 bits)   byte 0..8 g 8..14    y 14..22    f 22..30    t 30..34   lane_id 34..36
//! ```
//!
//! [`crate::document`] refuses a document whose records differ from these two tables, so the
//! wiring of a counterexample back to field names can be trusted.

/// The state record of the document, `(field, width)`.
pub const STATE: [(&str, usize); 8] = [
    ("r0", 8),
    ("r1", 8),
    ("r2", 8),
    ("r3", 8),
    ("moff", 1),
    ("c", 6),
    ("d", 6),
    ("done", 1),
];

/// The input record of the document, `(field, width)`.
pub const INPUTS: [(&str, usize); 6] = [
    ("byte", 8),
    ("g", 6),
    ("y", 8),
    ("f", 8),
    ("t", 4),
    ("lane_id", 2),
];

/// The state record's name.
pub const STATE_RECORD: &str = "LaneState";
/// The input record's name.
pub const INPUT_RECORD: &str = "LaneIn";

/// The number of state bits (the widths of [`STATE`]; a test adds them up).
pub const STATE_BITS: usize = 46;
/// The number of input bits (the widths of [`INPUTS`]).
pub const INPUT_BITS: usize = 36;

/// The value of each field of `fields` in `bits` (least significant first). A bit past the
/// end of `bits` reads as 0.
pub fn unpack(fields: &[(&str, usize)], bits: &[bool]) -> Vec<u32> {
    let mut at = 0;
    fields
        .iter()
        .map(|&(_, w)| {
            let v = (0..w).fold(0u32, |v, i| {
                v | (u32::from(bits.get(at + i).copied().unwrap_or(false)) << i)
            });
            at += w;
            v
        })
        .collect()
}

/// The bits of `values`, field by field: the inverse of [`unpack`].
pub fn pack(fields: &[(&str, usize)], values: &[u32]) -> Vec<bool> {
    fields
        .iter()
        .zip(values)
        .flat_map(|(&(_, w), &v)| (0..w).map(move |i| (v >> i) & 1 == 1))
        .collect()
}
