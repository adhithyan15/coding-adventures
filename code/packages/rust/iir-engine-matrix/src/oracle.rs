//! The oracle: `vm-core` executed in-process.
//!
//! The oracle is the contract. Drivers agree with it or fail; it is never
//! adjusted to match a driver.

use interpreter_ir::module::IIRModule;
use vm_core::{VMCore, VMError};

use crate::Outcome;

/// Execute `module`'s `main` on `vm-core` and classify the result.
pub fn run(module: &IIRModule) -> Outcome {
    let mut module = module.clone();
    match VMCore::new().execute(&mut module, "main", &[]) {
        Ok(value) => match value.and_then(|v| v.as_i64()) {
            Some(n) => Outcome::Value(n),
            None => Outcome::Crashed("oracle returned no integer".to_string()),
        },
        Err(VMError::Trap { kind, .. }) => Outcome::Trap(kind),
        Err(e) => Outcome::Crashed(format!("oracle error: {e:?}")),
    }
}
