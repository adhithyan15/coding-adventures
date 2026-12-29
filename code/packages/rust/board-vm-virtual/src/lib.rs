//! # The virtual board
//!
//! A board that is not there, for running Board VM programs without hardware.
//! It is the firmware's own code with one layer replaced:
//!
//! ```text
//!   bytes, as on a serial port
//!        |
//!   DeviceStreamEndpoint<1024, 512, 256>   the firmware's framing and buffers
//!        |
//!   BoardVmDevice                          the firmware's dispatcher
//!        |
//!   Runtime                                the firmware's interpreter
//!        |
//!   UnoR4Board / Esp32Board / PicoBoard    the firmware's HAL adapters
//!        |
//!   Backend                                THIS CRATE, where registers were
//!        |
//!   FakeBus                                board-vm-fake-peripherals
//! ```
//!
//! ## It must not be kinder than a real board
//!
//! | A real board | So the virtual board |
//! | --- | --- |
//! | echoes a chunk into a 256-byte reply | refuses a module over 248 bytes (same buffers) |
//! | configures only what its firmware can | asks `board_vm_uno_r4::wifi_firmware`, as the firmware does |
//! | has no verified bound on a stuck I²C bus | goes [silent](VirtualBoard::is_hung), outputs left as they are |
//! | loses its program and releases its pins on restart | does the same, and its clock starts again |
//! | offers only what is wired up | advertises no peripheral that has no fake |
//! | floats an input with no pull | reads it as noise |
//!
//! Only the `uno-r4-wifi` profile mirrors a firmware; see [`Profile`].
//!
//! ## One clock
//!
//! The [`SharedClock`] is given to the board. A host that sleeps on the same
//! clock moves the board's time, and `sleep_ms` on the board moves the
//! host's (BVM26 section 6, "One timebase").
//!
//! ## Using it
//!
//! [`VirtualBoard::from_scenario`] wires one from text.
//!
//! ```
//! use board_vm_virtual::{Profile, SharedClock, VirtualBoard};
//!
//! let mut board = VirtualBoard::new(Profile::UnoR4Wifi, SharedClock::default(), Default::default());
//! let outcome = board.exchange(&[]).unwrap();
//! assert!(outcome.reply.is_empty());
//! ```
#![forbid(unsafe_code)]

mod backend;
mod board;
mod clock;
mod reach;
mod scenario;

pub use backend::{Backend, ClockLoss, Event};
pub use board::{
    ClockLossBeforeBoot, ExchangeError, Options, Outcome, PollOutcome, Profile, VirtualBoard,
    MAX_BUDGET_CEILING, MAX_EVENTS_CEILING, MAX_FRAMES_PER_CALL, MAX_QUEUED_BYTES,
};
pub use board_vm_fake_peripherals::{BusConfig, FakeBus};
pub use clock::SharedClock;
pub use scenario::{
    ScenarioError, MAX_LINE_BYTES, MAX_SCENARIO_BYTES, MAX_SCENARIO_LINES, MAX_TIME_MS,
};

/// The fake hardware a virtual board is wired to.
pub type Bus = FakeBus<'static, SharedClock>;
