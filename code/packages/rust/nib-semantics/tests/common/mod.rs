//! Shared helpers for the integration tests.
#![allow(dead_code)]

use nib_semantics::{check, run, Outcome, RefusalId, Ty, TypedProgram, Value};
use std::collections::BTreeMap;

/// Wrap a body in `fn main() -> u8 { BODY }`, the convention of the catalogue.
pub fn body(b: &str) -> String {
    format!("fn main() -> u8 {{ {b} }}")
}

/// Check `src` and return its refusal id, panicking if it was accepted.
pub fn refusal_of(src: &str) -> RefusalId {
    match check(src) {
        Ok(_) => panic!("expected a refusal, but the program was accepted:\n{src}"),
        Err(r) => r.id,
    }
}

pub fn accept(src: &str) -> TypedProgram {
    match check(src) {
        Ok(p) => p,
        Err(r) => panic!("expected acceptance, got {r}\nin:\n{src}"),
    }
}

/// Run a complete program and return `(r, S)` as plain integers.
pub fn run_full(src: &str) -> (u8, BTreeMap<String, u8>) {
    let p = accept(src);
    match run(&p, 10_000_000) {
        Outcome::Finished { r, statics } => (
            r.n,
            statics.into_iter().map(|(k, v)| (k, v.n)).collect(),
        ),
        Outcome::OutOfFuel => panic!("out of fuel:\n{src}"),
    }
}

/// Run `fn main() -> u8 { BODY }` and return `r`, asserting there are no statics.
pub fn run_body(b: &str) -> u8 {
    let (r, s) = run_full(&body(b));
    assert!(s.is_empty());
    r
}

pub fn statics(pairs: &[(&str, u8)]) -> BTreeMap<String, u8> {
    pairs.iter().map(|(k, v)| (k.to_string(), *v)).collect()
}

pub fn val(ty: Ty, n: u8) -> Value {
    Value::new(ty, n).expect("in range")
}
