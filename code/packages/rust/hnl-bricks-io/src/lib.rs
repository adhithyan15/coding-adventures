//! # hnl-bricks-io: timing and peripheral bricks
//!
//! The family of bricks that talk to the world outside a chip: ports, and the clock-driven
//! sequences of a video signal, a serial line, a timer.  ING05 section 3 plans the whole family
//! (`uart-tx`, `pwm`, `watchdog`, ...).  So far it holds `vga-timing` (slice B14), the line and frame
//! counters that make `hsync`, `vsync` and `active`, and the three port bricks of slice B4:
//! **`port-latch`** (an output register), **`input-sync`** (the two-flop synchroniser) and
//! **`gpio`** (both, plus a direction register and a small register map).  Slice B9 adds
//! **`reset-sync`**: assert a reset at once, release it on a clock edge.  Slice B6 adds
//! **`timer`** (a prescaled counter with a compare and a sticky flag) and **`clock-enable-div`**
//! (one pulse every `div` clocks).
//!
//! Dependency direction: `gate-netlist-format` <- `hnl-builder` <- `hnl-bricks-comb` <-
//! `hnl-bricks-mem` <- `hnl-bricks-io`.  `port-latch` is the `register` of `hnl-bricks-mem`, `timer`
//! uses its `up_counter`, and
//! `vga_timing` uses the incrementer of `hnl-bricks-comb`.  No brick looks at any model of itself
//! (the models live in `brick-models`, ING05 2.7).

#![forbid(unsafe_code)]

/// The sealed capability witness generated from `required_capabilities.json`
/// (no capabilities: the library is pure).  Needed by the effect certificate.
pub mod capabilities;

mod clock_enable_div;
mod gpio;
mod input_sync;
mod port_latch;
mod reset_sync;
mod timer;
mod vga_timing;

pub use clock_enable_div::*;
pub use gpio::*;
pub use input_sync::*;
pub use port_latch::*;
pub use reset_sync::*;
pub use timer::*;
pub use vga_timing::*;

use hnl_builder::{BuildError, NetlistBuilder};

/// The widest port brick: ING05 4.1 gives `width` as 1..=16.
pub const PORT_MAX_WIDTH: usize = 16;

/// Record a typed error on `b` when a port width is outside 1..=[`PORT_MAX_WIDTH`].  Returns
/// whether the builder may go on.
pub(crate) fn check_width_in_range(b: &mut NetlistBuilder, what: &str, width: usize) -> bool {
    if (1..=PORT_MAX_WIDTH).contains(&width) {
        true
    } else {
        b.fail(BuildError::BadParameter(format!(
            "{what}: width must be 1 to {PORT_MAX_WIDTH}"
        )));
        false
    }
}
