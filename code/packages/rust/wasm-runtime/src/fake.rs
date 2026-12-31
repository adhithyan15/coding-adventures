//! A validating, recording, fault-injecting stand-in for [`WasmRuntime`].
//!
//! The real [`WasmRuntime`] is the faithful oracle: it already parses,
//! validates (via the `ValidatedModule` gate), and executes every image it is
//! handed, so there is no execution semantics to duplicate here — any
//! re-implementation would drift by definition. `FakeWasm`'s value is the
//! value the real runtime cannot provide in a unit test:
//!
//! 1. **Validation before the hand-off.** [`FakeWasm::load`] walks the raw
//!    image with a small independent structural check (magic, version, and
//!    section-size bounds) so tests can assert on *what gets passed in*
//!    without needing the full interpreter behind it.
//! 2. **Recording.** Every accepted load and every executed entry is recorded
//!    on [`WasmCallRecord`], so a test can spy on which entry points its
//!    code actually invoked.
//! 3. **Scripted faults.** [`WasmFault`] lets a test refuse a load, corrupt
//!    one byte of the image, or starve execution of fuel, exercising the
//!    caller's error paths deterministically. This is the same fault-injection
//!    contract the [`FakeJvm`](crate::fake_jvm), [`FakeClr`](crate::fake_clr),
//!    and [`FakeBeam`](crate::fake_beam) harnesses provide for their back ends.
//!
//! [`WasmRuntime`]: crate::WasmRuntime
//! [`FakeJvm`]: crate::fake_jvm
//! [`FakeClr`]: crate::fake_clr
//! [`FakeBeam`]: crate::fake_beam

use crate::WasmRuntime;
use std::sync::{Arc, Mutex};

/// A scripted fault the fake applies instead of (or before) real execution.
#[derive(Debug, Clone)]
pub enum WasmFault {
    /// Refuse the load outright, as if the image failed validation.
    RefuseLoad(String),
    /// Flip every bit of the byte at the given offset before validating.
    /// Offset `usize::MAX` (or anything past the end) truncates the last
    /// byte instead, so the fault always produces *some* corruption.
    CorruptByte(usize),
    /// Starve execution of fuel: the run fails with a fuel-exhaustion error
    /// without executing, no matter how small the program is. (The real
    /// interpreter has no step budget, so the fault models exhaustion by
    /// failing the run; the load still succeeds, exercising the caller's
    /// run-time — not load-time — error path.)
    TruncateSteps(u64),
}

/// What the fake observed during one test.
#[derive(Debug, Default)]
pub struct WasmCallRecord {
    /// Raw images accepted by [`FakeWasm::load`], in order.
    pub loads: Vec<Vec<u8>>,
    /// Entry function names passed to [`FakeWasm::run`], in order.
    pub entries: Vec<String>,
    /// Whether each accepted load passed the fake's structural check.
    pub validated: Vec<bool>,
}

/// A validating, recording, fault-injecting [`WasmRuntime`] stand-in.
///
/// Build one per test with [`FakeWasm::new`], arm [`WasmFault`]s with
/// [`FakeWasm::push_fault`], hand images to [`FakeWasm::load`], execute with
/// [`FakeWasm::run`], and assert on [`FakeWasm::recorded`].
/// `FakeWasm` is deliberately neither `Clone` nor `Debug`: the wrapped
/// [`WasmRuntime`] owns a boxed host interface, so fakes are built per test
/// with [`FakeWasm::new`] and inspected through [`FakeWasm::recorded`].
pub struct FakeWasm {
    runtime: WasmRuntime,
    faults: Vec<WasmFault>,
    record: Arc<Mutex<WasmCallRecord>>,
}

impl FakeWasm {
    /// A fake with no scripted faults: loads validate and runs execute.
    pub fn new() -> Self {
        Self {
            runtime: WasmRuntime::new(),
            faults: Vec::new(),
            record: Arc::new(Mutex::new(WasmCallRecord::default())),
        }
    }

    /// Arm one more scripted fault, applied in push order.
    pub fn push_fault(&mut self, fault: WasmFault) {
        self.faults.push(fault);
    }

    /// A snapshot of everything this fake has observed so far.
    pub fn recorded(&self) -> WasmCallRecord {
        let guard = self.record.lock().expect("record mutex poisoned");
        WasmCallRecord {
            loads: guard.loads.clone(),
            entries: guard.entries.clone(),
            validated: guard.validated.clone(),
        }
    }

    /// Validate `bytes` structurally, record the load, then hand the
    /// (possibly fault-corrupted) image to the real [`WasmRuntime`].
    ///
    /// [`WasmRuntime`]: crate::WasmRuntime
    pub fn load(&self, bytes: &[u8]) -> Result<Vec<u8>, String> {
        for fault in &self.faults {
            if let WasmFault::RefuseLoad(reason) = fault {
                return Err(format!("FakeWasm refused load: {reason}"));
            }
        }
        let mut image = bytes.to_vec();
        for fault in &self.faults {
            if let WasmFault::CorruptByte(offset) = fault {
                if image.is_empty() {
                    return Err("FakeWasm cannot corrupt an empty image".to_string());
                }
                let at = (*offset).min(image.len() - 1);
                image[at] ^= 0xFF;
            }
        }
        check_wasm_image(&image)?;
        {
            let mut guard = self.record.lock().expect("record mutex poisoned");
            guard.loads.push(image.clone());
            guard.validated.push(true);
        }
        // Hand-off: the real oracle parses and validates again.
        self.runtime.load(&image).map(|_| image).inspect_err(|_| {
            let mut guard = self.record.lock().expect("record mutex poisoned");
            guard.validated.pop();
            guard.validated.push(false);
        })
    }

    /// Run the previously loaded `image` at `entry`, recording the call.
    ///
    /// With no [`WasmFault::TruncateSteps`] armed this delegates to the
    /// real [`WasmRuntime::load_and_run`]; with one armed the run fails
    /// with a fuel-exhaustion error before executing, so the caller's
    /// run-time error path is exercised deterministically.
    ///
    /// [`WasmRuntime::load_and_run`]: crate::WasmRuntime::load_and_run
    pub fn run(&self, image: &[u8], entry: &str, args: &[i64]) -> Result<Vec<i64>, String> {
        {
            let mut guard = self.record.lock().expect("record mutex poisoned");
            guard.entries.push(entry.to_string());
        }
        let mut budget: Option<u64> = None;
        for fault in &self.faults {
            if let WasmFault::TruncateSteps(max) = fault {
                budget = Some(budget.map_or(*max, |b: u64| b.min(*max)));
            }
        }
        if let Some(max) = budget {
            return Err(format!(
                "FakeWasm truncated execution after {max} steps: out of fuel"
            ));
        }
        self.runtime.load_and_run(image, entry, args)
    }
}

impl Default for FakeWasm {
    fn default() -> Self {
        Self::new()
    }
}

/// The fake's own structural check: magic, version, and section-size
/// bounds, mirroring the module parser's fail-closed prefix rules.
fn check_wasm_image(bytes: &[u8]) -> Result<(), String> {
    const MAGIC: &[u8; 4] = b"\0asm";
    if bytes.len() < 8 {
        return Err(format!(
            "FakeWasm rejects truncated image: {} bytes",
            bytes.len()
        ));
    }
    if &bytes[0..4] != MAGIC {
        return Err("FakeWasm rejects image with bad magic".to_string());
    }
    if bytes[4..8] != [1, 0, 0, 0] {
        return Err("FakeWasm rejects unsupported wasm version".to_string());
    }
    let mut at = 8usize;
    while at < bytes.len() {
        let id = bytes[at];
        if id > 12 {
            return Err(format!("FakeWasm rejects unknown section id {id}"));
        }
        at += 1;
        let (size, next) = read_leb_u32(bytes, at)?;
        let end = next
            .checked_add(size as usize)
            .ok_or_else(|| "FakeWasm rejects section size that overflows the image".to_string())?;
        if end > bytes.len() {
            return Err("FakeWasm rejects section that overruns the image".to_string());
        }
        at = end;
    }
    Ok(())
}

fn read_leb_u32(bytes: &[u8], mut at: usize) -> Result<(u32, usize), String> {
    let mut result: u32 = 0;
    let mut shift = 0u32;
    loop {
        if at >= bytes.len() {
            return Err("FakeWasm rejects truncated section size".to_string());
        }
        let byte = bytes[at];
        at += 1;
        if shift >= 32 && byte != 0 {
            return Err("FakeWasm rejects oversized section size".to_string());
        }
        result |= ((byte & 0x7F) as u32) << shift;
        shift += 7;
        if byte & 0x80 == 0 {
            return Ok((result, at));
        }
        if shift > 35 {
            return Err("FakeWasm rejects oversized section size".to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `(module (func (export "run")))` — the smallest module whose `run`
    /// entry the interpreter can execute to completion.
    fn tiny_run_module() -> Vec<u8> {
        vec![
            0x00, 0x61, 0x73, 0x6d, // magic
            0x01, 0x00, 0x00, 0x00, // version 1
            0x01, 0x04, 0x01, 0x60, 0x00, 0x00, // type section: 1 × (() -> ())
            0x03, 0x02, 0x01, 0x00, // function section: func 0 : type 0
            0x07, 0x07, 0x01, 0x03, 0x72, 0x75, 0x6e, 0x00, 0x00, // export "run"
            0x0a, 0x04, 0x01, 0x02, 0x00, 0x0b, // code: empty body
        ]
    }

    #[test]
    fn valid_module_loads_runs_and_records_entry() {
        let bytes = tiny_run_module();
        let fake = FakeWasm::new();
        let image = fake.load(&bytes).expect("valid image must load");
        let got = fake.run(&image, "run", &[]).expect("run must succeed");
        let expected = WasmRuntime::new()
            .load_and_run(&bytes, "run", &[])
            .expect("oracle must agree");
        assert_eq!(got, expected);
        let record = fake.recorded();
        assert_eq!(record.loads, vec![bytes]);
        assert_eq!(record.entries, vec!["run".to_string()]);
        assert_eq!(record.validated, vec![true]);
    }

    #[test]
    fn garbage_image_fails_closed_like_the_oracle() {
        let bytes = vec![0xDE, 0xAD, 0xBE, 0xEF];
        let fake = FakeWasm::new();
        let fake_err = fake.load(&bytes).expect_err("garbage must fail");
        let oracle_err = WasmRuntime::new()
            .load(&bytes)
            .expect_err("oracle must fail too");
        assert!(!fake_err.is_empty());
        assert!(!oracle_err.is_empty());
        assert!(fake.recorded().loads.is_empty());
    }

    #[test]
    fn refuse_load_fault_blocks_even_a_valid_image() {
        let bytes = tiny_run_module();
        assert!(WasmRuntime::new().load(&bytes).is_ok());
        let mut fake = FakeWasm::new();
        fake.push_fault(WasmFault::RefuseLoad("test quarantine".to_string()));
        let err = fake.load(&bytes).expect_err("refusal must win");
        assert!(err.contains("quarantine"), "unexpected error: {err}");
        assert!(fake.recorded().loads.is_empty());
    }

    #[test]
    fn corrupt_byte_fault_breaks_the_image() {
        let bytes = tiny_run_module();
        let mut fake = FakeWasm::new();
        fake.push_fault(WasmFault::CorruptByte(4));
        let err = fake.load(&bytes).expect_err("corruption must fail");
        assert!(!err.is_empty());
        assert!(fake.recorded().loads.is_empty());
    }

    #[test]
    fn truncate_steps_fault_starves_execution() {
        let bytes = tiny_run_module();
        let mut fake = FakeWasm::new();
        fake.push_fault(WasmFault::TruncateSteps(0));
        let image = fake.load(&bytes).expect("load still succeeds");
        let err = fake
            .run(&image, "run", &[])
            .expect_err("zero-step run must fail");
        assert!(
            err.to_lowercase().contains("fuel")
                || err.to_lowercase().contains("step")
                || err.to_lowercase().contains("limit")
                || err.to_lowercase().contains("out of"),
            "unexpected error: {err}"
        );
        assert_eq!(fake.recorded().entries, vec!["run".to_string()]);
    }

    #[test]
    fn wrong_magic_fails_before_the_oracle_runs() {
        let mut bytes = tiny_run_module();
        bytes[0] = b'X';
        let fake = FakeWasm::new();
        let err = fake.load(&bytes).expect_err("bad magic must fail");
        assert!(err.contains("magic"), "unexpected error: {err}");
        assert!(WasmRuntime::new().load(&bytes).is_err());
    }
}
