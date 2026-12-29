//! The `board-vm-session` program (BVM04h), as a package of its own.
//!
//! ```text
//!   session_main.rs    the process: its arguments, streams and exit status
//!         |
//!   session_start.rs   what to connect to, and the bounds on that stream
//!         |
//!         +--> board-vm-session   the line protocol (library, no host streams)
//!         +--> board-vm-cli       open_hardware_stream
//! ```
//!
//! It is small on purpose: the capability analyzer runs over all of it, so
//! what the program touches on the host is declared and checked here.

#![forbid(unsafe_code)]

pub mod session_start;
