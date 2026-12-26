//! The two names `ct_select_bytes` needs from `alloc`, brought in here.
//!
//! The crate is `no_std`, so `alloc` has to be declared with `extern crate`.
//! That line lives in this module because `lib.rs` is also read by the proof
//! tooling, whose Rust subset has no `extern` item.

extern crate alloc;

pub use alloc::vec;
pub use alloc::vec::Vec;
