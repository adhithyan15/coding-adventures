//! safex-vm: the SafeX pattern VM (SAFEX21), milestone M1.
#![forbid(unsafe_code)]

pub mod ir;
mod error;
mod limits;
mod program;
mod validate;
mod cost;
mod lower;
mod vm;
