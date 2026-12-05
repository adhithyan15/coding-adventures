//! `install-sandbox`: run an untrusted install script under a deny-default
//! kernel sandbox, and fail loudly when it touches what it was not allowed to.
//!
//! See `code/specs/SC01-install-script-sandbox.md`.
//!
//! * [`policy`]: allowlist (capability manifest -> resolved grants), portable.
//! * [`profile`]: allowlist -> Seatbelt profile text, portable and pure.
//! * [`report`]: the `install_sandbox_report.v1` JSON and the verdict.
//! * [`runner`]: spawn, timeout, environment scrub, denial log parsing; the
//!   platform seam (macOS today).

pub mod policy;
pub mod profile;
pub mod report;
pub mod runner;
