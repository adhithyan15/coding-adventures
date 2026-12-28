//! # Lowering the rich I/O forms onto the core prelude
//!
//! LANG83 Amendment A3 / LANG108 §17.3 (CL01 to CL07).
//!
//! A front end may write any of these:
//!
//! | rich form                    | becomes                                 |
//! |------------------------------|-----------------------------------------|
//! | `call_builtin "putchar" v`   | `call __prelude_putchar v`              |
//! | `call_builtin "write_i64" v` | `call __prelude_write_i64 v`            |
//! | `call_builtin "print_i64" v` | `call __prelude_print_i64 v`            |
//! | `print_str s` (op or builtin)| `call __prelude_print_str s`            |
//! | `call_builtin "getchar"`     | `call __prelude_next_byte`              |
//! | `call_builtin "input_more"`  | `call __prelude_input_more`             |
//! | `call_builtin "input_i64"`   | `call __prelude_input_i64`              |
//! | `call_builtin "input_str"`   | `call __prelude_input_str`              |
//!
//! and [`lower_core_io`] rewrites it, then adds to the module exactly the
//! prelude functions that are reached. The definitions are in
//! [`interpreter_ir::core_prelude`]. The pass never looks at the module's
//! language or at a target (CL03).
//!
//! `print` and `print_string` are *not* rich rows of A3 and are left alone.
//!
//! ## One input position
//!
//! `input_more` holds a peeked byte in prelude state. A front end's own
//! `host_read_byte` would skip over it, so in a module that uses `input_more`
//! every `host_read_byte` is also sent through `__prelude_next_byte`:
//!
//! ```text
//! c = host_read_byte 0        c   = call __prelude_next_byte
//!                      ──▶    ok  = cmp_ge c, 0
//!                             jmp_if_false ok, eof
//!                             jmp done
//!                             eof: c = const 0
//!                             done:
//! ```

use std::collections::BTreeSet;
use std::fmt;

use interpreter_ir::core_prelude as prelude;
use interpreter_ir::host_ops::{self, HOST_READ_BYTE};
use interpreter_ir::{IIRFunction, IIRInstr, IIRModule, Operand};

/// Why a module cannot be lowered. The module is left unchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreIoError {
    /// The module already defines, imports, exports, calls, loads or stores a
    /// name in the `__prelude_` namespace.
    ReservedName { name: String },
    /// An already-lowered module `call`s a shipped prelude function that it
    /// does not hold, so there is no code behind the name.
    MissingPrelude { function: String, name: String },
    /// A rich form has the wrong number of operands.
    Arity { function: String, form: &'static str, expected: usize, found: usize },
    /// An output form has a `dest`.
    UnexpectedDest { function: String, form: &'static str },
    /// A `host_read_byte` that must be rerouted is itself malformed.
    BadHostRead { function: String },
}

impl fmt::Display for CoreIoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CoreIoError::ReservedName { name } => {
                write!(f, "the name {name:?} is reserved for the core prelude")
            }
            CoreIoError::MissingPrelude { function, name } => {
                write!(f, "in {function:?}: the core prelude function {name:?} is not in the module")
            }
            CoreIoError::Arity { function, form, expected, found } => {
                write!(f, "in {function:?}: {form} takes {expected} operand(s), found {found}")
            }
            CoreIoError::UnexpectedDest { function, form } => {
                write!(f, "in {function:?}: {form} produces no value")
            }
            CoreIoError::BadHostRead { function } => {
                write!(f, "in {function:?}: malformed host_read_byte")
            }
        }
    }
}

impl std::error::Error for CoreIoError {}

/// One row of the table above.
struct Form {
    name: &'static str,
    target: &'static str,
    args: usize,
    /// The result type, or `None` for an output form.
    result: Option<&'static str>,
}

const FORMS: &[Form] = &[
    Form { name: "putchar", target: prelude::PUTCHAR, args: 1, result: None },
    Form { name: "write_i64", target: prelude::WRITE_I64, args: 1, result: None },
    Form { name: "print_i64", target: prelude::PRINT_I64, args: 1, result: None },
    Form { name: "print_str", target: prelude::PRINT_STR, args: 1, result: None },
    Form { name: "getchar", target: prelude::NEXT_BYTE, args: 0, result: Some("i64") },
    Form { name: "input_more", target: prelude::INPUT_MORE, args: 0, result: Some("i64") },
    Form { name: "input_i64", target: prelude::INPUT_I64, args: 0, result: Some("i64") },
    Form { name: "input_str", target: prelude::INPUT_STR, args: 0, result: Some("str") },
];

/// The rich form `instr` spells, with its argument operands.
fn rich_form(instr: &IIRInstr) -> Option<(&'static Form, &[Operand])> {
    let (name, args) = match (instr.op.as_str(), instr.srcs.split_first()) {
        ("call_builtin", Some((Operand::Var(name), rest))) => (name.as_str(), rest),
        // `print_str` is also an op.
        ("print_str", _) => ("print_str", instr.srcs.as_slice()),
        _ => return None,
    };
    FORMS.iter().find(|form| form.name == name).map(|form| (form, args))
}

/// Refuse a module that already uses the reserved namespace.
///
/// `lowered` says the module is this pass's own output (see [`is_lowered`]).
/// Such a module holds the shipped `__prelude_*` functions, and its own code
/// `call`s them; that, and nothing else, is then allowed. The callee must be
/// in the module: the pass links every function it calls (CL04), so a `call`
/// of an absent one is not this pass's output. Its imports,
/// exports and every other use of a reserved name are still refused:
///
/// | use of a `__prelude_` name by the module's own code | fresh | lowered |
/// |-----------------------------------------------------|-------|---------|
/// | defines a function                                  | no    | shipped only |
/// | `call` of a shipped prelude function, present       | no    | yes     |
/// | `call` of a shipped prelude function, absent        | no    | no      |
/// | `call` of another reserved name, `call_builtin`     | no    | no      |
/// | `global_load` / `global_store`                      | no    | no      |
/// | import or export                                    | no    | no      |
fn check_reserved(module: &IIRModule, lowered: bool) -> Result<(), CoreIoError> {
    let reserved = |name: &str| -> Result<(), CoreIoError> {
        if name.starts_with(prelude::PRELUDE_PREFIX) {
            Err(CoreIoError::ReservedName { name: name.into() })
        } else {
            Ok(())
        }
    };
    for import in &module.imports {
        reserved(&import.function_name)?;
        reserved(import.local_alias.as_deref().unwrap_or_default())?;
    }
    for export in &module.exports {
        reserved(&export.function_name)?;
        reserved(export.alias.as_deref().unwrap_or_default())?;
    }
    // Built once: every `call` asks it, and a module's calls and functions are
    // both unbounded input.
    let held: BTreeSet<&str> = module.functions.iter().map(|f| f.name.as_str()).collect();
    for func in &module.functions {
        // The shipped bodies use prelude globals and call each other.
        // `is_lowered` has already compared them byte for byte, so only the
        // presence of their callees is left to check.
        if lowered && func.name.starts_with(prelude::PRELUDE_PREFIX) {
            for instr in &func.instructions {
                require_present(&held, func, instr)?;
            }
            continue;
        }
        reserved(&func.name)?;
        for instr in &func.instructions {
            if lowered {
                require_present(&held, func, instr)?;
            }
            let named = match (instr.op.as_str(), instr.srcs.first()) {
                ("call", Some(Operand::Var(n))) if lowered && is_shipped(n) => None,
                ("call" | "call_builtin", Some(Operand::Var(n))) => Some(n),
                ("global_load" | "global_store", Some(Operand::Str(n) | Operand::Var(n))) => Some(n),
                _ => None,
            };
            if let Some(name) = named {
                reserved(name)?;
            }
        }
    }
    Ok(())
}

/// Is `name` one of the shipped prelude functions? Asked per `call`, so it
/// compares names instead of building the function.
fn is_shipped(name: &str) -> bool {
    prelude::ALL.contains(&name)
}

/// If `instr` is a `call` of a shipped prelude function, the module must hold
/// that function. `held` is the set of the module's function names.
fn require_present(
    held: &BTreeSet<&str>,
    caller: &IIRFunction,
    instr: &IIRInstr,
) -> Result<(), CoreIoError> {
    match (instr.op.as_str(), instr.srcs.first()) {
        ("call", Some(Operand::Var(name)))
            if is_shipped(name) && !held.contains(name.as_str()) =>
        {
            Err(CoreIoError::MissingPrelude { function: caller.name.clone(), name: name.clone() })
        }
        _ => Ok(()),
    }
}

/// Has this pass already run on `module`? Yes when no rich form is left, at
/// least one prelude function is present, and every function in the reserved
/// namespace is exactly the shipped one (LANG108 DE08). A look-alike with a
/// different body is not "lowered": it falls through to the reserved-name
/// refusal.
fn is_lowered(module: &IIRModule) -> bool {
    let mut preludes = module
        .functions
        .iter()
        .filter(|f| f.name.starts_with(prelude::PRELUDE_PREFIX))
        .peekable();
    preludes.peek().is_some()
        && preludes.all(|f| prelude::function(&f.name).is_some_and(|shipped| same_code(f, &shipped)))
        && module.functions.iter().flat_map(|f| &f.instructions).all(|i| rich_form(i).is_none())
}

/// Do two functions have the same signature and the same instructions? (Run
/// time annotations, such as observed types, are not part of the code.)
fn same_code(a: &IIRFunction, b: &IIRFunction) -> bool {
    a.params == b.params
        && a.return_type == b.return_type
        && a.instructions.len() == b.instructions.len()
        && a.instructions.iter().zip(&b.instructions).all(|(x, y)| {
            x.op == y.op && x.dest == y.dest && x.srcs == y.srcs && x.type_hint == y.type_hint
        })
}

/// Rewrite every rich I/O form in `module` into a call of its core prelude
/// function, and link the reached functions in.
///
/// On error the module is not modified. A module with no rich form is returned
/// as it was, and running the pass twice is the same as running it once.
///
/// ```
/// use iir_builtin_lowering::lower_core_io;
/// use interpreter_ir::{IIRFunction, IIRInstr, IIRModule, Operand};
///
/// let body = vec![
///     IIRInstr::new("call_builtin", None,
///                   vec![Operand::Var("print_i64".into()), Operand::Int(-7)], "void"),
///     IIRInstr::new("ret_void", None, vec![], "void"),
/// ];
/// let mut module = IIRModule::new("demo", "doc");
/// module.add_or_replace(IIRFunction::new("main", vec![], "void", body));
/// lower_core_io(&mut module).unwrap();
/// let names: Vec<&str> = module.function_names();
/// assert_eq!(names, ["main", "__prelude_print_i64", "__prelude_write_i64"]);
/// ```
pub fn lower_core_io(module: &mut IIRModule) -> Result<(), CoreIoError> {
    // Running the pass at a second boundary must change nothing, so a module
    // that is already lowered is returned before the reserved-name check (its
    // `__prelude_*` names are the pass's own). The module's own code is still
    // checked, so one shipped function pasted into a hand-built module does
    // not open the namespace to it.
    if is_lowered(module) {
        return check_reserved(module, true);
    }
    check_reserved(module, false)?;

    let peeks = module
        .functions
        .iter()
        .flat_map(|f| &f.instructions)
        .any(|i| matches!(rich_form(i), Some((form, _)) if form.name == "input_more"));

    let mut reached: BTreeSet<&'static str> = BTreeSet::new();
    let mut lowered = Vec::with_capacity(module.functions.len());
    for func in &module.functions {
        lowered.push(lower_function(func, peeks, &mut reached)?);
    }

    // Close over the prelude's own calls (CL04). `order` keeps the result
    // deterministic: names sorted, callees added as they are found.
    let mut pending: Vec<&'static str> = reached.iter().copied().collect();
    while let Some(name) = pending.pop() {
        for &callee in prelude::callees(name) {
            if reached.insert(callee) {
                pending.push(callee);
            }
        }
    }

    module.functions = lowered;
    for name in reached {
        // Every name in `reached` comes from `FORMS` or `callees`.
        if let Some(function) = prelude::function(name) {
            module.functions.push(function);
        }
    }
    Ok(())
}

/// Fresh register and label names that cannot collide with the function's own.
struct Fresh {
    used: BTreeSet<String>,
    next: u32,
}

impl Fresh {
    fn new(func: &IIRFunction) -> Self {
        let mut used: BTreeSet<String> = func.params.iter().map(|(n, _)| n.clone()).collect();
        for instr in &func.instructions {
            used.extend(instr.dest.clone());
            used.extend(instr.srcs.iter().filter_map(|s| s.as_var()).map(str::to_string));
        }
        Fresh { used, next: 0 }
    }

    fn name(&mut self) -> String {
        loop {
            let candidate = format!("core_io_{}", self.next);
            self.next += 1;
            if self.used.insert(candidate.clone()) {
                return candidate;
            }
        }
    }
}

fn lower_function(
    func: &IIRFunction,
    peeks: bool,
    reached: &mut BTreeSet<&'static str>,
) -> Result<IIRFunction, CoreIoError> {
    let mut fresh = Fresh::new(func);
    let mut out: Vec<IIRInstr> = Vec::with_capacity(func.instructions.len());
    // `source_map`, when present, is parallel to the instructions, so each
    // emitted instruction keeps its caller's location (CL07).
    let mut source_map = Vec::new();
    let mut changed = false;

    for (index, instr) in func.instructions.iter().enumerate() {
        let start = out.len();
        if let Some((form, args)) = rich_form(instr) {
            changed = true;
            reached.insert(form.target);
            emit_call(&func.name, form, args, instr, &mut fresh, &mut out)?;
        } else if peeks && instr.op == HOST_READ_BYTE {
            changed = true;
            reached.insert(prelude::NEXT_BYTE);
            emit_shared_read(&func.name, instr, &mut fresh, &mut out)?;
        } else {
            out.push(instr.clone());
        }
        if let Some(location) = func.source_map.get(index) {
            source_map.extend(std::iter::repeat_n(*location, out.len() - start));
        }
    }

    let mut lowered = func.clone();
    if changed {
        lowered.instructions = out;
        lowered.source_map = source_map;
    }
    Ok(lowered)
}

fn emit_call(
    function: &str,
    form: &'static Form,
    args: &[Operand],
    instr: &IIRInstr,
    fresh: &mut Fresh,
    out: &mut Vec<IIRInstr>,
) -> Result<(), CoreIoError> {
    if args.len() != form.args {
        return Err(CoreIoError::Arity {
            function: function.into(),
            form: form.name,
            expected: form.args,
            found: args.len(),
        });
    }
    if form.result.is_none() && instr.dest.is_some() {
        return Err(CoreIoError::UnexpectedDest { function: function.into(), form: form.name });
    }

    // Calls take registers, so a literal argument gets one first.
    let mut srcs = vec![Operand::Var(form.target.into())];
    for arg in args {
        match arg {
            Operand::Var(_) => srcs.push(arg.clone()),
            literal => {
                let temp = fresh.name();
                let (op, ty) = match literal {
                    Operand::Str(_) | Operand::Bytes(_) => ("str_const", "str"),
                    Operand::Float(_) => ("const", "f64"),
                    Operand::Bool(_) => ("const", "bool"),
                    _ => ("const", "i64"),
                };
                out.push(IIRInstr::new(op, Some(temp.clone()), vec![literal.clone()], ty));
                srcs.push(Operand::Var(temp));
            }
        }
    }

    // A narrow hint on the rich form applies to the call's `dest`.
    let ty = match form.result {
        None => "void",
        Some(declared) => match instr.type_hint.as_str() {
            "" | "any" | "void" => declared,
            hint => hint,
        },
    };
    out.push(IIRInstr::new("call", instr.dest.clone(), srcs, ty));
    Ok(())
}

/// Route a front end's own `host_read_byte` through the shared input position.
fn emit_shared_read(
    function: &str,
    instr: &IIRInstr,
    fresh: &mut Fresh,
    out: &mut Vec<IIRInstr>,
) -> Result<(), CoreIoError> {
    let bad = || CoreIoError::BadHostRead { function: function.into() };
    let eof = host_ops::read_byte_end_value(instr).map_err(|_| bad())?;
    let dest = instr.dest.clone().ok_or_else(bad)?;
    let target = Operand::Var(prelude::NEXT_BYTE.into());
    if eof == host_ops::END_OF_INPUT {
        out.push(IIRInstr::new("call", Some(dest), vec![target], instr.type_hint.clone()));
        return Ok(());
    }
    let var = |n: &str| Operand::Var(n.into());
    let (zero, ok, at_eof, done) = (fresh.name(), fresh.name(), fresh.name(), fresh.name());
    let raw = fresh.name();
    out.push(IIRInstr::new("call", Some(raw.clone()), vec![target], "i64"));
    out.push(IIRInstr::new("const", Some(zero.clone()), vec![Operand::Int(0)], "i64"));
    out.push(IIRInstr::new("cmp_ge", Some(ok.clone()), vec![var(&raw), var(&zero)], "bool"));
    out.push(IIRInstr::new("jmp_if_false", None, vec![var(&ok), var(&at_eof)], "void"));
    out.push(IIRInstr::new("cast", Some(dest.clone()), vec![var(&raw), var(&instr.type_hint)], instr.type_hint.clone()));
    out.push(IIRInstr::new("jmp", None, vec![var(&done)], "void"));
    out.push(IIRInstr::new("label", None, vec![var(&at_eof)], "void"));
    out.push(IIRInstr::new("const", Some(dest), vec![Operand::Int(eof)], instr.type_hint.clone()));
    out.push(IIRInstr::new("label", None, vec![var(&done)], "void"));
    Ok(())
}
