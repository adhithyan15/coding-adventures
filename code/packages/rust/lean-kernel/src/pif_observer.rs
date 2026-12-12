//! Default-off diagnostic access to the PIF reader's actual kernel-call attempts.
//!
//! This module adds no parsing, gate inputs, checks, stopping decisions, or environment
//! mutation. It only exposes a borrowed callback at the two dispatch points already owned
//! and counted by `pif.rs`.

#[cfg(feature = "pif-test-observer")]
use crate::env::Environment;
#[cfg(feature = "pif-test-observer")]
use crate::expr::ExprStore;
use crate::inductive::InductiveDecl;
#[cfg(feature = "pif-test-observer")]
use crate::pif::{self, GateInputs, PifError, ReadReport};
use crate::Declaration;

/// One exact typed argument passed to one real public kernel call.
#[allow(dead_code)] // The default-off reader path uses a zero-sized no-op observer.
pub enum KernelAttempt<'a> {
    /// The declaration passed to `Environment::add_declaration`.
    Declaration(&'a Declaration),
    /// The inductive block passed to `Environment::add_inductive`.
    Inductive(&'a InductiveDecl),
}

/// Read one PIF file and synchronously observe each actual pre-dispatch attempt.
#[cfg(feature = "pif-test-observer")]
pub fn read_observed<F>(
    env: Environment,
    bytes: &[u8],
    gate: &GateInputs,
    observer: F,
) -> Result<ReadReport, PifError>
where
    F: for<'b> FnMut(&'b ExprStore, KernelAttempt<'b>),
{
    pif::read_with(env, bytes, gate, observer)
}
