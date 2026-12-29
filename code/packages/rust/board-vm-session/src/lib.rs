//! # board-vm-session — Board VM for hosts without a C interface
//!
//! Board VM's host logic is written once, in Rust. Languages normally reach it
//! by binding to it. This crate is for the ones that cannot: it is a small
//! program that reads one request per line and writes one response per line,
//! so "can start a process and use pipes" is all a language needs.
//!
//! ```text
//!  stdin line -> line::read_line   (bounded; never buffers an unbounded line)
//!             -> request::parse    (all checks; assembles `asm` programs)
//!             -> session::Session  (BoardVmClient over a reconnecting Link)
//!             -> response          (exactly one line, flushed)
//! ```
//!
//! Below the session, a serial port for a board that prints on the wire is
//! wrapped twice: `sync` brings it into step and closes it only when quiet,
//! and `console` drops the board's text chunks.
//!
//! The protocol is specified in `code/specs/BVM04h-board-vm-session-protocol.md`.
//! There is no VM here: bytecode runs on `board-vm-runtime`, on a board or in
//! the in-process simulator.

#![forbid(unsafe_code)]

pub mod assembly;
pub mod line;
pub mod link;
pub mod request;
pub mod response;
pub mod session;
pub mod shared;
pub mod sim;
pub mod sim_link;
pub mod transport;

/// The console filter and line synchronisation live in `board-vm-serial`, so
/// that `board-vm-cli` uses the same ones; they keep their names here.
pub use board_vm_serial::{console, sync};

/// The nonce a host puts in its `HELLO` unless it is told another.
pub const DEFAULT_HOST_NONCE: u32 = 0xB0A2_D001;
/// Longest request line, not counting the newline.
pub const MAX_LINE_BYTES: usize = 8192;
/// Largest module: what one PROGRAM_CHUNK holds in the client's 512-byte
/// payload buffer (2 bytes of id, 4 of offset, 2 of length).
pub const MAX_MODULE_BYTES: usize = 504;
/// Most words in one `upload .. asm` request.
pub const MAX_ASM_WORDS: usize = 256;
/// Program ids the protocol accepts; 0xFFFF means "no program".
pub const MAX_PROGRAM_ID: u16 = 0xFFFE;
/// Largest instruction budget one `run` may ask for.
pub const MAX_INSTRUCTION_BUDGET: u32 = 10_000_000;
/// Most simulator events listed in one response.
pub const MAX_EVENTS_PER_RESPONSE: usize = 64;
