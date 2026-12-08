//! # The limits an import enforces, and what they bound
//!
//! `hnl-aig` is handed a [`hnl_flat::FlatNetlist`] *value*. The value may have
//! come from the reader (which already enforced the reader limits) or from
//! hostile code that built it by hand. Either way the importer does not trust
//! it: it checks every count against an [`ImportLimits`] **before it
//! allocates anything that scales with that count**.
//!
//! ## The two policies
//!
//! | policy | what it is | counts |
//! |---|---|---|
//! | [`ImportLimits::default`] | the reader policy of `hnl-flat`, plus an AIG budget | 100,000 flops, 100,000 cells, 65,536 bits |
//! | [`ImportLimits::CEILING`] | the format itself (`hnl_flat::Limits::CEILING`) | 1,048,576 flops, 4,194,304 cells |
//!
//! A caller may raise a limit up to its ceiling and no further
//! ([`ImportLimits::validate`] refuses anything above, so every bound in the
//! README audit has a fixed worst case).
//!
//! ## The AIG budget
//!
//! The counts of the *input* do not bound the size of the *output*: one
//! `XOR3` cell is six AND nodes, one flop adds up to four more. So there is a
//! separate budget, [`ImportLimits::max_ands`], checked after every cell and
//! flop, which bounds the AIG itself (and with it the structural-hash table
//! that `bit_blaster::Aig` keeps). Work is bounded the same way: the importer
//! makes at most 9 `Aig::and` calls per cell and 6 per flop.
//!
//! ```text
//!   nodes <= 1 (constant) + IB + F + max_ands + 6 (overshoot of one cell)
//! ```
//!
//! At the default 2,097,152 ANDs the AIG is about 150 MB at its very worst
//! (16-byte node, a hash-table entry of about 40 bytes, vector doubling); the
//! worst case table in the README measures it. At the ceiling (8,388,608) a
//! worst-case design needs about 0.6 GB, which is why the ceiling is opt-in.

use crate::error::ImportError;
use hnl_flat::Limits;

/// Limits on a design handed to [`crate::import_with`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImportLimits {
    /// Most ports, in each direction.
    pub max_ports: u64,
    /// Widest port (input or output).
    pub max_port_width: u64,
    /// Most input bits, and most output bits.
    pub max_bits: u64,
    /// Most flops.
    pub max_flops: u64,
    /// Most cells.
    pub max_cells: u64,
    /// Most symbols.
    pub max_symbols: u64,
    /// Most AND nodes in the finished AIG.
    pub max_ands: u64,
}

impl ImportLimits {
    /// The hard ceilings: the format's own (`hnl_flat::Limits::CEILING`) and
    /// an AIG budget of 2^23 AND nodes.
    pub const CEILING: ImportLimits = ImportLimits {
        max_ports: Limits::CEILING.max_ports,
        max_port_width: Limits::CEILING.max_port_width,
        max_bits: Limits::CEILING.max_bits,
        max_flops: Limits::CEILING.max_flops,
        max_cells: Limits::CEILING.max_cells,
        max_symbols: Limits::CEILING.max_symbols,
        max_ands: 1 << 23,
    };

    /// Build an `ImportLimits`, refusing any field above its ceiling.
    pub fn new(
        max_ports: u64,
        max_port_width: u64,
        max_bits: u64,
        max_flops: u64,
        max_cells: u64,
        max_symbols: u64,
        max_ands: u64,
    ) -> Result<ImportLimits, ImportError> {
        let l = ImportLimits {
            max_ports,
            max_port_width,
            max_bits,
            max_flops,
            max_cells,
            max_symbols,
            max_ands,
        };
        l.validate()?;
        Ok(l)
    }

    /// Refuse a value with any field above its ceiling. The error names the
    /// field.
    pub fn validate(&self) -> Result<(), ImportError> {
        let c = ImportLimits::CEILING;
        let fields: [(&'static str, u64, u64); 7] = [
            ("max_ports", self.max_ports, c.max_ports),
            ("max_port_width", self.max_port_width, c.max_port_width),
            ("max_bits", self.max_bits, c.max_bits),
            ("max_flops", self.max_flops, c.max_flops),
            ("max_cells", self.max_cells, c.max_cells),
            ("max_symbols", self.max_symbols, c.max_symbols),
            ("max_ands", self.max_ands, c.max_ands),
        ];
        for (field, value, ceiling) in fields {
            if value > ceiling {
                return Err(ImportError::LimitAboveCeiling { field });
            }
        }
        Ok(())
    }
}

impl Default for ImportLimits {
    /// The reader policy of `hnl-flat` (`Limits::default()`), and an AIG
    /// budget of 2^21 AND nodes.
    fn default() -> Self {
        ImportLimits {
            max_ports: 1_024,
            max_port_width: 4_096,
            max_bits: 65_536,
            max_flops: 100_000,
            max_cells: 100_000,
            max_symbols: 200_000,
            max_ands: 1 << 21,
        }
    }
}
