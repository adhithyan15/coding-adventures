//! # Options and the output budget (spec section 6)
//!
//! The writer has three knobs and every one of them can only make it *more*
//! careful or rename the module:
//!
//! | Field | Default | Meaning |
//! |---|---|---|
//! | `limits` | `Limits::default()` | the netlist must be valid under these (hnl-flat 3.1) |
//! | `max_bytes` | 64 MiB | the Verilog text may not be longer than this |
//! | `module_name` | the HNLF `top` | the name on the `module` line |
//!
//! ## Why there is a budget on the *output*
//!
//! The HNLF reader bounds its *input*. A writer's output can be far larger
//! than the value it came from, because a name of up to 256 bytes is written
//! once for every line that mentions the wire. 100,000 cells with 256-byte
//! symbol names and four inputs each is well over 100 MB. The budget is
//! checked as text is produced, so a hostile value costs at most the budget
//! before it is refused.

use hnl_flat::Limits;

/// Default output budget: 64 MiB, the size of the largest HNLF file.
pub const MAX_BYTES_DEFAULT: u64 = 64 << 20;

/// The largest budget a caller may ask for: 1 GiB.
pub const MAX_BYTES_CEILING: u64 = 1 << 30;

/// Options for [`crate::write_verilog_with`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriteOptions {
    /// Limits the netlist is validated against. Must not exceed
    /// `Limits::CEILING`.
    pub limits: Limits,
    /// Largest output, in bytes. Must not exceed [`MAX_BYTES_CEILING`].
    pub max_bytes: u64,
    /// The module name; `None` uses the netlist's `top`. A name given here
    /// must satisfy the HNLF name grammar.
    pub module_name: Option<String>,
}

impl Default for WriteOptions {
    fn default() -> Self {
        WriteOptions {
            limits: Limits::default(),
            max_bytes: MAX_BYTES_DEFAULT,
            module_name: None,
        }
    }
}
