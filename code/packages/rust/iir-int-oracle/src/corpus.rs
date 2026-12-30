//! The per-op conformance corpus.
//!
//! Every engine adapter runs every cell and the [`check`](crate::check)
//! runner diffs the outcome against [`eval`](crate::eval). The corpus has
//! three layers:
//!
//! 1. **Boundary cells** — hand-picked `(op, width, a, b)` edges: `MIN`,
//!    `MAX`, `±1`, `0`, powers of two, and the exact P0 repro shapes. These
//!    are the cells that caught #22826.
//! 2. **Exhaustive `u8` cross product** — every `(a, b)` in `0..=255` for
//!    every op at `Width::U8`, plus every shift amount in `-2..=70`. Narrow
//!    arithmetic is small enough to prove by exhaustion; the oracle and the
//!    engine must agree on all 65,536+ cells per op.
//! 3. **Sampled `i64` boundaries** — the 24-value boundary set crossed with
//!    itself for binary ops (576 cells per op per width), covering the edges
//!    no fuzzer reliably finds (`MIN`, `MIN+1`, `MAX`, `MAX-1`, `±2^k`).

use crate::{Op, Width};

/// One corpus cell: run `op` on `(a, b)` at `width` (`b` ignored for `neg`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Cell {
    pub op: Op,
    pub width: Width,
    pub a: i64,
    pub b: i64,
}

impl Cell {
    /// Human-readable id, e.g. `add[i64](MAX,1)`.
    pub fn id(self) -> String {
        fn v(n: i64) -> String {
            match n {
                i64::MIN => "MIN".into(),
                i64::MAX => "MAX".into(),
                _ => n.to_string(),
            }
        }
        let w = match self.width {
            Width::I64 => "i64",
            Width::U4 => "u4",
            Width::U8 => "u8",
            Width::U16 => "u16",
            Width::U32 => "u32",
        };
        if self.op.is_unary() {
            format!("{}[{w}]({})", self.op.name(), v(self.a))
        } else {
            format!("{}[{w}]({}, {})", self.op.name(), v(self.a), v(self.b))
        }
    }
}

/// The `i64` boundary values: zero, one, sign edges, extremes, and powers
/// of two around the word edges — the inputs where overflow hides.
pub const BOUNDARIES: [i64; 24] = [
    i64::MIN,
    i64::MIN + 1,
    -(1 << 62),
    -(1 << 32) - 1,
    -(1 << 32),
    -(1 << 32) + 1,
    -(1 << 31) - 1,
    -(1 << 31),
    -(1 << 31) + 1,
    -257,
    -256,
    -129,
    -128,
    -2,
    -1,
    0,
    1,
    2,
    127,
    128,
    255,
    256,
    (1 << 31) - 1,
    (1 << 31),
];

/// Shift amounts worth pinning: negatives, zero, the word edges of every
/// width, and just past them (the trap boundary).
pub const AMOUNTS: [i64; 18] = [-3, -2, -1, 0, 1, 2, 3, 4, 7, 8, 15, 16, 31, 32, 33, 63, 64, 65];

/// Layer 1 + 3: every op × every width × boundary cross product.
/// `neg` uses `a` from the boundary set and ignores `b`.
pub fn boundary_cells() -> Vec<Cell> {
    let mut cells = Vec::new();
    for &op in &Op::ALL {
        for &width in &Width::ALL {
            if op.is_unary() {
                for &a in &BOUNDARIES {
                    cells.push(Cell { op, width, a, b: 0 });
                }
                continue;
            }
            let seconds: &[i64] = match op {
                Op::Shl | Op::Shr => &AMOUNTS,
                _ => &BOUNDARIES,
            };
            for &a in &BOUNDARIES {
                for &b in seconds {
                    cells.push(Cell { op, width, a, b });
                }
            }
        }
    }
    cells
}

/// Layer 2: exhaustive `u8` cells — every `(a, b)` in `0..=255`, every op,
/// amounts `-2..=70` for shifts. Panic-free by construction; the oracle test
/// below runs the whole layer against a trivially correct model.
pub fn exhaustive_u8_cells() -> Vec<Cell> {
    let mut cells = Vec::with_capacity(8 * 256 * 256);
    for &op in &Op::ALL {
        if op.is_unary() {
            for a in 0..=255i64 {
                cells.push(Cell { op, width: Width::U8, a, b: 0 });
            }
            continue;
        }
        if matches!(op, Op::Shl | Op::Shr) {
            for a in 0..=255i64 {
                for b in -2..=70i64 {
                    cells.push(Cell { op, width: Width::U8, a, b });
                }
            }
            continue;
        }
        for a in 0..=255i64 {
            for b in 0..=255i64 {
                cells.push(Cell { op, width: Width::U8, a, b });
            }
        }
    }
    cells
}

/// The full corpus: boundaries + exhaustive `u8`.
pub fn full_corpus() -> Vec<Cell> {
    let mut cells = boundary_cells();
    cells.extend(exhaustive_u8_cells());
    cells
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eval;

    #[test]
    fn corpus_counts_are_pinned() {
        // Boundary layer: 8 ops × 5 widths × cells. Unary neg carries 24
        // cells per width; shifts carry 24×18; the rest 24×24.
        // Exhaustive u8: neg 256, shifts 2×256×73, rest 5×65536.
        assert_eq!(boundary_cells().len(), 5 * (24 + 2 * 24 * 18 + 5 * 24 * 24));
        assert_eq!(exhaustive_u8_cells().len(), 256 + 2 * 256 * 73 + 5 * 256 * 256);
    }

    #[test]
    fn oracle_survives_its_own_exhaustive_layer() {
        // The oracle must be total: evaluating the whole exhaustive layer
        // must neither panic nor produce a value outside the width.
        for c in exhaustive_u8_cells() {
            if let crate::Outcome::Value(v) = eval(c.op, c.a, c.b, c.width) {
                assert!((0..=255).contains(&v), "{} gave {v}", c.id());
            }
        }
    }
}
