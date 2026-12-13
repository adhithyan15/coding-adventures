//! # Options and the output budget (spec section 6)
//!
//! The writer has four knobs and every one of them can only make it *more*
//! careful or rename the module:
//!
//! | Field | Default | Meaning |
//! |---|---|---|
//! | `limits` | `Limits::default()` | the netlist must be valid under these (hnl-flat 3.1) |
//! | `max_bytes` | 64 MiB | the Verilog text may not be longer than this |
//! | `module_name` | the HNLF `top` | the name on the `module` line |
//! | `strict_async` | `false` | refuse any `R`/`S` that is not hazard-free (spec 2.2) |
//!
//! ## Why `strict_async` is opt-in
//!
//! HNLF is a *zero-delay* format: a reset that is the AND of two inputs is
//! perfectly valid. An event simulator, though, may show a zero-width pulse
//! on such a reconvergent cone, and the `always @(posedge ck or posedge r)`
//! block then loads `D` with no clock. A fabricated chip has the same hazard
//! with real glitches. `strict_async` turns the hazard into an error for
//! callers who are heading to silicon; it is off by default so that the
//! output (and the committed goldens) for every other caller is unchanged.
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
    /// Refuse a netlist whose asynchronous `R` or `S` pin is not provably
    /// glitch-free: each must be a constant tie, a primary-input bit, or a
    /// chain of `BUF`/`NOT` cells from a **single** primary-input bit; and a
    /// `DFF_RS` must not take `R` and `S` from the same input bit. Failing
    /// is [`crate::VerilogError::AsyncNotHazardFree`]. Default `false`.
    pub strict_async: bool,
}

impl Default for WriteOptions {
    fn default() -> Self {
        WriteOptions {
            limits: Limits::default(),
            max_bytes: MAX_BYTES_DEFAULT,
            module_name: None,
            strict_async: false,
        }
    }
}
