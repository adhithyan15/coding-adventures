//! A WASM test host with the one import every string program needs since
//! LANG83 PR5a: `env.__trap(i32)`.
//!
//! An out-of-range `str_index` / `str_slice` raises `Trap.Bounds` and a
//! `str_concat` past the string ceiling raises `Trap.Overflow`, both through
//! `i32.const <id>; call $env.__trap; unreachable`. A WASM import is resolved
//! when the module is *instantiated*, not when the call runs, so a module that
//! merely contains one of these ops cannot load on a host without the import
//! (`WasmRuntime::new()` has none), even when it never fails. See the lesson
//! "Giving a WASM op a typed LANG83 trap makes every module that uses it
//! import env.__trap".
//!
//! The import records the kind id it receives and returns; the module's own
//! `unreachable` then stops the run, which is what the callers observe as an
//! `Err`.

#![allow(dead_code)] // each test file uses a different subset

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use wasm_execution::{GlobalStorage, HostFunction, HostInterface, LinearMemory, Table, TrapError, WasmValue};
use wasm_runtime::WasmRuntime;
use wasm_types::{FuncType, GlobalType, ValueType};

/// The kind id `env.__trap` received, if the program trapped.
pub type TrapSlot = Rc<Cell<Option<i32>>>;

struct TrapImport(FuncType, TrapSlot);

impl HostFunction for TrapImport {
    fn func_type(&self) -> &FuncType {
        &self.0
    }
    fn call(&self, args: &[WasmValue], _memory: Option<&mut LinearMemory>) -> Result<Vec<WasmValue>, TrapError> {
        match args.first() {
            Some(WasmValue::I32(id)) => {
                self.1.set(Some(*id));
                Ok(vec![])
            }
            other => Err(TrapError::new(format!("env.__trap: expected an i32 kind id, got {other:?}"))),
        }
    }
}

/// Every line a run reported to its host, in order, as the host would print it.
pub type Reports = Rc<RefCell<Vec<String>>>;

/// `env.__trap` for [`runtime_with_reports`]: records `trap: <kind>`.
struct ReportTrap(FuncType, Reports);

impl HostFunction for ReportTrap {
    fn func_type(&self) -> &FuncType {
        &self.0
    }
    fn call(&self, args: &[WasmValue], _memory: Option<&mut LinearMemory>) -> Result<Vec<WasmValue>, TrapError> {
        let kind = match args.first() {
            Some(WasmValue::I32(id)) => u32::try_from(*id)
                .ok()
                .and_then(interpreter_ir::exception_kind::trap_kind_name),
            _ => None,
        };
        let kind = kind.ok_or_else(|| TrapError::new(format!("env.__trap: bad kind id {args:?}")))?;
        self.1.borrow_mut().push(format!("trap: {kind}"));
        Ok(vec![])
    }
}

/// `env.__heap_limit_exceeded` (#23007): a budget ending, not a trap.
struct HeapLimit(FuncType, Reports);

impl HostFunction for HeapLimit {
    fn func_type(&self) -> &FuncType {
        &self.0
    }
    fn call(&self, _args: &[WasmValue], _memory: Option<&mut LinearMemory>) -> Result<Vec<WasmValue>, TrapError> {
        self.1.borrow_mut().push("ending: HeapLimitExceeded".to_string());
        Ok(vec![])
    }
}

/// `env.__print_str (ptr, len)`: accepts the call and prints nothing.
struct SilentPrintStr(FuncType);

impl HostFunction for SilentPrintStr {
    fn func_type(&self) -> &FuncType {
        &self.0
    }
    fn call(&self, _args: &[WasmValue], _memory: Option<&mut LinearMemory>) -> Result<Vec<WasmValue>, TrapError> {
        Ok(vec![])
    }
}

struct ReportHost(Reports);

impl HostInterface for ReportHost {
    fn resolve_function(&self, module: &str, name: &str) -> Option<Box<dyn HostFunction>> {
        match (module, name) {
            ("env", "__trap") => Some(Box::new(ReportTrap(
                FuncType { params: vec![ValueType::I32], results: vec![] },
                Rc::clone(&self.0),
            ))),
            ("env", "__heap_limit_exceeded") => Some(Box::new(HeapLimit(
                FuncType { params: vec![], results: vec![] },
                Rc::clone(&self.0),
            ))),
            ("env", "__print_str") => Some(Box::new(SilentPrintStr(FuncType {
                params: vec![ValueType::I32, ValueType::I32],
                results: vec![],
            }))),
            _ => None,
        }
    }
    fn resolve_global(&self, _: &str, _: &str) -> Option<(GlobalType, Rc<RefCell<GlobalStorage>>)> {
        None
    }
    fn resolve_memory(&self, _: &str, _: &str) -> Option<LinearMemory> {
        None
    }
    fn resolve_table(&self, _: &str, _: &str) -> Option<Table> {
        None
    }
}

/// A runtime for array programs, and the lines they report to it.
pub fn runtime_with_reports() -> (WasmRuntime, Reports) {
    let reports: Reports = Rc::default();
    (WasmRuntime::with_host(Box::new(ReportHost(Rc::clone(&reports)))), reports)
}

struct TrapHost(TrapSlot);

impl HostInterface for TrapHost {
    fn resolve_function(&self, module: &str, name: &str) -> Option<Box<dyn HostFunction>> {
        (module == "env" && name == "__trap").then(|| {
            Box::new(TrapImport(FuncType { params: vec![ValueType::I32], results: vec![] }, Rc::clone(&self.0)))
                as Box<dyn HostFunction>
        })
    }
    fn resolve_global(&self, _: &str, _: &str) -> Option<(GlobalType, Rc<RefCell<GlobalStorage>>)> {
        None
    }
    fn resolve_memory(&self, _: &str, _: &str) -> Option<LinearMemory> {
        None
    }
    fn resolve_table(&self, _: &str, _: &str) -> Option<Table> {
        None
    }
}

/// A runtime whose host provides `env.__trap`, and the slot it records into.
pub fn runtime_with_trap_slot() -> (WasmRuntime, TrapSlot) {
    let slot: TrapSlot = Rc::default();
    (WasmRuntime::with_host(Box::new(TrapHost(Rc::clone(&slot)))), slot)
}

/// A runtime whose host provides `env.__trap` (the kind is not inspected).
pub fn runtime() -> WasmRuntime {
    runtime_with_trap_slot().0
}
