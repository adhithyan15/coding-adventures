//! `JITCore` — the top-level JIT compilation and dispatch API.
//!
//! `JITCore` monitors a `VMCore` execution, detects hot functions, compiles
//! them through a registered [`Backend`], and registers native handlers with
//! the VM so subsequent calls bypass the interpreter entirely.
//!
//! # Compilation pipeline
//!
//! ```text
//! IIRFunction (with feedback vectors from VMProfiler)
//!         │
//!         ▼ specialise()
//! Vec<CIRInstr>   (typed, with guards)
//!         │
//!         ▼ CIROptimizer::run()
//! Vec<CIRInstr>   (constant-folded, DCE'd)
//!         │
//!         ▼ backend.compile()
//! Vec<u8>          (backend binary)
//!         │
//!         ▼ backend.run()   (registered as JIT handler in VMCore)
//! Value   (return value)
//! ```
//!
//! # Tiered compilation
//!
//! Three tiers control when a function is compiled:
//!
//! | Tier | Default threshold | Meaning |
//! |---|---|---|
//! | `FullyTyped` | 0 | Compile before the first interpreted call |
//! | `PartiallyTyped` | 10 | Compile after 10 interpreted calls |
//! | `Untyped` | 100 | Compile after 100 interpreted calls |
//!
//! A threshold of `0` means "compile before any interpreted call".
//!
//! # Deoptimisation
//!
//! The JIT handler wrapper tracks `exec_count` via an `Arc<AtomicU64>`.
//! When `deopt_count / exec_count > 0.10` the compiled function is invalidated
//! and the function is marked unspecializable — it runs interpreted forever.
//!
//! # Thread safety
//!
//! Not thread-safe.  Each thread should own its own `JITCore` instance.
//!
//! # Example
//!
//! ```
//! use jit_core::core::JITCore;
//! use jit_core::backend::NullBackend;
//! use vm_core::core::VMCore;
//! use interpreter_ir::{IIRModule, IIRFunction, IIRInstr, Operand};
//!
//! let mut vm = VMCore::new();
//! let mut jit = JITCore::new(&mut vm, Box::new(NullBackend));
//!
//! let fn_ = IIRFunction::new(
//!     "main", vec![], "u8",
//!     vec![
//!         IIRInstr::new("const", Some("v".into()), vec![Operand::Int(42)], "u8"),
//!         IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "u8"),
//!     ],
//! );
//! let mut module = IIRModule::new("test", "test");
//! module.add_or_replace(fn_);
//!
//! // Note: NullBackend always returns Null, so the compiled result is Null.
//! let _result = jit.execute_with_jit(&mut vm, &mut module, "main", &[]);
//! ```

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use interpreter_ir::module::IIRModule;
use interpreter_ir::function::{FunctionTypeStatus, IIRFunction};
use vm_core::core::{check_host_ops, VMCore};
use vm_core::value::Value;
use vm_core::errors::VMError;

use crate::backend::{Backend, FunctionContext};
use crate::cache::{JITCache, JITCacheEntry};
use crate::callees::{global_admits, Callees, ModuleCallees};
use crate::errors::{JITError, UnspecializableError};
use crate::optimizer::CIROptimizer;
use crate::specialise::{specialise, specialise_metered};

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

/// Deopt rate above which a function is permanently invalidated.
///
/// Mirrors the Python constant `_DEOPT_RATE_LIMIT = 0.1`.
const DEOPT_RATE_LIMIT: f64 = 0.1;

// ---------------------------------------------------------------------------
// JITCore
// ---------------------------------------------------------------------------

/// Generic JIT compilation engine.
///
/// # Parameters (at construction)
///
/// - `backend` — compilation and execution target.
/// - `threshold_fully_typed` — call count to compile `FullyTyped` functions.
///   `0` = before the first call.
/// - `threshold_partial` — call count to compile `PartiallyTyped` functions.
/// - `threshold_untyped` — call count to compile `Untyped` functions.
/// - `min_observations` — minimum profiler observation count before an
///   observed type is trusted for specialisation.
pub struct JITCore {
    backend: Arc<dyn Backend>,
    optimizer: CIROptimizer,
    cache: JITCache,
    unspecializable: HashSet<String>,
    min_observations: u32,
    thresholds: HashMap<FunctionTypeStatus, u32>,
    /// Functions auto-invalidated due to excessive deopt rate.
    ///
    /// Each entry is the function name that was permanently invalidated.
    /// Drain this buffer with [`take_deopt_events`](JITCore::take_deopt_events)
    /// so callers can react to silent deoptimisations — for example by
    /// logging, emitting metrics, or alerting the user.
    deopt_events: Vec<String>,
}

impl JITCore {
    /// Construct a `JITCore` with default thresholds (0 / 10 / 100).
    ///
    /// The `vm` parameter is accepted but not stored — it is only used if
    /// you call [`execute_with_jit`](JITCore::execute_with_jit), which
    /// mutates the VM's JIT handler table at runtime.
    ///
    /// # Panics
    ///
    /// Does not panic.
    pub fn new(_vm: &mut VMCore, backend: Box<dyn Backend>) -> Self {
        JITCore::with_config(backend, 0, 10, 100, 5)
    }

    /// Construct a `JITCore` with explicit compilation thresholds.
    ///
    /// # Parameters
    ///
    /// - `backend` — implementation of [`Backend`].
    /// - `threshold_fully_typed` — minimum call count before compiling a
    ///   `FullyTyped` function.  `0` = compile before any interpreted call.
    /// - `threshold_partial` — minimum call count before compiling a
    ///   `PartiallyTyped` function.
    /// - `threshold_untyped` — minimum call count before compiling an
    ///   `Untyped` function.
    /// - `min_observations` — minimum profiler observations before trusting
    ///   an observed type for specialisation.
    pub fn with_config(
        backend: Box<dyn Backend>,
        threshold_fully_typed: u32,
        threshold_partial: u32,
        threshold_untyped: u32,
        min_observations: u32,
    ) -> Self {
        let mut thresholds = HashMap::new();
        thresholds.insert(FunctionTypeStatus::FullyTyped, threshold_fully_typed);
        thresholds.insert(FunctionTypeStatus::PartiallyTyped, threshold_partial);
        thresholds.insert(FunctionTypeStatus::Untyped, threshold_untyped);
        JITCore {
            backend: Arc::from(backend),
            optimizer: CIROptimizer::new(),
            cache: JITCache::new(),
            unspecializable: HashSet::new(),
            min_observations,
            thresholds,
            deopt_events: Vec::new(),
        }
    }

    // ------------------------------------------------------------------
    // Public API
    // ------------------------------------------------------------------

    /// Run `module` under the interpreter with JIT compilation enabled.
    ///
    /// # Three-phase execution
    ///
    /// **Phase 1 — Eager compilation** of all `FullyTyped` functions (before the
    /// first interpreted call).
    ///
    /// **Phase 2 — Interpreted execution** of `fn_name`.  Any function that was
    /// compiled in Phase 1 fires its JIT handler instead of the interpreter.
    ///
    /// **Phase 3 — Hot-function promotion** after Phase 2: any function whose
    /// call count crossed its tier threshold during Phase 2 is compiled now.
    ///
    /// # Returns
    ///
    /// `Ok(Some(Value))` — the return value of `fn_name`, or
    /// `Ok(None)` for void functions.  Errors from the interpreter are
    /// propagated directly.
    pub fn execute_with_jit(
        &mut self,
        vm: &mut VMCore,
        module: &mut IIRModule,
        fn_name: &str,
        args: &[Value],
    ) -> Result<Option<Value>, VMError> {
        // Phase 1 — compile all FullyTyped functions eagerly.
        let fully_typed_names: Vec<String> = module
            .functions
            .iter()
            .filter(|f| {
                f.type_status == FunctionTypeStatus::FullyTyped
                    && !self.cache.contains(&f.name)
                    && !self.unspecializable.contains(&f.name)
            })
            .map(|f| f.name.clone())
            .collect();

        // One analysis of the module serves the whole pass, so its work is
        // done, and bounded, once.
        let mut callees = ModuleCallees::new(module);
        for name in &fully_typed_names {
            if let Some(fn_) = module.get_function(name) {
                self.compile_fn(vm, &mut callees, fn_);
            }
        }

        // Phase 2 — interpreted execution.
        let result = vm.execute(module, fn_name, args)?;

        // Phase 3 — promote functions that turned hot during Phase 2.
        self.promote_hot_functions(vm, module);

        Ok(result)
    }

    /// Manually compile `fn_name` in the given `module`.
    ///
    /// # Returns
    ///
    /// - `Ok(true)` — compiled successfully.
    /// - `Ok(false)` — function not found, or the backend returned `None`.
    ///
    /// # Errors
    ///
    /// [`JITError::Unspecializable`] — if the function has been permanently
    /// invalidated (deopt rate exceeded 10 %).
    pub fn compile(
        &mut self,
        vm: &mut VMCore,
        module: &IIRModule,
        fn_name: &str,
    ) -> Result<bool, JITError> {
        if self.unspecializable.contains(fn_name) {
            return Err(UnspecializableError::new(fn_name).into());
        }
        let fn_ = match module.get_function(fn_name) {
            Some(f) => f.clone(),
            None => return Ok(false),
        };
        Ok(self.compile_fn(vm, &mut ModuleCallees::new(module), &fn_))
    }

    /// Execute `fn_name` using the compiled binary or the interpreter.
    ///
    /// If the function is compiled, the backend runs it directly.
    /// If not, the interpreter runs it and hot functions are promoted.
    pub fn execute(
        &mut self,
        vm: &mut VMCore,
        module: &mut IIRModule,
        fn_name: &str,
        args: &[Value],
    ) -> Result<Option<Value>, VMError> {
        // Code that runs as VM frames needs no path of its own: `vm.execute`
        // below runs it, or interprets a call whose arguments it declines.
        // Arguments other compiled code cannot carry go to the interpreter.
        let compiled = self
            .cache
            .get(fn_name)
            .filter(|_| !self.backend.resumable())
            .filter(|entry| self.backend.accepts_args(&entry.binary, args));
        if let Some(entry) = compiled {
            let binary = entry.binary.clone();
            let fn_name_owned = entry.fn_name.clone();
            // SECURITY (TOCTOU fix): Snapshot the Arc<AtomicU64> counters
            // *before* running the backend.  This eliminates the window where
            // `invalidate()` could remove the cache entry between the run and
            // the second `cache.get()` call, causing exec_count to be silently
            // skipped and inflating the deopt rate.
            let exec_arc = entry.exec_count_arc();
            let deopt_arc = entry.deopt_count_arc();
            let _ = entry; // release borrow — we hold Arcs to the counters

            // The interpreter is not involved, so its load-time check of the
            // host byte ops is made here (LANG83 A3).
            check_host_ops(module)?;
            // Fail closed: a failure the run met (LANG83 trap, divide by
            // zero, host failure, malformed binary, fuel cap) is this call's
            // `Err`. The VM lends its host streams and globals to the run.
            let backend = &self.backend;
            let result = vm.run_compiled(|ctx| backend.run_with_context(&binary, args, ctx));

            exec_arc.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let ec = exec_arc.load(std::sync::atomic::Ordering::Relaxed);
            let dc = deopt_arc.load(std::sync::atomic::Ordering::Relaxed);
            if ec > 0 && (dc as f64 / ec as f64) > DEOPT_RATE_LIMIT {
                // SECURITY (LOW — silent deopt): queue the event so callers can
                // observe the invalidation via take_deopt_events().
                self.deopt_events.push(fn_name_owned.clone());
                self.invalidate(vm, &fn_name_owned);
            }
            return result.map(Some);
        }

        let result = vm.execute(module, fn_name, args)?;
        self.promote_hot_functions(vm, module);
        Ok(result)
    }

    /// Return `true` if `fn_name` has a cached native binary.
    pub fn is_compiled(&self, fn_name: &str) -> bool {
        self.cache.contains(fn_name)
    }

    /// Return per-function JIT cache statistics.
    ///
    /// Keys in the outer map are function names.  Each inner map has the
    /// keys: `fn_name`, `backend`, `param_count`, `ir_size`, `binary_size`,
    /// `compilation_time_ns`, `exec_count`, `deopt_count`, `deopt_rate`.
    pub fn cache_stats(&self) -> HashMap<String, HashMap<String, String>> {
        self.cache.stats()
    }

    /// Drain and return all deoptimisation events that occurred since the last
    /// call to this method.
    ///
    /// When [`execute`](JITCore::execute) or [`record_deopt`](JITCore::record_deopt)
    /// determines that a function's deopt rate exceeds the 10 % limit, the
    /// function is silently invalidated.  The event is queued here so callers
    /// can react — for example by emitting a log line, incrementing a metrics
    /// counter, or alerting the user.
    ///
    /// Each entry is the **function name** that was permanently invalidated.
    ///
    /// # Example
    ///
    /// ```ignore
    /// // After calling execute() many times:
    /// for name in jit.take_deopt_events() {
    ///     eprintln!("JIT: '{name}' permanently deoptimised — running interpreted");
    /// }
    /// ```
    pub fn take_deopt_events(&mut self) -> Vec<String> {
        std::mem::take(&mut self.deopt_events)
    }

    /// Return the post-optimisation CIR for `fn_name` as a human-readable string.
    ///
    /// Returns an empty string if the function has not been compiled.
    pub fn dump_ir(&self, fn_name: &str) -> String {
        match self.cache.get(fn_name) {
            None => String::new(),
            Some(entry) => entry.ir.iter().map(|i| i.to_string()).collect::<Vec<_>>().join("\n"),
        }
    }

    /// Remove the compiled version of `fn_name` and mark it as unspecializable.
    ///
    /// After this call:
    /// - `is_compiled(fn_name)` returns `false`.
    /// - The JIT will never attempt to re-compile `fn_name`.
    /// - The VM's JIT handler for `fn_name` is removed; interpreted execution
    ///   resumes.
    pub fn invalidate(&mut self, vm: &mut VMCore, fn_name: &str) {
        self.cache.invalidate(fn_name);
        self.unspecializable.insert(fn_name.to_string());
        vm.unregister_jit_handler(fn_name);
    }

    /// Increment the deoptimisation counter for `fn_name`.
    ///
    /// Called by the deopt stub when a compiled function falls back to the
    /// interpreter.  If the deopt rate exceeds the limit, the function is
    /// invalidated.
    pub fn record_deopt(&mut self, vm: &mut VMCore, fn_name: &str) {
        if let Some(entry) = self.cache.get(fn_name) {
            entry.inc_deopt();
            if entry.exec_count() > 0 && entry.deopt_rate() > DEOPT_RATE_LIMIT {
                let name = entry.fn_name.clone();
                let _ = entry; // release borrow
                // SECURITY (LOW — silent deopt): queue the event before invalidating
                // so callers can observe it via take_deopt_events().
                self.deopt_events.push(name.clone());
                self.invalidate(vm, &name);
            }
        }
    }

    // ------------------------------------------------------------------
    // Internal helpers
    // ------------------------------------------------------------------

    /// Compile any function that has crossed its tier threshold.
    fn promote_hot_functions(&mut self, vm: &mut VMCore, module: &mut IIRModule) {
        let counts = vm.fn_call_counts().clone();
        let to_compile: Vec<_> = module
            .functions
            .iter()
            .filter(|f| {
                !self.cache.contains(&f.name)
                    && !self.unspecializable.contains(&f.name)
                    && self.thresholds.get(&f.type_status)
                        .is_some_and(|&thresh| {
                            thresh > 0 // FULLY_TYPED compiled eagerly
                                && counts.get(&f.name).copied().unwrap_or(0) >= thresh
                        })
            }).cloned()
            .collect();

        let mut callees = ModuleCallees::new(module);
        for fn_ in to_compile {
            self.compile_fn(vm, &mut callees, &fn_);
        }
    }

    /// Specialise, optimise, and compile `fn_` via the backend.
    ///
    /// On success:
    /// 1. Stores a [`JITCacheEntry`] in the cache.
    /// 2. Registers a JIT handler with `vm` so subsequent `call fn_name`
    ///    instructions bypass the interpreter.
    ///
    /// Returns `true` on success, `false` on any failure.
    fn compile_fn(
        &mut self,
        vm: &mut VMCore,
        callees: &mut ModuleCallees<'_>,
        fn_: &IIRFunction,
    ) -> bool {
        let t0 = Instant::now();

        // LANG83 PR5b (security review L2): a raw-byte literal is a string
        // value, and the JIT compiles no string op until PR5d. In any other
        // position it is malformed (`BytesOperand`), and CIR would otherwise
        // read it as a name. Either way the function stays on the interpreter
        // tier, which refuses a malformed module at load.
        if fn_
            .instructions
            .iter()
            .flat_map(|i| i.srcs.iter())
            .any(|op| matches!(op, interpreter_ir::Operand::Bytes(_)))
        {
            return false;
        }

        // LANG83 A3: a malformed host byte op, or a write of a string
        // literal (`Trap.Type`, which CIR would read as a register name),
        // stays on the interpreter tier.
        if fn_
            .instructions
            .iter()
            .any(|i| !host_op_is_compilable(i) || !call_is_compilable(i))
        {
            return false;
        }

        // Specialise: IIRFunction → Vec<CIRInstr>. Code that runs as VM
        // frames also gets the interpreter's instruction accounting.
        let resumable = self.backend.resumable();
        let raw_cir = if resumable {
            specialise_metered(fn_, self.min_observations)
        } else {
            specialise(fn_, self.min_observations)
        };

        // Optimise: constant folding + DCE.
        let opt_cir = self.optimizer.run(raw_cir);

        // Compile: Vec<CIRInstr> → backend binary.
        //
        // Use `compile_function` (not the bare `compile`) so the backend
        // receives the function's shape — name, parameters in declaration
        // order, and return type.  A backend that compiles a function with
        // parameters needs this to bind the incoming call arguments to the
        // right registers; `GenericCirJit` pre-seeds its register file with
        // the params, and native backends lay out their ABI prologue from it.
        // IR-only backends ignore the context (the trait's default forwards
        // to `compile`), so this is a strict superset of the old call.
        let ctx = FunctionContext {
            name: &fn_.name,
            params: &fn_.params,
            return_type: &fn_.return_type,
        };
        // Opcode extensions may redefine any op, so on such a VM nothing is
        // known about a callee.
        let calls = fn_.instructions.iter().any(|i| i.op == "call");
        if resumable && calls && vm.has_opcode_extensions() {
            return false;
        }
        let binary = match self.backend.compile_linked(&ctx, &opt_cir, callees) {
            Some(b) => b,
            None => return false,
        };

        // SECURITY: `as_nanos()` returns u128; saturate to u64::MAX rather
        // than silently wrapping on absurdly long compilations (clock skew,
        // suspended processes, fuzz inputs).  Wrapping would produce a
        // near-zero value that poisons any heuristics built on compilation time.
        let elapsed_ns: u64 = t0.elapsed().as_nanos()
            .try_into()
            .unwrap_or(u64::MAX);
        let backend_name = self.backend.name().to_string();
        let param_count = fn_.params.len();

        let entry = JITCacheEntry::new(
            &fn_.name,
            binary.clone(),
            backend_name,
            param_count,
            opt_cir,
            elapsed_ns,
        );
        let exec_arc: Arc<AtomicU64> = entry.exec_count_arc();
        self.cache.put(entry);

        // Register a JIT handler so vm-core bypasses the interpreter.
        //
        // The handler is fallible and FAILS CLOSED: right after the run it
        // drains the backend's error slot (`Backend::take_error`) and returns
        // that failure as `Err`.  vm-core's `call` propagates it with `?`, so
        // an interpreted caller of a trapping compiled function stops at the
        // call — exactly as if the callee had been interpreted.  (Returning
        // the run's placeholder `Value::Null` here instead is the fail-open
        // bug the LANG83 PR1b security review found.)
        let backend = Arc::clone(&self.backend);
        if resumable {
            // Each call is a VM frame; one whose arguments the code cannot
            // carry is interpreted in that frame.
            let binary: Arc<[u8]> = binary.into();
            // What the kind of each call result rests on, checked on entry.
            let assumed = if calls { callees.global_assumptions() } else { Vec::new() };
            vm.register_compiled_function(&fn_.name, move |args, globals| {
                let holds = |(name, kinds): &(String, u8)| global_admits(*kinds, globals.get(name));
                if !backend.accepts_args(&binary, args) || !assumed.iter().all(holds) {
                    return None;
                }
                let activation = backend.activate(&binary, args);
                exec_arc.fetch_add(u64::from(activation.is_some()), Ordering::Relaxed);
                activation
            });
            return true;
        }
        vm.register_compiled_handler(&fn_.name, move |ctx, args| {
            // Arguments the code cannot carry are not an error: the VM
            // interprets this one call (nothing has run yet).
            if !backend.accepts_args(&binary, args) {
                return Err(VMError::CompiledHandlerDeclined);
            }
            let result = backend.run_with_context(&binary, args, ctx);
            exec_arc.fetch_add(1, Ordering::Relaxed);
            result
        });

        true
    }
}

/// `false` for a `call` the compiled tier must not take: its callee must be a
/// name and its arguments registers or scalar literals (CIR would read a
/// string literal as a register name).
fn call_is_compilable(instr: &interpreter_ir::IIRInstr) -> bool {
    use interpreter_ir::Operand;
    instr.op != "call"
        || matches!(instr.srcs.split_first(), Some((Operand::Var(_), args))
            if args.iter().all(|a| !matches!(a, Operand::Str(_) | Operand::Bytes(_))))
}

/// `false` for a host byte instruction the compiled tier must not take: one
/// that breaks the shared shape rules of [`interpreter_ir::host_ops`], or a
/// write whose operand is a string literal.
fn host_op_is_compilable(instr: &interpreter_ir::IIRInstr) -> bool {
    use interpreter_ir::host_ops::{read_byte_end_value, write_byte_operand, HOST_READ_BYTE, HOST_WRITE_BYTE};
    match instr.op.as_str() {
        HOST_READ_BYTE => read_byte_end_value(instr).is_ok(),
        HOST_WRITE_BYTE => {
            write_byte_operand(instr).is_ok_and(|v| !matches!(v, interpreter_ir::Operand::Str(_)))
        }
        _ => true,
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use interpreter_ir::{IIRInstr, IIRFunction, IIRModule, Operand};
    use crate::backend::NullBackend;

    fn simple_module() -> IIRModule {
        let fn_ = IIRFunction::new(
            "main",
            vec![],
            "u8",
            vec![
                IIRInstr::new("const", Some("v".into()), vec![Operand::Int(42)], "u8"),
                IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "u8"),
            ],
        );
        let mut m = IIRModule::new("test", "test");
        m.add_or_replace(fn_);
        m
    }

    fn jit_and_vm() -> (JITCore, VMCore) {
        let mut vm = VMCore::new();
        let jit = JITCore::new(&mut vm, Box::new(NullBackend));
        (jit, vm)
    }

    #[test]
    fn execute_with_jit_returns_result() {
        let (mut jit, mut vm) = jit_and_vm();
        let mut module = simple_module();
        // NullBackend always returns Null from run(), but the interpreter
        // (Phase 2) runs and returns 42.  After Phase 1, "main" gets a JIT
        // handler registered, which replaces the interpreter result.
        let result = jit.execute_with_jit(&mut vm, &mut module, "main", &[]);
        assert!(result.is_ok());
    }

    #[test]
    fn fully_typed_function_compiled_eagerly() {
        let (mut jit, mut vm) = jit_and_vm();
        let mut module = simple_module();
        jit.execute_with_jit(&mut vm, &mut module, "main", &[]).unwrap();
        assert!(jit.is_compiled("main"));
    }

    #[test]
    fn compile_manually() {
        let mut vm = VMCore::new();
        let mut jit = JITCore::new(&mut vm, Box::new(NullBackend));
        let module = simple_module();
        let ok = jit.compile(&mut vm, &module, "main").unwrap();
        assert!(ok);
        assert!(jit.is_compiled("main"));
    }

    #[test]
    fn compile_missing_function_returns_false() {
        let mut vm = VMCore::new();
        let mut jit = JITCore::new(&mut vm, Box::new(NullBackend));
        let module = simple_module();
        let ok = jit.compile(&mut vm, &module, "nonexistent").unwrap();
        assert!(!ok);
    }

    #[test]
    fn compile_unspecializable_function_raises() {
        let mut vm = VMCore::new();
        let mut jit = JITCore::new(&mut vm, Box::new(NullBackend));
        let module = simple_module();
        jit.invalidate(&mut vm, "main");
        let result = jit.compile(&mut vm, &module, "main");
        assert!(matches!(result, Err(JITError::Unspecializable(_))));
    }

    #[test]
    fn invalidate_removes_from_cache() {
        let mut vm = VMCore::new();
        let mut jit = JITCore::new(&mut vm, Box::new(NullBackend));
        let module = simple_module();
        jit.compile(&mut vm, &module, "main").unwrap();
        assert!(jit.is_compiled("main"));
        jit.invalidate(&mut vm, "main");
        assert!(!jit.is_compiled("main"));
    }

    #[test]
    fn dump_ir_empty_for_uncompiled() {
        let (jit, _vm) = jit_and_vm();
        assert_eq!(jit.dump_ir("main"), "");
    }

    #[test]
    fn dump_ir_nonempty_after_compile() {
        let mut vm = VMCore::new();
        let mut jit = JITCore::new(&mut vm, Box::new(NullBackend));
        let module = simple_module();
        jit.compile(&mut vm, &module, "main").unwrap();
        let ir = jit.dump_ir("main");
        // Simple "const + ret" function should produce at least one line.
        assert!(!ir.is_empty());
    }

    #[test]
    fn cache_stats_empty_before_compile() {
        let (jit, _vm) = jit_and_vm();
        assert!(jit.cache_stats().is_empty());
    }

    #[test]
    fn cache_stats_after_compile() {
        let mut vm = VMCore::new();
        let mut jit = JITCore::new(&mut vm, Box::new(NullBackend));
        let module = simple_module();
        jit.compile(&mut vm, &module, "main").unwrap();
        let stats = jit.cache_stats();
        assert!(stats.contains_key("main"));
    }

    #[test]
    fn record_deopt_increments_counter() {
        let mut vm = VMCore::new();
        let mut jit = JITCore::new(&mut vm, Box::new(NullBackend));
        let module = simple_module();
        jit.compile(&mut vm, &module, "main").unwrap();
        jit.record_deopt(&mut vm, "main");
        let stats = jit.cache_stats();
        let entry_stats = &stats["main"];
        assert_eq!(entry_stats["deopt_count"], "1");
    }

    #[test]
    fn with_config_custom_thresholds() {
        let jit = JITCore::with_config(Box::new(NullBackend), 0, 20, 200, 10);
        assert_eq!(jit.thresholds[&FunctionTypeStatus::PartiallyTyped], 20);
        assert_eq!(jit.thresholds[&FunctionTypeStatus::Untyped], 200);
        assert_eq!(jit.min_observations, 10);
    }

    #[test]
    fn execute_falls_back_to_interpreter_when_not_compiled() {
        // Use NullBackend (compiles successfully) — verify that the JIT
        // handler fires correctly after eager compilation.
        let mut vm = VMCore::new();
        let mut jit = JITCore::new(&mut vm, Box::new(NullBackend));
        let mut module = simple_module();
        // Phase 1 compiles eagerly for FullyTyped (NullBackend always succeeds).
        let result = jit.execute_with_jit(&mut vm, &mut module, "main", &[]).unwrap();
        // The JIT handler fires for "main" since it's compiled; NullBackend returns Null.
        // That's expected — just verifying no panic occurs.
        let _ = result;
    }

    #[test]
    fn execute_method_uses_cache() {
        let mut vm = VMCore::new();
        let mut jit = JITCore::new(&mut vm, Box::new(NullBackend));
        let module = simple_module();
        jit.compile(&mut vm, &module, "main").unwrap();
        // Now execute via cache path.
        let mut module2 = simple_module();
        let result = jit.execute(&mut vm, &mut module2, "main", &[]).unwrap();
        // NullBackend always returns Null.
        assert_eq!(result, Some(Value::Null));
    }

    #[test]
    fn take_deopt_events_empty_initially() {
        let (mut jit, _vm) = jit_and_vm();
        assert!(jit.take_deopt_events().is_empty());
    }

    #[test]
    fn take_deopt_events_queues_and_drains() {
        // Manually push a deopt event by simulating record_deopt() exceeding
        // the rate limit.  We need exec_count > 0 and deopt_rate > 10%.
        // The easiest way is to call compile(), then pump exec_count and deopt_count
        // via the cache entry directly, then trigger invalidation via record_deopt().
        //
        // Implementation detail: record_deopt() checks entry.deopt_rate() which
        // is deopt_count / exec_count.  We need to seed exec_count first so the
        // rate isn't division-by-zero, then add enough deopt_count to exceed 10%.
        let mut vm = VMCore::new();
        let mut jit = JITCore::new(&mut vm, Box::new(NullBackend));
        let module = simple_module();
        jit.compile(&mut vm, &module, "main").unwrap();

        // Seed exec_count so ratio math works.
        if let Some(entry) = jit.cache.get("main") {
            for _ in 0..10 {
                entry.inc_exec();
            }
        }

        // Now call record_deopt() enough times to push deopt_rate > 10%.
        // 10 execs + 2 deopts → rate = 0.167 > 0.10.
        jit.record_deopt(&mut vm, "main");
        jit.record_deopt(&mut vm, "main");

        // Function should now be invalidated and event queued.
        let events = jit.take_deopt_events();
        assert!(events.contains(&"main".to_string()), "expected 'main' in deopt events, got {events:?}");
        assert!(!jit.is_compiled("main"), "function should be invalidated after deopt");

        // Events are drained — second call returns empty.
        let events2 = jit.take_deopt_events();
        assert!(events2.is_empty());
    }
}

/// LANG83 A3 on compiled code: the host byte ops use the capabilities the
/// application injected into the VM, with vm-core's behaviour. Every test
/// compiles `main` first and asserts it, so nothing here can pass on the
/// interpreter tier.
#[cfg(test)]
mod host_byte_tests {
    use std::sync::{Arc, Mutex};

    use super::JITCore;
    use crate::generic_jit::GenericCirJit;
    use interpreter_ir::{IIRFunction, IIRInstr, IIRModule, Operand};
    use vm_core::core::VMCore;
    use vm_core::{ByteInput, ByteOutput, HostError, VMError};

    /// What the fake host saw, in order.
    #[derive(Debug, Clone, PartialEq)]
    enum Event {
        Write(u8),
        Flush,
        Read,
    }
    type Log = Arc<Mutex<Vec<Event>>>;

    /// Answers each read with the next entry, then `None`.
    struct Input(Vec<Result<Option<u8>, HostError>>, Log);
    impl ByteInput for Input {
        fn read_byte(&mut self) -> Result<Option<u8>, HostError> {
            self.1.lock().unwrap().push(Event::Read);
            if self.0.is_empty() {
                Ok(None)
            } else {
                self.0.remove(0)
            }
        }
    }

    struct Output(Log, bool);
    impl ByteOutput for Output {
        fn write_byte(&mut self, byte: u8) -> Result<(), HostError> {
            if self.1 {
                return Err(HostError::WriteFailed("closed".into()));
            }
            self.0.lock().unwrap().push(Event::Write(byte));
            Ok(())
        }
        fn flush(&mut self) -> Result<(), HostError> {
            self.0.lock().unwrap().push(Event::Flush);
            Ok(())
        }
    }

    fn read(dest: &str, eof: Option<i64>) -> IIRInstr {
        let srcs = eof.map(Operand::Int).into_iter().collect();
        IIRInstr::new("host_read_byte", Some(dest.into()), srcs, "i64")
    }
    fn write(v: Operand) -> IIRInstr {
        IIRInstr::new("host_write_byte", None, vec![v], "void")
    }
    fn var(name: &str) -> Operand {
        Operand::Var(name.into())
    }

    fn module(mut body: Vec<IIRInstr>) -> IIRModule {
        body.push(IIRInstr::new("ret_void", None, vec![], "void"));
        let mut module = IIRModule::new("host", "test");
        module.add_or_replace(IIRFunction::new("main", vec![], "void", body));
        module
    }

    fn compiled(vm: &mut VMCore, module: &IIRModule) -> JITCore {
        let mut jit = JITCore::new(vm, Box::new(GenericCirJit::new()));
        assert!(matches!(jit.compile(vm, module, "main"), Ok(true)), "main must compile");
        jit
    }

    /// A VM with both capabilities, and the log of what they saw.
    fn vm_with(reads: Vec<Result<Option<u8>, HostError>>, fail_writes: bool) -> (VMCore, Log) {
        let log = Log::default();
        let mut vm = VMCore::new();
        vm.set_byte_input(Input(reads, Arc::clone(&log)));
        vm.set_byte_output(Output(Arc::clone(&log), fail_writes));
        (vm, log)
    }

    fn run(vm: &mut VMCore, mut module: IIRModule) -> Result<(), VMError> {
        let mut jit = compiled(vm, &module);
        jit.execute(vm, &mut module, "main", &[]).map(|_| ())
    }

    #[test]
    fn end_of_input_is_the_operand_and_stays() {
        // The source would answer again after `None`; it must not be asked.
        let (mut vm, log) = vm_with(vec![Ok(None), Ok(Some(9))], false);
        let body = vec![read("a", Some(7)), read("b", Some(8)), write(var("a")), write(var("b"))];
        run(&mut vm, module(body)).unwrap();
        let log = log.lock().unwrap();
        assert_eq!(log.iter().filter(|e| **e == Event::Read).count(), 1);
        assert!(log.contains(&Event::Write(7)) && log.contains(&Event::Write(8)), "{log:?}");
    }

    #[test]
    fn a_value_outside_a_byte_traps_and_nothing_is_truncated() {
        for bad in [256, -1, i64::MIN] {
            let (mut vm, log) = vm_with(vec![], false);
            let body = vec![write(Operand::Int(65)), write(Operand::Int(bad)), write(Operand::Int(66))];
            let err = run(&mut vm, module(body)).unwrap_err();
            assert!(matches!(&err, VMError::Trap { kind } if kind == "Trap.Overflow"), "{bad}: {err}");
            assert_eq!(*log.lock().unwrap(), [Event::Write(65), Event::Flush], "{bad}");
        }
    }

    #[test]
    fn a_float_write_traps_trap_type() {
        let (mut vm, _log) = vm_with(vec![], false);
        let body = vec![
            IIRInstr::new("const", Some("x".into()), vec![Operand::Float(65.0)], "f64"),
            write(var("x")),
        ];
        let err = run(&mut vm, module(body)).unwrap_err();
        assert!(matches!(&err, VMError::Trap { kind } if kind == "Trap.Type"), "{err}");
    }

    #[test]
    fn output_is_flushed_before_every_read_and_at_the_end() {
        let (mut vm, log) = vm_with(vec![Ok(Some(b'x'))], false);
        let body = vec![write(Operand::Int(62)), read("a", None), write(var("a"))];
        run(&mut vm, module(body)).unwrap();
        assert_eq!(
            *log.lock().unwrap(),
            [Event::Write(62), Event::Flush, Event::Read, Event::Write(b'x'), Event::Flush]
        );
    }

    #[test]
    fn an_ungranted_stream_is_denied() {
        for body in [vec![read("a", None)], vec![write(Operand::Int(1))]] {
            let err = run(&mut VMCore::new(), module(body)).unwrap_err();
            assert!(matches!(err, VMError::Host(HostError::Denied)), "{err}");
        }
    }

    #[test]
    fn read_and_write_failures_stay_typed() {
        let failed = HostError::ReadFailed("gone".into());
        let (mut vm, _log) = vm_with(vec![Err(failed.clone())], false);
        let err = run(&mut vm, module(vec![read("a", None)])).unwrap_err();
        assert!(matches!(&err, VMError::Host(e) if *e == failed), "{err}");
        let (mut vm, _log) = vm_with(vec![], true);
        let err = run(&mut vm, module(vec![write(Operand::Int(1))])).unwrap_err();
        assert!(matches!(&err, VMError::Host(HostError::WriteFailed(why)) if why == "closed"), "{err}");
    }

    /// Compiled code reads and writes the VM's own globals. A value its
    /// register cannot carry fails the run rather than reading as 0. A loaded
    /// value is never returned by compiled code (its kind is unknown), so the
    /// callee here writes it out instead.
    #[test]
    fn globals_are_the_vms_and_a_non_integer_one_fails_closed() {
        let global = || Operand::Str("g".into());
        let load = |d: &str| IIRInstr::new("global_load", Some(d.into()), vec![global()], "i64");
        let store = |v: Operand| IIRInstr::new("global_store", None, vec![global(), v], "void");

        let (mut vm, log) = vm_with(vec![], false);
        let body = vec![load("a"), write(var("a")), store(Operand::Int(3)), load("b"), write(var("b"))];
        run(&mut vm, module(body)).unwrap();
        assert_eq!(*log.lock().unwrap(), [Event::Write(0), Event::Write(3), Event::Flush]);

        // The interpreted `main` stores a float; the compiled callee refuses it.
        let mut module = module(vec![
            IIRInstr::new("const", Some("x".into()), vec![Operand::Float(1.5)], "f64"),
            store(var("x")),
            IIRInstr::new("call", Some("r".into()), vec![var("get")], "i64"),
        ]);
        module.add_or_replace(IIRFunction::new(
            "get",
            vec![],
            "i64",
            vec![
                load("v"),
                write(var("v")),
                IIRInstr::new("const", Some("z".into()), vec![Operand::Int(0)], "i64"),
                IIRInstr::new("ret", None, vec![var("z")], "i64"),
            ],
        ));
        let mut vm = VMCore::new();
        let mut jit = JITCore::new(&mut vm, Box::new(GenericCirJit::new()));
        assert!(matches!(jit.compile(&mut vm, &module, "get"), Ok(true)));
        let err = jit.execute(&mut vm, &mut module, "main", &[]).unwrap_err();
        assert!(
            matches!(&err, VMError::CompiledKindMismatch { register: "integer or boolean", value, .. } if value == "f64"),
            "{err:?}"
        );
    }

    /// A parameter's type hint does not say what a caller passes: Oct types a
    /// `bool` parameter `i64`. The compiled code cannot carry the `Bool`, so
    /// that call is interpreted instead of aborting, and everything that can
    /// tell `#t` from `1` (a returned value, a global, equality) agrees with
    /// vm-core. An `Int` argument still runs compiled. A `bool` parameter
    /// handed an `Int` flag is the mirror case.
    #[test]
    fn an_argument_the_compiled_code_cannot_carry_is_interpreted_not_aborted() {
        use vm_core::value::Value;
        let ins = |op: &str, dest: Option<&str>, srcs: Vec<Operand>, ty: &str| {
            IIRInstr::new(op, dest.map(String::from), srcs, ty)
        };
        for (hint, arg, compiled_runs) in [
            ("i64", Operand::Bool(true), 0),
            ("i64", Operand::Int(1), 1),
            ("bool", Operand::Int(1), 0),
            ("bool", Operand::Bool(true), 1),
        ] {
            // id(b) = { g = b; return b }: both uses observe b's kind.
            let id = IIRFunction::new(
                "id",
                vec![("b".into(), hint.into())],
                hint,
                vec![
                    ins("global_store", None, vec![Operand::Str("g".into()), var("b")], "void"),
                    ins("ret", None, vec![var("b")], hint),
                ],
            );
            // main = { a = arg; r = id(a); return r }, called directly by name
            // (interpreter `call`) and as the entry (`JITCore::execute`).
            let main = IIRFunction::new(
                "main",
                vec![],
                "any",
                vec![
                    ins("const", Some("a"), vec![arg.clone()], "any"),
                    ins("call", Some("r"), vec![var("id"), var("a")], "any"),
                    ins("ret", None, vec![var("r")], "any"),
                ],
            );
            let mut module = IIRModule::new("kinds", "test");
            module.add_or_replace(main);
            module.add_or_replace(id);
            let value = match &arg {
                Operand::Bool(b) => Value::Bool(*b),
                _ => Value::Int(1),
            };
            let interpreted = VMCore::new().execute(&mut module.clone(), "main", &[]).unwrap();
            assert_eq!(interpreted, Some(value.clone()));

            let mut vm = VMCore::new();
            let mut jit = JITCore::new(&mut vm, Box::new(GenericCirJit::new()));
            assert!(matches!(jit.compile(&mut vm, &module, "id"), Ok(true)), "{hint}");
            let runs = |jit: &JITCore| jit.cache_stats()["id"]["exec_count"].clone();
            let got = jit.execute(&mut vm, &mut module, "main", &[]).expect("never aborts");
            assert_eq!(got, interpreted, "{hint} {arg:?}");
            assert_eq!(runs(&jit), compiled_runs.to_string(), "{hint} {arg:?}");
            // The entry itself compiled: the same rule.
            let direct = jit.execute(&mut vm, &mut module, "id", std::slice::from_ref(&value));
            assert_eq!(direct.expect("never aborts"), Some(value), "{hint} {arg:?}");
            assert_eq!(runs(&jit), (2 * compiled_runs).to_string(), "{hint} {arg:?}");
        }
    }

    /// An interpreted caller and a compiled callee share one input stream and
    /// one end-of-input state.
    #[test]
    fn the_two_tiers_share_the_streams() {
        let (mut vm, log) = vm_with(vec![Ok(Some(1)), Ok(None), Ok(Some(2))], false);
        let call = |d: &str| IIRInstr::new("call", Some(d.into()), vec![var("next")], "i64");
        let mut module = module(vec![
            call("a"),
            read("b", None),
            call("c"),
            write(var("a")),
            read("d", Some(5)),
            write(var("d")),
        ]);
        module.add_or_replace(IIRFunction::new(
            "next",
            vec![],
            "i64",
            vec![read("r", None), IIRInstr::new("ret", None, vec![var("r")], "i64")],
        ));
        let mut jit = JITCore::new(&mut vm, Box::new(GenericCirJit::new()));
        assert!(matches!(jit.compile(&mut vm, &module, "next"), Ok(true)));
        jit.execute(&mut vm, &mut module, "main", &[]).unwrap();
        let log = log.lock().unwrap();
        assert_eq!(log.iter().filter(|e| **e == Event::Read).count(), 2, "{log:?}");
        assert!(log.contains(&Event::Write(1)) && log.contains(&Event::Write(5)), "{log:?}");
    }
}

/// Differential tests on value **kinds**: compiled code must hand on the kind
/// of value vm-core would (`Int(1)` and `Bool(true)` are different values to
/// `cmp_eq`, a global and a builtin). Each runs one program twice, wholly
/// interpreted and with `callee` compiled, and compares.
#[cfg(test)]
mod compiled_kind_tests {
    use super::JITCore;
    use crate::generic_jit::GenericCirJit;
    use interpreter_ir::{IIRFunction, IIRInstr, IIRModule, Operand};
    use vm_core::core::VMCore;
    use vm_core::value::Value;

    fn var(name: &str) -> Operand {
        Operand::Var(name.into())
    }
    fn g() -> Operand {
        Operand::Str("g".into())
    }
    fn op(name: &str, dest: Option<&str>, srcs: Vec<Operand>, ty: &str) -> IIRInstr {
        IIRInstr::new(name, dest.map(Into::into), srcs, ty)
    }
    /// `main` (never compiled) runs `body`; `callee(a: i64, b: i64)` is the
    /// function under test.
    fn module(body: Vec<IIRInstr>, ret: &str, callee: Vec<IIRInstr>) -> IIRModule {
        let params = vec![("a".into(), "i64".into()), ("b".into(), "i64".into())];
        let mut module = IIRModule::new("kinds", "test");
        module.add_or_replace(IIRFunction::new("main", vec![], "any", body));
        module.add_or_replace(IIRFunction::new("callee", params, ret, callee));
        module
    }

    /// Call `callee(3, 1)`, then return what `tail` computes.
    fn call_then(mut tail: Vec<IIRInstr>) -> Vec<IIRInstr> {
        let args = vec![var("callee"), Operand::Int(3), Operand::Int(1)];
        tail.insert(0, op("call", Some("r"), args, "any"));
        tail
    }

    /// The interpreter's answer and the answer with `callee` offered to the
    /// JIT, plus whether the JIT took it.
    fn both(mut module: IIRModule) -> (Option<Value>, Option<Value>, bool) {
        let interpreted = VMCore::new().execute(&mut module.clone(), "main", &[]).unwrap();
        let mut vm = VMCore::new();
        let mut jit = JITCore::new(&mut vm, Box::new(GenericCirJit::new()));
        let compiled = jit.compile(&mut vm, &module, "callee").unwrap();
        let jitted = jit.execute(&mut vm, &mut module, "main", &[]).unwrap();
        (interpreted, jitted, compiled)
    }

    /// `and` typed `bool` yields `Int(3 & 1)`, not `#t`: stored in a global
    /// and compared, by the interpreter, with `Int(1)`.
    #[test]
    fn an_and_typed_bool_stays_an_integer_in_a_global() {
        let body = call_then(vec![
            op("global_load", Some("v"), vec![g()], "i64"),
            op("const", Some("one"), vec![Operand::Int(1)], "i64"),
            op("cmp_eq", Some("e"), vec![var("v"), var("one")], "bool"),
            op("ret", None, vec![var("e")], "bool"),
        ]);
        let callee = vec![
            op("and", Some("c"), vec![var("a"), var("b")], "bool"),
            op("global_store", None, vec![g(), var("c")], "void"),
            op("ret_void", None, vec![], "void"),
        ];
        let (interpreted, jitted, compiled) = both(module(body, "void", callee));
        assert!(compiled);
        assert_eq!(interpreted, Some(Value::Bool(true)));
        assert_eq!(jitted, interpreted);
    }

    /// The same kind through `ret`, `mov` and an integer `const` under a
    /// `bool` hint: each gives the interpreter's `Int`.
    #[test]
    fn a_bool_hint_does_not_make_an_integer_a_boolean() {
        for make in [
            op("and", Some("c"), vec![var("a"), var("b")], "bool"),
            op("add", Some("c"), vec![var("a"), var("b")], "bool"),
            op("const", Some("c"), vec![Operand::Int(1)], "bool"),
            op("mov", Some("c"), vec![var("a")], "bool"),
        ] {
            let body = call_then(vec![op("ret", None, vec![var("r")], "any")]);
            let callee = vec![make.clone(), op("ret", None, vec![var("c")], "bool")];
            let (interpreted, jitted, compiled) = both(module(body, "bool", callee));
            assert!(compiled, "{make:?}");
            assert!(matches!(interpreted, Some(Value::Int(_))), "{make:?}: {interpreted:?}");
            assert_eq!(jitted, interpreted, "{make:?}");
        }
    }

    /// A `bool`-typed load sees whatever the global holds: `Int(5)`, a
    /// `Bool`, or the `Int(0)` of a never-written one. Copied on, its kind
    /// would matter, so that function is not compiled. Used only by a branch
    /// it cannot, so that one is, and runs without aborting on any of them.
    #[test]
    fn a_bool_global_load_compiles_only_when_its_kind_is_unobserved() {
        let h = || Operand::Str("h".into());
        let copy = vec![
            op("global_load", Some("x"), vec![g()], "bool"),
            op("global_store", None, vec![h(), var("x")], "void"),
            op("ret_void", None, vec![], "void"),
        ];
        let branch = vec![
            op("global_load", Some("x"), vec![g()], "bool"),
            op("jmp_if_false", None, vec![var("x"), var("end")], "void"),
            op("global_store", None, vec![h(), Operand::Int(9)], "void"),
            op("label", None, vec![var("end")], "void"),
            op("ret_void", None, vec![], "void"),
        ];
        let seeds = [None, Some(Operand::Int(5)), Some(Operand::Bool(true))];
        for (callee, compiles) in [(copy, false), (branch, true)] {
            for seed in &seeds {
                let mut body = call_then(vec![
                    op("global_load", Some("v"), vec![h()], "any"),
                    op("ret", None, vec![var("v")], "any"),
                ]);
                if let Some(v) = seed {
                    body.insert(0, op("global_store", None, vec![g(), v.clone()], "void"));
                }
                let (interpreted, jitted, compiled) = both(module(body, "void", callee.clone()));
                assert_eq!(compiled, compiles, "{seed:?}");
                assert_eq!(jitted, interpreted, "{seed:?}");
            }
        }
    }

    /// A register that is a `Bool` on one path and an `Int` on another has no
    /// single kind, so it may reach neither a global nor an equality.
    #[test]
    fn a_kind_the_compiler_cannot_know_is_not_compiled() {
        let observers = [
            op("global_store", None, vec![g(), var("c")], "void"),
            op("cmp_eq", Some("e"), vec![var("c"), var("a")], "bool"),
        ];
        for observe in observers {
            let callee = vec![
                op("cmp_eq", Some("c"), vec![var("a"), var("b")], "bool"),
                op("jmp_if_false", None, vec![var("c"), var("join")], "void"),
                op("and", Some("c"), vec![var("a"), var("b")], "bool"),
                op("label", None, vec![var("join")], "void"),
                observe.clone(),
                // Keeps `e` live past the optimiser's dead-code pass.
                op("jmp_if_false", None, vec![var("e"), var("end")], "void"),
                op("label", None, vec![var("end")], "void"),
                op("ret_void", None, vec![], "void"),
            ];
            let body = call_then(vec![
                op("global_load", Some("v"), vec![g()], "any"),
                op("ret", None, vec![var("v")], "any"),
            ]);
            let module = module(body, "void", callee);
            let mut vm = VMCore::new();
            let mut jit = JITCore::new(&mut vm, Box::new(GenericCirJit::new()));
            assert!(!jit.compile(&mut vm, &module, "callee").unwrap(), "{observe:?}");
        }
    }
}
