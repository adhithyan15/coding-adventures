//! [`VMCore`] — the public API for the vm-core register interpreter.
//!
//! `VMCore` is a generic, language-agnostic register VM that executes
//! `InterpreterIR` (IIR) modules.  A language front-end produces an
//! `IIRModule` containing `IIRFunction` objects; calling `execute()` runs
//! the nominated entry-point function and returns the result.
//!
//! # Architecture
//!
//! ```text
//!              ┌─────────────┐
//!  IIRModule ──▶│  VMCore     │──▶  return Value
//!              │             │
//!              │ ┌─────────┐ │
//!              │ │ frame   │ │  ← VMFrame stack (one per call)
//!              │ │ stack   │ │
//!              │ └─────────┘ │
//!              │ ┌─────────┐ │
//!              │ │ opcode  │ │  ← handler lookup (O(1) match)
//!              │ │ table   │ │
//!              │ └─────────┘ │
//!              │ ┌─────────┐ │
//!              │ │profiler │ │  ← type observations → jit-core
//!              │ └─────────┘ │
//!              └─────────────┘
//! ```
//!
//! # Key configuration
//!
//! | Field | Default | Effect |
//! |-------|---------|--------|
//! | `u8_wrap` | `false` | Mask arithmetic results with `& 0xFF` (Tetrad mode) |
//! | `profiler_enabled` | `true` | Enable inline type profiling |
//! | `max_frames` | 512 | Maximum call-stack depth |
//! | `max_register_slots` | 2²² | Register slots (capacity) all live frames may hold together (96 MiB of `Value`s) |
//!
//! # JIT integration
//!
//! Call `register_jit_handler(fn_name, handler)` to short-circuit the
//! interpreter for a compiled function.  The handler receives a slice of
//! argument values and returns the result.  The handler is invoked whenever
//! the interpreter encounters a `call` instruction naming that function,
//! before the interpreter would normally push a new frame.
//!
//! # Thread safety
//!
//! Not thread-safe.  Each thread should own its own `VMCore` instance.
//!
//! # Example
//!
//! ```
//! use vm_core::core::VMCore;
//! use vm_core::value::Value;
//! use interpreter_ir::module::IIRModule;
//! use interpreter_ir::function::IIRFunction;
//! use interpreter_ir::instr::{IIRInstr, Operand};
//!
//! let fn_ = IIRFunction::new(
//!     "main",
//!     vec![],
//!     "u8",
//!     vec![
//!         IIRInstr::new("const", Some("v".into()), vec![Operand::Int(42)], "u8"),
//!         IIRInstr::new("ret",   None,             vec![Operand::Var("v".into())], "u8"),
//!     ],
//! );
//! let mut module = IIRModule::new("test", "test");
//! module.add_or_replace(fn_);
//!
//! let mut vm = VMCore::new();
//! let result = vm.execute(&mut module, "main", &[]).unwrap();
//! assert_eq!(result, Some(Value::Int(42)));
//! ```

use crate::builtins::BuiltinRegistry;
use crate::dispatch::{run_dispatch_loop, DispatchCtx, JitHandlerMap, OpcodeHandler};
use crate::errors::VMError;
use crate::frame::VMFrame;
use crate::io::{SharedSink, StdoutSink};
use crate::profiler::VMProfiler;
use crate::value::Value;
use interpreter_ir::module::IIRModule;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// The vm-core register interpreter.
pub struct VMCore {
    // ------------------------------------------------------------------
    // Configuration (set at construction, usually not changed after)
    // ------------------------------------------------------------------
    /// When `true`, all arithmetic results are masked with `& 0xFF`.
    ///
    /// Required for Tetrad compatibility (8-bit register semantics).
    /// Disabled by default so other languages get full 64-bit precision.
    pub u8_wrap: bool,

    /// Toggle the inline type profiler.
    ///
    /// Disable for benchmarks where profiling overhead is unwanted.
    /// Default: `true`.
    pub profiler_enabled: bool,

    /// Hard limit on call-stack depth.
    ///
    /// Prevents stack overflow from runaway recursion — raises
    /// `VMError::FrameOverflow` instead.  Default: 512.
    pub max_frames: usize,

    /// VM-wide budget of register slots, summed over every live frame.
    ///
    /// `max_frames` bounds how *deep* the call stack gets and
    /// [`VMFrame::MAX_FRAME_REGISTERS`] how big *one* frame gets, but their
    /// product (512 × 65,536 slots ≈ 768 MiB) is no useful bound: a
    /// three-instruction recursive function that does `store_reg 65535, …`
    /// reaches it.  This budget caps the sum directly, so the register files
    /// of one `execute` occupy at most `max_register_slots ×
    /// size_of::<Value>()` bytes.  Growing past it raises
    /// [`VMError::RegisterBudgetExceeded`].
    ///
    /// Counted in `Vec` capacity (what is allocated), checked whenever a
    /// register file grows; see the [`crate::frame`] module docs for why a
    /// running sum down the stack is exact.  Default:
    /// [`Self::DEFAULT_MAX_REGISTER_SLOTS`] (2²² slots, 96 MiB), which keeps
    /// every function that ran before the budget existed running to the same
    /// depth — see that constant for the exact guarantee.
    pub max_register_slots: usize,

    /// Maximum number of distinct addresses in the flat memory map.
    ///
    /// Guards against unbounded `HashMap` growth from loops that call
    /// `store_mem` with ever-increasing addresses.  Default: 1_000_000.
    pub max_memory_entries: usize,

    /// Aggregate ceiling on live bytes across every `gc_alloc`'d object
    /// (`FlatHeap::live_bytes`), checked before each allocation alongside
    /// `max_memory_entries`'s object-*count* cap.
    ///
    /// `max_memory_entries` bounds how many objects can be live at once, but
    /// says nothing about any single object's size — `gc_alloc [<size_bytes>]`
    /// takes an explicit, IR-controlled byte count, so a handful of
    /// allocations each requesting gigabytes would pass the count cap
    /// outright. This is a genuinely separate unit (bytes, not a count) from
    /// `max_memory_entries`, so it's its own field rather than a derived
    /// multiple. Default: 64 MiB — generous enough for a legitimate large
    /// single allocation (e.g. a multi-megabyte byte buffer) while still
    /// bounding runaway per-allocation requests.
    pub max_gc_heap_bytes: usize,

    /// Optional hard cap on the total number of instructions dispatched per
    /// `execute()` call.
    ///
    /// `None` — no limit (suitable for trusted, ahead-of-time compiled code).
    /// `Some(N)` — raises `VMError::Custom` after N instructions, preventing
    /// infinite-loop denial-of-service when running untrusted user code.
    pub max_instructions: Option<u64>,

    // ------------------------------------------------------------------
    // Runtime state
    // ------------------------------------------------------------------
    /// Active call-stack frames (top = last).
    frames: Vec<VMFrame>,

    /// Flat address-space memory (used by `load_mem` / `store_mem` / I/O).
    memory: HashMap<i64, Value>,

    /// Module-level global variables (LANG-FULL E6), keyed by name.
    /// `global_store("g", v)` writes here; `global_load("g")` reads it (a
    /// never-written global reads as `Value::Int(0)`, matching the zero-init the
    /// code-gen backends give their `_twig_globals` slots). This is distinct
    /// from `memory` (addressed by `i64`) and from the dynamic
    /// `call_builtin "global_set"/"global_get"` table the Twig front-end uses —
    /// these are the *lowered, typed* `global_load`/`global_store` IIR ops a
    /// statically-typed frontend (ALGOL procedures over an enclosing variable)
    /// emits directly.
    globals: HashMap<String, Value>,

    /// Heap of bounds-checked arrays (LANG-FULL E5). `alloc_array` pushes a new
    /// `Vec<Value>` and binds its 0-based index as the array *handle* (an
    /// `i64`); `array_get`/`array_set` index the `Vec` with a range check, and
    /// `array_len` reads its length. This is the interpreter's representation of
    /// the representation-agnostic IIR array — the managed backends use a native
    /// array, the static backends a length-prefixed flat block, but the VM keeps
    /// it simplest with a per-allocation `Vec` so distinct arrays never alias
    /// (unlike the single Brainfuck byte-tape, which is one flat space).
    arrays: Vec<Vec<Value>>,

    /// The shared GC engine (`gc-core`'s `FlatHeap`) `gc_alloc`'d objects live
    /// on. This is a real, per-`VMCore` collector instance — not a C-ABI
    /// singleton like `gc-core-capi`'s — allocating and collecting through
    /// the exact same engine the native-AOT backends use, just linked
    /// directly as a Rust dependency instead of through the C ABI. Rooted
    /// precisely at each `safepoint` from `Value::HeapRef`s found in
    /// `frames`/`globals`/`memory`/`arrays` (see `dispatch::run_safepoint`) —
    /// no stack scanning needed, because an interpreter already knows
    /// exactly where every reference lives.
    heap: gc_core::FlatHeap,

    /// **(AOT00-T10)** Kind id `heap` registers `handle_gc_alloc`'s default 2-field
    /// (`{0, 8}`) shape under — every current `alloc`/`gc_alloc` emission site in the
    /// pipeline passes zero operands, always this same 16-byte default (confirmed by
    /// grep across every call site; see `AOT00-T1v`'s own finding). Registered via
    /// [`gc_core::FlatHeap::register_tagged_kind`], NOT `register_kind` — vm-core's
    /// fields are NaN-boxed tagged words (`Value::HeapRef`/`Value::Int` share the same
    /// ref-shaped slot, disambiguated only by the tag bits `handle_gc_field_store`
    /// writes and `FIELD_TAG_MASK`/`FIELD_TAG_HEAP_REF` read back), so the boxed mode
    /// `register_kind` uses (every slot always a reference-candidate) would be unsound
    /// here — see `handle_gc_alloc`'s own doc and `code/specs/AOT00-T10-tagged-field-
    /// kinds.md` for the full soundness argument this field's registration relies on.
    /// `handle_gc_alloc` uses this kind only when its own `bytes == 16` (the one shape
    /// proven to match); any other size falls back to kind `0`, unconditionally sound
    /// per `FlatHeap`'s own "unregistered kind falls back to conservative" invariant.
    pair_kind: u16,

    /// Live count of `gc_alloc`'d objects — incremented on `gc_alloc`,
    /// decremented by each collection's `freed` count (a relocated survivor
    /// under compaction is not freed, so it correctly stays counted).
    ///
    /// This is a **security-relevant cap input**, not just a metric:
    /// `gc_field_load`/`gc_field_store` bounds-check against
    /// `FlatHeap::payload_size_at_base`, which is O(live object count) (it walks the
    /// block list — the same cost `kind_of`'s own docs already flag as
    /// unsuitable for a hot per-instruction loop). Without a cap on how many
    /// objects can be live at once, a program could allocate N objects then
    /// perform M field accesses against the oldest one for O(N·M) wall-clock
    /// work while an instruction budget (`max_instructions`) only charges
    /// O(N+M) — a quadratic blowup that defeats the budget's intended linear
    /// bound. `handle_gc_alloc` enforces `max_memory_entries` against this
    /// counter before allocating, exactly mirroring the aggregate ceiling
    /// `handle_alloc`/`handle_alloc_array` already enforce against
    /// `ctx.arrays.len()`. Tracked in O(1) precisely *because* `FlatHeap`
    /// itself doesn't expose an O(1) live-object counter (only `live_bytes`,
    /// which bounds total payload size, not object *count* — the actual
    /// driver of `payload_size_at_base`'s O(n) cost).
    gc_object_count: usize,

    /// JIT handler registry.  When a `call` instruction names a function
    /// listed here, the handler is called instead of the interpreter.
    jit_handlers: JitHandlerMap,

    /// Language-specific opcode extensions.  Entries here shadow the
    /// standard opcode table, enabling languages to add or override any
    /// mnemonic.
    extra_opcodes: HashMap<String, OpcodeHandler>,

    /// Built-in function registry for `call_builtin` instructions.
    builtins: BuiltinRegistry,

    /// Where the output builtins write. Injected, never assumed: the
    /// composing program installs its sink with
    /// [`VMCore::set_output_sink`] (stdout by default, so existing programs
    /// behave identically). A browser host installs its console bridge, a
    /// test its capture buffer, bare metal its UART or null — `vm-core`
    /// never names any of them.
    output: crate::io::SharedSink,

    /// Per-function call count accumulator (distinct from `IIRFunction.call_count`
    /// which lives on the module).  Exposed via `fn_call_counts()`.
    fn_call_counts: HashMap<String, u32>,

    /// The inline type profiler.  `None` when `profiler_enabled = false`.
    profiler: Option<VMProfiler>,

    // ------------------------------------------------------------------
    // Metrics (read-only externally via accessor methods)
    // ------------------------------------------------------------------
    /// Total instructions dispatched since construction.
    metrics_instrs: u64,
    /// Total JIT handler invocations since construction.
    metrics_jit_hits: u64,

    // ── LANG17: branch + loop metrics ────────────────────────────────────
    /// Per-function, per-ip conditional branch taken/not-taken counts.
    ///
    /// Written by `jmp_if_true` / `jmp_if_false` handlers in the dispatch
    /// loop.  Read via `VMCore::branch_profile(fn_name, ip)`.
    branch_stats: HashMap<String, HashMap<usize, crate::branch_stats::BranchStats>>,

    /// Per-function, per-source-ip back-edge (loop iteration) counts.
    ///
    /// Written whenever any jump lands on an earlier instruction index.
    /// Read via `VMCore::loop_iterations(fn_name)`.
    loop_back_edge_counts: HashMap<String, HashMap<usize, u64>>,
}

impl VMCore {
    /// Default [`Self::max_register_slots`]: 2²² = 4,194,304 register slots,
    /// 96 MiB of 24-byte `Value`s across the whole call stack — still 8×
    /// below the ~768 MiB (512 × 65,536 slots) it exists to prevent.
    ///
    /// # Why 2²², not 2²⁰
    ///
    /// The budget counts **capacity**, and capacity runs ahead of use:
    /// growth doubles from the pre-allocation (the frontend's
    /// `register_count` hint — 8 by default, which almost every frontend
    /// keeps), so a frame using `u` slots holds up to the next power of two
    /// above `u`:
    ///
    /// ```text
    ///   capacity  ≤  max( pre-allocation ,  2·u − 1 )      (doubling slack < 2×)
    /// ```
    ///
    /// At 2²⁰ a function using 2,049 registers held 4,096 a frame and stopped
    /// at depth 255 with `RegisterBudgetExceeded` where it used to reach 512.
    /// At 2²² the full 512-frame stack gets 8,192 slots a frame, so:
    ///
    /// - a function whose frames use ≤ 4,096 registers (and pre-allocate
    ///   ≤ 8,192) reaches `max_frames` = 512, whatever its hint; and
    /// - frames of up to the 65,536-register frame limit reach depth 64.
    ///
    /// Only deeper or larger stacks than these — the shapes that used to pin
    /// hundreds of MiB — meet the budget.
    pub const DEFAULT_MAX_REGISTER_SLOTS: usize = 1 << 22;

    /// Create a `VMCore` with sensible defaults.
    pub fn new() -> Self {
        // Attest generational-barrier coverage (gc-core AOT00-T8): `should_collect_minor`
        // is hardcoded `false` on a fresh `FlatHeap` until this is set, because a minor
        // collection's soundness depends on every old→young reference store having gone
        // through `write_barrier`. vm-core satisfies that: `handle_gc_field_store` — the
        // only op that stores a reference into a heap object's field — calls
        // `ctx.heap.write_barrier` unconditionally on every store. Unlike the native-AOT/
        // LLVM code generators (which do not emit the barrier yet, so must NOT attest
        // this), vm-core can safely opt in here once, at construction. This attestation
        // binds every opcode that ever runs against `DispatchCtx.heap` — including
        // extension opcodes registered via `register_opcode` — not just the built-in
        // table: an extension that writes a heap-object field must call the barrier too.
        let mut heap = gc_core::FlatHeap::new();
        heap.set_auto_minor(true);
        // (AOT00-T10) Register the tagged-mode pair kind `handle_gc_alloc`'s default
        // 16-byte allocation uses — see `pair_kind`'s own doc for the full soundness
        // argument (why `register_tagged_kind`, not `register_kind`, is the sound
        // choice for vm-core's NaN-boxed fields).
        //
        // SAFETY: every write to offsets 0 and 8 of a `pair_kind`-tagged object goes
        // through `handle_gc_field_store` (the only op that writes a `gc_alloc`'d
        // object's fields), which unconditionally applies the tag convention this
        // registration trusts (`FIELD_TAG_HEAP_REF` for a `Value::HeapRef`, a shifted
        // value — never that tag — for a `Value::Int`) before storing.
        let pair_kind = unsafe { heap.register_tagged_kind(&[0, 8]) };
        // One shared output sink: the registry's output builtins and this
        // VM close over the same handle, so `set_output_sink` swaps both
        // atomically and output can never split across two destinations.
        let output: SharedSink = Arc::new(Mutex::new(StdoutSink));
        let mut builtins = BuiltinRegistry::new();
        builtins.set_output_sink(output.clone());
        VMCore {
            u8_wrap: false,
            profiler_enabled: true,
            max_frames: 512,
            max_register_slots: VMCore::DEFAULT_MAX_REGISTER_SLOTS,
            max_memory_entries: 1_000_000,
            max_gc_heap_bytes: 64 * 1024 * 1024,
            max_instructions: None, // unlimited — trusted code path
            frames: Vec::new(),
            memory: HashMap::new(),
            globals: HashMap::new(),
            arrays: Vec::new(),
            heap,
            pair_kind,
            gc_object_count: 0,
            jit_handlers: HashMap::new(),
            extra_opcodes: HashMap::new(),
            builtins,
            output,
            fn_call_counts: HashMap::new(),
            profiler: Some(VMProfiler::new()),
            metrics_instrs: 0,
            metrics_jit_hits: 0,
            branch_stats: HashMap::new(),
            loop_back_edge_counts: HashMap::new(),
        }
    }

    /// Create a `VMCore` with `u8_wrap = true` (Tetrad 8-bit mode).
    pub fn with_u8_wrap() -> Self {
        let mut vm = VMCore::new();
        vm.u8_wrap = true;
        vm
    }

    // ------------------------------------------------------------------
    // JIT integration
    // ------------------------------------------------------------------

    /// Register a native handler for `fn_name`.
    ///
    /// When the interpreter encounters `call fn_name`, it calls this handler
    /// with the resolved argument values instead of pushing a new frame.
    /// Call `unregister_jit_handler` to revert to interpreted execution.
    ///
    /// The handler returns `Result`: `Err` (e.g. [`VMError::Trap`] or
    /// [`VMError::DivisionByZero`]) stops the calling program exactly as the
    /// same failure in interpreted code would — `execute` returns that error
    /// and no later instruction of any caller runs.
    pub fn register_jit_handler<F>(&mut self, fn_name: impl Into<String>, handler: F)
    where
        F: Fn(&[Value]) -> Result<Value, VMError> + Send + Sync + 'static,
    {
        self.jit_handlers.insert(fn_name.into(), Box::new(handler));
    }

    /// Remove the JIT handler for `fn_name`, reverting to interpreted execution.
    pub fn unregister_jit_handler(&mut self, fn_name: &str) {
        self.jit_handlers.remove(fn_name);
    }

    /// Return `true` if a JIT handler is registered for `fn_name`.
    pub fn is_jit_compiled(&self, fn_name: &str) -> bool {
        self.jit_handlers.contains_key(fn_name)
    }

    // ------------------------------------------------------------------
    // Language extension
    // ------------------------------------------------------------------

    /// Register a language-specific opcode handler.
    ///
    /// Entries here shadow the standard opcode table.  Use this to add
    /// language-specific opcodes (e.g. `"tetrad.move"`) without subclassing.
    pub fn register_opcode(&mut self, op: impl Into<String>, handler: OpcodeHandler) {
        self.extra_opcodes.insert(op.into(), handler);
    }

    /// Return a mutable reference to the built-in registry.
    pub fn builtins_mut(&mut self) -> &mut BuiltinRegistry {
        &mut self.builtins
    }

    // ------------------------------------------------------------------
    // Execution
    // ------------------------------------------------------------------

    /// Execute the named function in `module` with the given arguments.
    ///
    /// # Arguments
    ///
    /// - `module` — the program to run; its `IIRFunction` call counts and
    ///   profiling feedback slots are mutated in place.
    /// - `fn_name` — name of the entry-point function.
    /// - `args` — argument values, mapped to the first N parameters.
    ///
    /// # Returns
    ///
    /// The value produced by the outermost `ret` instruction, or `None` if
    /// the function ends with `ret_void`.
    ///
    /// # Errors
    ///
    /// Before running anything, every function in `module` is checked
    /// against the frame register limit ([`check_register_limits`]); a
    /// function that needs more than [`VMFrame::MAX_FRAME_REGISTERS`]
    /// registers fails the call with [`VMError::RegisterLimitExceeded`] and
    /// no instruction executes.  Likewise a module whose string literals do
    /// not fit its LANG83 string ceiling fails with
    /// [`VMError::InvalidModule`] ([`check_str_ceiling`], #18800).
    /// Otherwise any error an instruction raises.
    ///
    /// On error the call stack is cleared before returning, so a failed run
    /// does not keep up to [`Self::max_register_slots`] of register files
    /// alive until the next `execute` (a successful run always ends with an
    /// empty stack anyway).
    pub fn execute(
        &mut self,
        module: &mut IIRModule,
        fn_name: &str,
        args: &[Value],
    ) -> Result<Option<Value>, VMError> {
        let result = self.run_entry(module, fn_name, args);
        if result.is_err() {
            self.frames.clear();
        }
        result
    }

    /// The body of [`Self::execute`], leaving the call stack as the error
    /// found it — `execute` clears it; tests inspect it.
    fn run_entry(
        &mut self,
        module: &mut IIRModule,
        fn_name: &str,
        args: &[Value],
    ) -> Result<Option<Value>, VMError> {
        // Find the entry-point function.
        let fn_idx = module
            .functions
            .iter()
            .position(|f| f.name == fn_name)
            .ok_or_else(|| VMError::UnknownOpcode(format!("function {fn_name:?}")))?;

        // Load-time check: refuse a module with a function too big for a
        // frame, naming it, before any output or side effect happens.
        check_register_limits(module)?;
        // And one whose string literals do not fit its string ceiling
        // (LANG83 PR5a, #18800) — the compiled columns refuse it too.
        check_str_ceiling(module)?;

        // Build the root frame.  `for_function` sizes the register file to
        // at least one slot per parameter, so the argument writes are in
        // bounds.
        let entry = &module.functions[fn_idx];
        let mut root_frame = VMFrame::for_call(entry, None, 0, self.max_register_slots)?;
        for (i, arg) in args.iter().enumerate().take(entry.params.len()) {
            root_frame.registers[i] = arg.clone();
        }

        // Push root frame and run.
        self.frames.clear();
        self.frames.push(root_frame);

        // Count the entry-point call (handle_call only counts callee functions
        // reached via `call` instructions, not the top-level execute() entry).
        *self.fn_call_counts.entry(fn_name.to_string()).or_insert(0) += 1;

        let mut profiler = if self.profiler_enabled {
            Some(VMProfiler::new())
        } else {
            None
        };

        // Reset the per-execute instruction counter so max_instructions applies
        // to this invocation, not cumulative lifetime instructions.
        let instrs_before = self.metrics_instrs;

        // LANG83 PR5a: read before `module.functions` is borrowed below.
        let str_max_bytes = module.str_ceiling();
        let mut ctx = DispatchCtx {
            frames: &mut self.frames,
            module_fns: &mut module.functions,
            builtins: &self.builtins,
            memory: &mut self.memory,
            globals: &mut self.globals,
            arrays: &mut self.arrays,
            heap: &mut self.heap,
            pair_kind: self.pair_kind,
            gc_object_count: &mut self.gc_object_count,
            u8_wrap: self.u8_wrap,
            max_frames: self.max_frames,
            max_register_slots: self.max_register_slots,
            max_memory_entries: self.max_memory_entries,
            max_gc_heap_bytes: self.max_gc_heap_bytes,
            // Use saturating_add so that a near-u64::MAX metrics_instrs + a
            // large limit does not overflow (which would panic in debug builds
            // or wrap silently in release builds, disabling the limit).
            max_instructions: self
                .max_instructions
                .map(|limit| instrs_before.saturating_add(limit)),
            str_max_bytes: str_max_bytes as usize,
            fn_call_counts: &mut self.fn_call_counts,
            metrics_instrs: &mut self.metrics_instrs,
            metrics_jit_hits: &mut self.metrics_jit_hits,
            branch_stats: &mut self.branch_stats,
            loop_back_edge_counts: &mut self.loop_back_edge_counts,
            tracer: None,
        };

        // extra_opcodes and jit_handlers are passed as separate references
        // so that handlers can also borrow ctx mutably without conflict.
        let result = run_dispatch_loop(
            &mut ctx,
            &self.extra_opcodes,
            &self.jit_handlers,
            &mut profiler,
        )?;
        self.profiler = profiler;
        Ok(result)
    }

    /// Execute `fn_name` and record a per-instruction `VMTrace` for each
    /// dispatched instruction.
    ///
    /// Returns `(result, traces)`.  Traces are in execution order.
    ///
    /// **Overhead warning**: this path clones the register file twice per
    /// instruction.  Use only for debugging, test assertions, and reproducer
    /// generation — never on the hot measurement path.
    pub fn execute_traced(
        &mut self,
        module: &mut IIRModule,
        fn_name: &str,
        args: &[Value],
    ) -> Result<(Option<Value>, Vec<crate::trace::VMTrace>), VMError> {
        let fn_idx = module
            .functions
            .iter()
            .position(|f| f.name == fn_name)
            .ok_or_else(|| VMError::UnknownOpcode(format!("function {fn_name:?}")))?;

        // Same load-time checks as `execute`.
        check_register_limits(module)?;
        check_str_ceiling(module)?;

        let entry = &module.functions[fn_idx];
        let mut root_frame = VMFrame::for_call(entry, None, 0, self.max_register_slots)?;
        for (i, arg) in args.iter().enumerate().take(entry.params.len()) {
            root_frame.registers[i] = arg.clone();
        }

        self.frames.clear();
        self.frames.push(root_frame);

        // Count the entry-point call (same as execute()).
        *self.fn_call_counts.entry(fn_name.to_string()).or_insert(0) += 1;

        let mut profiler = if self.profiler_enabled {
            Some(VMProfiler::new())
        } else {
            None
        };

        let instrs_before = self.metrics_instrs;
        let mut traces: Vec<crate::trace::VMTrace> = Vec::new();

        // LANG83 PR5a: read before `module.functions` is borrowed below.
        let str_max_bytes = module.str_ceiling();
        let mut ctx = DispatchCtx {
            frames: &mut self.frames,
            module_fns: &mut module.functions,
            builtins: &self.builtins,
            memory: &mut self.memory,
            globals: &mut self.globals,
            arrays: &mut self.arrays,
            heap: &mut self.heap,
            pair_kind: self.pair_kind,
            gc_object_count: &mut self.gc_object_count,
            u8_wrap: self.u8_wrap,
            max_frames: self.max_frames,
            max_register_slots: self.max_register_slots,
            max_memory_entries: self.max_memory_entries,
            max_gc_heap_bytes: self.max_gc_heap_bytes,
            max_instructions: self
                .max_instructions
                .map(|limit| instrs_before.saturating_add(limit)),
            str_max_bytes: str_max_bytes as usize,
            fn_call_counts: &mut self.fn_call_counts,
            metrics_instrs: &mut self.metrics_instrs,
            metrics_jit_hits: &mut self.metrics_jit_hits,
            branch_stats: &mut self.branch_stats,
            loop_back_edge_counts: &mut self.loop_back_edge_counts,
            tracer: Some(&mut traces),
        };

        let result = run_dispatch_loop(
            &mut ctx,
            &self.extra_opcodes,
            &self.jit_handlers,
            &mut profiler,
        );
        // Same as `execute`: a failed run releases its frames now.
        let result = match result {
            Ok(value) => value,
            Err(err) => {
                self.frames.clear();
                return Err(err);
            }
        };
        self.profiler = profiler;
        Ok((result, traces))
    }

    // ------------------------------------------------------------------
    // Metrics / introspection
    // ------------------------------------------------------------------

    /// Total instructions dispatched since construction.
    pub fn metrics_instrs(&self) -> u64 {
        self.metrics_instrs
    }

    /// Total JIT handler invocations since construction.
    pub fn metrics_jit_hits(&self) -> u64 {
        self.metrics_jit_hits
    }

    /// Per-function call counts accumulated by the interpreter.
    ///
    /// Note: JIT handler calls are counted separately in `metrics_jit_hits`,
    /// not in this map.
    pub fn fn_call_counts(&self) -> &HashMap<String, u32> {
        &self.fn_call_counts
    }

    /// Total profiling observations recorded in the last `execute()` call.
    pub fn total_observations(&self) -> u64 {
        self.profiler.as_ref().map_or(0, |p| p.total_observations())
    }

    /// Read-only view of the shared GC engine `gc_alloc`'d objects live on.
    ///
    /// Useful for tests and diagnostics (live byte count, collection count,
    /// profile) without exposing mutation outside the dispatch loop.
    pub fn gc_heap(&self) -> &gc_core::FlatHeap {
        &self.heap
    }

    /// Mutable view of the shared GC heap: the fault-injection seam.
    ///
    /// Tests arm `set_alloc_fault_after` here to force allocation failures
    /// and prove every `gc_alloc` site in a program returns a typed error
    /// instead of panicking or corrupting memory — vm-core runs standalone,
    /// with no other component in the loop.
    pub fn gc_heap_mut(&mut self) -> &mut gc_core::FlatHeap {
        &mut self.heap
    }

    /// Install the output sink the composing program created, rebinding all
    /// five output builtins to it and replacing the stdout default.
    ///
    /// This is the "no globals bag" rule made concrete: `vm-core` never
    /// assumes stdout (or any output) exists — the composer passes in
    /// whatever the target has (console bridge, capture buffer, UART,
    /// null), and the core writes through the trait. After this call no
    /// program running on this VM can reach the process stdout.
    pub fn set_output_sink(&mut self, sink: crate::io::SharedSink) {
        self.output = sink.clone();
        self.builtins.set_output_sink(sink);
    }

    /// The installed output sink (stdout by default).
    pub fn output_sink(&self) -> &crate::io::SharedSink {
        &self.output
    }

    // ── LANG17: branch / loop / hot-function introspection ────────────────

    /// Names of functions called at least `threshold` times.
    ///
    /// Useful for identifying hot functions that the JIT should prioritise.
    /// The list is sorted by call count descending.
    // Explicit descending comparator is clearer than sort_by_key+Reverse here (allow 1.97 unnecessary_sort_by).
    #[allow(clippy::unnecessary_sort_by)]
    pub fn hot_functions(&self, threshold: u32) -> Vec<String> {
        let mut pairs: Vec<(&String, u32)> = self
            .fn_call_counts
            .iter()
            .filter(|(_, &count)| count >= threshold)
            .map(|(name, &count)| (name, count))
            .collect();
        pairs.sort_by(|a, b| b.1.cmp(&a.1));
        pairs.into_iter().map(|(name, _)| name.clone()).collect()
    }

    /// Branch taken/not-taken statistics for the conditional at instruction
    /// index `ip` in function `fn_name`.
    ///
    /// Returns `None` if that instruction has never been observed (function
    /// not called, or non-conditional instruction at `ip`).
    pub fn branch_profile(
        &self,
        fn_name: &str,
        ip: usize,
    ) -> Option<&crate::branch_stats::BranchStats> {
        self.branch_stats.get(fn_name)?.get(&ip)
    }

    /// Back-edge (loop iteration) counts for all back-edges in `fn_name`.
    ///
    /// Keys are the instruction index of the jump instruction.  Values are
    /// the number of times that jump was executed as a backward jump.
    ///
    /// Returns an empty map if the function has never been called or has no
    /// back-edges.
    pub fn loop_iterations(&self, fn_name: &str) -> HashMap<usize, u64> {
        self.loop_back_edge_counts
            .get(fn_name)
            .cloned()
            .unwrap_or_default()
    }

    /// Reference to the full branch-stats map (all functions).
    pub fn all_branch_stats(
        &self,
    ) -> &HashMap<String, HashMap<usize, crate::branch_stats::BranchStats>> {
        &self.branch_stats
    }

    /// Reference to the full loop-back-edge-counts map (all functions).
    pub fn all_loop_back_edge_counts(&self) -> &HashMap<String, HashMap<usize, u64>> {
        &self.loop_back_edge_counts
    }

    /// Zero all metrics accumulators and per-instruction feedback.
    ///
    /// Useful in REPL scenarios where the user wants a clean profiling
    /// snapshot after warm-up without recreating the VM.
    pub fn reset_metrics(&mut self) {
        self.metrics_instrs = 0;
        self.metrics_jit_hits = 0;
        self.fn_call_counts.clear();
        self.branch_stats.clear();
        self.loop_back_edge_counts.clear();
        if let Some(prof) = self.profiler.as_mut() {
            *prof = VMProfiler::new();
        }
    }
}

impl Default for VMCore {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for VMCore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VMCore")
            .field("u8_wrap", &self.u8_wrap)
            .field("profiler_enabled", &self.profiler_enabled)
            .field("max_frames", &self.max_frames)
            .field("max_register_slots", &self.max_register_slots)
            .field("frames_depth", &self.frames.len())
            .field("metrics_instrs", &self.metrics_instrs)
            .finish()
    }
}

/// Check every function in `module` against the frame register limit.
///
/// This is vm-core's load-time check: [`VMCore::execute`] and
/// [`VMCore::execute_traced`] call it before pushing the root frame.  It
/// covers the whole module, not just the entry point, because callees get
/// their frames from the `call` handler deep inside the dispatch loop — by
/// then the program may already have printed output, and a callee over the
/// limit used to be discovered only as a confusing `undefined variable`.
///
/// Cost: one pass over the instructions, with no allocation for any function
/// that is obviously within the limit (see [`VMFrame::check_register_limit`]).
///
/// # Errors
///
/// [`VMError::RegisterLimitExceeded`] for the first function over the limit.
pub fn check_register_limits(module: &IIRModule) -> Result<(), VMError> {
    module
        .functions
        .iter()
        .try_for_each(VMFrame::check_register_limit)
}

/// Check `module` against its LANG83 string ceiling (#18800): no `str_const`
/// longer than `IIRModule::str_ceiling()`, and no `str_max_bytes` above
/// `STR_MAX_BYTES`.
///
/// This is the second load-time check [`VMCore::execute`] and
/// [`VMCore::execute_traced`] run, after [`check_register_limits`]. It is
/// `interpreter-ir`'s shared [`IIRModule::str_literal_errors`], the check every
/// compiled column runs before code generation, so the reference interpreter
/// refuses exactly the modules they refuse: a literal over the ceiling
/// (#18800), and since LANG83 PR5b a raw-byte literal anywhere but
/// `str_const`'s literal (`BytesOperand`). Without it the VM printed a
/// literal longer than the ceiling, which `str_concat`'s `Trap.Overflow` says
/// no string may be.
///
/// Cost: one pass over the instructions, allocating only for a violation.
///
/// # Errors
///
/// [`VMError::InvalidModule`] listing every violation.
pub fn check_str_ceiling(module: &IIRModule) -> Result<(), VMError> {
    let errors = module.str_literal_errors();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(VMError::InvalidModule { errors })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use interpreter_ir::function::IIRFunction;
    use interpreter_ir::instr::{IIRInstr, Operand};

    // ------------------------------------------------------------------
    // Frame register limit (VMFrame::MAX_FRAME_REGISTERS)
    // ------------------------------------------------------------------

    /// `n` `const` instructions into fresh registers `r0..r{n-1}` (each
    /// holding its own index), then `ret r{n-1}` — the shape of a long
    /// straight-line `main` from a frontend that gives every temporary a
    /// fresh name.
    fn fn_with_registers(name: &str, n: usize) -> IIRFunction {
        let mut body: Vec<IIRInstr> = (0..n)
            .map(|i| {
                IIRInstr::new(
                    "const",
                    Some(format!("r{i}")),
                    vec![Operand::Int(i as i64)],
                    "i64",
                )
            })
            .collect();
        body.push(IIRInstr::new(
            "ret",
            None,
            vec![Operand::Var(format!("r{}", n - 1))],
            "i64",
        ));
        IIRFunction::new(name, vec![], "i64", body)
    }

    fn module_of(fns: Vec<IIRFunction>) -> IIRModule {
        let mut module = IIRModule::new("regs", "test");
        for f in fns {
            module.add_or_replace(f);
        }
        module
    }

    /// The boundary: a function with exactly 65,536 registers runs, and its
    /// last register (index 65,535) holds its value — nothing was dropped.
    #[test]
    fn execute_runs_a_function_with_exactly_the_register_limit() {
        let n = VMFrame::MAX_FRAME_REGISTERS;
        let mut module = module_of(vec![fn_with_registers("main", n)]);
        let result = VMCore::new().execute(&mut module, "main", &[]).unwrap();
        assert_eq!(result, Some(Value::Int((n - 1) as i64)));
    }

    /// One register past the limit is refused up front with a typed error
    /// naming the function — never the old `undefined variable "r65536"`,
    /// and before a single instruction runs.
    #[test]
    fn execute_refuses_a_function_one_register_past_the_limit() {
        let n = VMFrame::MAX_FRAME_REGISTERS + 1;
        let mut module = module_of(vec![fn_with_registers("main", n)]);
        let mut vm = VMCore::new();
        let err = vm.execute(&mut module, "main", &[]).unwrap_err();
        match &err {
            VMError::RegisterLimitExceeded {
                function,
                registers,
                limit,
            } => {
                assert_eq!(function, "main");
                assert_eq!(*registers, n);
                assert_eq!(*limit, VMFrame::MAX_FRAME_REGISTERS);
            }
            other => panic!("expected RegisterLimitExceeded, got {other:?}"),
        }
        assert!(!err.to_string().contains("undefined variable"));
        assert_eq!(vm.metrics_instrs(), 0, "no instruction may run");
    }

    /// The check covers callees too: `main` is tiny, but the module also
    /// holds `big`, which is over the limit.  The whole module is refused
    /// and the error names `big`.
    #[test]
    fn execute_refuses_a_module_whose_callee_is_past_the_limit() {
        let main = IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                IIRInstr::new(
                    "call",
                    Some("x".into()),
                    vec![Operand::Var("big".into())],
                    "i64",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("x".into())], "i64"),
            ],
        );
        let big = fn_with_registers("big", VMFrame::MAX_FRAME_REGISTERS + 1);
        let mut module = module_of(vec![main, big]);
        let mut vm = VMCore::new();
        let err = vm.execute(&mut module, "main", &[]).unwrap_err();
        assert!(
            matches!(&err, VMError::RegisterLimitExceeded { function, .. } if function == "big"),
            "got {err:?}"
        );
        assert_eq!(vm.metrics_instrs(), 0);
    }

    /// 65,537 parameters that all share the name `a` are 65,537 positional
    /// argument slots.  The distinct-name count used to let this through, and
    /// writing the 65,537th argument panicked (index out of bounds).  Now it
    /// is the typed error, before anything runs.
    #[test]
    fn execute_refuses_duplicate_named_params_past_the_limit_without_panicking() {
        let n = VMFrame::MAX_FRAME_REGISTERS + 1;
        let params = vec![("a".to_string(), "any".to_string()); n];
        let main = IIRFunction::new(
            "main",
            params,
            "any",
            vec![IIRInstr::new(
                "ret",
                None,
                vec![Operand::Var("a".into())],
                "any",
            )],
        );
        let mut module = module_of(vec![main]);
        let args = vec![Value::Int(1); n];
        let mut vm = VMCore::new();
        let err = vm.execute(&mut module, "main", &args).unwrap_err();
        assert!(
            matches!(&err, VMError::RegisterLimitExceeded { function, registers, .. }
                if function == "main" && *registers == n),
            "got {err:?}"
        );
        assert_eq!(vm.metrics_instrs(), 0);
    }

    /// The same through `call`: `main` calls `g` with 65,537 arguments, and
    /// `g` declares 65,537 parameters all named `a`.  The module is refused
    /// (naming `g`) instead of the call handler panicking on the 65,537th
    /// argument write.
    #[test]
    fn execute_refuses_a_callee_with_duplicate_named_params_past_the_limit() {
        let n = VMFrame::MAX_FRAME_REGISTERS + 1;
        let mut srcs = vec![Operand::Var("g".into())];
        srcs.extend((0..n).map(|_| Operand::Int(1)));
        let main = IIRFunction::new(
            "main",
            vec![],
            "any",
            vec![
                IIRInstr::new("call", Some("x".into()), srcs, "any"),
                IIRInstr::new("ret", None, vec![Operand::Var("x".into())], "any"),
            ],
        );
        let g = IIRFunction::new(
            "g",
            vec![("a".to_string(), "any".to_string()); n],
            "any",
            vec![IIRInstr::new(
                "ret",
                None,
                vec![Operand::Var("a".into())],
                "any",
            )],
        );
        let mut module = module_of(vec![main, g]);
        let err = VMCore::new().execute(&mut module, "main", &[]).unwrap_err();
        assert!(
            matches!(&err, VMError::RegisterLimitExceeded { function, .. } if function == "g"),
            "got {err:?}"
        );
    }

    /// Duplicate parameter names below the limit still run, and a local does
    /// not overwrite the second argument: `f(a, a) { x = 5; ret a }` called
    /// with (10, 20) returns 20 (the later `a` wins the name).
    #[test]
    fn duplicate_named_params_keep_every_argument_slot() {
        let f = IIRFunction::new(
            "main",
            vec![("a".into(), "any".into()), ("a".into(), "any".into())],
            "any",
            vec![
                IIRInstr::new("const", Some("x".into()), vec![Operand::Int(5)], "any"),
                IIRInstr::new("ret", None, vec![Operand::Var("a".into())], "any"),
            ],
        );
        let mut module = module_of(vec![f]);
        let result = VMCore::new()
            .execute(&mut module, "main", &[Value::Int(10), Value::Int(20)])
            .unwrap();
        assert_eq!(result, Some(Value::Int(20)));
    }

    /// `execute_traced` applies the same load-time check.
    #[test]
    fn execute_traced_refuses_a_function_past_the_limit() {
        let mut module = module_of(vec![fn_with_registers(
            "main",
            VMFrame::MAX_FRAME_REGISTERS + 1,
        )]);
        let err = VMCore::new()
            .execute_traced(&mut module, "main", &[])
            .unwrap_err();
        assert!(
            matches!(err, VMError::RegisterLimitExceeded { .. }),
            "got {err:?}"
        );
    }

    /// An over-reported `register_count` is a hint, not a requirement: a
    /// tiny function declaring `usize::MAX` registers still runs (the frame
    /// clamps the pre-allocation instead of aborting on it).
    #[test]
    fn execute_tolerates_an_absurd_register_count_hint() {
        let mut f = fn_with_registers("main", 2);
        f.register_count = usize::MAX;
        let mut module = module_of(vec![f]);
        let result = VMCore::new().execute(&mut module, "main", &[]).unwrap();
        assert_eq!(result, Some(Value::Int(1)));
    }

    // ------------------------------------------------------------------
    // VM-wide register-slot budget (VMCore::max_register_slots)
    // ------------------------------------------------------------------

    /// `f() { store_reg <idx>, 1; r = call f(); ret r }` — recursion whose
    /// every frame writes register slot `idx` by index, so every frame's
    /// register file grows to `idx + 1` slots although the function names
    /// just one register.
    fn recursive_store_reg(idx: i64) -> IIRModule {
        let f = IIRFunction::new(
            "f",
            vec![],
            "any",
            vec![
                IIRInstr::new(
                    "store_reg",
                    None,
                    vec![Operand::Int(idx), Operand::Int(1)],
                    "any",
                ),
                IIRInstr::new(
                    "call",
                    Some("r".into()),
                    vec![Operand::Var("f".into())],
                    "any",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "any"),
            ],
        );
        module_of(vec![f])
    }

    /// Sum of the register-file capacities of every live frame — what the
    /// budget bounds — computed independently of the frames' running sums.
    fn live_register_slots(vm: &VMCore) -> usize {
        vm.frames.iter().map(|f| f.registers.capacity()).sum()
    }

    /// The security-review reproducer.  Each frame grows to 65,536 slots
    /// (1.5 MiB); with the default budget of 2²² slots exactly 64 such frames
    /// fit (96 MiB), and the 65th frame's `store_reg` is refused with the
    /// typed error — long before the 512-frame `FrameOverflow` that used to
    /// end it after pinning ~768 MiB.  The accounting is asserted directly
    /// (through `run_entry`, which leaves the stack as the error found it):
    /// the live frames hold exactly the budget, never more.
    #[test]
    fn recursive_store_reg_hits_the_register_budget_not_hundreds_of_mib() {
        let mut module = recursive_store_reg(65_535);
        let mut vm = VMCore::new();
        let budget = vm.max_register_slots;
        assert_eq!(budget, 1 << 22);

        let err = vm.run_entry(&mut module, "f", &[]).unwrap_err();
        let per_frame = VMFrame::MAX_FRAME_REGISTERS;
        let full_frames = budget / per_frame; // 64
        match &err {
            VMError::RegisterBudgetExceeded {
                function,
                slots,
                budget: b,
            } => {
                assert_eq!(function, "f");
                assert_eq!(*b, budget);
                // The refused growth: 64 full frames beneath, plus 65,536 more.
                assert_eq!(*slots, full_frames * per_frame + per_frame);
            }
            other => panic!("expected RegisterBudgetExceeded, got {other:?}"),
        }
        // 64 full frames plus the 65th, which was refused its growth (the
        // budget left it no slots at all, so it holds none).
        assert_eq!(vm.frames.len(), full_frames + 1);
        assert_eq!(vm.frames.last().unwrap().registers.capacity(), 0);
        // The bound: everything the live frames hold, by an independent sum.
        assert_eq!(live_register_slots(&vm), budget);
        assert_eq!(vm.frames.last().unwrap().stack_slots(), budget);
    }

    /// The bound scales with the setting: a host that lowers the budget gets
    /// the error correspondingly sooner, and never holds more than it.
    #[test]
    fn a_lower_register_budget_is_enforced_exactly() {
        let mut module = recursive_store_reg(999); // 1,000 slots a frame
        let mut vm = VMCore::new();
        vm.max_register_slots = 4_500;
        let err = vm.run_entry(&mut module, "f", &[]).unwrap_err();
        assert!(
            matches!(
                &err,
                VMError::RegisterBudgetExceeded {
                    slots: 5_000,
                    budget: 4_500,
                    ..
                }
            ),
            "got {err:?}"
        );
        // Four full frames fit (4,000 slots); the fifth may hold at most the
        // 500 left, so its `store_reg 999` is refused.
        assert_eq!(vm.frames.len(), 5);
        assert!(live_register_slots(&vm) <= 4_500);
    }

    /// Moderate by-index use is untouched: 1,024 slots a frame × 512 frames
    /// is an eighth of the default budget, so the recursion still ends
    /// exactly as it always did, at `max_frames` with `FrameOverflow`.
    #[test]
    fn store_reg_within_the_budget_still_reaches_frame_overflow() {
        let mut module = recursive_store_reg(1_023);
        let mut vm = VMCore::new();
        let err = vm.run_entry(&mut module, "f", &[]).unwrap_err();
        assert!(
            matches!(err, VMError::FrameOverflow { depth: 512, .. }),
            "got {err:?}"
        );
        assert_eq!(vm.frames.len(), 512);
        assert!(live_register_slots(&vm) <= vm.max_register_slots);
    }

    /// The doubling slack is covered by the default budget.  A recursive
    /// function with 3,004 registers (3,003 `const`s, plus the `call`'s
    /// result) keeps the default `register_count` hint of 8, so each frame's
    /// capacity doubles 8 → 16 → … → 4,096 — the slack the budget counts.
    /// 512 × 4,096 = 2²¹ slots fits the default 2²², so the recursion runs
    /// to `max_frames` and ends in `FrameOverflow`, exactly as before the
    /// budget existed (at a 2²⁰ default it stopped at depth 255 with
    /// `RegisterBudgetExceeded`).
    #[test]
    fn a_large_frame_with_the_default_hint_still_reaches_frame_overflow() {
        let n = 3_003;
        let mut body: Vec<IIRInstr> = (0..n)
            .map(|i| {
                IIRInstr::new(
                    "const",
                    Some(format!("r{i}")),
                    vec![Operand::Int(i as i64)],
                    "i64",
                )
            })
            .collect();
        body.push(IIRInstr::new(
            "call",
            Some("r".into()),
            vec![Operand::Var("deep".into())],
            "i64",
        ));
        body.push(IIRInstr::new(
            "ret",
            None,
            vec![Operand::Var("r".into())],
            "i64",
        ));
        let deep = IIRFunction::new("deep", vec![], "i64", body);
        assert_eq!(
            deep.register_count, 8,
            "the default hint every frontend keeps"
        );
        let mut module = module_of(vec![deep]);

        let mut vm = VMCore::new();
        let err = vm.run_entry(&mut module, "deep", &[]).unwrap_err();
        assert!(
            matches!(err, VMError::FrameOverflow { depth: 512, .. }),
            "got {err:?}"
        );
        assert_eq!(vm.frames.len(), 512);
        assert!(vm.frames.iter().all(|f| f.registers.capacity() == 4_096));
        assert_eq!(live_register_slots(&vm), 512 * 4_096);
        assert!(live_register_slots(&vm) <= vm.max_register_slots);
    }

    /// A failed `execute` releases its call stack — and with it up to the
    /// budget's worth of register files — instead of keeping it alive until
    /// the next run.  `execute_traced` does the same.
    #[test]
    fn a_failed_execute_clears_its_frames() {
        let mut vm = VMCore::new();
        vm.max_register_slots = 4_500;
        let mut module = recursive_store_reg(999);
        let err = vm.execute(&mut module, "f", &[]).unwrap_err();
        assert!(
            matches!(err, VMError::RegisterBudgetExceeded { .. }),
            "got {err:?}"
        );
        assert!(vm.frames.is_empty());

        let mut module = recursive_store_reg(999);
        let err = vm.execute_traced(&mut module, "f", &[]).unwrap_err();
        assert!(
            matches!(err, VMError::RegisterBudgetExceeded { .. }),
            "got {err:?}"
        );
        assert!(vm.frames.is_empty());

        // The VM is still usable afterwards.
        vm.max_register_slots = VMCore::DEFAULT_MAX_REGISTER_SLOTS;
        let mut module = module_of(vec![fn_with_registers("main", 3)]);
        assert_eq!(
            vm.execute(&mut module, "main", &[]).unwrap(),
            Some(Value::Int(2))
        );
    }

    /// Ordinary recursion — named registers, a few per frame — runs to a
    /// depth of 500 under the default budget, and a store/load by index
    /// round-trips.
    #[test]
    fn ordinary_recursion_and_load_reg_are_unaffected_by_the_budget() {
        // count(n) { if n == 0 ret 0; m = n - 1; r = count(m); s = r + 1; ret s }
        let count = IIRFunction::new(
            "count",
            vec![("n".into(), "i64".into())],
            "i64",
            vec![
                IIRInstr::new(
                    "cmp_eq",
                    Some("z".into()),
                    vec![Operand::Var("n".into()), Operand::Int(0)],
                    "bool",
                ),
                IIRInstr::new(
                    "jmp_if_false",
                    None,
                    vec![Operand::Var("z".into()), Operand::Var("rec".into())],
                    "void",
                ),
                IIRInstr::new("ret", None, vec![Operand::Int(0)], "i64"),
                IIRInstr::new("label", None, vec![Operand::Var("rec".into())], "void"),
                IIRInstr::new(
                    "sub",
                    Some("m".into()),
                    vec![Operand::Var("n".into()), Operand::Int(1)],
                    "i64",
                ),
                IIRInstr::new(
                    "call",
                    Some("r".into()),
                    vec![Operand::Var("count".into()), Operand::Var("m".into())],
                    "i64",
                ),
                IIRInstr::new(
                    "add",
                    Some("s".into()),
                    vec![Operand::Var("r".into()), Operand::Int(1)],
                    "i64",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("s".into())], "i64"),
            ],
        );
        let mut module = module_of(vec![count]);
        let result = VMCore::new()
            .execute(&mut module, "count", &[Value::Int(500)])
            .unwrap();
        assert_eq!(result, Some(Value::Int(500)));

        // store_reg 7, 42 then load_reg 7 → 42 (slot 7 is past every name).
        let main = IIRFunction::new(
            "main",
            vec![],
            "any",
            vec![
                IIRInstr::new(
                    "store_reg",
                    None,
                    vec![Operand::Int(7), Operand::Int(42)],
                    "any",
                ),
                IIRInstr::new("load_reg", Some("x".into()), vec![Operand::Int(7)], "any"),
                IIRInstr::new("ret", None, vec![Operand::Var("x".into())], "any"),
            ],
        );
        let mut module = module_of(vec![main]);
        let result = VMCore::new().execute(&mut module, "main", &[]).unwrap();
        assert_eq!(result, Some(Value::Int(42)));
    }

    /// A budget too small for even the entry point's parameters refuses the
    /// root frame with the same typed error, before anything runs.
    #[test]
    fn a_budget_too_small_for_the_entry_parameters_is_refused_up_front() {
        let f = IIRFunction::new(
            "main",
            vec![("a".into(), "any".into()), ("b".into(), "any".into())],
            "any",
            vec![IIRInstr::new(
                "ret",
                None,
                vec![Operand::Var("a".into())],
                "any",
            )],
        );
        let mut module = module_of(vec![f]);
        let mut vm = VMCore::new();
        vm.max_register_slots = 1;
        let err = vm
            .execute(&mut module, "main", &[Value::Int(1), Value::Int(2)])
            .unwrap_err();
        assert!(
            matches!(
                &err,
                VMError::RegisterBudgetExceeded {
                    slots: 2,
                    budget: 1,
                    ..
                }
            ),
            "got {err:?}"
        );
        assert_eq!(vm.metrics_instrs(), 0);
    }

    fn make_const_fn(value: i64) -> IIRModule {
        let fn_ = IIRFunction::new(
            "main",
            vec![],
            "u8",
            vec![
                IIRInstr::new("const", Some("v".into()), vec![Operand::Int(value)], "u8"),
                IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "u8"),
            ],
        );
        let mut module = IIRModule::new("test", "test");
        module.add_or_replace(fn_);
        module
    }

    fn make_add_fn() -> IIRModule {
        let fn_ = IIRFunction::new(
            "add",
            vec![("a".into(), "u8".into()), ("b".into(), "u8".into())],
            "u8",
            vec![
                IIRInstr::new(
                    "add",
                    Some("v0".into()),
                    vec![Operand::Var("a".into()), Operand::Var("b".into())],
                    "u8",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("v0".into())], "u8"),
            ],
        );
        let mut module = IIRModule::new("test", "test");
        module.add_or_replace(fn_);
        module
    }

    #[test]
    fn execute_const_returns_value() {
        let mut vm = VMCore::new();
        let mut module = make_const_fn(42);
        let result = vm.execute(&mut module, "main", &[]).unwrap();
        assert_eq!(result, Some(Value::Int(42)));
    }

    #[test]
    fn execute_add_with_args() {
        let mut vm = VMCore::new();
        let mut module = make_add_fn();
        let result = vm
            .execute(&mut module, "add", &[Value::Int(10), Value::Int(32)])
            .unwrap();
        assert_eq!(result, Some(Value::Int(42)));
    }

    #[test]
    fn u8_wrap_mode_masks_result() {
        let mut vm = VMCore::with_u8_wrap();
        // 200 + 100 = 300, wraps to 300 & 0xFF = 44
        let fn_ = IIRFunction::new(
            "main",
            vec![],
            "u8",
            vec![
                IIRInstr::new("const", Some("a".into()), vec![Operand::Int(200)], "u8"),
                IIRInstr::new("const", Some("b".into()), vec![Operand::Int(100)], "u8"),
                IIRInstr::new(
                    "add",
                    Some("c".into()),
                    vec![Operand::Var("a".into()), Operand::Var("b".into())],
                    "u8",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("c".into())], "u8"),
            ],
        );
        let mut module = IIRModule::new("test", "test");
        module.add_or_replace(fn_);
        let result = vm.execute(&mut module, "main", &[]).unwrap();
        assert_eq!(result, Some(Value::Int(44))); // 300 & 0xFF = 44
    }

    #[test]
    fn jit_handler_intercepts_call() {
        let mut vm = VMCore::new();
        vm.register_jit_handler("double", |args| {
            let n = args.first().and_then(|v| v.as_i64()).unwrap_or(0);
            Ok(Value::Int(n * 2))
        });

        let double_fn = IIRFunction::new(
            "double",
            vec![("n".into(), "u8".into())],
            "u8",
            vec![
                IIRInstr::new(
                    "add",
                    Some("v".into()),
                    vec![Operand::Var("n".into()), Operand::Var("n".into())],
                    "u8",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "u8"),
            ],
        );
        let main_fn = IIRFunction::new(
            "main",
            vec![],
            "u8",
            vec![
                IIRInstr::new("const", Some("x".into()), vec![Operand::Int(21)], "u8"),
                IIRInstr::new(
                    "call",
                    Some("r".into()),
                    vec![Operand::Var("double".into()), Operand::Var("x".into())],
                    "u8",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "u8"),
            ],
        );
        let mut module = IIRModule::new("test", "test");
        module.add_or_replace(double_fn);
        module.add_or_replace(main_fn);

        let result = vm.execute(&mut module, "main", &[]).unwrap();
        assert_eq!(result, Some(Value::Int(42)));
        assert_eq!(vm.metrics_jit_hits(), 1);
    }

    /// A JIT handler that fails must stop its interpreted caller (fail
    /// closed): `execute` returns the handler's error, the call's
    /// destination is never assigned, and the `mark` builtin after the call
    /// never runs.  Regression test for the LANG83 PR1b security review —
    /// handlers used to return a bare `Value`, so a trapping compiled callee
    /// handed back `Null` and the caller kept going.
    #[test]
    fn failing_jit_handler_stops_interpreted_caller() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;

        let marks = Arc::new(AtomicUsize::new(0));
        let mut vm = VMCore::new();
        let seen = Arc::clone(&marks);
        vm.builtins_mut().register("mark", move |_| {
            seen.fetch_add(1, Ordering::SeqCst);
            Ok(Value::Null)
        });
        vm.register_jit_handler("boom", |_args| {
            Err(VMError::Trap {
                kind: "Trap.Overflow".into(),
            })
        });

        let main_fn = IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                IIRInstr::new(
                    "call",
                    Some("r".into()),
                    vec![Operand::Var("boom".into())],
                    "i64",
                ),
                IIRInstr::new(
                    "call_builtin",
                    None,
                    vec![Operand::Var("mark".into())],
                    "void",
                ),
                IIRInstr::new("ret", None, vec![Operand::Int(0)], "i64"),
            ],
        );
        let mut module = IIRModule::new("test", "test");
        module.add_or_replace(main_fn);

        let err = vm.execute(&mut module, "main", &[]).unwrap_err();
        assert!(
            matches!(&err, VMError::Trap { kind } if kind == "Trap.Overflow"),
            "expected Trap.Overflow, got {err:?}"
        );
        assert_eq!(
            marks.load(Ordering::SeqCst),
            0,
            "caller ran past a failed JIT call"
        );
        assert_eq!(vm.metrics_jit_hits(), 1);
        // The mark builtin itself works — the failure path above only proves
        // a trapping callee never reaches it. Calling it here covers the
        // builtin body directly.
        vm.builtins_mut().call("mark", &[]).unwrap();
        assert_eq!(marks.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn conditional_branch_works() {
        // if 10 > 5: ret 1 else: ret 0
        let fn_ = IIRFunction::new(
            "main",
            vec![],
            "u8",
            vec![
                IIRInstr::new("const", Some("a".into()), vec![Operand::Int(10)], "u8"),
                IIRInstr::new("const", Some("b".into()), vec![Operand::Int(5)], "u8"),
                IIRInstr::new(
                    "cmp_gt",
                    Some("cond".into()),
                    vec![Operand::Var("a".into()), Operand::Var("b".into())],
                    "bool",
                ),
                IIRInstr::new(
                    "jmp_if_true",
                    None,
                    vec![Operand::Var("cond".into()), Operand::Var("taken".into())],
                    "void",
                ),
                IIRInstr::new("const", Some("r".into()), vec![Operand::Int(0)], "u8"),
                IIRInstr::new("jmp", None, vec![Operand::Var("end".into())], "void"),
                IIRInstr::new("label", None, vec![Operand::Var("taken".into())], "void"),
                IIRInstr::new("const", Some("r".into()), vec![Operand::Int(1)], "u8"),
                IIRInstr::new("label", None, vec![Operand::Var("end".into())], "void"),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "u8"),
            ],
        );
        let mut module = IIRModule::new("test", "test");
        module.add_or_replace(fn_);
        let mut vm = VMCore::new();
        let result = vm.execute(&mut module, "main", &[]).unwrap();
        // The taken branch assigns r = Int(1) via "const r 1"; ret returns that.
        assert_eq!(result, Some(Value::Int(1)));
    }

    #[test]
    fn function_call_and_return() {
        // main calls add(3, 4) → 7
        let add_fn = IIRFunction::new(
            "add",
            vec![("a".into(), "u8".into()), ("b".into(), "u8".into())],
            "u8",
            vec![
                IIRInstr::new(
                    "add",
                    Some("r".into()),
                    vec![Operand::Var("a".into()), Operand::Var("b".into())],
                    "u8",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "u8"),
            ],
        );
        let main_fn = IIRFunction::new(
            "main",
            vec![],
            "u8",
            vec![
                IIRInstr::new("const", Some("x".into()), vec![Operand::Int(3)], "u8"),
                IIRInstr::new("const", Some("y".into()), vec![Operand::Int(4)], "u8"),
                IIRInstr::new(
                    "call",
                    Some("result".into()),
                    vec![
                        Operand::Var("add".into()),
                        Operand::Var("x".into()),
                        Operand::Var("y".into()),
                    ],
                    "u8",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("result".into())], "u8"),
            ],
        );
        let mut module = IIRModule::new("test", "test");
        module.add_or_replace(add_fn);
        module.add_or_replace(main_fn);

        let mut vm = VMCore::new();
        let result = vm.execute(&mut module, "main", &[]).unwrap();
        assert_eq!(result, Some(Value::Int(7)));
    }

    #[test]
    fn loop_with_counter() {
        // sum = 0; i = 0; while i < 5: sum += i; i++; ret sum
        // Expected: 0+1+2+3+4 = 10
        let fn_ = IIRFunction::new(
            "main",
            vec![],
            "u8",
            vec![
                IIRInstr::new("const", Some("sum".into()), vec![Operand::Int(0)], "u8"),
                IIRInstr::new("const", Some("i".into()), vec![Operand::Int(0)], "u8"),
                IIRInstr::new("const", Some("limit".into()), vec![Operand::Int(5)], "u8"),
                IIRInstr::new("const", Some("one".into()), vec![Operand::Int(1)], "u8"),
                IIRInstr::new(
                    "label",
                    None,
                    vec![Operand::Var("loop_start".into())],
                    "void",
                ),
                IIRInstr::new(
                    "cmp_lt",
                    Some("cond".into()),
                    vec![Operand::Var("i".into()), Operand::Var("limit".into())],
                    "bool",
                ),
                IIRInstr::new(
                    "jmp_if_false",
                    None,
                    vec![Operand::Var("cond".into()), Operand::Var("loop_end".into())],
                    "void",
                ),
                IIRInstr::new(
                    "add",
                    Some("sum".into()),
                    vec![Operand::Var("sum".into()), Operand::Var("i".into())],
                    "u8",
                ),
                IIRInstr::new(
                    "add",
                    Some("i".into()),
                    vec![Operand::Var("i".into()), Operand::Var("one".into())],
                    "u8",
                ),
                IIRInstr::new("jmp", None, vec![Operand::Var("loop_start".into())], "void"),
                IIRInstr::new("label", None, vec![Operand::Var("loop_end".into())], "void"),
                IIRInstr::new("ret", None, vec![Operand::Var("sum".into())], "u8"),
            ],
        );
        let mut module = IIRModule::new("test", "test");
        module.add_or_replace(fn_);
        let mut vm = VMCore::new();
        let result = vm.execute(&mut module, "main", &[]).unwrap();
        assert_eq!(result, Some(Value::Int(10)));
    }

    #[test]
    fn unknown_function_returns_error() {
        let mut vm = VMCore::new();
        let mut module = IIRModule::new("test", "test");
        module.entry_point = None;
        assert!(vm.execute(&mut module, "missing", &[]).is_err());
    }

    #[test]
    fn profiler_records_observations_for_any_type() {
        let fn_ = IIRFunction::new(
            "main",
            vec![],
            "any",
            vec![
                IIRInstr::new("const", Some("v".into()), vec![Operand::Int(42)], "any"),
                IIRInstr::new("ret", None, vec![Operand::Var("v".into())], "any"),
            ],
        );
        let mut module = IIRModule::new("test", "test");
        module.add_or_replace(fn_);
        let mut vm = VMCore::new();
        vm.execute(&mut module, "main", &[]).unwrap();
        // The const instruction (type_hint="any") should have been profiled.
        let obs_count = module.get_function("main").unwrap().instructions[0].observation_count;
        assert_eq!(obs_count, 1);
    }

    // ── LANG17 metrics tests ──────────────────────────────────────────────────

    /// Build a loop module: i = 0; while i < limit: i++; ret i
    /// The loop runs `limit` iterations.
    fn make_loop_module(limit: i64) -> IIRModule {
        let fn_ = IIRFunction::new(
            "main",
            vec![],
            "u8",
            vec![
                /* 0 */
                IIRInstr::new("const", Some("i".into()), vec![Operand::Int(0)], "u8"),
                /* 1 */
                IIRInstr::new("const", Some("lim".into()), vec![Operand::Int(limit)], "u8"),
                /* 2 */
                IIRInstr::new("const", Some("one".into()), vec![Operand::Int(1)], "u8"),
                /* 3 */
                IIRInstr::new("label", None, vec![Operand::Var("top".into())], "void"),
                /* 4 */
                IIRInstr::new(
                    "cmp_lt",
                    Some("cond".into()),
                    vec![Operand::Var("i".into()), Operand::Var("lim".into())],
                    "bool",
                ),
                /* 5 */
                IIRInstr::new(
                    "jmp_if_false",
                    None,
                    vec![Operand::Var("cond".into()), Operand::Var("end".into())],
                    "void",
                ),
                /* 6 */
                IIRInstr::new(
                    "add",
                    Some("i".into()),
                    vec![Operand::Var("i".into()), Operand::Var("one".into())],
                    "u8",
                ),
                /* 7 */ IIRInstr::new("jmp", None, vec![Operand::Var("top".into())], "void"),
                /* 8 */
                IIRInstr::new("label", None, vec![Operand::Var("end".into())], "void"),
                /* 9 */ IIRInstr::new("ret", None, vec![Operand::Var("i".into())], "u8"),
            ],
        );
        let mut module = IIRModule::new("test", "test");
        module.add_or_replace(fn_);
        module
    }

    #[test]
    fn branch_stats_not_taken_incremented_on_loop_exit() {
        let mut module = make_loop_module(3);
        let mut vm = VMCore::new();
        vm.execute(&mut module, "main", &[]).unwrap();

        // jmp_if_false at ip=5: taken 1 time (loop exits when i==3),
        // not taken 3 times (when i<3 the branch is not taken and loop continues).
        let stats = vm
            .branch_profile("main", 5)
            .expect("branch stats for jmp_if_false");
        assert_eq!(stats.taken_count, 1); // one exit
        assert_eq!(stats.not_taken_count, 3); // three iterations
    }

    #[test]
    fn branch_stats_taken_ratio_near_zero_for_busy_loop() {
        // With limit=100, the branch is NOT taken 100 times and taken 1 time.
        let mut module = make_loop_module(100);
        let mut vm = VMCore::new();
        vm.execute(&mut module, "main", &[]).unwrap();
        let stats = vm.branch_profile("main", 5).unwrap();
        assert_eq!(stats.taken_count, 1);
        assert_eq!(stats.not_taken_count, 100);
        // taken_ratio ≈ 0.0099 (well below 0.5)
        assert!(stats.taken_ratio() < 0.05);
    }

    #[test]
    fn loop_iterations_counts_back_edges() {
        // limit=5 → jmp at ip=7 is the back-edge; it fires 5 times.
        let mut module = make_loop_module(5);
        let mut vm = VMCore::new();
        vm.execute(&mut module, "main", &[]).unwrap();
        let counts = vm.loop_iterations("main");
        // jmp at ip=7 is a back-edge (target = "top" = ip 3 < 7).
        assert!(
            counts.contains_key(&7),
            "back-edge at ip=7 not found: {:?}",
            counts
        );
        assert_eq!(counts[&7], 5);
    }

    #[test]
    fn loop_iterations_empty_for_no_loops() {
        let mut vm = VMCore::new();
        let mut module = make_const_fn(99);
        vm.execute(&mut module, "main", &[]).unwrap();
        assert!(vm.loop_iterations("main").is_empty());
    }

    #[test]
    fn hot_functions_returns_names_above_threshold() {
        let mut vm = VMCore::new();
        let mut module = make_const_fn(1);
        // Call "main" 5 times.
        for _ in 0..5 {
            vm.execute(&mut module, "main", &[]).unwrap();
        }
        let hot = vm.hot_functions(3);
        assert!(hot.contains(&"main".to_string()));
        let not_hot = vm.hot_functions(10);
        assert!(not_hot.is_empty());
    }

    #[test]
    fn reset_metrics_clears_all_counters() {
        let mut vm = VMCore::new();
        let mut module = make_loop_module(3);
        vm.execute(&mut module, "main", &[]).unwrap();

        assert!(vm.metrics_instrs() > 0);
        assert!(vm.branch_profile("main", 5).is_some());
        assert!(!vm.loop_iterations("main").is_empty());

        vm.reset_metrics();

        assert_eq!(vm.metrics_instrs(), 0);
        assert!(vm.branch_profile("main", 5).is_none());
        assert!(vm.loop_iterations("main").is_empty());
    }

    #[test]
    fn execute_traced_returns_trace_records() {
        let mut vm = VMCore::new();
        let mut module = make_const_fn(42);
        let (result, traces) = vm.execute_traced(&mut module, "main", &[]).unwrap();
        assert_eq!(result, Some(Value::Int(42)));
        // "const" + "ret" = 2 instructions → 2 trace records.
        assert_eq!(traces.len(), 2);
        assert_eq!(traces[0].fn_name, "main");
        assert_eq!(traces[0].ip, 0);
        assert_eq!(traces[0].instr.op, "const");
        assert_eq!(traces[1].instr.op, "ret");
    }

    #[test]
    fn execute_traced_records_registers_before_and_after() {
        let mut vm = VMCore::new();
        let mut module = make_const_fn(7);
        let (_result, traces) = vm.execute_traced(&mut module, "main", &[]).unwrap();
        // After "const v=7": registers_after[0] should be Int(7).
        let after = &traces[0].registers_after;
        assert!(!after.is_empty());
        assert_eq!(after[0], Value::Int(7));
    }

    #[test]
    fn execute_traced_records_frame_depth() {
        let mut vm = VMCore::new();
        let mut module = make_const_fn(1);
        let (_result, traces) = vm.execute_traced(&mut module, "main", &[]).unwrap();
        // Top-level function: frame_depth = 0.
        assert_eq!(traces[0].frame_depth, 0);
    }

    #[test]
    fn branch_stats_profile_returns_none_for_unexecuted_branch() {
        let vm = VMCore::new();
        assert!(vm.branch_profile("main", 0).is_none());
        assert!(vm.branch_profile("nonexistent", 42).is_none());
    }

    /// The byte-tape ops (LANG-MATRIX Phase V — Brainfuck on the VM). `alloc_bytes`
    /// binds a tape base, `store_byte` writes a cell's low byte (so a value > 255
    /// wraps — Brainfuck's 8-bit cell), and `load_byte` reads it back *unsigned*
    /// (so a high byte like 200 reads as 200, never a sign-extended negative).
    #[test]
    fn byte_tape_round_trips_unsigned_and_wraps() {
        // 200 stored, read back unsigned as 200.
        let fn_ = IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                IIRInstr::new("const", Some("size".into()), vec![Operand::Int(8)], "i64"),
                IIRInstr::new(
                    "alloc_bytes",
                    Some("tape".into()),
                    vec![Operand::Var("size".into())],
                    "i64",
                ),
                IIRInstr::new("const", Some("idx".into()), vec![Operand::Int(0)], "i64"),
                IIRInstr::new("const", Some("v".into()), vec![Operand::Int(200)], "i64"),
                IIRInstr::new(
                    "store_byte",
                    None,
                    vec![
                        Operand::Var("tape".into()),
                        Operand::Var("idx".into()),
                        Operand::Var("v".into()),
                    ],
                    "i64",
                ),
                IIRInstr::new(
                    "load_byte",
                    Some("got".into()),
                    vec![Operand::Var("tape".into()), Operand::Var("idx".into())],
                    "i64",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("got".into())], "i64"),
            ],
        );
        let mut module = IIRModule::new("test", "test");
        module.add_or_replace(fn_);
        let mut vm = VMCore::new();
        assert_eq!(
            vm.execute(&mut module, "main", &[]).unwrap(),
            Some(Value::Int(200))
        );

        // 257 stored wraps to 1 (257 & 0xFF) — the 8-bit cell.
        let wrap = IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                IIRInstr::new("const", Some("size".into()), vec![Operand::Int(8)], "i64"),
                IIRInstr::new(
                    "alloc_bytes",
                    Some("tape".into()),
                    vec![Operand::Var("size".into())],
                    "i64",
                ),
                IIRInstr::new("const", Some("idx".into()), vec![Operand::Int(3)], "i64"),
                IIRInstr::new("const", Some("v".into()), vec![Operand::Int(257)], "i64"),
                IIRInstr::new(
                    "store_byte",
                    None,
                    vec![
                        Operand::Var("tape".into()),
                        Operand::Var("idx".into()),
                        Operand::Var("v".into()),
                    ],
                    "i64",
                ),
                IIRInstr::new(
                    "load_byte",
                    Some("got".into()),
                    vec![Operand::Var("tape".into()), Operand::Var("idx".into())],
                    "i64",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("got".into())], "i64"),
            ],
        );
        let mut wm = IIRModule::new("test", "test");
        wm.add_or_replace(wrap);
        let mut vm2 = VMCore::new();
        assert_eq!(
            vm2.execute(&mut wm, "main", &[]).unwrap(),
            Some(Value::Int(1))
        );
    }

    /// An untouched tape cell reads `0` (Brainfuck's zero-cell convention): the
    /// sparse `memory` map has no entry, so `load_byte` returns the default.
    #[test]
    fn untouched_byte_tape_cell_reads_zero() {
        let fn_ = IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                IIRInstr::new("const", Some("size".into()), vec![Operand::Int(8)], "i64"),
                IIRInstr::new(
                    "alloc_bytes",
                    Some("tape".into()),
                    vec![Operand::Var("size".into())],
                    "i64",
                ),
                IIRInstr::new("const", Some("idx".into()), vec![Operand::Int(5)], "i64"),
                IIRInstr::new(
                    "load_byte",
                    Some("got".into()),
                    vec![Operand::Var("tape".into()), Operand::Var("idx".into())],
                    "i64",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("got".into())], "i64"),
            ],
        );
        let mut module = IIRModule::new("test", "test");
        module.add_or_replace(fn_);
        let mut vm = VMCore::new();
        assert_eq!(
            vm.execute(&mut module, "main", &[]).unwrap(),
            Some(Value::Int(0))
        );
    }

    // ---- E2: register-arithmetic width & wrap (mod-2ⁿ) ----

    /// Run `op a b` with the given result `type_hint` and return the i64 value.
    fn run_binop(op: &str, a: i64, b: i64, ty: &str) -> i64 {
        let fn_ = IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                IIRInstr::new("const", Some("a".into()), vec![Operand::Int(a)], "i64"),
                IIRInstr::new("const", Some("b".into()), vec![Operand::Int(b)], "i64"),
                IIRInstr::new(
                    op,
                    Some("r".into()),
                    vec![Operand::Var("a".into()), Operand::Var("b".into())],
                    ty,
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
            ],
        );
        let mut m = IIRModule::new("test", "test");
        m.add_or_replace(fn_);
        VMCore::new()
            .execute(&mut m, "main", &[])
            .unwrap()
            .unwrap()
            .as_i64()
            .unwrap()
    }

    /// Run `r = op(a, b)` with the given result `type_hint`, returning the
    /// raw outcome so trapping edges can assert the trap kind.
    fn run_binop_result(
        op: &str,
        a: i64,
        b: i64,
        ty: &str,
    ) -> Result<Value, crate::errors::VMError> {
        let fn_ = IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                IIRInstr::new("const", Some("a".into()), vec![Operand::Int(a)], "i64"),
                IIRInstr::new("const", Some("b".into()), vec![Operand::Int(b)], "i64"),
                IIRInstr::new(
                    op,
                    Some("r".into()),
                    vec![Operand::Var("a".into()), Operand::Var("b".into())],
                    ty,
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
            ],
        );
        let mut m = IIRModule::new("test", "test");
        m.add_or_replace(fn_);
        VMCore::new()
            .execute(&mut m, "main", &[])
            .map(|o| o.unwrap())
    }

    /// Run `op a` (unary) with the given result `type_hint`.
    fn run_unop(op: &str, a: i64, ty: &str) -> i64 {
        let fn_ = IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                IIRInstr::new("const", Some("a".into()), vec![Operand::Int(a)], "i64"),
                IIRInstr::new(op, Some("r".into()), vec![Operand::Var("a".into())], ty),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
            ],
        );
        let mut m = IIRModule::new("test", "test");
        m.add_or_replace(fn_);
        VMCore::new()
            .execute(&mut m, "main", &[])
            .unwrap()
            .unwrap()
            .as_i64()
            .unwrap()
    }

    #[test]
    fn u8_arithmetic_wraps_mod_256() {
        assert_eq!(run_binop("add", 200, 100, "u8"), 44); // 300 & 0xFF
        assert_eq!(run_binop("mul", 16, 16, "u8"), 0); // 256 & 0xFF
        assert_eq!(run_binop("sub", 0, 1, "u8"), 255); // -1 & 0xFF
        assert_eq!(run_binop("add", 255, 1, "u8"), 0); // classic cell wrap
    }

    #[test]
    fn u8_bitwise_not_flips_eight_bits() {
        assert_eq!(run_unop("not", 0, "u8"), 255); // ~0 over a byte
        assert_eq!(run_unop("not", 0xF0, "u8"), 0x0F);
    }

    #[test]
    fn u8_left_shift_masks_off_high_bits() {
        assert_eq!(run_binop("shl", 1, 7, "u8"), 128);
        // Owner rule (P0 #23308): an amount outside `0..width` traps instead
        // of clamping, so `1u8 << 8` no longer wraps to 0.
        assert!(matches!(
            run_binop_result("shl", 1, 8, "u8"),
            Err(crate::errors::VMError::Trap { kind }) if kind == "Trap.Overflow"
        ));
        assert_eq!(run_binop("shl", 3, 6, "u8"), 192); // 0b11000000
    }

    #[test]
    fn u4_arithmetic_wraps_mod_16() {
        assert_eq!(run_binop("add", 10, 10, "u4"), 4); // 20 & 0xF
        assert_eq!(run_unop("not", 0, "u4"), 15);
    }

    #[test]
    fn u16_and_u32_widths_wrap() {
        assert_eq!(run_binop("add", 60000, 10000, "u16"), 70000 & 0xFFFF); // 4464
        assert_eq!(run_binop("mul", 0x1_0000, 0x1_0000, "u32"), 0); // 2^32 & 0xFFFF_FFFF
    }

    #[test]
    fn i64_hint_does_not_mask() {
        // The width mask only fires for narrow hints; plain i64 keeps full width.
        assert_eq!(run_binop("add", 200, 100, "i64"), 300);
        assert_eq!(run_binop("mul", 16, 16, "i64"), 256);
        assert_eq!(run_unop("not", 0, "i64"), -1);
    }

    // ---- E3: floating-point (f64) execution ----

    /// Run `op fa fb` with an `f64` result hint and return the float value.
    /// Operands are `Operand::Float` constants — exactly what the ALGOL real
    /// frontend emits for a `real` expression.
    fn run_fbinop(op: &str, fa: f64, fb: f64) -> f64 {
        let fn_ = IIRFunction::new(
            "main",
            vec![],
            "f64",
            vec![
                IIRInstr::new("const", Some("a".into()), vec![Operand::Float(fa)], "f64"),
                IIRInstr::new("const", Some("b".into()), vec![Operand::Float(fb)], "f64"),
                IIRInstr::new(
                    op,
                    Some("r".into()),
                    vec![Operand::Var("a".into()), Operand::Var("b".into())],
                    "f64",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "f64"),
            ],
        );
        let mut m = IIRModule::new("test", "test");
        m.add_or_replace(fn_);
        VMCore::new()
            .execute(&mut m, "main", &[])
            .unwrap()
            .unwrap()
            .as_f64()
            .unwrap()
    }

    /// Run a float comparison `cmp_* fa fb` and return the resulting bool.
    fn run_fcmp(op: &str, fa: f64, fb: f64) -> bool {
        let fn_ = IIRFunction::new(
            "main",
            vec![],
            "bool",
            vec![
                IIRInstr::new("const", Some("a".into()), vec![Operand::Float(fa)], "f64"),
                IIRInstr::new("const", Some("b".into()), vec![Operand::Float(fb)], "f64"),
                IIRInstr::new(
                    op,
                    Some("r".into()),
                    vec![Operand::Var("a".into()), Operand::Var("b".into())],
                    "f64",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "bool"),
            ],
        );
        let mut m = IIRModule::new("test", "test");
        m.add_or_replace(fn_);
        VMCore::new()
            .execute(&mut m, "main", &[])
            .unwrap()
            .unwrap()
            .as_bool()
            .unwrap()
    }

    #[test]
    fn f64_arithmetic_computes_in_double() {
        assert_eq!(run_fbinop("add", 2.5, 0.25), 2.75);
        assert_eq!(run_fbinop("sub", 2.5, 0.25), 2.25);
        assert_eq!(run_fbinop("mul", 2.5, 4.0), 10.0);
        assert_eq!(run_fbinop("div", 7.0, 2.0), 3.5); // true division, not 3
    }

    #[test]
    fn f64_division_by_zero_is_inf_not_a_trap() {
        // IEEE-754: matches LLVM/WASM/JVM `fdiv` (the other backends), so a
        // real-division program agrees cross-backend instead of trapping.
        assert!(run_fbinop("div", 1.0, 0.0).is_infinite());
    }

    #[test]
    fn f64_ordered_comparisons() {
        assert!(run_fcmp("cmp_lt", 1.5, 2.5));
        assert!(!run_fcmp("cmp_lt", 2.5, 1.5));
        assert!(run_fcmp("cmp_gt", 2.5, 1.5));
        assert!(run_fcmp("cmp_le", 2.5, 2.5));
        assert!(run_fcmp("cmp_ge", 2.5, 2.5));
    }

    #[test]
    fn f64_equality_via_value_eq() {
        // cmp_eq / cmp_ne route through Value's PartialEq, which compares floats.
        assert!(run_fcmp("cmp_eq", 5.0, 5.0));
        assert!(!run_fcmp("cmp_eq", 5.0, 5.1));
        assert!(run_fcmp("cmp_ne", 5.0, 5.1));
    }

    #[test]
    fn f64_neg_stays_float() {
        let fn_ = IIRFunction::new(
            "main",
            vec![],
            "f64",
            vec![
                IIRInstr::new("const", Some("a".into()), vec![Operand::Float(2.5)], "f64"),
                IIRInstr::new(
                    "neg",
                    Some("r".into()),
                    vec![Operand::Var("a".into())],
                    "f64",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "f64"),
            ],
        );
        let mut m = IIRModule::new("test", "test");
        m.add_or_replace(fn_);
        let r = VMCore::new().execute(&mut m, "main", &[]).unwrap().unwrap();
        assert_eq!(r, Value::Float(-2.5));
    }

    // ---- E8: numeric conversions (integer ↔ real) ----

    /// Run a single unary conversion `op` on a constant operand and return the
    /// raw `Value` (or the error). `lit` is the input constant, `in_ty`/`ret_ty`
    /// its IIR types.
    fn run_convert(
        op: &str,
        lit: Operand,
        in_ty: &str,
        ret_ty: &str,
    ) -> Result<Value, crate::errors::VMError> {
        let fn_ = IIRFunction::new(
            "main",
            vec![],
            ret_ty,
            vec![
                IIRInstr::new("const", Some("a".into()), vec![lit], in_ty),
                IIRInstr::new(op, Some("r".into()), vec![Operand::Var("a".into())], ret_ty),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], ret_ty),
            ],
        );
        let mut m = IIRModule::new("test", "test");
        m.add_or_replace(fn_);
        VMCore::new()
            .execute(&mut m, "main", &[])
            .map(|o| o.unwrap())
    }

    #[test]
    fn int_to_real_widens_exactly() {
        assert_eq!(
            run_convert("int_to_real", Operand::Int(3), "i64", "f64").unwrap(),
            Value::Float(3.0)
        );
        assert_eq!(
            run_convert("int_to_real", Operand::Int(-7), "i64", "f64").unwrap(),
            Value::Float(-7.0)
        );
        assert_eq!(
            run_convert("int_to_real", Operand::Int(0), "i64", "f64").unwrap(),
            Value::Float(0.0)
        );
    }

    #[test]
    fn real_to_int_trunc_rounds_toward_zero() {
        // Truncation: positive and negative both round toward zero.
        assert_eq!(
            run_convert("real_to_int_trunc", Operand::Float(2.7), "f64", "i64").unwrap(),
            Value::Int(2)
        );
        assert_eq!(
            run_convert("real_to_int_trunc", Operand::Float(-2.7), "f64", "i64").unwrap(),
            Value::Int(-2)
        );
        assert_eq!(
            run_convert("real_to_int_trunc", Operand::Float(5.0), "f64", "i64").unwrap(),
            Value::Int(5)
        );
    }

    #[test]
    fn real_to_int_floor_rounds_toward_neg_inf() {
        // Floor (ALGOL entier): a negative non-integer rounds DOWN, the key
        // difference from truncation — entier(-2.7) = -3, not -2.
        assert_eq!(
            run_convert("real_to_int_floor", Operand::Float(2.7), "f64", "i64").unwrap(),
            Value::Int(2)
        );
        assert_eq!(
            run_convert("real_to_int_floor", Operand::Float(-2.7), "f64", "i64").unwrap(),
            Value::Int(-3)
        );
        assert_eq!(
            run_convert("real_to_int_floor", Operand::Float(-3.0), "f64", "i64").unwrap(),
            Value::Int(-3)
        );
    }

    /// `true` when `r` is LANG83's typed `Trap.ConvRange` (stable id 4) — the
    /// one failure every backend reports for a narrowing that cannot fit.
    fn is_conv_range(r: Result<Value, crate::errors::VMError>) -> bool {
        matches!(r, Err(crate::errors::VMError::Trap { kind }) if kind == "Trap.ConvRange")
    }

    #[test]
    fn real_to_int_traps_on_nan_and_infinity() {
        // Fail-closed (like array bounds / divide-by-zero), never a garbage int.
        assert!(is_conv_range(run_convert(
            "real_to_int_trunc",
            Operand::Float(f64::NAN),
            "f64",
            "i64"
        )));
        assert!(is_conv_range(run_convert(
            "real_to_int_floor",
            Operand::Float(f64::NAN),
            "f64",
            "i64"
        )));
        assert!(is_conv_range(run_convert(
            "real_to_int_floor",
            Operand::Float(f64::INFINITY),
            "f64",
            "i64"
        )));
        assert!(is_conv_range(run_convert(
            "real_to_int_trunc",
            Operand::Float(f64::NEG_INFINITY),
            "f64",
            "i64"
        )));
    }

    #[test]
    fn real_to_int_traps_on_out_of_range() {
        // 2^63 and beyond does not fit i64 — trap rather than saturate/wrap.
        let two_pow_63 = 9_223_372_036_854_775_808.0_f64; // = 2^63 = -(i64::MIN as f64)
        assert!(is_conv_range(run_convert(
            "real_to_int_trunc",
            Operand::Float(two_pow_63),
            "f64",
            "i64"
        )));
        assert!(is_conv_range(run_convert(
            "real_to_int_floor",
            Operand::Float(-1e30),
            "f64",
            "i64"
        )));
        // -2^63 itself fits: the lower bound is inclusive.
        assert_eq!(
            run_convert(
                "real_to_int_trunc",
                Operand::Float(-two_pow_63),
                "f64",
                "i64"
            )
            .unwrap(),
            Value::Int(i64::MIN)
        );
    }

    // ---- E5: bounds-checked arrays ----

    /// Helper: build `main` from instrs returning `ret_ty`, run, return result.
    fn run_arr(
        instrs: Vec<IIRInstr>,
        ret_ty: &str,
    ) -> Result<Option<Value>, crate::errors::VMError> {
        let fn_ = IIRFunction::new("main", vec![], ret_ty, instrs);
        let mut m = IIRModule::new("test", "test");
        m.add_or_replace(fn_);
        VMCore::new().execute(&mut m, "main", &[])
    }

    /// `integer array A[3]; A[0]:=10; A[2]:=12; ret A[0]+A[2]` → 22.
    #[test]
    fn array_alloc_set_get_roundtrip() {
        let r = run_arr(
            vec![
                IIRInstr::new("const", Some("n".into()), vec![Operand::Int(3)], "i64"),
                IIRInstr::new(
                    "alloc_array",
                    Some("a".into()),
                    vec![Operand::Var("n".into())],
                    "array<i64>",
                ),
                IIRInstr::new("const", Some("i0".into()), vec![Operand::Int(0)], "i64"),
                IIRInstr::new("const", Some("i2".into()), vec![Operand::Int(2)], "i64"),
                IIRInstr::new("const", Some("v10".into()), vec![Operand::Int(10)], "i64"),
                IIRInstr::new("const", Some("v12".into()), vec![Operand::Int(12)], "i64"),
                IIRInstr::new(
                    "array_set",
                    None,
                    vec![
                        Operand::Var("a".into()),
                        Operand::Var("i0".into()),
                        Operand::Var("v10".into()),
                    ],
                    "array<i64>",
                ),
                IIRInstr::new(
                    "array_set",
                    None,
                    vec![
                        Operand::Var("a".into()),
                        Operand::Var("i2".into()),
                        Operand::Var("v12".into()),
                    ],
                    "array<i64>",
                ),
                IIRInstr::new(
                    "array_get",
                    Some("x".into()),
                    vec![Operand::Var("a".into()), Operand::Var("i0".into())],
                    "i64",
                ),
                IIRInstr::new(
                    "array_get",
                    Some("y".into()),
                    vec![Operand::Var("a".into()), Operand::Var("i2".into())],
                    "i64",
                ),
                IIRInstr::new(
                    "add",
                    Some("r".into()),
                    vec![Operand::Var("x".into()), Operand::Var("y".into())],
                    "i64",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
            ],
            "i64",
        );
        assert_eq!(r.unwrap(), Some(Value::Int(22)));
    }

    /// A fresh array is zero-initialised: reading an unset element gives 0.
    #[test]
    fn array_default_initialised_to_zero() {
        let r = run_arr(
            vec![
                IIRInstr::new("const", Some("n".into()), vec![Operand::Int(4)], "i64"),
                IIRInstr::new(
                    "alloc_array",
                    Some("a".into()),
                    vec![Operand::Var("n".into())],
                    "array<i64>",
                ),
                IIRInstr::new("const", Some("i".into()), vec![Operand::Int(1)], "i64"),
                IIRInstr::new(
                    "array_get",
                    Some("r".into()),
                    vec![Operand::Var("a".into()), Operand::Var("i".into())],
                    "i64",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
            ],
            "i64",
        );
        assert_eq!(r.unwrap(), Some(Value::Int(0)));
    }

    /// `array_len` returns the element count.
    #[test]
    fn array_len_returns_count() {
        let r = run_arr(
            vec![
                IIRInstr::new("const", Some("n".into()), vec![Operand::Int(7)], "i64"),
                IIRInstr::new(
                    "alloc_array",
                    Some("a".into()),
                    vec![Operand::Var("n".into())],
                    "array<i64>",
                ),
                IIRInstr::new(
                    "array_len",
                    Some("r".into()),
                    vec![Operand::Var("a".into())],
                    "i64",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
            ],
            "i64",
        );
        assert_eq!(r.unwrap(), Some(Value::Int(7)));
    }

    /// An `f64` array zero-inits to `0.0` and round-trips a real value.
    #[test]
    fn f64_array_roundtrips() {
        let r = run_arr(
            vec![
                IIRInstr::new("const", Some("n".into()), vec![Operand::Int(2)], "i64"),
                IIRInstr::new(
                    "alloc_array",
                    Some("a".into()),
                    vec![Operand::Var("n".into())],
                    "array<f64>",
                ),
                IIRInstr::new("const", Some("i".into()), vec![Operand::Int(0)], "i64"),
                IIRInstr::new("const", Some("v".into()), vec![Operand::Float(2.5)], "f64"),
                IIRInstr::new(
                    "array_set",
                    None,
                    vec![
                        Operand::Var("a".into()),
                        Operand::Var("i".into()),
                        Operand::Var("v".into()),
                    ],
                    "array<f64>",
                ),
                IIRInstr::new(
                    "array_get",
                    Some("r".into()),
                    vec![Operand::Var("a".into()), Operand::Var("i".into())],
                    "f64",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "f64"),
            ],
            "f64",
        );
        assert_eq!(r.unwrap(), Some(Value::Float(2.5)));
    }

    /// An out-of-bounds `array_get` traps (the index check is by-definition).
    #[test]
    fn array_get_out_of_bounds_traps() {
        let r = run_arr(
            vec![
                IIRInstr::new("const", Some("n".into()), vec![Operand::Int(3)], "i64"),
                IIRInstr::new(
                    "alloc_array",
                    Some("a".into()),
                    vec![Operand::Var("n".into())],
                    "array<i64>",
                ),
                IIRInstr::new("const", Some("i".into()), vec![Operand::Int(5)], "i64"),
                IIRInstr::new(
                    "array_get",
                    Some("r".into()),
                    vec![Operand::Var("a".into()), Operand::Var("i".into())],
                    "i64",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
            ],
            "i64",
        );
        assert!(r.is_err(), "out-of-bounds array_get must trap, got {r:?}");
    }

    /// A negative index also traps (the lower-bound half of the check).
    #[test]
    fn array_set_negative_index_traps() {
        let r = run_arr(
            vec![
                IIRInstr::new("const", Some("n".into()), vec![Operand::Int(3)], "i64"),
                IIRInstr::new(
                    "alloc_array",
                    Some("a".into()),
                    vec![Operand::Var("n".into())],
                    "array<i64>",
                ),
                IIRInstr::new("const", Some("i".into()), vec![Operand::Int(-1)], "i64"),
                IIRInstr::new("const", Some("v".into()), vec![Operand::Int(9)], "i64"),
                IIRInstr::new(
                    "array_set",
                    None,
                    vec![
                        Operand::Var("a".into()),
                        Operand::Var("i".into()),
                        Operand::Var("v".into()),
                    ],
                    "array<i64>",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("a".into())], "i64"),
            ],
            "i64",
        );
        assert!(r.is_err(), "negative array_set index must trap, got {r:?}");
    }

    /// Distinct arrays do not alias (the per-allocation Vec model).
    #[test]
    fn distinct_arrays_do_not_alias() {
        let r = run_arr(
            vec![
                IIRInstr::new("const", Some("n".into()), vec![Operand::Int(2)], "i64"),
                IIRInstr::new(
                    "alloc_array",
                    Some("a".into()),
                    vec![Operand::Var("n".into())],
                    "array<i64>",
                ),
                IIRInstr::new(
                    "alloc_array",
                    Some("b".into()),
                    vec![Operand::Var("n".into())],
                    "array<i64>",
                ),
                IIRInstr::new("const", Some("i".into()), vec![Operand::Int(0)], "i64"),
                IIRInstr::new("const", Some("va".into()), vec![Operand::Int(11)], "i64"),
                IIRInstr::new("const", Some("vb".into()), vec![Operand::Int(22)], "i64"),
                IIRInstr::new(
                    "array_set",
                    None,
                    vec![
                        Operand::Var("a".into()),
                        Operand::Var("i".into()),
                        Operand::Var("va".into()),
                    ],
                    "array<i64>",
                ),
                IIRInstr::new(
                    "array_set",
                    None,
                    vec![
                        Operand::Var("b".into()),
                        Operand::Var("i".into()),
                        Operand::Var("vb".into()),
                    ],
                    "array<i64>",
                ),
                // a[0] must still be 11 (not clobbered by b[0]=22).
                IIRInstr::new(
                    "array_get",
                    Some("r".into()),
                    vec![Operand::Var("a".into()), Operand::Var("i".into())],
                    "i64",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
            ],
            "i64",
        );
        assert_eq!(r.unwrap(), Some(Value::Int(11)));
    }

    /// `max_memory_entries` is an **aggregate** ceiling: many small arrays whose
    /// element counts sum past the cap must trap, not just one oversized array.
    /// (Defeats an `alloc_array`-in-a-loop OOM, the E5 security-review finding.)
    #[test]
    fn aggregate_array_allocation_is_capped() {
        let mut m = IIRModule::new("test", "test");
        m.add_or_replace(IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                IIRInstr::new("const", Some("n".into()), vec![Operand::Int(6)], "i64"),
                // First 6-element array: fits under a cap of 10.
                IIRInstr::new(
                    "alloc_array",
                    Some("a".into()),
                    vec![Operand::Var("n".into())],
                    "array<i64>",
                ),
                // Second 6-element array: 6 + 6 = 12 > 10 → must trap.
                IIRInstr::new(
                    "alloc_array",
                    Some("b".into()),
                    vec![Operand::Var("n".into())],
                    "array<i64>",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("a".into())], "i64"),
            ],
        ));
        let mut vm = VMCore::new();
        vm.max_memory_entries = 10;
        let r = vm.execute(&mut m, "main", &[]);
        assert!(r.is_err(), "aggregate over-allocation must trap, got {r:?}");
    }

    // ── LANG83 PR1b: floor division, trap, legacy div edges ────────────────

    fn run_i64_op(op: &str, a: i64, b: i64) -> Result<Value, crate::errors::VMError> {
        let fn_ = IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                IIRInstr::new("const", Some("a".into()), vec![Operand::Int(a)], "i64"),
                IIRInstr::new("const", Some("b".into()), vec![Operand::Int(b)], "i64"),
                IIRInstr::new(
                    op,
                    Some("r".into()),
                    vec![Operand::Var("a".into()), Operand::Var("b".into())],
                    "i64",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
            ],
        );
        let mut m = IIRModule::new("test", "test");
        m.add_or_replace(fn_);
        VMCore::new()
            .execute(&mut m, "main", &[])
            .map(|o| o.unwrap())
    }

    fn lang83_trap_kind(r: Result<Value, crate::errors::VMError>) -> String {
        match r {
            Err(crate::errors::VMError::Trap { kind }) => kind,
            other => panic!("expected a LANG83 trap, got {other:?}"),
        }
    }

    /// The helper fails loudly on a non-trap: a passing program handed here
    /// is a test bug, not a second outcome.
    #[test]
    #[should_panic(expected = "expected a LANG83 trap")]
    fn lang83_trap_kind_rejects_non_traps() {
        let _ = lang83_trap_kind(Ok(Value::Int(0)));
    }

    #[test]
    fn i64_div_and_mod_floor_follow_the_sign_table() {
        // (a, b, floor quotient, floor remainder) — Python's // and %.
        for (a, b, q, r) in [
            (7, 2, 3, 1),
            (-7, 2, -4, 1),
            (7, -2, -4, -1),
            (-7, -2, 3, -1),
            (6, 3, 2, 0),
            (-6, 3, -2, 0),
        ] {
            assert_eq!(
                run_i64_op("i64_div_floor", a, b).unwrap(),
                Value::Int(q),
                "{a} // {b}"
            );
            assert_eq!(
                run_i64_op("i64_mod_floor", a, b).unwrap(),
                Value::Int(r),
                "{a} % {b}"
            );
        }
        assert_eq!(
            run_i64_op("i64_div_floor", i64::MIN, 1).unwrap(),
            Value::Int(i64::MIN)
        );
        assert_eq!(
            run_i64_op("i64_mod_floor", i64::MIN, 1).unwrap(),
            Value::Int(0)
        );
    }

    #[test]
    fn i64_floor_ops_trap_with_defined_kinds() {
        assert_eq!(
            lang83_trap_kind(run_i64_op("i64_div_floor", 7, 0)),
            "Trap.DivZero"
        );
        assert_eq!(
            lang83_trap_kind(run_i64_op("i64_mod_floor", 7, 0)),
            "Trap.DivZero"
        );
        assert_eq!(
            lang83_trap_kind(run_i64_op("i64_div_floor", i64::MIN, -1)),
            "Trap.Overflow"
        );
        // MIN mod -1 is mathematically 0 — no trap.
        assert_eq!(
            run_i64_op("i64_mod_floor", i64::MIN, -1).unwrap(),
            Value::Int(0)
        );
    }

    #[test]
    fn legacy_div_and_mod_no_longer_panic_on_min_by_minus_one() {
        // Used to abort the host with "attempt to divide with overflow".
        // Owner rule (P0 #23308): legacy `div` no longer wraps `MIN / -1`;
        // it traps `Trap.Overflow` like every other full-width overflow.
        // `mod` is unaffected (`MIN % -1` is mathematically 0).
        assert!(matches!(
            run_i64_op("div", i64::MIN, -1),
            Err(crate::errors::VMError::Trap { kind }) if kind == "Trap.Overflow"
        ));
        assert_eq!(run_i64_op("mod", i64::MIN, -1).unwrap(), Value::Int(0));
        assert!(matches!(
            run_i64_op("div", 1, 0),
            Err(crate::errors::VMError::DivisionByZero)
        ));
    }

    // ── LANG83 PR6c: IEEE f64 arithmetic and the sign bit ──────────────────

    /// Run `r = op(a[, b])` on f64 constants and return `r`.
    fn run_f64_op(op: &str, srcs: &[f64]) -> Result<Value, crate::errors::VMError> {
        let mut body: Vec<IIRInstr> = srcs
            .iter()
            .enumerate()
            .map(|(i, x)| {
                IIRInstr::new(
                    "const",
                    Some(format!("a{i}")),
                    vec![Operand::Float(*x)],
                    "f64",
                )
            })
            .collect();
        let vars = (0..srcs.len())
            .map(|i| Operand::Var(format!("a{i}")))
            .collect();
        // `f64_signbit` and the PR7b queries are Float-family ops with an
        // INTEGER result.
        let ty = if matches!(op, "f64_signbit" | "f64_class" | "f64_digits" | "f64_exp10") {
            "i64"
        } else {
            "f64"
        };
        body.push(IIRInstr::new(op, Some("r".into()), vars, ty));
        body.push(IIRInstr::new(
            "ret",
            None,
            vec![Operand::Var("r".into())],
            ty,
        ));
        let mut m = IIRModule::new("test", "test");
        m.add_or_replace(IIRFunction::new("main", vec![], ty, body));
        VMCore::new()
            .execute(&mut m, "main", &[])
            .map(|o| o.unwrap())
    }

    fn f64_bits(v: Value) -> u64 {
        match v {
            Value::Float(f) => f.to_bits(),
            other => panic!("expected a float, got {other:?}"),
        }
    }

    /// The helper fails loudly on a non-float: reading bits off an integer
    /// is a test bug, not a second outcome.
    #[test]
    #[should_panic(expected = "expected a float")]
    fn f64_bits_rejects_non_floats() {
        let _ = f64_bits(Value::Int(0));
    }

    #[test]
    fn ieee_f64_ops_follow_the_edge_table_and_never_trap() {
        let (inf, ninf, nz) = (f64::INFINITY, f64::NEG_INFINITY, -0.0f64);
        for (op, srcs, want) in [
            ("f64_div", &[1.0, 0.0][..], inf),
            ("f64_div", &[-1.0, 0.0][..], ninf),
            ("f64_div", &[1.0, nz][..], ninf),
            ("f64_add", &[1e308, 1e308][..], inf),
            ("f64_mul", &[-1.0, 0.0][..], nz),
            ("f64_mul", &[-1.0, nz][..], 0.0),
            ("f64_add", &[nz, nz][..], nz),
            ("f64_add", &[nz, 0.0][..], 0.0),
            ("f64_sub", &[0.0, 0.0][..], 0.0),
            ("f64_neg", &[0.0][..], nz),
            ("f64_neg", &[nz][..], 0.0),
            ("f64_add", &[0.1, 0.2][..], 0.30000000000000004),
        ] {
            let got = f64_bits(run_f64_op(op, srcs).unwrap());
            assert_eq!(got, want.to_bits(), "{op}{srcs:?}");
        }
        for (op, srcs) in [
            ("f64_div", &[0.0, 0.0][..]),
            ("f64_sub", &[inf, inf][..]),
            ("f64_mul", &[0.0, inf][..]),
        ] {
            assert!(
                f64::from_bits(f64_bits(run_f64_op(op, srcs).unwrap())).is_nan(),
                "{op}{srcs:?}"
            );
        }
        for (x, want) in [
            (nz, 1),
            (0.0, 0),
            (-2.5, 1),
            (2.5, 0),
            (ninf, 1),
            (inf, 0),
            (-5e-324, 1),
            (5e-324, 0),
        ] {
            assert_eq!(
                run_f64_op("f64_signbit", &[x]).unwrap(),
                Value::Int(want),
                "signbit({x:e})"
            );
        }
    }

    /// LANG83 PR7b: the three neutral float primitives through the dispatch
    /// table, on the spec's examples and the digit-less classes.
    #[test]
    fn neutral_float_primitives_dispatch() {
        let q = |op: &str, x: f64| run_f64_op(op, &[x]).unwrap();
        for (x, class, digits, exp10) in [
            (1.5, 1, 15, 0),
            (-1.5, 1, 15, 0),
            (5e-324, 1, 5, -324),
            (1e21, 1, 1, 21),
            (0.1, 1, 1, -1),
            (2f64.powi(-25), 1, 29802322387695312, -8),
            (-0.0, 0, 0, 0),
            (f64::NEG_INFINITY, 2, 0, 0),
            (f64::NAN, 3, 0, 0),
        ] {
            assert_eq!(q("f64_class", x), Value::Int(class), "class({x:e})");
            assert_eq!(q("f64_digits", x), Value::Int(digits), "digits({x:e})");
            assert_eq!(q("f64_exp10", x), Value::Int(exp10), "exp10({x:e})");
        }
    }

    #[test]
    fn ieee_f64_ops_refuse_a_non_float_operand() {
        let mut m = IIRModule::new("test", "test");
        m.add_or_replace(IIRFunction::new(
            "main",
            vec![],
            "f64",
            vec![
                IIRInstr::new("const", Some("a".into()), vec![Operand::Int(1)], "i64"),
                IIRInstr::new(
                    "f64_add",
                    Some("r".into()),
                    vec![Operand::Var("a".into()), Operand::Var("a".into())],
                    "f64",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "f64"),
            ],
        ));
        let err = VMCore::new().execute(&mut m, "main", &[]).unwrap_err();
        assert!(
            err.to_string().contains("f64_add: srcs[0] is not a real"),
            "{err}"
        );
    }

    // ── LANG83 PR4: overflow-checked arithmetic ────────────────────────────

    fn run_neg_ovf(a: i64) -> Result<Value, crate::errors::VMError> {
        let mut m = IIRModule::new("test", "test");
        m.add_or_replace(IIRFunction::new(
            "main",
            vec![],
            "i64",
            vec![
                IIRInstr::new("const", Some("a".into()), vec![Operand::Int(a)], "i64"),
                IIRInstr::new(
                    "i64_neg_ovf",
                    Some("r".into()),
                    vec![Operand::Var("a".into())],
                    "i64",
                ),
                IIRInstr::new("ret", None, vec![Operand::Var("r".into())], "i64"),
            ],
        ));
        VMCore::new()
            .execute(&mut m, "main", &[])
            .map(|o| o.unwrap())
    }

    #[test]
    fn checked_ops_return_the_exact_result_at_the_range_edges() {
        const MAX: i64 = i64::MAX;
        const MIN: i64 = i64::MIN;
        for (op, a, b, want) in [
            ("i64_add_ovf", MAX, 0, MAX),
            ("i64_add_ovf", MAX - 1, 1, MAX),
            ("i64_add_ovf", MIN, MAX, -1),
            ("i64_sub_ovf", MIN, 0, MIN),
            ("i64_sub_ovf", MIN + 1, 1, MIN),
            ("i64_sub_ovf", -1, MAX, MIN),
            ("i64_mul_ovf", MIN, 1, MIN),
            ("i64_mul_ovf", -(1 << 32), 1 << 31, MIN),
            (
                "i64_mul_ovf",
                3_037_000_499,
                3_037_000_499,
                9_223_372_030_926_249_001,
            ),
        ] {
            assert_eq!(
                run_i64_op(op, a, b).unwrap(),
                Value::Int(want),
                "{op}({a}, {b})"
            );
        }
        assert_eq!(run_neg_ovf(MAX).unwrap(), Value::Int(-MAX));
        assert_eq!(run_neg_ovf(0).unwrap(), Value::Int(0));
    }

    #[test]
    fn checked_ops_trap_overflow_one_past_the_range() {
        const MAX: i64 = i64::MAX;
        const MIN: i64 = i64::MIN;
        for (op, a, b) in [
            ("i64_add_ovf", MAX, 1),
            ("i64_add_ovf", MIN, -1),
            ("i64_sub_ovf", MIN, 1),
            ("i64_sub_ovf", MAX, -1),
            ("i64_sub_ovf", 0, MIN),
            ("i64_mul_ovf", MIN, -1),
            ("i64_mul_ovf", -1, MIN),
            ("i64_mul_ovf", 1 << 32, 1 << 31),
            ("i64_mul_ovf", 3_037_000_500, 3_037_000_500),
        ] {
            assert_eq!(
                lang83_trap_kind(run_i64_op(op, a, b)),
                "Trap.Overflow",
                "{op}({a}, {b})"
            );
        }
        assert_eq!(lang83_trap_kind(run_neg_ovf(MIN)), "Trap.Overflow");
    }

    #[test]
    fn trap_reports_its_kind_and_rejects_unregistered_kinds() {
        let build = |kind: &str| {
            let mut m = IIRModule::new("test", "test");
            m.add_or_replace(IIRFunction::new(
                "main",
                vec![],
                "void",
                vec![IIRInstr::new(
                    "trap",
                    None,
                    vec![Operand::Str(kind.into())],
                    "void",
                )],
            ));
            m
        };
        let r = VMCore::new().execute(&mut build("Trap.User"), "main", &[]);
        assert_eq!(
            lang83_trap_kind(r.map(|o| o.unwrap_or(Value::Null))),
            "Trap.User"
        );
        let r = VMCore::new().execute(&mut build("Not.A.Kind"), "main", &[]);
        assert!(matches!(r, Err(crate::errors::VMError::Custom(_))), "{r:?}");
    }
}
