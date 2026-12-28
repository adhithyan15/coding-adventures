//! Shared plumbing of the VER04w slice 5 test targets (`differential`, `hostile`,
//! `lowering`).  Every item is used by at least one target and not by all, hence the
//! `dead_code` allowance.
#![allow(dead_code)]

pub mod aggregates;
pub mod backends;
pub mod catalog;
pub mod diff;
pub mod doc;
pub mod rng;
