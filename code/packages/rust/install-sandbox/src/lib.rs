//! `install-sandbox`: run an untrusted install script under a deny-default
//! kernel sandbox, and fail loudly when it touches what it was not allowed to.
//!
//! See `code/specs/SC01-install-script-sandbox.md`.
//!
//! * [`policy`]: allowlist (capability manifest -> resolved grants), portable.
//! * [`profile`]: allowlist -> Seatbelt profile text, portable and pure.
//!
//! The runner (spawn, timeout, environment scrub, log parsing) lives in
//! the platform seam added alongside the CLI.

pub mod policy;
pub mod profile;
