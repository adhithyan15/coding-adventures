//! # `nib-iir-compiler` — Nib source → `InterpreterIR` (IIRModule).
//!
//! Compiles a Nib source program to the language-agnostic
//! [`interpreter_ir::IIRModule`] used by the LANG-runtime AOT and JIT
//! pipelines.  Once a Nib program is in IIR form, the rest of the
//! native-codegen story (`aot-core` specialisation → `aarch64-backend`
//! lowering → `code-packager::macho_object` → `ld`) runs unchanged.
//!
//! ## Why this crate exists
//!
//! Historically Nib went through `compiler-ir::IrProgram`, an older
//! more assembly-flavoured IR shared with brainfuck-wasm and the
//! Intel-4004 toolchain.  The new pipeline (twig-aot, jit-core,
//! aot-core) sits on `interpreter_ir::IIRModule`, which is closer to
//! a typed bytecode and has the `call_builtin` lowering pass that
//! turns operators into native instructions.  Bridging Nib into IIR
//! lets the same backend produce native ARM64 binaries for Nib.
//!
//! ## Coverage (V1)
//!
//! | Nib construct | Status |
//! |---|---|
//! | `fn main() { ... }` with statements | ✓ |
//! | `let name: ty = expr;` | ✓ |
//! | `return expr;` | ✓ |
//! | Integer literals (`5`, `0x1F`) | ✓ |
//! | Identifiers / parameters | ✓ |
//! | Binary arithmetic (`+`, `-`) | ✓ — emitted as `call_builtin "+"` etc., which `aot-core::specialise` lowers to typed CIR |
//! | Comparisons (`==`, `!=`, `<`, `<=`, `>`, `>=`) | ✓ — same lowering path |
//! | `if expr { ... } else { ... }` | ✓ |
//! | Cross-function calls | ✗ — V1 has no cross-fn `call` lowering in aarch64-backend |
//! | Wrap/sat add, bitwise ops, for loops, BCD | ✗ — out of V1 scope |
//!
//! Calling other user-defined Nib functions emits IR but the V1
//! aarch64-backend rejects `call` (no relocation support yet); top-level
//! `main` stays self-contained.

#![warn(missing_docs)]
#![warn(rust_2018_idioms)]

use std::collections::HashMap;

use interpreter_ir::function::IIRFunction;
use interpreter_ir::instr::{IIRInstr, Operand};
use interpreter_ir::module::IIRModule;
use interpreter_ir::source_loc::SourceLoc;
use nib_type_checker::{check, NibType, TypedAst};
use parser::grammar_parser::{ASTNodeOrToken, GrammarASTNode};

/// Extract a [`SourceLoc`] from a `GrammarASTNode`, falling back to
/// [`SourceLoc::SYNTHETIC`] when the parser couldn't attach position
/// info (rare — mostly synthesised wrapper nodes).
///
/// Used by the Nib compiler to tag every emitted IIR instruction with
/// the source position of the AST node that produced it.  The
/// resulting `IIRFunction.source_map` powers line-based breakpoints
/// in the future `nib-dap` debugger crate and source-line reporting
/// in stack traces.
fn node_loc(node: &GrammarASTNode) -> SourceLoc {
    match (node.start_line, node.start_column) {
        (Some(line), Some(col)) => SourceLoc::new(line, col),
        _ => SourceLoc::SYNTHETIC,
    }
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Errors raised by the compiler.
#[derive(Debug)]
#[allow(dead_code)]
pub enum CompileError {
    /// Parser rejected the source.
    Parse(String),
    /// Type-checker reported errors.
    Type(Vec<String>),
    /// AST contained a construct we don't yet handle.
    Unsupported(String),
}

impl std::fmt::Display for CompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CompileError::Parse(s) => write!(f, "nib parse: {s}"),
            CompileError::Type(errs) => write!(f, "nib type-check failed:\n{}", errs.join("\n")),
            CompileError::Unsupported(s) => write!(f, "nib unsupported: {s}"),
        }
    }
}

impl std::error::Error for CompileError {}

/// Compile a Nib source string to an [`IIRModule`] ready for AOT or JIT.
///
/// The module's `entry_point` is set to `"main"` if the source contains a
/// `fn main()` declaration; otherwise the first compiled function.
pub fn compile_source(source: &str, module_name: &str) -> Result<IIRModule, CompileError> {
    // `check_source` lexes, parses and checks in one go and never panics, so
    // the refusal of a program with a lexical error is a value here (NIB00
    // N15, `nib.E26-syntax`), and the id of every refusal reaches the caller.
    let result = nib_type_checker::check_source(source);
    if !result.ok {
        let messages: Vec<String> = result.errors.iter().map(|e| e.message.clone()).collect();
        return Err(match messages.first() {
            Some(first) if first.starts_with("nib.E26-syntax") => {
                CompileError::Parse(first.clone())
            }
            _ => CompileError::Type(messages),
        });
    }
    compile_typed(result.typed_ast, module_name)
}

/// Compile an already-parsed Nib AST, including one parsed from a
/// preprocessed token stream. Nib's type rules and lowering are shared with
/// [`compile_source`].
pub fn compile_ast(ast: GrammarASTNode, module_name: &str) -> Result<IIRModule, CompileError> {
    let result = check(ast);
    if !result.ok {
        return Err(CompileError::Type(
            result.errors.iter().map(|e| e.message.clone()).collect(),
        ));
    }
    compile_typed(result.typed_ast, module_name)
}

/// Compile an already-type-checked Nib AST.
pub fn compile_typed(typed: TypedAst, module_name: &str) -> Result<IIRModule, CompileError> {
    let mut module = IIRModule::new(module_name, "nib");
    let mut compiler = Compiler::default();
    compiler.compile_program(&typed.root, &typed.types, &mut module)?;
    if module.entry_point.is_none() {
        // IIRModule::new defaults to Some("main"); only override if the
        // source genuinely had no main.
        module.entry_point = module.functions.first().map(|f| f.name.clone());
    }
    Ok(module)
}

// ---------------------------------------------------------------------------
// Compiler state
// ---------------------------------------------------------------------------

struct Compiler {
    /// Counter for synthesised SSA-ish virtual register names within a
    /// function: `_n0`, `_n1`, …
    var_counter: usize,
    /// Counter for synthesised label names: `_L0`, `_L1`, …
    label_counter: usize,
    /// Per-instruction source positions, built in lockstep with the
    /// emitted instruction vector via [`Compiler::emit_to`].  Moved
    /// onto `IIRFunction.source_map` at end of [`compile_function`].
    source_map: Vec<SourceLoc>,
    /// "Currently compiling" source position.  Updated by every
    /// `compile_stmt` entry and read by [`emit_to`] when it appends
    /// to the instruction stream.  A [`Cell`](std::cell::Cell) so
    /// `set_loc` doesn't need `&mut self`, which keeps the
    /// `&self`-style call sites in expression compilation from
    /// requiring a borrow-checker dance.
    current_loc: std::cell::Cell<SourceLoc>,
    /// Top-level `const NAME: type = const-expr;` values, keyed by name.
    /// Collected once before any function is compiled (consts are
    /// module-scoped — `top_decl`, like `fn`).  A reference to a const in a
    /// function body resolves to its literal value (a compile-time fold), so
    /// consts need no runtime storage and run on every backend.
    consts: HashMap<String, i64>,
    /// Top-level mutable `static NAME: type = const-expr;` declarations, keyed by
    /// name. Unlike consts, statics live in runtime module globals: unshadowed
    /// reads lower to `global_load` and assignments lower to `global_store`.
    statics: HashMap<String, String>,
    /// Source name -> IIR slot, for names whose slot differs from the name
    /// itself.  Only `for` loop variables appear here: each loop gets a fresh
    /// slot (`_for<N>_<name>`) for the duration of its body so that a loop
    /// variable can never clobber an outer variable of the same name (nor an
    /// enclosing loop's counter).  Everything else maps to itself.
    slots: HashMap<String, String>,
    /// Declared function name -> whether it returns no value.  Collected up
    /// front in [`Compiler::compile_program`] (so forward references and
    /// recursion resolve) and read by `compile_call_expr` to give a void call
    /// the statement-shaped `call` (no destination, `void` hint) that the
    /// code-gen backends accept.
    fn_is_void: HashMap<String, bool>,
}

impl Default for Compiler {
    fn default() -> Self {
        Compiler {
            var_counter: 0,
            label_counter: 0,
            source_map: Vec::new(),
            current_loc: std::cell::Cell::new(SourceLoc::SYNTHETIC),
            consts: HashMap::new(),
            statics: HashMap::new(),
            slots: HashMap::new(),
            fn_is_void: HashMap::new(),
        }
    }
}

impl Compiler {
    /// Push an instruction onto the function body and tag it with
    /// the "currently compiling" source position.  Every IIR-emitting
    /// site in this module funnels through this helper so the
    /// lockstep invariant (`source_map.len() == instructions.len()`)
    /// holds.
    ///
    /// Statement-level entry points (`compile_stmt`) set
    /// `self.current_loc` so every instruction emitted while
    /// compiling that statement — including from sub-expressions —
    /// inherits the statement's source line.
    ///
    /// Line-based debuggers care about which line a breakpoint sits
    /// on, not the per-expression column.  Statement-level
    /// granularity is both sufficient and cheaper than per-expression
    /// threading.
    fn emit_to(&mut self, out: &mut Vec<IIRInstr>, instr: IIRInstr) {
        out.push(instr);
        self.source_map.push(self.current_loc.get());
    }

    /// Update the "currently compiling" source position.  Subsequent
    /// [`emit_to`] calls tag their instructions with this position.
    fn set_loc(&self, loc: SourceLoc) {
        self.current_loc.set(loc);
    }
}

impl Compiler {
    // ---- Top level ------------------------------------------------------

    fn compile_program(
        &mut self,
        root: &GrammarASTNode,
        types: &HashMap<usize, NibType>,
        module: &mut IIRModule,
    ) -> Result<(), CompileError> {
        // Collect module-scoped `const`s first, so a function body that
        // references one resolves to its folded value (see `compile_primary`).
        self.consts = collect_consts(root, types)?;
        let static_inits = collect_static_inits(root, &self.consts, types)?;
        self.statics = static_inits
            .iter()
            .map(|init| (init.name.clone(), init.ty.clone()))
            .collect();
        // Declared void-ness of every function, before any body is compiled,
        // so a call resolves regardless of definition order or recursion.
        // `extract_return_type` reports "void" exactly when the declaration
        // carries no return type.
        self.fn_is_void = function_nodes(root)
            .into_iter()
            .filter_map(|decl| {
                first_name(decl).map(|name| (name, extract_return_type(decl) == "void"))
            })
            .collect();
        for fn_decl in function_nodes(root) {
            let f = self.compile_function(fn_decl, types, &static_inits)?;
            module.add_or_replace(f);
        }
        Ok(())
    }

    fn compile_function(
        &mut self,
        fn_decl: &GrammarASTNode,
        types: &HashMap<usize, NibType>,
        static_inits: &[StaticInit],
    ) -> Result<IIRFunction, CompileError> {
        // Reset per-function counters for stable register naming.
        self.var_counter = 0;
        self.label_counter = 0;
        // Reset per-function source-map state.  The vec accumulates
        // one `SourceLoc` per emitted instruction so the resulting
        // `IIRFunction.source_map` stays in lockstep with
        // `instructions` — the lockstep invariant the IIR consumers
        // (debugger, stack traces, AOT debug info) require.
        self.source_map.clear();
        // Default position for instructions emitted before any
        // statement (e.g. the synthesised trailing ret_void): the fn
        // declaration's own line.
        self.set_loc(node_loc(fn_decl));

        let name = first_name(fn_decl)
            .ok_or_else(|| CompileError::Unsupported("fn_decl missing name".into()))?;
        let params = extract_params(fn_decl);
        let ret_ty = extract_return_type(fn_decl);

        let mut body: Vec<IIRInstr> = Vec::new();
        let mut env: HashMap<String, String> = params.iter().cloned().collect();

        // Top-level statics are seeded once at program entry. There is no
        // module-initializer hook in the shared AOT/JIT contract, so `main`
        // materialises each literal initializer and stores it through the
        // existing E6 module-global ops before any user statement runs.
        if name == "main" {
            for init in static_inits {
                let v = self.fresh_var();
                self.emit_to(
                    &mut body,
                    IIRInstr::new(
                        "const",
                        Some(v.clone()),
                        vec![Operand::Int(init.value)],
                        &init.ty,
                    ),
                );
                self.emit_to(
                    &mut body,
                    IIRInstr::new(
                        "global_store",
                        None,
                        vec![Operand::Str(init.name.clone()), Operand::Var(v)],
                        &init.ty,
                    ),
                );
            }
        }

        if let Some(block) = child_nodes(fn_decl)
            .into_iter()
            .find(|n| n.rule_name == "block")
        {
            self.compile_block(block, types, &mut env, &mut body)?;
        }

        // Defensive trailing `ret_void` so a function without an explicit
        // return doesn't fall off the end at runtime.  The aarch64-backend
        // emits a defensive epilogue too, but a well-formed IIR should
        // always end in some `ret*`.  Funnelled through `emit_to` so the
        // source_map stays in lockstep (tagged with the fn_decl's loc,
        // set above).
        if !body.iter().any(|i| i.op.starts_with("ret")) {
            self.emit_to(&mut body, IIRInstr::new("ret_void", None, vec![], "void"));
        }

        let mut iir_fn = IIRFunction::new(&name, params, &ret_ty, body);
        // Override `IIRFunction::new`'s automatic `infer_type_status` —
        // it returns `PartiallyTyped` because Nib's control-flow ops
        // (`label`, `jmp`, `jmp_if_false`, `ret_void`) use `"void"`
        // type hints and `"void"` is NOT in
        // `interpreter_ir::opcodes::CONCRETE_TYPES`.  Every Nib
        // instruction is in fact statically known (no `"any"` hints
        // anywhere), so the function is genuinely fully typed for the
        // JIT's threshold-zero compile path.  Mirrors Brainfuck +
        // Dartmouth BASIC + Oct.
        iir_fn.type_status = interpreter_ir::function::FunctionTypeStatus::FullyTyped;
        // Move the accumulated source positions onto the function.
        // The lockstep invariant (one entry per instruction) is
        // enforced by [`emit_to`]: every push to `body` pairs with a
        // push to `self.source_map`.  We defensively pad with the fn
        // declaration's own location in case any pre-source_map code
        // path slipped through (this branch is dead today but cheap
        // to keep — mirrors the same shape in oct-iir-compiler and
        // dartmouth-basic-iir-compiler).
        let body_len = iir_fn.instructions.len();
        while self.source_map.len() < body_len {
            self.source_map.push(node_loc(fn_decl));
        }
        if self.source_map.len() > body_len {
            self.source_map.truncate(body_len);
        }
        iir_fn.source_map = std::mem::take(&mut self.source_map);
        Ok(iir_fn)
    }

    // ---- Statements -----------------------------------------------------

    fn compile_block(
        &mut self,
        block: &GrammarASTNode,
        types: &HashMap<usize, NibType>,
        env: &mut HashMap<String, String>,
        out: &mut Vec<IIRInstr>,
    ) -> Result<(), CompileError> {
        for stmt in child_nodes(block) {
            self.compile_stmt(stmt, types, env, out)?;
        }
        Ok(())
    }

    fn compile_stmt(
        &mut self,
        stmt: &GrammarASTNode,
        types: &HashMap<usize, NibType>,
        env: &mut HashMap<String, String>,
        out: &mut Vec<IIRInstr>,
    ) -> Result<(), CompileError> {
        // The grammar wraps statements in a generic `stmt` node — unwrap.
        if stmt.rule_name == "stmt" {
            if let Some(inner) = child_nodes(stmt).first() {
                return self.compile_stmt(inner, types, env, out);
            }
            return Ok(());
        }

        // Tag every instruction emitted while compiling this statement
        // (including from sub-expressions) with the statement's source
        // position.  See [`emit_to`] for why statement-level
        // granularity is correct for line-based breakpoints.
        self.set_loc(node_loc(stmt));

        match stmt.rule_name.as_str() {
            "let_stmt" => self.compile_let(stmt, types, env, out),
            "return_stmt" => {
                if let Some(expr) = expression_children(stmt).first() {
                    let v = self.compile_expr(expr, types, env, out)?;
                    // Use the expression's inferred type if the type
                    // checker annotated it; otherwise default to "i64"
                    // (Nib's u4/u8/bool all materialise as i64 at the
                    // IIR level — same convention as compile_binary_chain
                    // and oct-iir-compiler).  Falling back to "any" used
                    // to leak through to the IIR-to-* backends which
                    // reject untyped instructions.
                    let ty_str = lookup_node_type(expr, types)
                        .map(nib_ty_str)
                        .unwrap_or("i64")
                        .to_string();
                    self.emit_to(
                        out,
                        IIRInstr::new("ret", None, vec![Operand::Var(v)], &ty_str),
                    );
                } else {
                    self.emit_to(out, IIRInstr::new("ret_void", None, vec![], "void"));
                }
                Ok(())
            }
            "assign_stmt" => {
                let name = first_name(stmt)
                    .ok_or_else(|| CompileError::Unsupported("assign_stmt missing name".into()))?;
                let static_ty = if env.contains_key(&name) {
                    None
                } else {
                    self.statics.get(&name).cloned()
                };
                if let Some(expr) = expression_children(stmt).first() {
                    let v = self.compile_expr(expr, types, env, out)?;
                    if let Some(ty) = static_ty {
                        self.emit_to(
                            out,
                            IIRInstr::new(
                                "global_store",
                                None,
                                vec![Operand::Str(name), Operand::Var(v)],
                                &ty,
                            ),
                        );
                    } else {
                        // Re-emit as a typed `mov` so the destination's slot
                        // updates.  Previously this was `call_builtin "_move"`;
                        // typed `mov` is the canonical form recognised by
                        // vm-core's dispatch, GenericCirJit's bytecode
                        // compiler, and the AOT backends.
                        self.emit_to(
                            out,
                            IIRInstr::new(
                                "mov",
                                Some(self.slot(&name)),
                                vec![Operand::Var(v)],
                                "any",
                            ),
                        );
                    }
                }
                Ok(())
            }
            "expr_stmt" => {
                if let Some(expr) = expression_children(stmt).first() {
                    let _ = self.compile_expr(expr, types, env, out)?;
                }
                Ok(())
            }
            "if_stmt" => self.compile_if(stmt, types, env, out),
            "while_stmt" => self.compile_while(stmt, types, env, out),
            "for_stmt" => self.compile_for(stmt, types, env, out),
            other => Err(CompileError::Unsupported(format!("stmt: {other}"))),
        }
    }

    /// NIB04 step 3 — compile `while expr block` to the canonical
    /// IIR loop shape that both x86_64 + aarch64 backends already
    /// lower:
    ///
    /// ```text
    /// label  while_<n>_top
    /// <eval cond → c>
    /// jmp_if_false c, while_<n>_end
    /// <body>
    /// jmp while_<n>_top
    /// label  while_<n>_end
    /// ```
    ///
    /// Re-evaluates the guard each iteration (no hoisting); the body
    /// mutates locals via `assign_stmt`, which already maps to a
    /// `call_builtin "_move"` that updates the slot in-place.
    fn compile_while(
        &mut self,
        stmt: &GrammarASTNode,
        types: &HashMap<usize, NibType>,
        env: &mut HashMap<String, String>,
        out: &mut Vec<IIRInstr>,
    ) -> Result<(), CompileError> {
        // Children: cond expr, body block.
        let kids = child_nodes(stmt);
        let cond_node = kids
            .iter()
            .find(|n| is_expr_rule(&n.rule_name))
            .copied()
            .ok_or_else(|| CompileError::Unsupported("while_stmt missing condition".into()))?;
        let body = kids
            .iter()
            .find(|n| n.rule_name == "block")
            .copied()
            .ok_or_else(|| CompileError::Unsupported("while_stmt missing body block".into()))?;

        let top_lbl = self.fresh_label();
        let end_lbl = self.fresh_label();

        // label while_<n>_top
        self.emit_to(
            out,
            IIRInstr::new("label", None, vec![Operand::Var(top_lbl.clone())], "void"),
        );

        // <eval cond → c>; jmp_if_false c, while_<n>_end
        let cond_v = self.compile_expr(cond_node, types, env, out)?;
        self.emit_to(
            out,
            IIRInstr::new(
                "jmp_if_false",
                None,
                vec![Operand::Var(cond_v), Operand::Var(end_lbl.clone())],
                "void",
            ),
        );

        // <body>
        self.compile_block(body, types, env, out)?;

        // jmp while_<n>_top; label while_<n>_end
        self.emit_to(
            out,
            IIRInstr::new("jmp", None, vec![Operand::Var(top_lbl)], "void"),
        );
        self.emit_to(
            out,
            IIRInstr::new("label", None, vec![Operand::Var(end_lbl)], "void"),
        );
        Ok(())
    }

    /// LANG-FULL N2 — compile `for NAME: type in lo .. hi block` by desugaring
    /// to the same canonical loop shape `compile_while` uses.  The range is
    /// **exclusive** of the upper bound (`for i in 1 .. 6` runs `i = 1,2,3,4,5`),
    /// matching the Rust-style `..` the grammar borrows; the bounds are evaluated
    /// **once** at loop entry.
    ///
    /// ```text
    /// <eval lo → i>            ; mov  i = lo
    /// <eval hi → h>           ; (evaluated once)
    /// label for_<n>_top
    /// cmp_lt c = i, h         ; loop while i < hi  (exclusive)
    /// jmp_if_false c, for_<n>_end
    /// <body>
    /// add  t = i, 1 ; mov i = t   ; i += 1
    /// jmp for_<n>_top
    /// label for_<n>_end
    /// ```
    ///
    /// At the IIR level every value flows through `i64` slots, exactly like
    /// `compile_binary_chain` — so the loop counter's reassignment is the same
    /// shape every backend already lowers for Brainfuck's pointer increment.
    /// (The 4004's "bounds must be const" rule is a *backend* concern; the shared
    /// IIR loop is fully general and runs on the VM/JIT/native/LLVM/WASM/JVM/CLR.)
    fn compile_for(
        &mut self,
        stmt: &GrammarASTNode,
        types: &HashMap<usize, NibType>,
        env: &mut HashMap<String, String>,
        out: &mut Vec<IIRInstr>,
    ) -> Result<(), CompileError> {
        let name = first_name(stmt)
            .ok_or_else(|| CompileError::Unsupported("for_stmt missing loop variable".into()))?;
        // Children (tokens filtered out): [type, lo_expr, hi_expr, block].
        let kids = child_nodes(stmt);
        let bounds: Vec<&GrammarASTNode> = kids
            .iter()
            .filter(|n| is_expr_rule(&n.rule_name))
            .copied()
            .collect();
        let lo_node = bounds
            .first()
            .ok_or_else(|| CompileError::Unsupported("for_stmt missing lower bound".into()))?;
        let hi_node = bounds
            .get(1)
            .ok_or_else(|| CompileError::Unsupported("for_stmt missing upper bound".into()))?;
        let body = kids
            .iter()
            .find(|n| n.rule_name == "block")
            .copied()
            .ok_or_else(|| CompileError::Unsupported("for_stmt missing body block".into()))?;

        // Both bounds are evaluated in the *enclosing* scope: in
        // `for i in i .. 5` the `i` of the lower bound is the outer one.
        let lo_v = self.compile_expr(lo_node, types, env, out)?;
        // hi evaluated once into its own slot.
        let hi_v = self.compile_expr(hi_node, types, env, out)?;

        // The loop variable is in scope for the body only.  It gets a fresh,
        // unique IIR slot, so it can never overwrite an outer variable (or an
        // enclosing loop's counter) of the same name:
        //
        //   let i = 99; for i in 0..3 { }  return i;   // 99, not 3
        //
        // The outer bindings (type entry and slot alias) are saved here and
        // restored after the loop.  Like every other Nib slot the counter
        // materialises as an `i64` register (the narrow declared type stays on
        // the source; the IIR is machine-word-uniform).
        let loop_slot = format!("_for{}_{}", self.label_counter, name);
        let src_name = name.clone();
        let saved_env = env.insert(name.clone(), "i64".to_string());
        let saved_slot = self.slots.insert(name.clone(), loop_slot.clone());
        let name = loop_slot;

        // i = lo
        self.emit_to(
            out,
            IIRInstr::new("mov", Some(name.clone()), vec![Operand::Var(lo_v)], "i64"),
        );

        let top_lbl = self.fresh_label();
        let end_lbl = self.fresh_label();

        // label for_<n>_top
        self.emit_to(
            out,
            IIRInstr::new("label", None, vec![Operand::Var(top_lbl.clone())], "void"),
        );
        // c = i < hi ; jmp_if_false c, for_<n>_end
        let cond = self.fresh_var();
        self.emit_to(
            out,
            IIRInstr::new(
                "cmp_lt",
                Some(cond.clone()),
                vec![Operand::Var(name.clone()), Operand::Var(hi_v)],
                "i64",
            ),
        );
        self.emit_to(
            out,
            IIRInstr::new(
                "jmp_if_false",
                None,
                vec![Operand::Var(cond), Operand::Var(end_lbl.clone())],
                "void",
            ),
        );
        // body
        self.compile_block(body, types, env, out)?;
        // i = i + 1
        let one = self.fresh_var();
        self.emit_to(
            out,
            IIRInstr::new("const", Some(one.clone()), vec![Operand::Int(1)], "i64"),
        );
        let next = self.fresh_var();
        self.emit_to(
            out,
            IIRInstr::new(
                "add",
                Some(next.clone()),
                vec![Operand::Var(name.clone()), Operand::Var(one)],
                "i64",
            ),
        );
        self.emit_to(
            out,
            IIRInstr::new("mov", Some(name), vec![Operand::Var(next)], "i64"),
        );
        // jmp for_<n>_top ; label for_<n>_end
        self.emit_to(
            out,
            IIRInstr::new("jmp", None, vec![Operand::Var(top_lbl)], "void"),
        );
        self.emit_to(
            out,
            IIRInstr::new("label", None, vec![Operand::Var(end_lbl)], "void"),
        );
        // Leave the loop's scope: put the outer bindings back.
        match saved_env {
            Some(ty) => env.insert(src_name.clone(), ty),
            None => env.remove(&src_name),
        };
        match saved_slot {
            Some(slot) => self.slots.insert(src_name, slot),
            None => self.slots.remove(&src_name),
        };
        Ok(())
    }

    fn compile_let(
        &mut self,
        stmt: &GrammarASTNode,
        types: &HashMap<usize, NibType>,
        env: &mut HashMap<String, String>,
        out: &mut Vec<IIRInstr>,
    ) -> Result<(), CompileError> {
        let name = first_name(stmt)
            .ok_or_else(|| CompileError::Unsupported("let_stmt missing name".into()))?;
        let ty_str = extract_let_type(stmt).unwrap_or_else(|| "any".to_string());
        env.insert(name.clone(), ty_str.clone());

        if let Some(expr) = expression_children(stmt).first() {
            let v = self.compile_expr(expr, types, env, out)?;
            // Bind the user-named variable via typed `mov` so subsequent
            // references resolve to the same slot.  Canonical form
            // (was `call_builtin "_move"` historically).
            self.emit_to(
                out,
                IIRInstr::new("mov", Some(name.clone()), vec![Operand::Var(v)], &ty_str),
            );
        }
        Ok(())
    }

    fn compile_if(
        &mut self,
        stmt: &GrammarASTNode,
        types: &HashMap<usize, NibType>,
        env: &mut HashMap<String, String>,
        out: &mut Vec<IIRInstr>,
    ) -> Result<(), CompileError> {
        // Children: cond, then_block, [else_block]
        let kids = child_nodes(stmt);
        let cond_node = kids
            .iter()
            .find(|n| is_expr_rule(&n.rule_name))
            .copied()
            .ok_or_else(|| CompileError::Unsupported("if_stmt missing condition".into()))?;
        let blocks: Vec<&GrammarASTNode> = kids
            .iter()
            .filter(|n| n.rule_name == "block")
            .copied()
            .collect();
        let then_block = blocks
            .first()
            .ok_or_else(|| CompileError::Unsupported("if_stmt missing then-block".into()))?;
        let else_block = blocks.get(1).copied();

        let cond_v = self.compile_expr(cond_node, types, env, out)?;
        let else_lbl = self.fresh_label();
        let end_lbl = self.fresh_label();

        // jmp_if_false cond_v, else_lbl
        self.emit_to(
            out,
            IIRInstr::new(
                "jmp_if_false",
                None,
                vec![Operand::Var(cond_v), Operand::Var(else_lbl.clone())],
                "void",
            ),
        );

        self.compile_block(then_block, types, env, out)?;
        self.emit_to(
            out,
            IIRInstr::new("jmp", None, vec![Operand::Var(end_lbl.clone())], "void"),
        );

        self.emit_to(
            out,
            IIRInstr::new("label", None, vec![Operand::Var(else_lbl)], "void"),
        );
        if let Some(eb) = else_block {
            self.compile_block(eb, types, env, out)?;
        }

        self.emit_to(
            out,
            IIRInstr::new("label", None, vec![Operand::Var(end_lbl)], "void"),
        );
        Ok(())
    }

    // ---- Expressions ----------------------------------------------------

    /// Compile an expression and return the IIR variable name holding
    /// its value.
    fn compile_expr(
        &mut self,
        node: &GrammarASTNode,
        types: &HashMap<usize, NibType>,
        env: &mut HashMap<String, String>,
        out: &mut Vec<IIRInstr>,
    ) -> Result<String, CompileError> {
        // Single-child wrapper rules pass through to the inner expression.
        //
        // `child_nodes` filters out tokens, so a `unary_expr` that applies an operator
        // (`~x` → children `[TILDE, operand]`) has exactly ONE child *node* and would be
        // mistaken for a transparent wrapper — silently dropping the `~`. Guard against
        // that: a `unary_expr` carrying a leading operator token must reach
        // `compile_unary`, not be unwrapped. (Other expr levels with operators have ≥2
        // child nodes, so they never hit this passthrough.)
        let kids = child_nodes(node);
        let unary_with_op = node.rule_name == "unary_expr"
            && node
                .children
                .iter()
                .any(|c| matches!(c, ASTNodeOrToken::Token(_)));
        if kids.len() == 1
            && node.rule_name != "primary"
            && !is_terminal_expr(node)
            && !unary_with_op
        {
            return self.compile_expr(kids[0], types, env, out);
        }

        match node.rule_name.as_str() {
            "primary" => self.compile_primary(node, types, env, out),
            // `&&` / `||` must SHORT-CIRCUIT (LANG-FULL N4) — they cannot go through
            // `compile_binary_chain` (which would eagerly evaluate both sides and has
            // no `cir_op_for` mapping for LAND/LOR anyway). A multi-operand
            // `and_expr`/`or_expr` reaching here always contains a real operator (the
            // single-operand case is handled by the passthrough above).
            "or_expr" => self.compile_short_circuit(node, false, types, env, out),
            "and_expr" => self.compile_short_circuit(node, true, types, env, out),
            "eq_expr" | "cmp_expr" | "add_expr" | "shift_expr" | "mul_expr" | "bitwise_expr" => {
                self.compile_binary_chain(node, types, env, out)
            }
            "unary_expr" => self.compile_unary(node, types, env, out),
            // Default: single-child fallthrough already handled above; if
            // we get here with a multi-child unknown rule, walk first.
            _ => {
                if let Some(c) = kids.first() {
                    return self.compile_expr(c, types, env, out);
                }
                Err(CompileError::Unsupported(format!(
                    "expr: {}",
                    node.rule_name
                )))
            }
        }
    }

    fn compile_primary(
        &mut self,
        node: &GrammarASTNode,
        types: &HashMap<usize, NibType>,
        env: &mut HashMap<String, String>,
        out: &mut Vec<IIRInstr>,
    ) -> Result<String, CompileError> {
        // primary is one of: INT_LIT | HEX_LIT | NAME | call_expr | "(" expr ")" | …
        // `true` / `false` (NIB00 N1, S8 / #21479).  They are `bool` primaries, so
        // they materialise as a `bool`-typed `const` with a boolean immediate
        // (`Operand::Bool`), the same type a comparison's destination carries.
        // The immediate must be a boolean, not the integer 1 or 0: the VM's `==`
        // compares tagged values, so `(x > y) == true` is false for a `Bool`
        // result against an `Int(1)` literal.
        // This used to fall through to the `primary: primary` error below, because
        // `parse_literal` only knows the integer token kinds.
        if let Some(value) = parse_bool_literal(node) {
            let v = self.fresh_var();
            self.emit_to(
                out,
                IIRInstr::new("const", Some(v.clone()), vec![Operand::Bool(value)], "bool"),
            );
            return Ok(v);
        }

        if let Some(value) = parse_literal(node) {
            let v = self.fresh_var();
            // An integer literal materialises as `i64` (the machine-word convention
            // used everywhere else in the Nib IIR). When the type-checker annotated
            // the node, `nib_ty_str` already returns `i64`; the **fallback** for an
            // un-annotated literal must also be `i64`, not the narrow `"u8"` — else a
            // bare literal argument (e.g. `double(21)`) is emitted as `i32` and traps
            // the strict WASM backend when the callee's parameter is `i64`.
            let ty = lookup_node_type(node, types)
                .map(nib_ty_str)
                .unwrap_or("i64");
            self.emit_to(
                out,
                IIRInstr::new("const", Some(v.clone()), vec![Operand::Int(value)], ty),
            );
            return Ok(v);
        }

        // NIB04: detect a call_expr child *before* treating a NAME as a variable
        // reference, so a call is never mistaken for a bare variable (which
        // would silently drop all arguments).
        if let Some(call) = child_nodes(node)
            .into_iter()
            .find(|c| c.rule_name == "call_expr")
        {
            return self.compile_call_expr(call, types, env, out);
        }

        if let Some(name) = direct_name(node) {
            // A reference to a module-scoped `const` folds to its literal value
            // (LANG-FULL N5) — emit a fresh `const` instruction rather than a
            // dangling variable reference, so it needs no runtime storage and
            // runs on every backend.  A local `let`/parameter of the same name
            // SHADOWS the const, so only fold when the name is not already a
            // local in scope (`env`).
            if !env.contains_key(&name) {
                if let Some(ty) = self.statics.get(&name).cloned() {
                    let v = self.fresh_var();
                    self.emit_to(
                        out,
                        IIRInstr::new(
                            "global_load",
                            Some(v.clone()),
                            vec![Operand::Str(name)],
                            &ty,
                        ),
                    );
                    return Ok(v);
                }
                if let Some(&value) = self.consts.get(&name) {
                    let v = self.fresh_var();
                    self.emit_to(
                        out,
                        IIRInstr::new("const", Some(v.clone()), vec![Operand::Int(value)], "i64"),
                    );
                    return Ok(v);
                }
            }
            // Otherwise it's an ordinary variable reference — return its IIR
            // name directly.
            return Ok(self.slot(&name));
        }

        // A parenthesised expression `( expr )`: compile the inner expression.
        // (Only a NAME token that is a *direct* child of `primary` is a variable
        // reference; searching recursively used to find the first variable inside
        // the parentheses and silently drop the rest of the expression.)
        if let Some(c) = child_nodes(node)
            .into_iter()
            .find(|c| is_expr_rule(&c.rule_name))
        {
            return self.compile_expr(c, types, env, out);
        }

        Err(CompileError::Unsupported(format!(
            "primary: {}",
            node.rule_name
        )))
    }

    /// NIB04 — compile a `call_expr` node.
    ///
    /// Three cases:
    ///
    /// 1. **`print(x)`** — lowers to `call_builtin "print_i64", x`.  The
    ///    runtime helper `__twig_print_i64` already exists from LANG75.
    ///    `print` always takes exactly one integer argument; passing zero
    ///    or more than one is an `Unsupported` error.  The result slot
    ///    is a synthetic void marker (`_void_N`); callers that use
    ///    `print(x)` in expression position (which Nib doesn't generate
    ///    today, but the grammar permits) just ignore it.
    ///
    /// 2. **User-defined function call** — `f(a, b, c)` lowers to
    ///    `call f, a, b, c -> dest`.  The IIR `call` opcode is already
    ///    handled by the x86_64-backend (cross-function relocations
    ///    landed in PR #3331 / #3332).  The dest slot's IIR type is
    ///    inferred from the call-expression's `lookup_node_type` if
    ///    the type-checker annotated it, falling back to `"any"`.
    ///
    /// 3. **Zero-arg call `f()`** — same as case 2 with an empty arg
    ///    list.
    fn compile_call_expr(
        &mut self,
        node: &GrammarASTNode,
        types: &HashMap<usize, NibType>,
        env: &mut HashMap<String, String>,
        out: &mut Vec<IIRInstr>,
    ) -> Result<String, CompileError> {
        let fn_name = first_name(node)
            .ok_or_else(|| CompileError::Unsupported("call_expr missing function name".into()))?;

        // Compile each argument expression in order.  The grammar shape
        // is `call_expr = NAME LPAREN [arg_list] RPAREN` where
        // `arg_list = expr { COMMA expr }`.  So `call_expr.children`
        // contains an optional `arg_list` sub-node whose non-token
        // children are the argument expressions.
        let mut arg_slots: Vec<String> = Vec::new();
        if let Some(args_node) = child_nodes(node)
            .into_iter()
            .find(|c| c.rule_name == "arg_list")
        {
            for arg in child_nodes(args_node) {
                if is_expr_rule(&arg.rule_name) {
                    let v = self.compile_expr(arg, types, env, out)?;
                    arg_slots.push(v);
                }
            }
        }

        // Case 0 (NIB00 N17, 14a): the four conversion built-ins.  They are
        // total and pure, and they are NOT calls: each is lowered in place to
        // the existing IIR ops `and`/`shr`/`mov`, so no helper function and no `call`
        // edge exists for them (N10, N12).  The type checker has already
        // refused a wrong arity or argument type, so a mismatch here can only
        // come from compiling an unchecked tree.
        if let Some(builtin) = nib_builtin(&fn_name) {
            let [arg] = arg_slots.as_slice() else {
                return Err(CompileError::Unsupported(format!(
                    "{fn_name}() takes exactly 1 argument, got {}",
                    arg_slots.len(),
                )));
            };
            return Ok(self.lower_nib_builtin(builtin, arg.clone(), out));
        }

        // Case 1: `print(x)` → `call_builtin "print_i64", x`.
        if fn_name == "print" {
            if arg_slots.len() != 1 {
                return Err(CompileError::Unsupported(format!(
                    "print() takes exactly 1 argument, got {}",
                    arg_slots.len(),
                )));
            }
            self.emit_to(
                out,
                IIRInstr::new(
                    "call_builtin",
                    None,
                    vec![
                        Operand::Var("print_i64".into()),
                        Operand::Var(arg_slots.into_iter().next().unwrap()),
                    ],
                    "void",
                ),
            );
            // print returns no value; emit a synthetic name so callers
            // that use print in expression position (rare) don't blow up.
            return Ok(self.fresh_var());
        }

        // Case 2/3: user-defined function call.
        //
        // CIR srcs convention: srcs[0] = callee_name (as Var), srcs[1..] =
        // arguments.  The x86_64 / aarch64 backends already implement this
        // for cross-function `call` (see LANG43 PR #3331).
        // A call to a declared-void function is statement-shaped: no
        // destination slot, `void` hint.  Naming a result for a void callee
        // is invalid IIR — the LLVM backend emits a named `call void` that
        // clang rejects, WASM underflows its operand stack and the CLR
        // throws `InvalidProgramException` at load (#24516) — while the VM,
        // BEAM and JVM tolerate it, which hid the bug from every column but
        // clr/llvm/wasm.  The checker records no type for a void call, so an
        // undeclared callee (reachable only on an unchecked tree) keeps the
        // legacy value shape rather than guessing.
        let is_void = self.fn_is_void.get(&fn_name).copied().unwrap_or(false);
        let mut srcs = Vec::with_capacity(arg_slots.len() + 1);
        srcs.push(Operand::Var(fn_name));
        for a in arg_slots {
            srcs.push(Operand::Var(a));
        }
        if is_void {
            self.emit_to(out, IIRInstr::new("call", None, srcs, "void"));
            // A void call has no value; hand back an unused name so a call in
            // expression position (refused by the checker, E23) cannot reuse
            // a live slot.  Statement position discards it.
            return Ok(self.fresh_var());
        }
        let dest = self.fresh_var();
        let result_ty = lookup_node_type(node, types)
            .map(nib_ty_str)
            .unwrap_or("any")
            .to_string();
        self.emit_to(
            out,
            IIRInstr::new("call", Some(dest.clone()), srcs, &result_ty),
        );
        Ok(dest)
    }

    /// Lower one NIB00 N17 conversion built-in applied to the value in `arg`.
    ///
    /// Every Nib integer lives in an `i64` IIR slot; the narrow width is a
    /// *mask hint* on the op that produces the value (LANG-FULL E2).  So a
    /// conversion between widths is a mask or a shift, never a call:
    ///
    /// ```text
    /// lo(x)     u8 -> u4    c = const 0xF ; r = and x, c   : u4   (x mod 16)
    /// hi(x)     u8 -> u4    c = const 4   ; r = shr x, c   : u8   (x div 16)
    /// widen(x)  u4 -> u8    r = mov x                      : i64  (zero-extend)
    /// digit(x)  bcd -> u4   r = mov x                      : i64  (same 0..9)
    /// ```
    ///
    /// * `lo` masks with the `u4` hint, so the result is exactly `x & 0xF` on
    ///   every backend, whatever the backend does with the high bits.
    /// * `hi` carries the **`u8`** hint, the width of its *operand*: a logical
    ///   right shift of an 8-bit value by 4 is already in `0..=15`, and an
    ///   unsigned hint makes the RV32 backend pick a logical (not arithmetic)
    ///   shift.  Hinting `u4` would also be correct for the result but would
    ///   let a backend that narrows operands to the hint width truncate `x`
    ///   to its low nibble before shifting.
    /// * `widen` and `digit` change only the *type*, never the integer: a
    ///   `u4` slot is already a masked non-negative value, and a conforming
    ///   `bcd` slot holds 0..9, so zero-extension to `u8` and reading a
    ///   `bcd` digit as a `u4` are both the same bits.  (`+` and `+?` on
    ///   `bcd` keep that invariant, so `digit` needs no mask.)  A `mov` keeps the result in its own slot, exactly
    ///   as `let` does.
    fn lower_nib_builtin(
        &mut self,
        builtin: NibBuiltin,
        arg: String,
        out: &mut Vec<IIRInstr>,
    ) -> String {
        let dest = self.fresh_var();
        match builtin {
            NibBuiltin::Lo | NibBuiltin::Hi => {
                let (op, operand, hint) = match builtin {
                    NibBuiltin::Lo => ("and", 0xF, "u4"),
                    _ => ("shr", 4, "u8"),
                };
                let c = self.fresh_var();
                self.emit_to(
                    out,
                    IIRInstr::new("const", Some(c.clone()), vec![Operand::Int(operand)], "i64"),
                );
                self.emit_to(
                    out,
                    IIRInstr::new(
                        op,
                        Some(dest.clone()),
                        vec![Operand::Var(arg), Operand::Var(c)],
                        hint,
                    ),
                );
            }
            NibBuiltin::Widen | NibBuiltin::Digit => {
                self.emit_to(
                    out,
                    IIRInstr::new("mov", Some(dest.clone()), vec![Operand::Var(arg)], "i64"),
                );
            }
        }
        dest
    }

    /// Compile a short-circuiting `&&` (`is_and = true`) or `||` chain (LANG-FULL N4).
    ///
    /// `&&` / `||` are NOT ordinary binary ops: the right operand is evaluated only
    /// when the left does not already decide the result. We lower to a result slot +
    /// branches, using only `jmp_if_false` / `jmp` / `label` (the portable subset every
    /// backend lowers — the CLR textual `.il` path has no `jmp_if_true`):
    ///
    /// ```text
    /// // a && b              // a || b
    /// mov r = a              mov r = a
    /// jmp_if_false r, end    jmp_if_false r, eval_b   ; r false → must try b
    /// mov r = b              jmp end                  ; r true  → keep r (short-circuit)
    /// label end              label eval_b
    ///                        mov r = b
    ///                        label end
    /// ```
    ///
    /// The result is the value of the deciding operand (C-style truthiness: any
    /// non-zero is "true"); the operands here are boolean (comparisons), so `r` is the
    /// `0`/`1` the rest of the pipeline expects. Chains fold left-to-right, so each later
    /// operand sees the accumulated short-circuit. `r` is the `dest` of two-or-more `mov`s,
    /// so every backend promotes it to a stack slot automatically.
    fn compile_short_circuit(
        &mut self,
        node: &GrammarASTNode,
        is_and: bool,
        types: &HashMap<usize, NibType>,
        env: &mut HashMap<String, String>,
        out: &mut Vec<IIRInstr>,
    ) -> Result<String, CompileError> {
        let operands: Vec<&GrammarASTNode> = child_nodes(node)
            .into_iter()
            .filter(|n| is_expr_rule(&n.rule_name))
            .collect();
        // Defensive: a single operand is normally handled by compile_expr's
        // passthrough, but if we ever land here with one, just compile it.
        if operands.len() < 2 {
            let only = operands
                .first()
                .ok_or_else(|| CompileError::Unsupported(format!("empty {}", node.rule_name)))?;
            return self.compile_expr(only, types, env, out);
        }

        let result = self.fresh_var();
        let end_lbl = self.fresh_label();

        // result = first operand
        let v0 = self.compile_expr(operands[0], types, env, out)?;
        self.emit_to(
            out,
            IIRInstr::new("mov", Some(result.clone()), vec![Operand::Var(v0)], "i64"),
        );

        for operand in &operands[1..] {
            if is_and {
                // If the accumulator is already false, short-circuit: it stays false.
                self.emit_to(
                    out,
                    IIRInstr::new(
                        "jmp_if_false",
                        None,
                        vec![Operand::Var(result.clone()), Operand::Var(end_lbl.clone())],
                        "void",
                    ),
                );
                let v = self.compile_expr(operand, types, env, out)?;
                self.emit_to(
                    out,
                    IIRInstr::new("mov", Some(result.clone()), vec![Operand::Var(v)], "i64"),
                );
            } else {
                // `||`: if the accumulator is already true, short-circuit and keep it.
                // With only `jmp_if_false` available: false → fall through to evaluate
                // the next operand; true → jump over the evaluation to `end`.
                let eval_lbl = self.fresh_label();
                self.emit_to(
                    out,
                    IIRInstr::new(
                        "jmp_if_false",
                        None,
                        vec![Operand::Var(result.clone()), Operand::Var(eval_lbl.clone())],
                        "void",
                    ),
                );
                self.emit_to(
                    out,
                    IIRInstr::new("jmp", None, vec![Operand::Var(end_lbl.clone())], "void"),
                );
                self.emit_to(
                    out,
                    IIRInstr::new("label", None, vec![Operand::Var(eval_lbl)], "void"),
                );
                let v = self.compile_expr(operand, types, env, out)?;
                self.emit_to(
                    out,
                    IIRInstr::new("mov", Some(result.clone()), vec![Operand::Var(v)], "i64"),
                );
            }
        }

        self.emit_to(
            out,
            IIRInstr::new("label", None, vec![Operand::Var(end_lbl)], "void"),
        );
        Ok(result)
    }

    /// Compile a left-associative binary chain like `a + b + c` by walking
    /// children pairwise.  The grammar uses rules like
    /// `add_expr = shift_expr { (PLUS|MINUS|...) shift_expr }`.
    fn compile_binary_chain(
        &mut self,
        node: &GrammarASTNode,
        types: &HashMap<usize, NibType>,
        env: &mut HashMap<String, String>,
        out: &mut Vec<IIRInstr>,
    ) -> Result<String, CompileError> {
        let kids = node.children.iter().collect::<Vec<_>>();
        if kids.is_empty() {
            return Err(CompileError::Unsupported(format!(
                "empty {}",
                node.rule_name
            )));
        }

        // First child is always an expression sub-node.  Subsequent come
        // in (operator-token, expression-node) pairs.
        let mut iter = kids.into_iter();
        let first_child = iter.next().unwrap();
        let mut acc = match first_child {
            ASTNodeOrToken::Node(n) => self.compile_expr(n, types, env, out)?,
            ASTNodeOrToken::Token(_) => {
                return Err(CompileError::Unsupported(format!(
                    "{} starts with a token",
                    node.rule_name
                )));
            }
        };

        loop {
            let op_tok = match iter.next() {
                Some(ASTNodeOrToken::Token(t)) => t,
                Some(_) => {
                    return Err(CompileError::Unsupported(format!(
                        "{} expected operator token",
                        node.rule_name
                    )))
                }
                None => break, // chain done
            };
            let rhs_node = match iter.next() {
                Some(ASTNodeOrToken::Node(n)) => n,
                _ => {
                    return Err(CompileError::Unsupported(format!(
                        "{} dangling operator",
                        node.rule_name
                    )))
                }
            };

            let rhs = self.compile_expr(rhs_node, types, env, out)?;

            // LANG-FULL N7 — saturating add (`+?`): `dest = min(acc + b, MAX)`,
            // where MAX is the type's maximum (u4 → 15, u8 → 255). Unlike `+%`/
            // `+` (which WRAP via the E2 mask), `+?` CLAMPS: `15u4 +? 1 = 15`,
            // `200u8 +? 100 = 255`. It needs the *wide* sum (an i64 add, NOT
            // masked) to see the true total, then a branch to clamp it at MAX.
            // (It is not a single CIR op, so it is lowered here, before
            // `cir_op_for`.)
            if op_tok.effective_type_name() == "SAT_ADD" || op_tok.value == "+?" {
                let max: i64 = match lookup_node_type(node, types) {
                    Some(NibType::U4) => 0xF,
                    Some(NibType::U8) => 0xFF,
                    // NIB00 N3: a `bcd` digit saturates at 9, not at a bit width.
                    Some(NibType::Bcd) => 9,
                    // Saturating needs a width; default to the u8 max when the
                    // context is unconstrained.
                    _ => 0xFF,
                };
                let sum = self.fresh_var();
                self.emit_to(
                    out,
                    IIRInstr::new(
                        "add",
                        Some(sum.clone()),
                        vec![Operand::Var(acc), Operand::Var(rhs)],
                        "i64",
                    ),
                ); // wide, unmasked
                let maxc = self.fresh_var();
                self.emit_to(
                    out,
                    IIRInstr::new("const", Some(maxc.clone()), vec![Operand::Int(max)], "i64"),
                );
                let over = self.fresh_var();
                self.emit_to(
                    out,
                    IIRInstr::new(
                        "cmp_gt",
                        Some(over.clone()),
                        vec![Operand::Var(sum.clone()), Operand::Var(maxc.clone())],
                        "i64",
                    ),
                );
                let dest = self.fresh_var();
                self.emit_to(
                    out,
                    IIRInstr::new("mov", Some(dest.clone()), vec![Operand::Var(sum)], "i64"),
                ); // dest = sum
                let skip = self.fresh_label();
                self.emit_to(
                    out,
                    IIRInstr::new(
                        "jmp_if_false",
                        None,
                        vec![Operand::Var(over), Operand::Var(skip.clone())],
                        "void",
                    ),
                ); // !over → skip
                self.emit_to(
                    out,
                    IIRInstr::new("mov", Some(dest.clone()), vec![Operand::Var(maxc)], "i64"),
                ); // dest = MAX (saturate)
                self.emit_to(
                    out,
                    IIRInstr::new("label", None, vec![Operand::Var(skip)], "void"),
                );
                acc = dest;
                continue;
            }

            // NIB00 N3 (#21473) — `bcd +` is a decimal wrap, so it is not a
            // plain `add` either: see `emit_decimal_add`.  The other operator
            // of this level on `bcd`, `+?`, was handled above; `-` and `+%`
            // are refused on `bcd` by the checker.
            if (op_tok.effective_type_name() == "PLUS" || op_tok.value == "+")
                && lookup_node_type(node, types) == Some(&NibType::Bcd)
            {
                acc = self.emit_decimal_add(acc, rhs, out);
                continue;
            }

            // Map operator token to a typed CIR mnemonic the IIR-to-*
            // backends (wasm/jvm/clr/beam) recognise.  Mirrors the
            // pattern oct-iir-compiler uses — emit `add` / `cmp_eq` etc.
            // directly instead of `call_builtin "+"` (the latter requires
            // a downstream `pre_lower_aot_builtins` pass that only runs
            // in the AOT chain, not in the IIR-to-* backends).
            let cir_op = cir_op_for(&op_tok.value, op_tok.effective_type_name())
                .ok_or_else(|| CompileError::Unsupported(format!("op {:?}", op_tok.value)))?;

            let dest = self.fresh_var();
            // LANG-FULL E2 — register width & wrap. An **arithmetic / bitwise**
            // op carries the narrow width (`u8`/`u4`) of its result so every
            // backend masks the value mod-2ⁿ (e.g. `200u8 + 100u8 = 44`). A
            // **comparison** (`cmp_*`) yields a 0/1 bool that is never masked,
            // and its operands ride i64 slots — so it stays `i64` (the operand
            // width; emitting `bool`/`u8` here would mis-type the LLVM `icmp`).
            // Falls back to `i64` when the result width is unknown (an
            // unconstrained expression) — preserving the legacy "collapse to
            // i64, no wrap" behaviour. Consts/lets/ret/calls remain `i64` (see
            // `nib_ty_str`); the narrow hint lives only on the arithmetic op.
            let hint = if cir_op.starts_with("cmp_") {
                "i64"
            } else {
                match lookup_node_type(node, types) {
                    Some(NibType::U8) => "u8",
                    Some(NibType::U4) => "u4",
                    _ => "i64",
                }
            };
            self.emit_to(
                out,
                IIRInstr::new(
                    cir_op,
                    Some(dest.clone()),
                    vec![Operand::Var(acc), Operand::Var(rhs)],
                    hint,
                ),
            );
            acc = dest;
        }

        Ok(acc)
    }

    /// NIB00 N3 — decimal add of two `bcd` digits: `(a + b) mod 10`.
    ///
    /// The Intel 4004 does this as `ADD` followed by `DAA` (decimal adjust
    /// accumulator), dropping the carry.  A Nib program stops at IIR, so the
    /// adjust is spelled out in ordinary core ops that every engine already
    /// runs; no engine needs to know what `bcd` is.
    ///
    /// Both inputs are digits, so the binary sum is 0..=18 and a single
    /// conditional subtraction of ten is enough:
    ///
    /// ```text
    ///   dest     = a + b              ; i64, 0..=18
    ///   bcd.ten  = 10
    ///   bcd.over = dest >= bcd.ten
    ///   jmp_if_false bcd.over, done   ; 0..=9 is already a digit
    ///   dest     = dest - bcd.ten     ; 10..=18 -> 0..=8 (carry dropped)
    /// done:
    /// ```
    ///
    /// | a + b | dest |
    /// |-------|------|
    /// | 4 + 3 |  7   |
    /// | 9 + 1 |  0   |
    /// | 7 + 5 |  2   |
    /// | 9 + 9 |  8   |
    ///
    /// The result is again a digit, so a chain `a + b + c` adjusts after every
    /// step and the invariant holds by induction.
    ///
    /// Why not `mod 10`?  The compiled JIT tier refuses `mod`, so a program
    /// using it would silently fall back to the interpreter there.  And why
    /// do the two scratch values have fixed names?  BEAM has only 255
    /// registers per function.  Neither value outlives its own adjust, so
    /// every adjust in a function shares [`BCD_TEN`] and [`BCD_OVER`]: `bcd`
    /// adds cost two names per function on top of what binary adds cost.
    /// (The two are deliberately not merged: a comparison that writes over
    /// its own operand is miscompiled by the BEAM backend, #23512.)
    fn emit_decimal_add(&mut self, a: String, b: String, out: &mut Vec<IIRInstr>) -> String {
        let dest = self.fresh_var();
        self.emit_to(
            out,
            IIRInstr::new(
                "add",
                Some(dest.clone()),
                vec![Operand::Var(a), Operand::Var(b)],
                "i64",
            ),
        );
        let ten = BCD_TEN.to_string();
        self.emit_to(
            out,
            IIRInstr::new("const", Some(ten.clone()), vec![Operand::Int(10)], "i64"),
        );
        let over = BCD_OVER.to_string();
        self.emit_to(
            out,
            IIRInstr::new(
                "cmp_ge",
                Some(over.clone()),
                vec![Operand::Var(dest.clone()), Operand::Var(ten.clone())],
                "i64",
            ),
        );
        let done = self.fresh_label();
        self.emit_to(
            out,
            IIRInstr::new(
                "jmp_if_false",
                None,
                vec![Operand::Var(over), Operand::Var(done.clone())],
                "void",
            ),
        );
        self.emit_to(
            out,
            IIRInstr::new(
                "sub",
                Some(dest.clone()),
                vec![Operand::Var(dest.clone()), Operand::Var(ten)],
                "i64",
            ),
        );
        self.emit_to(
            out,
            IIRInstr::new("label", None, vec![Operand::Var(done)], "void"),
        );
        dest
    }

    fn compile_unary(
        &mut self,
        node: &GrammarASTNode,
        types: &HashMap<usize, NibType>,
        env: &mut HashMap<String, String>,
        out: &mut Vec<IIRInstr>,
    ) -> Result<String, CompileError> {
        // unary_expr = (BANG|TILDE) unary_expr | primary | …
        //
        // The first child is the operator token when one is present (`~x` → the
        // children are `[TILDE, unary_expr]`); a bare operand has no leading token
        // (just `[primary]`). `child_nodes` filters tokens out, so it always returns
        // the operand sub-node.
        let inner = child_nodes(node)
            .into_iter()
            .find(|c| is_expr_rule(&c.rule_name))
            .ok_or_else(|| CompileError::Unsupported("empty unary_expr".into()))?;
        let val = self.compile_expr(inner, types, env, out)?;

        // The leading operator token, if any (`~`/TILDE or `!`/BANG).
        let op = node.children.iter().find_map(|c| match c {
            ASTNodeOrToken::Token(t) => Some(t),
            ASTNodeOrToken::Node(_) => None,
        });

        match op.map(|t| (t.value.as_str(), t.effective_type_name())) {
            // LANG-FULL N3 — bitwise NOT (`~`) → IIR `not` (flip every bit). The
            // result carries the narrow width (`u8`/`u4`) of the unary node so every
            // backend masks it mod-2ⁿ (the E2 value-mask): `~0u8 = 255` (`-1 & 0xFF`),
            // `~15u4 = 0`. Without the mask a `not` would yield the i64 all-ones
            // (`-1`), not the type's bitwise complement. `iir-to-llvm` 0.12.0 grew the
            // `not` op (synthesised as `xor x, -1` + mask) — the last backend that
            // lacked it — so this now runs on every backend. Falls back to `i64`
            // (legacy "collapse, no mask") only when the width is unconstrained.
            Some(("~", _)) | Some((_, "TILDE")) => {
                let hint = match lookup_node_type(node, types) {
                    Some(NibType::U8) => "u8",
                    Some(NibType::U4) => "u4",
                    _ => "i64",
                };
                let dest = self.fresh_var();
                self.emit_to(
                    out,
                    IIRInstr::new("not", Some(dest.clone()), vec![Operand::Var(val)], hint),
                );
                Ok(dest)
            }
            // LANG-FULL N9 — logical NOT (`!`) maps the same truthiness
            // contract that conditions consume to a 0/1 scalar result. This
            // branch form avoids relying on tagged equality between VM bools
            // and integer zero while staying inside the common IIR branch set.
            Some(("!", _)) | Some((_, "BANG")) => {
                let result = self.fresh_var();
                let end_lbl = self.fresh_label();

                let one = self.fresh_var();
                self.emit_to(
                    out,
                    IIRInstr::new("const", Some(one.clone()), vec![Operand::Int(1)], "i64"),
                );
                self.emit_to(
                    out,
                    IIRInstr::new("mov", Some(result.clone()), vec![Operand::Var(one)], "i64"),
                );
                self.emit_to(
                    out,
                    IIRInstr::new(
                        "jmp_if_false",
                        None,
                        vec![Operand::Var(val), Operand::Var(end_lbl.clone())],
                        "void",
                    ),
                );

                let zero = self.fresh_var();
                self.emit_to(
                    out,
                    IIRInstr::new("const", Some(zero.clone()), vec![Operand::Int(0)], "i64"),
                );
                self.emit_to(
                    out,
                    IIRInstr::new("mov", Some(result.clone()), vec![Operand::Var(zero)], "i64"),
                );
                self.emit_to(
                    out,
                    IIRInstr::new("label", None, vec![Operand::Var(end_lbl)], "void"),
                );
                Ok(result)
            }
            // A bare operand (no operator) passes through.
            _ => Ok(val),
        }
    }

    // ---- Helpers --------------------------------------------------------

    /// The IIR slot currently bound to source name `name` (see [`Self::slots`]).
    fn slot(&self, name: &str) -> String {
        self.slots
            .get(name)
            .cloned()
            .unwrap_or_else(|| name.to_string())
    }

    fn fresh_var(&mut self) -> String {
        let i = self.var_counter;
        self.var_counter += 1;
        format!("_n{i}")
    }

    fn fresh_label(&mut self) -> String {
        let i = self.label_counter;
        self.label_counter += 1;
        format!("_L{i}")
    }
}

/// Scratch slots of the decimal adjust (`Compiler::emit_decimal_add`): the
/// constant 10 and the "did the sum pass 9?" flag.  A Nib identifier cannot
/// contain `.`, so no user variable can share them.
const BCD_TEN: &str = "bcd.ten";
const BCD_OVER: &str = "bcd.over";

// ---------------------------------------------------------------------------
// AST traversal helpers
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct StaticInit {
    name: String,
    ty: String,
    value: i64,
}

/// Collect module-scoped `const NAME: type = const-expr;` declarations into a
/// `name → value` map.  Consts appear at the top level (`top_decl`), like `fn`.
///
/// LANG-FULL N10 folds deterministic integer/boolean expressions at compile
/// time, so a const reference in a function body compiles to a plain `const`
/// instruction and needs no runtime storage.
fn collect_consts(
    root: &GrammarASTNode,
    types: &HashMap<usize, NibType>,
) -> Result<HashMap<String, i64>, CompileError> {
    let mut consts = HashMap::new();
    for decl in child_nodes(root) {
        // A `const_decl` may be wrapped in a generic `top_decl` node.
        let cd = if decl.rule_name == "const_decl" {
            decl
        } else if decl.rule_name == "top_decl" {
            match child_nodes(decl)
                .into_iter()
                .find(|c| c.rule_name == "const_decl")
            {
                Some(c) => c,
                None => continue,
            }
        } else {
            continue;
        };

        let name = first_name(cd)
            .ok_or_else(|| CompileError::Unsupported("const_decl missing name".into()))?;
        let declared = child_nodes(cd)
            .into_iter()
            .find(|n| n.rule_name == "type")
            .and_then(nib_type_from_node);
        let value_expr = child_nodes(cd)
            .into_iter()
            .find(|n| is_expr_rule(&n.rule_name))
            .ok_or_else(|| CompileError::Unsupported(format!("const `{name}` missing value")))?;
        let value = const_expr_value(
            value_expr,
            &ConstCx {
                vals: &consts,
                types,
            },
            declared.as_ref(),
        )
        .map_err(|msg| CompileError::Unsupported(format!("const `{name}`: {msg}")))?;
        consts.insert(name, value);
    }
    Ok(consts)
}

/// Collect module-scoped `static NAME: type = const-expr;` declarations.
/// Initializers fold at compile time, then seed the shared E6 global storage
/// path at `main` entry.
fn collect_static_inits(
    root: &GrammarASTNode,
    consts: &HashMap<String, i64>,
    types: &HashMap<usize, NibType>,
) -> Result<Vec<StaticInit>, CompileError> {
    let mut statics = Vec::new();
    for decl in child_nodes(root) {
        // A `static_decl` may be wrapped in a generic `top_decl` node.
        let sd = if decl.rule_name == "static_decl" {
            decl
        } else if decl.rule_name == "top_decl" {
            match child_nodes(decl)
                .into_iter()
                .find(|c| c.rule_name == "static_decl")
            {
                Some(c) => c,
                None => continue,
            }
        } else {
            continue;
        };

        let name = first_name(sd)
            .ok_or_else(|| CompileError::Unsupported("static_decl missing name".into()))?;
        let ty = child_nodes(sd)
            .into_iter()
            .find(|n| n.rule_name == "type")
            .map(type_str_from_node)
            .unwrap_or_else(|| "i64".to_string());
        let declared = child_nodes(sd)
            .into_iter()
            .find(|n| n.rule_name == "type")
            .and_then(nib_type_from_node);
        let value_expr = child_nodes(sd)
            .into_iter()
            .find(|n| is_expr_rule(&n.rule_name))
            .ok_or_else(|| CompileError::Unsupported(format!("static `{name}` missing value")))?;
        let value = const_expr_value(
            value_expr,
            &ConstCx {
                vals: consts,
                types,
            },
            declared.as_ref(),
        )
        .map_err(|msg| CompileError::Unsupported(format!("static `{name}`: {msg}")))?;
        statics.push(StaticInit { name, ty, value });
    }
    Ok(statics)
}

/// What a constant fold needs besides the expression: the values of the
/// consts folded so far, and the types the checker recorded for every node.
///
/// Folding used to apply the *declared* type of the const or static to every
/// literal in its initialiser.  With `const K: bool = 3 == 12;` that squashed
/// `3` and `12` to `bool` (1 and 1) before comparing, so `K` was true.  NIB00
/// N1 types the two literals of a comparison as `u8` (the declared type only
/// applies to the comparison's *result*), so each node now folds at the type
/// the checker recorded for it, and the declared type is only the fallback.
struct ConstCx<'a> {
    vals: &'a HashMap<String, i64>,
    types: &'a HashMap<usize, NibType>,
}

fn const_expr_value(
    expr: &GrammarASTNode,
    consts: &ConstCx<'_>,
    declared: Option<&NibType>,
) -> Result<i64, String> {
    // The type the checker recorded for THIS node wins over the type the
    // position declares (see `ConstCx`): that is what makes the operands of
    // a comparison fold at their own type and only the result at `bool`.
    let declared = lookup_node_type(expr, consts.types).or(declared);
    if let Some(v) = parse_const_literal(expr) {
        return Ok(fold_width(v, declared));
    }

    match expr.rule_name.as_str() {
        "expr" => fold_single_const_child(expr, consts, declared),
        "or_expr" | "and_expr" | "eq_expr" | "cmp_expr" | "add_expr" | "shift_expr"
        | "mul_expr" | "bitwise_expr" => fold_const_chain(expr, consts, declared),
        "unary_expr" => fold_const_unary(expr, consts, declared),
        "primary" => fold_const_primary(expr, consts, declared),
        "call_expr" => Err("calls are not const-expressions".to_string()),
        other => {
            let kids = child_nodes(expr);
            if kids.len() == 1 {
                const_expr_value(kids[0], consts, declared)
            } else {
                Err(format!("unsupported const-expression node `{other}`"))
            }
        }
    }
}

fn fold_single_const_child(
    node: &GrammarASTNode,
    consts: &ConstCx<'_>,
    declared: Option<&NibType>,
) -> Result<i64, String> {
    child_nodes(node)
        .into_iter()
        .find(|child| is_expr_rule(&child.rule_name))
        .ok_or_else(|| format!("empty `{}`", node.rule_name))
        .and_then(|child| const_expr_value(child, consts, declared))
}

fn fold_const_chain(
    node: &GrammarASTNode,
    consts: &ConstCx<'_>,
    declared: Option<&NibType>,
) -> Result<i64, String> {
    let mut iter = node.children.iter();
    let first = match iter.next() {
        Some(ASTNodeOrToken::Node(child)) => const_expr_value(child, consts, declared)?,
        Some(ASTNodeOrToken::Token(_)) => {
            return Err(format!("`{}` starts with an operator", node.rule_name))
        }
        None => return Err(format!("empty `{}`", node.rule_name)),
    };
    let mut acc = first;

    while let Some(next) = iter.next() {
        let ASTNodeOrToken::Token(op) = next else {
            return Err(format!("`{}` expected an operator", node.rule_name));
        };
        let rhs = match iter.next() {
            Some(ASTNodeOrToken::Node(child)) => const_expr_value(child, consts, declared)?,
            _ => return Err(format!("`{}` has a dangling operator", node.rule_name)),
        };
        acc = fold_const_binary(acc, rhs, &op.value, op.effective_type_name(), declared)?;
    }

    Ok(fold_width(acc, declared))
}

fn fold_const_binary(
    lhs: i64,
    rhs: i64,
    op_value: &str,
    op_type: &str,
    declared: Option<&NibType>,
) -> Result<i64, String> {
    let value = match (op_value, op_type) {
        ("||", _) | (_, "LOR") => bool_int(truthy(lhs) || truthy(rhs)),
        ("&&", _) | (_, "LAND") => bool_int(truthy(lhs) && truthy(rhs)),
        // `+`, `-` and `*` are checked on the i64.  A checked Nib program can
        // not overflow here (E01 keeps every literal inside its type's range,
        // so the largest intermediate is a product of two u8 values, and the
        // narrow mask below is applied after the operation, not before), so
        // refusing an i64 overflow changes no program a checker accepts.  An
        // unchecked AST with huge literals gets a clean refusal instead of a
        // debug-build panic.
        ("+", _) | (_, "PLUS") => {
            let sum = lhs
                .checked_add(rhs)
                .ok_or_else(|| overflow_refusal("`+`"))?;
            fold_width(sum, declared)
        }
        // `+%` is the explicit wrapping add: wrapping is its meaning, so it
        // keeps `wrapping_add` and never refuses.
        ("+%", _) | (_, "WRAP_ADD") => fold_width(lhs.wrapping_add(rhs), declared),
        ("-", _) | (_, "MINUS") => {
            let difference = lhs
                .checked_sub(rhs)
                .ok_or_else(|| overflow_refusal("`-`"))?;
            fold_width(difference, declared)
        }
        ("*", _) | (_, "STAR") => {
            let product = lhs
                .checked_mul(rhs)
                .ok_or_else(|| overflow_refusal("`*`"))?;
            fold_width(product, declared)
        }
        ("/", _) | (_, "SLASH") => {
            // Dividing by zero has no value, so it is refused by name.  The
            // only other quotient that leaves the i64 range is `i64::MIN / -1`
            // (+2^63 does not fit), which `checked_div` reports as `None` and
            // which would otherwise panic in a debug build.
            if rhs == 0 {
                return Err("division by zero in const-expression".to_string());
            }
            let quotient = lhs
                .checked_div(rhs)
                .ok_or_else(|| overflow_refusal("`/` of `i64::MIN` by `-1`"))?;
            fold_width(quotient, declared)
        }
        ("%", _) | (_, "PERCENT") => {
            // The same two cases as `/`: a zero divisor has no remainder, and
            // `i64::MIN % -1` panics in a debug build even though its
            // mathematical value is 0.  `checked_rem` refuses it cleanly.
            if rhs == 0 {
                return Err("remainder by zero in const-expression".to_string());
            }
            let remainder = lhs
                .checked_rem(rhs)
                .ok_or_else(|| overflow_refusal("`%` of `i64::MIN` by `-1`"))?;
            fold_width(remainder, declared)
        }
        ("+?", _) | (_, "SAT_ADD") => {
            let max = match declared {
                Some(NibType::U4) => 0xF,
                Some(NibType::U8) => 0xFF,
                Some(NibType::Bcd) => 9,
                _ => 0xFF,
            };
            lhs.saturating_add(rhs).min(max)
        }
        ("&", _) | (_, "AMP") => fold_width(lhs & rhs, declared),
        ("|", _) | (_, "PIPE") => fold_width(lhs | rhs, declared),
        ("^", _) | (_, "CARET") => fold_width(lhs ^ rhs, declared),
        // A shift amount must be in `0..64`: Rust panics in a debug build
        // for a negative amount or one of 64 or more.  A negative amount has
        // no meaning, so it is refused.  An amount of 64 or more shifts every
        // bit out, so it folds to 0; that is the existing behaviour, and a
        // checked program can write `x << 64` (E01 only limits the literal),
        // so it must keep compiling to the same value.
        ("<<", _) | (_, "SHL") => {
            if rhs < 0 {
                return Err(negative_shift_refusal("<<"));
            }
            if rhs >= 64 {
                0
            } else {
                fold_width(lhs << rhs, declared)
            }
        }
        (">>", _) | (_, "SHR") => {
            if rhs < 0 {
                return Err(negative_shift_refusal(">>"));
            }
            if rhs >= 64 {
                0
            } else {
                fold_width(lhs >> rhs, declared)
            }
        }
        ("==", _) | (_, "EQ_EQ") => bool_int(lhs == rhs),
        ("!=", _) | (_, "NEQ") => bool_int(lhs != rhs),
        ("<", _) | (_, "LT") => bool_int(lhs < rhs),
        (">", _) | (_, "GT") => bool_int(lhs > rhs),
        ("<=", _) | (_, "LEQ") => bool_int(lhs <= rhs),
        (">=", _) | (_, "GEQ") => bool_int(lhs >= rhs),
        _ => {
            return Err(format!(
                "unsupported const-expression operator `{op_value}`"
            ))
        }
    };
    Ok(value)
}

/// The folder's refusal for an operation whose i64 result does not fit.
///
/// It is the same `Err(String)` every other refusal uses (for example
/// "division by zero in const-expression"), so the compiler reports it as a
/// clean error and never as a panic.
fn overflow_refusal(operation: &str) -> String {
    format!("integer overflow in const-expression: {operation}")
}

/// The folder's refusal for a shift by a negative amount.
fn negative_shift_refusal(operator: &str) -> String {
    format!("negative shift amount in const-expression `{operator}`")
}

fn fold_const_unary(
    node: &GrammarASTNode,
    consts: &ConstCx<'_>,
    declared: Option<&NibType>,
) -> Result<i64, String> {
    let inner = child_nodes(node)
        .into_iter()
        .find(|child| is_expr_rule(&child.rule_name))
        .ok_or_else(|| "empty unary const-expression".to_string())?;
    let value = const_expr_value(inner, consts, declared)?;
    let op = node.children.iter().find_map(|child| match child {
        ASTNodeOrToken::Token(token) => Some(token),
        ASTNodeOrToken::Node(_) => None,
    });

    match op.map(|token| (token.value.as_str(), token.effective_type_name())) {
        Some(("!", _)) | Some((_, "BANG")) => Ok(bool_int(!truthy(value))),
        Some(("~", _)) | Some((_, "TILDE")) => Ok(fold_width(!value, declared)),
        _ => Ok(value),
    }
}

fn fold_const_primary(
    node: &GrammarASTNode,
    consts: &ConstCx<'_>,
    declared: Option<&NibType>,
) -> Result<i64, String> {
    if let Some(v) = parse_const_literal(node) {
        return Ok(fold_width(v, declared));
    }
    if child_nodes(node)
        .into_iter()
        .any(|child| child.rule_name == "call_expr")
    {
        return Err("calls are not const-expressions".to_string());
    }
    if let Some(name) = direct_name(node) {
        return consts
            .vals
            .get(&name)
            .copied()
            .ok_or_else(|| format!("unknown const `{name}` in const-expression"));
    }
    fold_single_const_child(node, consts, declared)
}

/// The value of a `true` / `false` primary, or `None` for any other
/// primary.  Only a keyword token that is a *direct* child of `primary` counts,
/// so `(true)` (a parenthesised `expr` child) is reached through the
/// parenthesis path instead.
fn parse_bool_literal(node: &GrammarASTNode) -> Option<bool> {
    node.children.iter().find_map(|child| match child {
        ASTNodeOrToken::Token(token) if token.value == "true" => Some(true),
        ASTNodeOrToken::Token(token) if token.value == "false" => Some(false),
        _ => None,
    })
}

fn parse_const_literal(node: &GrammarASTNode) -> Option<i64> {
    for child in &node.children {
        if let ASTNodeOrToken::Token(token) = child {
            if token.value == "true" {
                return Some(1);
            }
            if token.value == "false" {
                return Some(0);
            }
        }
    }
    parse_literal(node)
}

fn fold_width(value: i64, declared: Option<&NibType>) -> i64 {
    match declared {
        Some(NibType::U4) => value & 0xF,
        Some(NibType::U8) => value & 0xFF,
        // NIB00 N3: a `const`/`static` initialiser such as `9 + 1` must fold to
        // the same digit the run-time decimal add produces.
        Some(NibType::Bcd) => value.rem_euclid(10),
        Some(NibType::Bool) => bool_int(truthy(value)),
        _ => value,
    }
}

fn truthy(value: i64) -> bool {
    value != 0
}

fn bool_int(value: bool) -> i64 {
    if value {
        1
    } else {
        0
    }
}

fn function_nodes(root: &GrammarASTNode) -> Vec<&GrammarASTNode> {
    child_nodes(root)
        .into_iter()
        .filter_map(|n| {
            if n.rule_name == "fn_decl" {
                Some(n)
            } else if n.rule_name == "top_decl" {
                child_nodes(n)
                    .into_iter()
                    .find(|c| c.rule_name == "fn_decl")
            } else {
                None
            }
        })
        .collect()
}

fn child_nodes(node: &GrammarASTNode) -> Vec<&GrammarASTNode> {
    node.children
        .iter()
        .filter_map(|c| match c {
            ASTNodeOrToken::Node(n) => Some(n),
            _ => None,
        })
        .collect()
}

fn expression_children(node: &GrammarASTNode) -> Vec<&GrammarASTNode> {
    child_nodes(node)
        .into_iter()
        .filter(|c| is_expr_rule(&c.rule_name))
        .collect()
}

fn is_expr_rule(name: &str) -> bool {
    matches!(
        name,
        "expr"
            | "or_expr"
            | "and_expr"
            | "eq_expr"
            | "cmp_expr"
            | "add_expr"
            | "shift_expr"
            | "mul_expr"
            | "bitwise_expr"
            | "unary_expr"
            | "primary"
            | "call_expr"
    )
}

fn is_terminal_expr(node: &GrammarASTNode) -> bool {
    node.rule_name == "primary" || node.rule_name == "call_expr"
}

fn first_name(node: &GrammarASTNode) -> Option<String> {
    for c in &node.children {
        if let ASTNodeOrToken::Token(t) = c {
            if t.effective_type_name() == "NAME" {
                return Some(t.value.clone());
            }
        }
    }
    None
}

fn direct_name(node: &GrammarASTNode) -> Option<String> {
    node.children.iter().find_map(|child| match child {
        ASTNodeOrToken::Token(token) if token.effective_type_name() == "NAME" => {
            Some(token.value.clone())
        }
        _ => None,
    })
}

fn extract_params(fn_decl: &GrammarASTNode) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for c in child_nodes(fn_decl) {
        if c.rule_name == "param_list" {
            for p in child_nodes(c) {
                if p.rule_name == "param" {
                    let nm = first_name(p).unwrap_or_else(|| "_arg".to_string());
                    let ty = first_type_name(p).unwrap_or_else(|| "any".to_string());
                    out.push((nm, ty));
                }
            }
        }
    }
    out
}

/// Find the return type after `ARROW` in `fn_decl`.
fn extract_return_type(fn_decl: &GrammarASTNode) -> String {
    if let Some(ty_node) = child_nodes(fn_decl)
        .into_iter()
        .find(|n| n.rule_name == "type")
    {
        return type_str_from_node(ty_node);
    }
    "void".to_string()
}

/// Extract the declared type from a `let_stmt` (after the COLON).
fn extract_let_type(stmt: &GrammarASTNode) -> Option<String> {
    child_nodes(stmt)
        .into_iter()
        .find(|n| n.rule_name == "type")
        .map(type_str_from_node)
}

fn type_str_from_node(node: &GrammarASTNode) -> String {
    // The type rule contains a single keyword token like "u4" / "u8".
    // We widen Nib's narrower integer types to the closest CIR type so
    // `aot-core::specialise`'s ALLOWED_TYPES accepts them — `u4` widens
    // to `u8`, `bcd` likewise.  CIR's own typed mnemonics (`add_u8`,
    // …) operate on full 64-bit registers internally; the narrower
    // semantic width is enforceable later via masking at the backend
    // (deferred to a follow-up).
    for c in &node.children {
        if let ASTNodeOrToken::Token(t) = c {
            return widen_nib_type(&t.value).to_string();
        }
    }
    "any".to_string()
}

fn nib_type_from_node(node: &GrammarASTNode) -> Option<NibType> {
    for c in &node.children {
        if let ASTNodeOrToken::Token(t) = c {
            return match t.value.as_str() {
                "u4" => Some(NibType::U4),
                "u8" => Some(NibType::U8),
                "bcd" => Some(NibType::Bcd),
                "bool" => Some(NibType::Bool),
                _ => None,
            };
        }
    }
    None
}

/// Map a raw Nib type name to the closest CIR-allowed type string.
fn widen_nib_type(t: &str) -> &str {
    // Nib's integer types all **materialise as `i64`** in the IIR — the same
    // machine-word convention the instruction bodies already use (`compile_binary_chain`
    // and the `ret` default both emit `"i64"`), and the model the native AOT backend
    // runs in. Before, the *function signature* (`extract_params` / `extract_return_type`)
    // and `let` types went through here as the narrow `"u8"` while the bodies were `i64`,
    // leaving the IIR type-inconsistent. A strict backend then rejected it: `iir-to-llvm`
    // faithfully emitted `define i8 @double(i8 %x)` but `add i64 %x, %x`
    // (`'%x' defined with type 'i8' but expected 'i64'`). Materialising integers to `i64`
    // here makes the whole function uniform (params/lets/arith/ret all `i64`), so the
    // backend — which correctly emits *consistent* narrow types when given them
    // (see `iir-to-llvm/tests/test_backend.rs`) — produces valid LLVM. The narrow
    // semantic width (u4/u8 wraparound) is a backend-masking concern, deferred.
    match t {
        "u4" | "u8" | "bcd" => "i64",
        other => other, // bool, void, and any already-`i64` pass through unchanged
    }
}

fn first_type_name(node: &GrammarASTNode) -> Option<String> {
    child_nodes(node)
        .into_iter()
        .find(|c| c.rule_name == "type")
        .map(type_str_from_node)
}

fn parse_literal(node: &GrammarASTNode) -> Option<i64> {
    for c in &node.children {
        if let ASTNodeOrToken::Token(t) = c {
            match t.effective_type_name() {
                "INT_LIT" => return t.value.parse().ok(),
                "HEX_LIT" => {
                    let s = t.value.trim_start_matches("0x").trim_start_matches("0X");
                    return i64::from_str_radix(s, 16).ok();
                }
                _ => {}
            }
        }
    }
    None
}

/// The four NIB00 N17 conversion built-ins (decision 14a).  The names are
/// case-sensitive and cannot be declared by a program (the type checker
/// refuses them as `nib.E11-duplicate-global` / `nib.E12-duplicate-local`),
/// so a call to one of them is always the built-in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NibBuiltin {
    /// `lo(u8) -> u4`: the low nibble.
    Lo,
    /// `hi(u8) -> u4`: the high nibble.
    Hi,
    /// `widen(u4) -> u8`: zero-extension.
    Widen,
    /// `digit(bcd) -> u4`: the bcd digit as a nibble.
    Digit,
}

fn nib_builtin(name: &str) -> Option<NibBuiltin> {
    match name {
        "lo" => Some(NibBuiltin::Lo),
        "hi" => Some(NibBuiltin::Hi),
        "widen" => Some(NibBuiltin::Widen),
        "digit" => Some(NibBuiltin::Digit),
        _ => None,
    }
}

fn lookup_node_type<'a>(
    node: &'a GrammarASTNode,
    types: &'a HashMap<usize, NibType>,
) -> Option<&'a NibType> {
    let id = node as *const GrammarASTNode as usize;
    types.get(&id)
}

fn nib_ty_str(t: &NibType) -> &'static str {
    // Nib's integer types materialise as `i64` in the IIR — the same machine-word
    // convention `widen_nib_type` (function signatures / `let`s) uses and the bodies
    // already use. This function types **const literals, `ret` values, and call
    // results**; before, those were emitted as the narrow `"u8"` while signatures
    // were `i64`, so a `const 21 : u8` passed to an `i64` parameter trapped on the
    // strict WASM backend (`type mismatch: expected i64, got I32(21)`) — LLVM had
    // tolerated it because its call site uses the param type. Materialising integers
    // to `i64` here keeps the whole module uniform (consts/lets/arith/ret/calls all
    // `i64`). Narrow semantic width is a backend-masking concern, deferred.
    match t {
        NibType::U4 | NibType::U8 | NibType::Bcd => "i64",
        NibType::Bool => "bool",
        NibType::Void => "void",
    }
}

/// Map a Nib operator token to a typed CIR mnemonic that every IIR
/// consumer in the workspace recognises (vm-core, aarch64-backend,
/// x86_64-backend, iir-to-wasm, iir-to-jvm-class-file,
/// iir-to-cil-bytecode, iir-to-beam).
///
/// Pre-NIB04-fix this returned the operator *symbol* (`"+"`, `"=="`)
/// inside a `call_builtin` instruction, on the assumption that the AOT
/// chain's `pre_lower_aot_builtins` pass would rewrite each one to a
/// typed CIR op before the native backends saw it.  That assumption
/// holds for `lang-aot`'s AOT path but breaks every IIR-to-* backend
/// (they validate against concrete CIR opcodes and reject
/// `call_builtin`).  Returning the typed op directly keeps the AOT
/// path working (the rewrite pass is a no-op when there's nothing to
/// rewrite) and unblocks the IIR-to-* backends.
///
/// Mirrors `oct-iir-compiler::compile_binary` exactly.
fn cir_op_for(text: &str, type_name: &str) -> Option<&'static str> {
    match (text, type_name) {
        // Arithmetic
        ("+", _) | (_, "PLUS") => Some("add"),
        // LANG-FULL N7 — wrapping add (`+%`). Lowers to the same `add` as `+`,
        // and carries the narrow `type_hint` so the E2 backend mask wraps it:
        // `15u4 +% 1` → `16 & 0xF = 0`, `200u8 +% 100` → `44`. (Under E2 a plain
        // `+` on a narrow type already wraps; `+%` makes that intent explicit.)
        // `+?` (SAT_ADD, saturating) is NOT a single op — it lowers to a wide
        // add + clamp in `compile_binary_chain` and never reaches here.
        ("+%", _) | (_, "WRAP_ADD") => Some("add"),
        ("-", _) | (_, "MINUS") => Some("sub"),
        ("*", _) | (_, "STAR") => Some("mul"),
        ("/", _) | (_, "SLASH") => Some("div"),
        ("%", _) | (_, "PERCENT") => Some("mod"),
        // Bitwise (LANG-FULL N3). The grammar's `bitwise_expr` level already
        // produces these; they lower to the shared IIR `and`/`or`/`xor` ops, which
        // every backend implements directly. (Unary `~` (TILDE) lowers to the IIR
        // `not` op in `compile_unary`, narrow-masked per the E2 width so `~0u8 = 255`
        // — see there; it never reaches this binary-operator map.)
        ("&", _) | (_, "AMP") => Some("and"),
        ("|", _) | (_, "PIPE") => Some("or"),
        ("^", _) | (_, "CARET") => Some("xor"),
        // Shifts preserve the integer type. The RV32 backend selects logical
        // versus arithmetic right shift from the CIR type's signedness.
        ("<<", _) | (_, "SHL") => Some("shl"),
        (">>", _) | (_, "SHR") => Some("shr"),
        // Comparisons
        ("==", _) | (_, "EQ_EQ") => Some("cmp_eq"),
        ("!=", _) | (_, "NEQ") => Some("cmp_ne"),
        ("<", _) | (_, "LT") => Some("cmp_lt"),
        (">", _) | (_, "GT") => Some("cmp_gt"),
        ("<=", _) | (_, "LEQ") => Some("cmp_le"),
        (">=", _) | (_, "GEQ") => Some("cmp_ge"),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use coding_adventures_nib_parser::parse_nib;

    /// Lower `src` WITHOUT refusing it first: type-check for the recorded
    /// types only and hand the tree to [`compile_typed`], ignoring the
    /// verdict.  NIB00 v1 refuses `while`, `*`, `/`, `%` (`nib.E25-not-in-v1`)
    /// and `print` (`nib.E10-unknown-function`), so [`compile_source`] never
    /// reaches the lowering of these forms; the tests below that pin that
    /// lowering call this instead, as the backstop for an AST that reaches
    /// `compile_typed` unchecked.  Each is paired with a test that the public
    /// entry point refuses the same program.
    fn compile_unchecked(src: &str) -> Result<IIRModule, CompileError> {
        compile_typed(nib_type_checker::check_source(src).typed_ast, "test")
    }

    /// The public entry point refuses `src` with the NIB00 id `id`.
    fn assert_refused(src: &str, id: &str) {
        match compile_source(src, "test") {
            Err(CompileError::Type(messages)) => assert!(
                messages.iter().any(|m| m.starts_with(&format!("nib.{id}"))),
                "expected nib.{id} for {src}; got {messages:?}"
            ),
            other => panic!("expected nib.{id} for {src}; got {other:?}"),
        }
    }

    #[test]
    fn v1_excluded_forms_are_refused_by_compile_source() {
        for src in [
            "fn main() -> u8 { return 6 * 7; }",
            "fn main() -> u8 { return 84 / 2; }",
            "fn main() -> u8 { return 86 % 7; }",
            "fn main() -> u8 { return 2 + 3 * 4; }",
            "const N: u8 = 6 * 7; fn main() -> u8 { return N; }",
            "fn main() -> u4 { let n: u4 = 0; while n < 10 { n = n + 1; } return n; }",
            "fn one() -> u4 { return 1; } fn main() -> u4 { let n: u4 = 0; while n < 3 { n = n + one(); } return n; }",
        ] {
            assert_refused(src, "E25-not-in-v1");
        }
        assert_refused(
            "fn main() -> u8 { print(42); return 0; }",
            "E10-unknown-function",
        );
        assert_refused(
            "fn main() -> u8 { print(); return 0; }",
            "E10-unknown-function",
        );
    }

    #[test]
    fn compiles_minimal_main() {
        let src = "fn main() -> u8 { return 42; }";
        let m = compile_source(src, "test").expect("ok");
        assert_eq!(m.entry_point.as_deref(), Some("main"));
        assert_eq!(m.functions.len(), 1);
        assert_eq!(m.functions[0].name, "main");
        // Body should produce a const + ret.
        let body = &m.functions[0].instructions;
        assert!(body.iter().any(|i| i.op == "const"));
        assert!(body.iter().any(|i| i.op == "ret"));
    }

    #[test]
    fn compiles_arithmetic() {
        let src = "fn main() -> u8 { return 30 + 12; }";
        let m = compile_source(src, "test").expect("ok");
        let body = &m.functions[0].instructions;
        // Expected after the typed-CIR fix:
        //   const _n0 = 30 (u8)
        //   const _n1 = 12 (u8)
        //   add   _n2 = _n0, _n1 (i64)   ← was `call_builtin "+"` pre-fix
        //   ret   _n2 (u8)
        let consts = body.iter().filter(|i| i.op == "const").count();
        assert!(consts >= 2, "got body: {body:?}");
        assert!(
            body.iter().any(|i| i.op == "add"),
            "expected typed `add` op (not `call_builtin \"+\"`); got body: {body:?}"
        );
        // Old behaviour leaked `call_builtin "+"` — verify we no longer do that.
        assert!(
            !body.iter().any(|i| i.op == "call_builtin"
                && i.srcs.first().and_then(|s| match s {
                    Operand::Var(n) => Some(n.as_str()),
                    _ => None,
                }) == Some("+")),
            "regression: `call_builtin \"+\"` leaked into IIR (would break IIR-to-* backends)"
        );
        assert!(body.iter().any(|i| i.op == "ret"));
    }

    #[test]
    fn compiles_multiplication() {
        // LANG-FULL N1: `*` lowers to the shared IIR `mul` op (not `call_builtin "*"`),
        // so it runs on every IIR-to-* backend.
        let src = "fn main() -> u8 { return 6 * 7; }";
        let m = compile_unchecked(src).expect("ok");
        let body = &m.functions[0].instructions;
        assert!(
            body.iter().any(|i| i.op == "mul"),
            "expected typed `mul` op; got body: {body:?}"
        );
        assert!(
            !body.iter().any(|i| i.op == "call_builtin"),
            "regression: `*` leaked a call_builtin; got body: {body:?}"
        );
    }

    #[test]
    fn compiles_division() {
        // LANG-FULL N1: `/` lowers to the shared IIR `div` op.
        let src = "fn main() -> u8 { return 84 / 2; }";
        let m = compile_unchecked(src).expect("ok");
        let body = &m.functions[0].instructions;
        assert!(
            body.iter().any(|i| i.op == "div"),
            "expected typed `div` op; got body: {body:?}"
        );
        assert!(
            !body.iter().any(|i| i.op == "call_builtin"),
            "regression: `/` leaked a call_builtin; got body: {body:?}"
        );
    }

    #[test]
    fn compiles_remainder() {
        let src = "fn main() -> u8 { return 86 % 7; }";
        let m = compile_unchecked(src).expect("ok");
        let body = &m.functions[0].instructions;
        assert!(
            body.iter().any(|i| i.op == "mod"),
            "expected typed `mod` op; got body: {body:?}"
        );
        assert!(
            !body.iter().any(|i| i.op == "call_builtin"),
            "regression: `%` leaked a call_builtin; got body: {body:?}"
        );
    }

    #[test]
    fn compiles_bitwise_and_or_xor() {
        // LANG-FULL N3: `&`/`|`/`^` lower to the shared IIR `and`/`or`/`xor` ops.
        for (src, op) in [
            ("fn main() -> u8 { return 12 & 10; }", "and"),
            ("fn main() -> u8 { return 12 | 3; }", "or"),
            ("fn main() -> u8 { return 6 ^ 5; }", "xor"),
        ] {
            let m = compile_source(src, "test").expect("ok");
            let body = &m.functions[0].instructions;
            assert!(
                body.iter().any(|i| i.op == op),
                "expected typed `{op}` op for {src:?}; got body: {body:?}"
            );
            assert!(
                !body.iter().any(|i| i.op == "call_builtin"),
                "regression: bitwise op leaked a call_builtin in {src:?}; got body: {body:?}"
            );
        }
    }

    #[test]
    fn compiles_bitwise_not_with_narrow_hint() {
        // LANG-FULL N3: unary `~` lowers to the shared IIR `not` op, carrying the
        // narrow result width so every backend masks it mod-2ⁿ (`~0u8 = 255`). The
        // hint MUST be the type's width, not `i64` — an unmasked `not 0` is the i64
        // all-ones (`-1`), not the u8/u4 complement.
        for (src, hint) in [
            ("fn main() -> u8 { return ~0; }", "u8"),
            ("fn main() -> u4 { return ~15; }", "u4"),
        ] {
            let m = compile_source(src, "test").expect("ok");
            let body = &m.functions[0].instructions;
            let not = body
                .iter()
                .find(|i| i.op == "not")
                .unwrap_or_else(|| panic!("expected a `not` op for {src:?}; got body: {body:?}"));
            assert_eq!(
                not.type_hint, hint,
                "`~` must carry the narrow width {hint:?} for {src:?}; got {:?}",
                not.type_hint
            );
            assert!(
                !body.iter().any(|i| i.op == "call_builtin"),
                "regression: `~` leaked a call_builtin in {src:?}; got body: {body:?}"
            );
        }
    }

    /// The narrow width of every arithmetic/shift op, by op name, in `main`
    /// (the IIR contract: the op's `type_hint` is the width every backend
    /// masks to, so a missing hint is a silent wrong result).
    fn arith_hints(src: &str, fn_name: &str) -> Vec<(String, String)> {
        let m = compile_source(src, "test").expect("ok");
        let f = m.functions.iter().find(|f| f.name == fn_name).expect("fn");
        f.instructions
            .iter()
            .filter(|i| matches!(i.op.as_str(), "add" | "sub" | "mul" | "shl" | "shr"))
            .map(|i| (i.op.clone(), i.type_hint.clone()))
            .collect()
    }

    #[test]
    fn narrow_arithmetic_and_shifts_carry_the_width_hint() {
        // #21512 shapes: every narrow op must carry its width so the compiled
        // JIT / wasm / jvm / ... masks it.
        for (src, op, hint) in [
            ("fn main() -> u8 { return 0 - 1; }", "sub", "u8"),
            (
                "fn main() -> u8 { let r: u8 = 3 - 5; return r; }",
                "sub",
                "u8",
            ),
            (
                "fn main() -> u8 { let r: u8 = 1 << 8; return r; }",
                "shl",
                "u8",
            ),
            (
                "fn main() -> u4 { let r: u4 = 3 - 5; return r; }",
                "sub",
                "u4",
            ),
            (
                "fn main() -> u4 { let r: u4 = 12 +% 9; return r; }",
                "add",
                "u4",
            ),
            (
                "const A: u8 = 200; const B: u8 = 100; fn main() -> u8 { return A +% B; }",
                "add",
                "u8",
            ),
        ] {
            assert_eq!(
                arith_hints(src, "main"),
                vec![(op.to_string(), hint.to_string())],
                "{src}"
            );
        }
    }

    #[test]
    fn arithmetic_on_call_results_carries_the_width_hint() {
        // #21502: `a() - b()` has two calls as operands.  A call used to have no
        // type at all, so the subtraction fell back to the unmasked `i64` hint
        // and went to -10 instead of 246 on every backend that trusts the hint.
        let src = "static s: u8 = 0; \
                   fn a() -> u8 { s = s + 1; return s; } \
                   fn b() -> u8 { s = s + 10; return s; } \
                   fn main() -> u8 { return a() - b(); }";
        assert_eq!(
            arith_hints(src, "main"),
            vec![("sub".to_string(), "u8".to_string())]
        );
        // One call operand and one literal / variable, on either side.
        for src in [
            "fn f() -> u8 { return 1; } fn main() -> u8 { return f() - 2; }",
            "fn f() -> u8 { return 1; } fn main() -> u8 { return 2 - f(); }",
            "fn f() -> u8 { return 1; } fn main() -> u8 { let x: u8 = 2; return x - f(); }",
        ] {
            assert_eq!(
                arith_hints(src, "main"),
                vec![("sub".to_string(), "u8".to_string())],
                "{src}"
            );
        }
        // The callee's *return* type decides the width, not an argument's:
        // `g(x)` takes a u4 and returns u8, so `g(x) - g(x)` is a u8 subtraction.
        let src = "fn g(n: u4) -> u8 { return 200; } \
                   fn main() -> u8 { let x: u4 = 3; return g(x) - g(x); }";
        assert_eq!(
            arith_hints(src, "main"),
            vec![("sub".to_string(), "u8".to_string())]
        );
        // Arithmetic inside an argument is typed from the parameter.
        let src = "fn g(n: u8) -> u8 { return n; } fn main() -> u8 { return g(3 - 5); }";
        assert_eq!(
            arith_hints(src, "main"),
            vec![("sub".to_string(), "u8".to_string())]
        );
    }

    #[test]
    fn sibling_typing_gives_every_narrow_op_its_width_hint() {
        // NIB00 N1: a literal takes its SIBLING's type first.  Each program
        // below is valid per the reference checker; the (op, hint) list is the
        // arithmetic the lowering must mask.
        let f = "fn f() -> u8 { return 1; } ";
        for (src, want) in [
            // The comparison is `bool`, but the addition under it is a u8 add.
            (format!("{f}fn main() -> u8 {{ if f() + 1 == 2 {{ return 1; }} return 0; }}"), vec![("add", "u8")]),
            (format!("{f}fn main() -> u8 {{ if 1 + f() == 2 {{ return 1; }} return 0; }}"), vec![("add", "u8")]),
            (format!("{f}fn main() -> u8 {{ if f() << 1 == 2 {{ return 1; }} return 0; }}"), vec![("shl", "u8")]),
            (format!("{f}fn main() -> u8 {{ let b: bool = f() + 200 == 201; if b {{ return 1; }} return 0; }}"), vec![("add", "u8")]),
            // A call on the RIGHT of a comparison (finding: only the first
            // operand used to be typed).
            (
                "fn f() -> u8 { return 200; } fn main() -> u8 { let x: u8 = 144; if x == f() + f() { return 1; } return 0; }".to_string(),
                vec![("add", "u8")],
            ),
            (
                "fn f() -> u4 { return 9; } fn main() -> u8 { let x: u4 = 2; if x == f() + f() { return 1; } return 0; }".to_string(),
                vec![("add", "u4")],
            ),
            (
                "fn f() -> u8 { return 250; } fn main() -> u8 { if 4 == f() + 10 { return 1; } return 0; }".to_string(),
                vec![("add", "u8")],
            ),
            // #21503: `15 + 1` beside a u4 variable is a u4 sum.
            (
                "fn main() -> u8 { let x: u4 = 0; if x == 15 + 1 { return 1; } return 0; }".to_string(),
                vec![("add", "u4")],
            ),
            // #21519: every step of a chain, not the first two operands.
            (
                "fn main() -> u8 { let a: u8 = 1; let b: u8 = 2; let c: u8 = 3; let d: u8 = 4; let r: u8 = a + b - c + d; return r; }".to_string(),
                vec![("add", "u8"), ("sub", "u8"), ("add", "u8")],
            ),
            (
                "fn main() -> u8 { let a: u8 = 5; let r: u8 = 1 - 2 + a; return r; }".to_string(),
                vec![("sub", "u8"), ("add", "u8")],
            ),
        ] {
            let want: Vec<(String, String)> = want
                .into_iter()
                .map(|(o, h)| (o.to_string(), h.to_string()))
                .collect();
            assert_eq!(arith_hints(&src, "main"), want, "{src}");
        }
    }

    #[test]
    fn saturating_add_of_a_call_result_clamps_at_the_type_maximum() {
        // `+?` reads the node's type for its MAX; an untyped call operand used
        // to leave it at the u8 default even for a u4.
        for (src, max) in [
            (
                "fn f() -> u4 { return 9; } fn main() -> u8 { let r: u4 = f() +? 10; return 0; }",
                15,
            ),
            (
                "fn f() -> u8 { return 250; } fn main() -> u8 { let r: u8 = f() +? 10; return 0; }",
                255,
            ),
        ] {
            let m = compile_source(src, "test").expect("ok");
            let main = m.functions.iter().find(|f| f.name == "main").unwrap();
            assert!(
                main.instructions
                    .iter()
                    .any(|i| i.op == "const" && i.srcs == vec![Operand::Int(max)]),
                "{src}: no clamp constant {max}"
            );
        }
    }

    #[test]
    fn void_calls_emit_destless_void_call() {
        // #24516: a call to a declared-void function used to name a result
        // (`call _n2 [f, ...]` with an `any` hint).  That is invalid IIR —
        // clang rejects the named `call void`, WASM underflows its stack and
        // the CLR throws `InvalidProgramException` at load — while the VM,
        // BEAM and JVM tolerate it, so only the clr/llvm/wasm columns failed.
        for src in [
            "fn bump() { } fn main() -> u8 { bump(); return 1; }",
            // A forward reference resolves too: the callee is declared after
            // the call site.
            "fn main() -> u8 { later(); return 1; } fn later() { }",
            // So does a call with arguments, and a void-to-void call.
            "fn bump(x: u4) { } fn outer() { bump(1); } fn main() -> u8 { outer(); return 1; }",
        ] {
            let m = compile_source(src, "test").expect("ok");
            let calls: Vec<_> = m
                .functions
                .iter()
                .flat_map(|f| f.instructions.iter())
                .filter(|i| i.op == "call")
                .collect();
            assert!(!calls.is_empty(), "{src}: no call emitted");
            for c in calls {
                assert_eq!(c.dest, None, "{src}: void call names a result: {c:?}");
                assert_eq!(c.type_hint, "void", "{src}: void call hint: {c:?}");
            }
        }
    }

    #[test]
    fn value_calls_still_carry_a_destination() {
        // The void-call fix must not flatten value calls: a call to a
        // function with a return type keeps its destination and hint, and a
        // `let` over it still resolves.
        let m = compile_source(
            "fn f() -> u4 { return 9; } fn main() -> u8 { let r: u4 = f(); return 1; }",
            "test",
        )
        .expect("ok");
        let main = m.functions.iter().find(|f| f.name == "main").unwrap();
        let call = main
            .instructions
            .iter()
            .find(|i| i.op == "call")
            .expect("a call");
        assert!(call.dest.is_some(), "value call lost its dest: {call:?}");
        assert_eq!(call.type_hint, "i64", "value call hint: {call:?}");
    }

    #[test]
    fn saturating_accumulator_through_a_void_call_clamps_at_nine() {
        // The exact #24516 shape: the `+?` sits in a void function that
        // mutates a static, and `main` calls it as a statement.  The clamp
        // constant is 9 (the `bcd` maximum, not a bit width), the calls are
        // dest-less `void` calls, and the static still round-trips through
        // `global_load` / `global_store`.
        // Same shape as `spec-example-ex5-saturating-accumulator.nib`.
        let src = "static accumulator: bcd = 0; \
             fn add_clamped(delta: bcd) { accumulator = accumulator +? delta; } \
             fn main() -> bcd { add_clamped(7); add_clamped(5); return accumulator; }";
        let m = compile_source(src, "test").expect("ok");
        let bump = m
            .functions
            .iter()
            .find(|f| f.name == "add_clamped")
            .expect("add_clamped");
        assert!(
            bump.instructions
                .iter()
                .any(|i| i.op == "const" && i.srcs == vec![Operand::Int(9)]),
            "no bcd clamp constant 9: {:?}",
            bump.instructions
        );
        assert!(
            bump.instructions.iter().any(|i| i.op == "global_load")
                && bump.instructions.iter().any(|i| i.op == "global_store"),
            "static must round-trip through globals: {:?}",
            bump.instructions
        );
        let main = m.functions.iter().find(|f| f.name == "main").unwrap();
        let calls: Vec<_> = main
            .instructions
            .iter()
            .filter(|i| i.op == "call")
            .collect();
        assert_eq!(calls.len(), 2, "two void calls: {calls:?}");
        for c in calls {
            assert_eq!(c.dest, None, "void call names a result: {c:?}");
            assert_eq!(c.type_hint, "void", "void call hint: {c:?}");
        }
    }

    #[test]
    fn double_bitwise_not_is_identity() {
        // `~~x` nests two unary_exprs → `not(not(x))`. Two `not` ops must be emitted
        // (the operator is no longer silently dropped).
        let m = compile_source("fn main() -> u8 { return ~~5; }", "test").expect("ok");
        let nots = m.functions[0]
            .instructions
            .iter()
            .filter(|i| i.op == "not")
            .count();
        assert_eq!(nots, 2, "expected two `not` ops for `~~5`; got {nots}");
    }

    #[test]
    fn logical_and_short_circuits() {
        // LANG-FULL N4: `a && b` must lower to a result slot + a `jmp_if_false` BEFORE the
        // right operand is evaluated, so `b` is only reached when `a` is true. The two
        // operands here are `1 == 2` and `3 == 4`, both `cmp_eq`; the second `cmp_eq` must
        // appear AFTER the `jmp_if_false` that guards it.
        let m = compile_source(
            "fn main() -> u8 { if 1 == 2 && 3 == 4 { return 1; } return 0; }",
            "test",
        )
        .expect("ok");
        let ops: Vec<&str> = m.functions[0]
            .instructions
            .iter()
            .map(|i| i.op.as_str())
            .collect();
        let first_guard = ops
            .iter()
            .position(|o| *o == "jmp_if_false")
            .expect("a jmp_if_false");
        let cmp_positions: Vec<usize> = ops
            .iter()
            .enumerate()
            .filter(|(_, o)| **o == "cmp_eq")
            .map(|(i, _)| i)
            .collect();
        assert_eq!(
            cmp_positions.len(),
            2,
            "both operands compiled; got {ops:?}"
        );
        // The second operand's compare is emitted after the short-circuit guard.
        assert!(
            cmp_positions[1] > first_guard,
            "right operand must be guarded by jmp_if_false (short-circuit); got {ops:?}"
        );
        assert!(
            !ops.contains(&"call_builtin"),
            "&& must not leak a call_builtin; got {ops:?}"
        );
    }

    #[test]
    fn logical_or_short_circuits() {
        // `a || b`: the right operand is guarded so it is skipped when `a` is true. The
        // lowering emits an extra `jmp` (the "left was true → keep result" arm) that the
        // `&&` form does not.
        let m = compile_source(
            "fn main() -> u8 { if 1 == 1 || 3 == 4 { return 1; } return 0; }",
            "test",
        )
        .expect("ok");
        let ops: Vec<&str> = m.functions[0]
            .instructions
            .iter()
            .map(|i| i.op.as_str())
            .collect();
        assert!(
            ops.contains(&"jmp_if_false"),
            "|| must emit a short-circuit guard; got {ops:?}"
        );
        assert!(
            ops.contains(&"jmp"),
            "|| must emit the short-circuit jump; got {ops:?}"
        );
        let cmp_count = ops.iter().filter(|o| **o == "cmp_eq").count();
        assert_eq!(cmp_count, 2, "both operands compiled; got {ops:?}");
        assert!(
            !ops.contains(&"call_builtin"),
            "|| must not leak a call_builtin; got {ops:?}"
        );
    }

    #[test]
    fn logical_not_lowers_to_truthiness_branch() {
        // LANG-FULL N9: the old behavior passed the inner expression through,
        // so `!(1 == 2)` behaved like `1 == 2`. The fixed lowering inverts via
        // the same truthiness branch contract used by conditions.
        let m = compile_source(
            "fn main() -> u8 { if !(1 == 2) { return 42; } return 0; }",
            "test",
        )
        .expect("ok");
        let ops: Vec<&str> = m.functions[0]
            .instructions
            .iter()
            .map(|instr| instr.op.as_str())
            .collect();
        assert!(
            ops.contains(&"jmp_if_false"),
            "`!` must branch on operand truthiness; got {ops:?}"
        );
        assert!(
            m.functions[0]
                .instructions
                .iter()
                .any(|instr| instr.op == "const"
                    && matches!(instr.srcs.first(), Some(Operand::Int(1)))),
            "`!` must materialise a true scalar; got {:?}",
            m.functions[0].instructions
        );
        assert!(
            m.functions[0]
                .instructions
                .iter()
                .any(|instr| instr.op == "const"
                    && matches!(instr.srcs.first(), Some(Operand::Int(0)))),
            "`!` must materialise a false scalar; got {:?}",
            m.functions[0].instructions
        );
    }

    #[test]
    fn const_reference_folds_to_its_literal() {
        // LANG-FULL N5: a module-scoped `const` reference compiles to a `const`
        // instruction with the const's value — no dangling variable reference.
        let m =
            compile_source("const N: u8 = 42; fn main() -> u8 { return N; }", "test").expect("ok");
        let main = m.functions.iter().find(|f| f.name == "main").expect("main");
        let folded = main
            .instructions
            .iter()
            .any(|i| i.op == "const" && matches!(i.srcs.first(), Some(Operand::Int(42))));
        assert!(
            folded,
            "const N must fold to `const 42`; got {:?}",
            main.instructions
        );
        // The const is not a function of its own (it's module-scoped, folded away).
        assert!(
            !m.functions.iter().any(|f| f.name == "N"),
            "a const must not become a function"
        );
    }

    #[test]
    fn multiple_consts_in_arithmetic() {
        // Two consts used in `A + B` both fold; the result still lowers to a real `add`.
        let m = compile_source(
            "const A: u8 = 30; const B: u8 = 12; fn main() -> u8 { return A + B; }",
            "test",
        )
        .expect("ok");
        let body = &m.functions[0].instructions;
        let const_vals: Vec<i64> = body
            .iter()
            .filter(|i| i.op == "const")
            .filter_map(|i| match i.srcs.first() {
                Some(Operand::Int(n)) => Some(*n),
                _ => None,
            })
            .collect();
        assert!(
            const_vals.contains(&30) && const_vals.contains(&12),
            "both consts must fold to their literals; got {const_vals:?}"
        );
        assert!(
            body.iter().any(|i| i.op == "add"),
            "A + B must still emit an add"
        );
    }

    #[test]
    fn local_shadows_module_const() {
        // A `let` of the same name as a module const wins — the body must read the
        // local slot, NOT fold to the const's literal. (Both literals are > 15 so
        // they infer `u8` and satisfy Nib's strict literal-width type checker.)
        let m = compile_source(
            "const N: u8 = 20; fn main() -> u8 { let N: u8 = 30; return N; }",
            "test",
        )
        .expect("ok");
        let body = &m.functions[0].instructions;
        // The local's value 30 is materialised and bound via `mov N`...
        assert!(
            body.iter()
                .any(|i| i.op == "const" && matches!(i.srcs.first(), Some(Operand::Int(30)))),
            "the local's value 30 must be materialised; got {body:?}"
        );
        assert!(
            body.iter()
                .any(|i| i.op == "mov" && i.dest.as_deref() == Some("N")),
            "the local `N` must be bound via mov; got {body:?}"
        );
        // ...and the const's value 20 is NEVER folded in (the local shadows it).
        assert!(
            !body
                .iter()
                .any(|i| i.op == "const" && matches!(i.srcs.first(), Some(Operand::Int(20)))),
            "the const value 20 must NOT appear — the local shadows it; got {body:?}"
        );
    }

    #[test]
    fn const_expression_folds_to_its_value() {
        // LANG-FULL N10: const initializers may be deterministic expressions.
        // The expression folds at compile time, so using N later emits a literal
        // 42 and no runtime `mul`.
        let m =
            compile_unchecked("const N: u8 = 6 * 7; fn main() -> u8 { return N; }").expect("ok");
        let body = &m.functions[0].instructions;
        assert!(
            body.iter()
                .any(|i| i.op == "const" && matches!(i.srcs.first(), Some(Operand::Int(42)))),
            "const N must fold to 42; got {body:?}"
        );
        assert!(
            !body.iter().any(|i| i.op == "mul"),
            "const initializer work must not run in main; got {body:?}"
        );
    }

    #[test]
    fn const_expression_can_reference_previous_const() {
        let m = compile_source(
            "const A: u8 = 40; const B: u8 = A + 2; fn main() -> u8 { return B; }",
            "test",
        )
        .expect("ok");
        let body = &m.functions[0].instructions;
        assert!(
            body.iter()
                .any(|i| i.op == "const" && matches!(i.srcs.first(), Some(Operand::Int(42)))),
            "const B must fold through A; got {body:?}"
        );
    }

    #[test]
    fn const_expression_rejects_calls() {
        let err = compile_source(
            "const N: u8 = f(); fn f() -> u8 { return 1; } fn main() -> u8 { return N; }",
            "test",
        )
        .unwrap_err();
        let msg = format!("{err:?}");
        // NIB00 N9: the type checker refuses any call in an initialiser as
        // `nib.E24-nonconst-init` before lowering is reached; the folder's own
        // "calls are not const-expressions" stays as a backstop for ASTs that
        // reach `compile_typed` unchecked.
        assert!(
            msg.contains("nib.E24-nonconst-init"),
            "expected a clear const call error; got {msg}"
        );
    }

    /// The folder's own refusal is a backstop for ASTs that reach
    /// `compile_typed` without the checker (an embedder that skips it, or a
    /// checker bug).  The checker now refuses first, so this test drives the
    /// folder directly with an unchecked AST and an empty type table to keep
    /// the backstop's message pinned.
    #[test]
    fn const_folder_still_refuses_calls_on_an_unchecked_ast() {
        let root = parse_nib(
            "const N: u8 = f(); fn f() -> u8 { return 1; } fn main() -> u8 { return N; }",
        )
        .expect("parses");
        let typed = TypedAst {
            root,
            types: HashMap::new(),
        };
        let msg = format!("{:?}", compile_typed(typed, "test").unwrap_err());
        assert!(
            msg.contains("calls are not const-expressions"),
            "expected the folder's backstop refusal; got {msg}"
        );
    }

    // Const-folder guards on an unchecked AST.
    //
    // Each source case is built the same way as
    // `const_folder_still_refuses_calls_on_an_unchecked_ast`: parse, then hand
    // `compile_typed` an empty type table so no checker has run.  Nib source
    // has no negative literal (the folder has no unary minus) and cannot spell
    // `i64::MIN` or an i64 overflow, so the cases that need those operands call
    // `fold_const_binary` directly with the operands the folder would see.

    /// Compile `const K: u8 = <expr>;` with an empty type table, no checker.
    /// Returns `Ok(())` if it compiled, or the refusal's text.
    fn compile_const_unchecked(expr: &str) -> Result<(), String> {
        let root = parse_nib(&format!(
            "const K: u8 = {expr}; fn main() -> u8 {{ return K; }}"
        ))
        .expect("parses");
        let typed = TypedAst {
            root,
            types: HashMap::new(),
        };
        compile_typed(typed, "test")
            .map(|_| ())
            .map_err(|e| format!("{e:?}"))
    }

    #[test]
    fn const_folder_refuses_division_by_zero_on_an_unchecked_ast() {
        // A zero divisor has no quotient, so the folder refuses it cleanly.
        let msg = compile_const_unchecked("7 / 0").unwrap_err();
        assert!(msg.contains("division by zero"), "got {msg}");
    }

    #[test]
    fn const_folder_refuses_remainder_by_zero_on_an_unchecked_ast() {
        let msg = compile_const_unchecked("7 % 0").unwrap_err();
        assert!(msg.contains("remainder by zero"), "got {msg}");
    }

    #[test]
    fn const_folder_folds_a_shift_of_64_or_more_to_zero_on_an_unchecked_ast() {
        // A shift of 64 or more shifts every bit out and folds to 0 (the value
        // checked Nib gets for `x << 64`).  It must compile, not panic.
        compile_const_unchecked("1 << 64").expect("1 << 64 compiles");
        compile_const_unchecked("1 << 200").expect("1 << 200 compiles");
        compile_const_unchecked("1 >> 200").expect("1 >> 200 compiles");
        assert_eq!(fold_const_binary(1, 64, "<<", "SHL", None), Ok(0));
        assert_eq!(fold_const_binary(1, 200, "<<", "SHL", None), Ok(0));
        assert_eq!(fold_const_binary(1, 200, ">>", "SHR", None), Ok(0));
    }

    #[test]
    fn const_folder_refuses_a_negative_shift_amount() {
        // Rust panics on a negative shift amount in a debug build.  Each is
        // refused by name for both shift operators.
        for (op_value, op_type) in [("<<", "SHL"), (">>", "SHR")] {
            for rhs in [-1, -64, i64::MIN] {
                let msg = fold_const_binary(1, rhs, op_value, op_type, None).unwrap_err();
                assert!(
                    msg.contains("negative shift amount"),
                    "`{op_value}` by {rhs}: got {msg}"
                );
            }
        }
    }

    #[test]
    fn const_folder_refuses_i64_min_divided_or_reduced_by_minus_one() {
        // `i64::MIN / -1` leaves the i64 range and panics in a debug build; the
        // remainder panics too, though its mathematical value is 0.
        let msg = fold_const_binary(i64::MIN, -1, "/", "SLASH", None).unwrap_err();
        assert!(msg.contains("integer overflow"), "got {msg}");
        let msg = fold_const_binary(i64::MIN, -1, "%", "PERCENT", None).unwrap_err();
        assert!(msg.contains("integer overflow"), "got {msg}");
        // The neighbouring quotients and remainders are ordinary and still fold.
        assert_eq!(
            fold_const_binary(i64::MIN, 1, "/", "SLASH", None),
            Ok(i64::MIN)
        );
        assert_eq!(
            fold_const_binary(i64::MIN, -2, "/", "SLASH", None),
            Ok(1 << 62)
        );
        assert_eq!(fold_const_binary(i64::MIN, 2, "%", "PERCENT", None), Ok(0));
    }

    #[test]
    fn const_folder_refuses_i64_add_sub_mul_overflow() {
        // Each i64 result falls outside the i64 range, so each is refused.
        // Called directly: a `const` literal is masked to its declared width
        // before the operation, so no source program reaches these values.
        for (lhs, rhs, op_value, op_type) in [
            (i64::MAX, 1, "+", "PLUS"),
            (i64::MIN, 1, "-", "MINUS"),
            (i64::MAX, 2, "*", "STAR"),
            (i64::MIN, -1, "*", "STAR"),
        ] {
            let msg = fold_const_binary(lhs, rhs, op_value, op_type, None).unwrap_err();
            assert!(
                msg.contains("integer overflow"),
                "{lhs} {op_value} {rhs}: got {msg}"
            );
        }
        // Operands a checked program produces fold exactly as before, and the
        // narrow mask still applies after the operation.
        assert_eq!(
            fold_const_binary(200, 100, "+", "PLUS", Some(&NibType::U8)),
            Ok(44)
        );
        assert_eq!(
            fold_const_binary(3, 5, "-", "MINUS", Some(&NibType::U4)),
            Ok(14)
        );
        assert_eq!(
            fold_const_binary(15, 15, "*", "STAR", Some(&NibType::U8)),
            Ok(225)
        );
    }

    #[test]
    fn explicit_wrapping_add_still_wraps_instead_of_refusing() {
        // `+%` is the explicit wrapping add, so overflow is its defined result.
        assert_eq!(
            fold_const_binary(i64::MAX, 1, "+%", "WRAP_ADD", None),
            Ok(i64::MIN)
        );
    }

    #[test]
    fn static_read_lowers_to_global_load() {
        // LANG-FULL N8: a module-scoped `static` lives in shared global storage,
        // so reading it must not return a bare register name.
        let m = compile_source(
            "static counter: u8 = 40; fn main() -> u8 { return counter; }",
            "test",
        )
        .expect("ok");
        let main = m.functions.iter().find(|f| f.name == "main").expect("main");
        assert!(
            main.instructions.iter().any(|i| i.op == "global_load"),
            "reading a static must emit global_load; got {:?}",
            main.instructions
        );
    }

    #[test]
    fn static_write_lowers_to_global_store() {
        let m = compile_source(
            "static counter: u8 = 40; \
             fn bump(step: u8) -> u8 { counter = counter + step; return counter; } \
             fn main() -> u8 { return bump(1); }",
            "test",
        )
        .expect("ok");
        let bump = m.functions.iter().find(|f| f.name == "bump").expect("bump");
        assert!(
            bump.instructions.iter().any(|i| i.op == "global_load"),
            "counter + step must load the static; got {:?}",
            bump.instructions
        );
        assert!(
            bump.instructions.iter().any(|i| i.op == "global_store"),
            "assigning counter must store the static; got {:?}",
            bump.instructions
        );
    }

    #[test]
    fn main_initialises_statics_before_user_code() {
        let m = compile_source(
            "static counter: u8 = 40; fn main() -> u8 { return counter; }",
            "test",
        )
        .expect("ok");
        let main = m.functions.iter().find(|f| f.name == "main").expect("main");
        let ops: Vec<&str> = main.instructions.iter().map(|i| i.op.as_str()).collect();
        assert_eq!(
            ops.first().copied(),
            Some("const"),
            "main must first materialise the static initializer; got {ops:?}"
        );
        let store_idx = ops.iter().position(|op| *op == "global_store");
        let load_idx = ops.iter().position(|op| *op == "global_load");
        assert!(
            store_idx.is_some() && load_idx.is_some(),
            "main must seed and read the static; got {ops:?}"
        );
        assert!(
            store_idx < load_idx,
            "the initializer store must precede the first static load; got {ops:?}"
        );
    }

    #[test]
    fn local_shadows_module_static() {
        let m = compile_source(
            "static counter: u8 = 40; \
             fn main() -> u8 { let counter: u8 = 30; return counter; }",
            "test",
        )
        .expect("ok");
        let main = m.functions.iter().find(|f| f.name == "main").expect("main");
        let load_count = main
            .instructions
            .iter()
            .filter(|i| i.op == "global_load")
            .count();
        assert_eq!(
            load_count, 0,
            "a local with the same name must shadow the static; got {:?}",
            main.instructions
        );
        assert!(
            main.instructions
                .iter()
                .any(|i| i.op == "mov" && i.dest.as_deref() == Some("counter")),
            "the local counter must still be bound with mov; got {:?}",
            main.instructions
        );
    }

    #[test]
    fn static_expression_initializer_folds_to_global_seed() {
        let m = compile_source(
            "const BASE: u8 = 40 + 1; \
             static counter: u8 = BASE + 1; \
             fn main() -> u8 { return counter; }",
            "test",
        )
        .expect("ok");
        let main = m.functions.iter().find(|f| f.name == "main").expect("main");
        assert!(
            main.instructions
                .iter()
                .any(|i| i.op == "const" && matches!(i.srcs.first(), Some(Operand::Int(42)))),
            "static initializer must fold to 42; got {:?}",
            main.instructions
        );
        assert!(
            main.instructions.iter().any(|i| i.op == "global_store"),
            "folded static initializer must still seed the global; got {:?}",
            main.instructions
        );
    }

    #[test]
    fn multiplication_binds_tighter_than_addition() {
        // `2 + 3 * 4` must parse as `2 + (3 * 4)`: the `add` consumes the result of the
        // `mul`, so the mul is emitted before the add reads it. The VM-checked value
        // (14, not 20) lives in lang-aot's lang_matrix battery; here we assert structure.
        let src = "fn main() -> u8 { return 2 + 3 * 4; }";
        let m = compile_unchecked(src).expect("ok");
        let body = &m.functions[0].instructions;
        let mul_idx = body.iter().position(|i| i.op == "mul").expect("a mul op");
        let add_idx = body.iter().position(|i| i.op == "add").expect("an add op");
        assert!(
            mul_idx < add_idx,
            "mul must be emitted before add (mul binds tighter); got body: {body:?}"
        );
    }

    #[test]
    fn compiles_let_then_return() {
        // Nib's type checker is strict — `7` is u4 by default, so the
        // declared type must match.
        let src = "fn main() -> u4 { let x: u4 = 7; return x; }";
        let m = compile_source(src, "test").expect("ok");
        let body = &m.functions[0].instructions;
        assert!(body.iter().any(|i| i.op == "ret"));
    }

    #[test]
    fn compiles_if_else() {
        let src = "fn main() -> u8 { if 1 == 1 { return 100; } else { return 200; } }";
        let m = compile_source(src, "test").expect("ok");
        let body = &m.functions[0].instructions;
        assert!(body.iter().any(|i| i.op == "jmp_if_false"));
        assert!(body.iter().any(|i| i.op == "label"));
    }

    #[test]
    fn rejects_parse_error() {
        let err = compile_source("fn main(", "test").unwrap_err();
        assert!(matches!(err, CompileError::Parse(_)));
    }

    // ── NIB04 — print + cross-function calls ──────────────────────────────────

    /// `print(x)` lowers to `call_builtin "print_i64", x` (LANG75).
    #[test]
    fn compiles_print_call() {
        let src = "fn main() -> u8 { print(42); return 0; }";
        let m = compile_unchecked(src).expect("ok");
        let body = &m.functions[0].instructions;
        let print_call = body.iter().find(|i| {
            i.op == "call_builtin"
                && i.srcs.first().and_then(|s| match s {
                    Operand::Var(n) => Some(n.as_str()),
                    _ => None,
                }) == Some("print_i64")
        });
        assert!(
            print_call.is_some(),
            "expected `call_builtin print_i64` in {body:?}"
        );
        let pc = print_call.unwrap();
        assert_eq!(pc.dest, None, "print_i64 returns void; dest must be None");
        // Two srcs: the helper name + the value.
        assert_eq!(pc.srcs.len(), 2);
    }

    /// `double(21)` from main lowers to a `call` IIR with srcs[0] =
    /// callee name and srcs[1..] = arguments.
    #[test]
    fn compiles_cross_function_call() {
        let src = "fn double(x: u8) -> u8 { return x + x; } \
                   fn main() -> u8 { return double(21); }";
        let m = compile_source(src, "test").expect("ok");
        let main_fn = m
            .functions
            .iter()
            .find(|f| f.name == "main")
            .expect("main fn");
        let body = &main_fn.instructions;
        let call_instr = body.iter().find(|i| i.op == "call");
        assert!(call_instr.is_some(), "expected `call` in {body:?}");
        let call = call_instr.unwrap();
        // srcs[0] = "double", srcs[1] = the constant slot holding 21.
        assert!(call.dest.is_some(), "call must have a dest");
        assert!(
            matches!(call.srcs.first(), Some(Operand::Var(n)) if n == "double"),
            "call srcs[0] must be Var(\"double\"); got {:?}",
            call.srcs
        );
        assert_eq!(call.srcs.len(), 2, "call should have callee + 1 arg");
    }

    /// Zero-argument call: `f()` → `call f -> dest`.
    #[test]
    fn compiles_zero_arg_call() {
        let src = "fn forty_two() -> u8 { return 42; } \
                   fn main() -> u8 { return forty_two(); }";
        let m = compile_source(src, "test").expect("ok");
        let main_fn = m
            .functions
            .iter()
            .find(|f| f.name == "main")
            .expect("main fn");
        let call = main_fn
            .instructions
            .iter()
            .find(|i| i.op == "call")
            .expect("expected `call`");
        assert_eq!(
            call.srcs.len(),
            1,
            "zero-arg call has only the callee in srcs"
        );
        assert!(matches!(call.srcs.first(), Some(Operand::Var(n)) if n == "forty_two"));
    }

    /// `print()` with zero or two arguments is rejected — V1 print
    /// expects exactly one i64 arg.
    #[test]
    fn rejects_print_with_wrong_arity() {
        // V1 print() takes exactly one arg.
        let err = compile_unchecked("fn main() -> u8 { print(); return 0; }").unwrap_err();
        match err {
            CompileError::Unsupported(_) => {}
            other => panic!("expected Unsupported for print() with 0 args, got {other:?}"),
        }
    }

    // ── NIB04 step 3 — while loops ─────────────────────────────────────────────

    /// `while n < 10 { n = n + 1; }` lowers to the canonical
    /// label / jmp_if_false / body / jmp / label loop shape.
    ///
    /// Uses `u4` because integer literals (`0`, `10`, `1`) default to
    /// the smaller width in Nib's type-checker; widening would require
    /// explicit cast syntax which V1 Nib doesn't have.
    #[test]
    fn compiles_while_loop() {
        let src = "fn main() -> u4 { \
                     let n: u4 = 0; \
                     while n < 10 { n = n + 1; } \
                     return n; \
                   }";
        let m = compile_unchecked(src).expect("ok");
        let body = &m.functions[0].instructions;
        let ops: Vec<&str> = body.iter().map(|i| i.op.as_str()).collect();
        // Must have a label, a cmp via call_builtin "<", a jmp_if_false, an
        // unconditional jmp back, and a closing label.
        assert!(
            ops.contains(&"jmp_if_false"),
            "while loop must emit jmp_if_false; got {ops:?}"
        );
        assert!(
            ops.contains(&"jmp"),
            "while loop must emit a back-edge jmp; got {ops:?}"
        );
        let label_count = ops.iter().filter(|o| **o == "label").count();
        assert!(
            label_count >= 2,
            "while loop must emit at least 2 labels (top + end); got {label_count} in {ops:?}"
        );
    }

    /// `while` body that performs cross-function calls + arithmetic — verifies
    /// the loop integrates with the broader IIR pipeline.
    #[test]
    fn compiles_while_with_nested_call() {
        let src = "fn one() -> u4 { return 1; } \
                   fn main() -> u4 { \
                     let n: u4 = 0; \
                     while n < 3 { n = n + one(); } \
                     return n; \
                   }";
        let m = compile_unchecked(src).expect("ok");
        let main_fn = m
            .functions
            .iter()
            .find(|f| f.name == "main")
            .expect("main fn");
        // The body should include both a `call` (to `one`) and a `jmp_if_false`.
        let ops: Vec<&str> = main_fn.instructions.iter().map(|i| i.op.as_str()).collect();
        assert!(
            ops.contains(&"call"),
            "missing `call` to `one`; got {ops:?}"
        );
        assert!(
            ops.contains(&"jmp_if_false"),
            "missing jmp_if_false; got {ops:?}"
        );
    }

    #[test]
    fn compiles_for_loop() {
        // LANG-FULL N2: `for i in lo .. hi` desugars to the canonical counter loop.
        let src = "fn main() -> u4 { \
                     let s: u4 = 0; \
                     for i: u4 in 1 .. 6 { s = s + i; } \
                     return s; \
                   }";
        let m = compile_source(src, "test").expect("for_stmt must compile (was Unsupported)");
        let ops: Vec<&str> = m.functions[0]
            .instructions
            .iter()
            .map(|i| i.op.as_str())
            .collect();
        // The loop: init mov, top label, cmp_lt guard, jmp_if_false exit, body,
        // increment (const 1 + add), back-edge jmp, exit label.
        assert!(
            ops.contains(&"cmp_lt"),
            "for loop must emit cmp_lt guard; got {ops:?}"
        );
        assert!(
            ops.contains(&"jmp_if_false"),
            "for loop must emit jmp_if_false; got {ops:?}"
        );
        assert!(
            ops.contains(&"jmp"),
            "for loop must emit a back-edge jmp; got {ops:?}"
        );
        assert!(
            ops.contains(&"add"),
            "for loop must emit the +1 increment; got {ops:?}"
        );
        assert!(
            ops.iter().filter(|o| **o == "label").count() >= 2,
            "for loop must emit top + end labels; got {ops:?}"
        );
        assert!(
            !ops.contains(&"call_builtin"),
            "for loop must not leak a call_builtin; got {ops:?}"
        );
    }

    // ---- Regression: parenthesised sub-expressions and for-loop scoping ----

    /// Every variable name an instruction reads (its `Operand::Var` sources).
    fn var_reads(i: &IIRInstr) -> Vec<String> {
        i.srcs
            .iter()
            .filter_map(|o| match o {
                Operand::Var(v) => Some(v.clone()),
                _ => None,
            })
            .collect()
    }

    /// #21479: `true` / `false` lower to a `bool`-typed `const` holding `Operand::Bool` instead
    /// of failing with `primary: primary`.
    #[test]
    fn bool_literals_lower_to_bool_consts() {
        for (src, want) in [
            ("fn main() -> u8 { if true { return 1; } return 0; }", true),
            (
                "fn main() -> u8 { let b: bool = false; if b { return 1; } return 0; }",
                false,
            ),
        ] {
            let m = compile_source(src, "test").unwrap_or_else(|e| panic!("{src}: {e}"));
            assert!(
                m.functions[0].instructions.iter().any(|i| i.op == "const"
                    && i.type_hint == "bool"
                    && i.srcs == vec![Operand::Bool(want)]),
                "{src}: expected a bool const {want}"
            );
        }
    }

    #[test]
    fn parenthesised_sum_of_variables_uses_both_operands() {
        // Before the fix `(a + b)` compiled to the bare name `a` and the IIR was
        // just `ret a`: the `lookup_name` helper dug the first NAME token out of
        // the `( expr )` node instead of compiling the inner expression.
        let m = compile_source(
            "fn main() -> u8 { let a: u8 = 1; let b: u8 = 2; return (a + b); }",
            "test",
        )
        .unwrap();
        let ins = &m.functions[0].instructions;
        let add = ins
            .iter()
            .find(|i| i.op == "add")
            .expect("`(a + b)` must emit an `add`");
        let reads = var_reads(add);
        assert!(reads.contains(&"a".to_string()), "add reads {reads:?}");
        assert!(reads.contains(&"b".to_string()), "add reads {reads:?}");
        let ret = ins.iter().find(|i| i.op == "ret").unwrap();
        assert_eq!(var_reads(ret), vec![add.dest.clone().unwrap()]);
    }

    #[test]
    fn parenthesised_operands_in_every_operator_position_use_both_variables() {
        // (source, op that must appear, variables the whole program must read
        // through that op).
        let cases = [
            ("(a + b) & c", "and", "u8"),
            ("a + (b & c)", "and", "u8"),
            // A comparison is a `bool`: returning one from a `-> u8` function is
            // `nib.E05-return-type`, so these functions return `bool`.
            ("a == (b + 4)", "cmp_eq", "bool"),
            ("~(a & b)", "and", "u8"),
            ("!(a == b)", "cmp_eq", "bool"),
        ];
        for (expr, op, ret) in cases {
            let src = format!(
                "fn main() -> {ret} {{ let a: u8 = 6; let b: u8 = 3; let c: u8 = 2; return {expr}; }}"
            );
            let m = compile_source(&src, "test").unwrap_or_else(|e| panic!("{expr}: {e:?}"));
            let ins = &m.functions[0].instructions;
            let node = ins
                .iter()
                .find(|i| i.op == op)
                .unwrap_or_else(|| panic!("{expr}: no `{op}` in {ins:?}"));
            // The inner op must read at least one source (not be elided), and the
            // `ret` must not be a bare variable reference.
            assert!(!var_reads(node).is_empty(), "{expr}: {node:?}");
            let ret = ins.iter().find(|i| i.op == "ret").unwrap();
            let rv = &var_reads(ret)[0];
            assert!(
                !["a", "b", "c"].contains(&rv.as_str()),
                "{expr}: `ret {rv}` returns a bare variable (parens dropped)"
            );
        }
    }

    #[test]
    fn const_folder_handles_parenthesised_const_references() {
        // The const-expression folder never had the `lookup_name` bug: it asks
        // for a *direct* NAME child and otherwise recurses into the inner
        // expression.  Pin that so `(A + B)` keeps folding to the sum.
        let m = compile_source(
            "const A: u8 = 3; const B: u8 = (A + 4); fn main() -> u8 { return (B + A); }",
            "test",
        )
        .unwrap();
        let ins = &m.functions[0].instructions;
        assert!(
            ins.iter()
                .any(|i| i.op == "const" && i.srcs == vec![Operand::Int(7)]),
            "B must fold to 7; got {ins:?}"
        );
    }

    #[test]
    fn for_loop_variable_gets_its_own_slot() {
        // The loop variable must not share an IIR slot with an outer `i`.
        let m = compile_source(
            "fn main() -> u8 { let i: u8 = 99; for i: u8 in 0 .. 3 { } return i; }",
            "test",
        )
        .unwrap();
        let ins = &m.functions[0].instructions;
        let ret = ins.iter().find(|i| i.op == "ret").unwrap();
        assert_eq!(var_reads(ret), vec!["i".to_string()], "outer i restored");
        let cmp = ins.iter().find(|i| i.op == "cmp_lt").unwrap();
        assert_ne!(
            var_reads(cmp)[0],
            "i",
            "loop guard must test the loop's own slot, not the outer `i`"
        );
        // No write to the outer `i` after its `let`.
        let writes = ins
            .iter()
            .filter(|i| i.dest.as_deref() == Some("i"))
            .count();
        assert_eq!(writes, 1, "only the `let i` may write slot `i`");
    }

    #[test]
    fn nested_for_loops_with_the_same_name_use_distinct_slots() {
        let m = compile_source(
            "fn main() -> u8 { let c: u8 = 0; \
             for i: u8 in 0 .. 3 { for i: u8 in 0 .. 4 { c = c + 1; } } return c; }",
            "test",
        )
        .unwrap();
        let guards: Vec<String> = m.functions[0]
            .instructions
            .iter()
            .filter(|i| i.op == "cmp_lt")
            .map(|i| var_reads(i)[0].clone())
            .collect();
        assert_eq!(guards.len(), 2);
        assert_ne!(guards[0], guards[1], "inner and outer loop share a slot");
    }

    #[test]
    fn compiles_shift_operators_to_typed_iir() {
        let m = compile_source("fn main() -> u8 { return (1 << 5) >> 1; }", "test")
            .expect("shift expression must compile");
        let shifts: Vec<_> = m.functions[0]
            .instructions
            .iter()
            .filter(|instr| matches!(instr.op.as_str(), "shl" | "shr"))
            .collect();
        assert_eq!(shifts.len(), 2, "expected both shifts; got {shifts:?}");
        assert!(shifts.iter().any(|instr| instr.op == "shl"));
        assert!(shifts.iter().any(|instr| instr.op == "shr"));
        assert!(
            shifts.iter().all(|instr| instr.type_hint == "u8"),
            "parenthesized u8 shifts must stay narrow; got {shifts:?}"
        );
    }

    #[test]
    fn nested_for_loops_get_distinct_labels() {
        // Two nested for-loops must not collide on label names, else the inner
        // back-edge would jump to the outer loop.
        let src = "fn main() -> u4 { let s: u4 = 0; \
                   for i: u4 in 0 .. 3 { for j: u4 in 0 .. 2 { s = s + 1; } } return s; }";
        let m = compile_source(src, "test").expect("ok");
        let labels: Vec<String> = m.functions[0]
            .instructions
            .iter()
            .filter(|i| i.op == "label")
            .filter_map(|i| match i.srcs.first() {
                Some(Operand::Var(n)) => Some(n.clone()),
                _ => None,
            })
            .collect();
        let unique: std::collections::HashSet<&String> = labels.iter().collect();
        assert_eq!(
            labels.len(),
            unique.len(),
            "duplicate loop labels: {labels:?}"
        );
        // Two loops × (top + end) = 4 labels.
        assert!(
            labels.len() >= 4,
            "expected >= 4 loop labels for nested fors; got {labels:?}"
        );
    }

    // ── Source-map invariants (NIB05 — debugger prerequisite) ──────────

    /// Every function's `source_map` must have exactly one entry per
    /// instruction.  Without this lockstep invariant the debugger's
    /// sidecar cannot map a paused IIR PC back to a source line.
    #[test]
    fn source_map_lockstep_with_instructions() {
        // Note on the literals chosen here: Nib's type-checker infers
        // the narrowest fitting unsigned integer for an int literal
        // (so `12` infers as `u4`), and a `let y: u8 = 12;` fails the
        // exact-match constraint.  We use `30` and `40` so both
        // statements stay valid `u8` programs.
        let m = compile_source(
            "fn main() -> u8 { let x: u8 = 30; let y: u8 = 40; return x + y; }",
            "test",
        )
        .expect("ok");
        for f in &m.functions {
            assert_eq!(
                f.source_map.len(),
                f.instructions.len(),
                "fn {} source_map ({}) must be lockstep with instructions ({})",
                f.name,
                f.source_map.len(),
                f.instructions.len(),
            );
        }
    }

    /// The compiler should thread real source positions through the
    /// emitted IIR, not just `SYNTHETIC` (line=0, col=0).  Without
    /// real positions, line-based breakpoints cannot resolve.
    ///
    /// We construct a multi-line Nib program and assert that at least
    /// one instruction is tagged with each non-fn-decl source line.
    /// NIB00 N3 (#21473): a `bcd` `+` is adjusted with core IIR ops, and no
    /// other width pays for it.
    #[test]
    fn bcd_add_is_decimal_adjusted_in_iir() {
        let ops = |ty: &str| -> Vec<String> {
            let src = format!("fn f(a: {ty}, b: {ty}) -> {ty} {{ return a + b; }} fn main() {{ }}");
            let m = compile_source(&src, "test").expect("ok");
            let f = m.functions.iter().find(|f| f.name == "f").expect("f");
            f.instructions.iter().map(|i| i.op.clone()).collect()
        };
        assert_eq!(
            ops("bcd"),
            ["add", "const", "cmp_ge", "jmp_if_false", "sub", "label", "ret"]
        );
        assert_eq!(ops("u8"), ["add", "ret"]);
    }

    /// A constant-folded `bcd` initialiser is a digit too.
    #[test]
    fn bcd_constant_folding_is_decimal() {
        for (expr, want) in [("9 + 1", 0), ("9 + 9", 8), ("7 +? 5", 9), ("9 + 9 + 9", 7)] {
            let src = format!("const K: bcd = {expr}; fn main() -> bcd {{ return K; }}");
            let m = compile_source(&src, "test").expect("ok");
            let main = m.functions.iter().find(|f| f.name == "main").expect("main");
            assert!(
                main.instructions
                    .iter()
                    .any(|i| i.op == "const" && i.srcs == vec![Operand::Int(want)]),
                "{expr} should fold to {want}"
            );
        }
    }

    #[test]
    fn source_map_carries_real_line_numbers() {
        let src = "fn main() -> u8 {\n\
                   let x: u8 = 30;\n\
                   let y: u8 = 40;\n\
                   return x + y;\n\
                   }\n";
        let m = compile_source(src, "test").expect("ok");
        let main = m.functions.iter().find(|f| f.name == "main").unwrap();
        let lines_seen: std::collections::BTreeSet<u32> = main
            .source_map
            .iter()
            .filter(|l| **l != SourceLoc::SYNTHETIC)
            .map(|l| l.line)
            .collect();
        // We expect at least lines 2, 3, and 4 to be tagged (the two
        // let statements and the return statement).  The synthesised
        // trailing ret_void — if any — may carry line 1 (the fn
        // declaration) or be SYNTHETIC, either is acceptable.
        assert!(
            lines_seen.contains(&2),
            "expected line 2 (first let stmt) to appear in source_map; got: {lines_seen:?}"
        );
        assert!(
            lines_seen.contains(&3),
            "expected line 3 (second let stmt) to appear in source_map; got: {lines_seen:?}"
        );
        assert!(
            lines_seen.contains(&4),
            "expected line 4 (return stmt) to appear in source_map; got: {lines_seen:?}"
        );
    }
}
