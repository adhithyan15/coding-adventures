//! The fast-form tests, compiled by `fast16.rs` and `fast32.rs` with their
//! own `MAX_STACK`.
//!
//! | module         | BVM25 verification                                  |
//! |----------------|-----------------------------------------------------|
//! | `differential` | 1: generated programs against the stack interpreter |
//! | `unstructured` | 1: programs that keep values across joins           |
//! | `form`         | 1, 3, 4, 5: directed tests                          |
//! | `check`        | 3: the image check's rules, one by one and in bulk  |
//! | `timed`        | 1: timed slices, against the stack interpreter's    |
//! | `forged`       | 3: what words nobody translated can do              |
//! | `charge`       | the bound on what a dispatched word may charge      |

pub mod common;

mod charge;
mod check;
mod differential;
mod forged;
mod form;
mod timed;
mod unstructured;
