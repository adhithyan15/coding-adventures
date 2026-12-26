//! # What a compiled caller may assume about its callees
//!
//! A compiled register is a bare machine word, so the compiler has to know,
//! before the code runs, what **kind** of value each register can hold
//! (see `generic_jit`'s register kinds). For the result of a `call` that is a
//! fact about the callee, and it has to be the callee as **vm-core** runs it,
//! because the callee may well be interpreted.
//!
//! The declared return type is not that fact. vm-core hands back whatever
//! value `ret` names, and a front end may pass a `Bool` to a parameter typed
//! `i64` (Oct does):
//!
//! ```text
//! fn id(x: i64) -> i64 { ret x }     id(Int(1))     returns Int
//!                                    id(Bool(true)) returns Bool
//! ```
//!
//! So the answer depends on the argument kinds, and this module computes it
//! from the callee's own instructions, for the argument kinds of the call:
//! an abstract run of the function in which a value is only a set of kinds.
//!
//! | bit          | meaning                                            |
//! |--------------|----------------------------------------------------|
//! | [`KIND_INT`]  | may be an `Int`                                   |
//! | [`KIND_BOOL`] | may be a `Bool`                                   |
//! | [`KIND_OTHER`]| may be anything else, or nothing at all (`ret_void`) |
//!
//! Every rule errs toward **more** bits: an operation this table does not
//! know may give anything. Too many bits only keeps the caller on the
//! interpreter; too few would let compiled code change a value's kind.
//!
//! # Globals
//!
//! A `global_load` hands back whatever was stored, whatever its type hint
//! says. The one writer of the VM's globals is `global_store`, so the module
//! bounds the answer: `Int(0)` for a global never written, or a kind some
//! `global_store` of that name may write. Those are computed once, assuming
//! nothing about parameters or call results. The core prelude's held input
//! byte is stored only from constants and arithmetic on a byte read, so its
//! loads are known to be `Int`, and code that reads input compiles.
//!
//! Recursion is solved as a fixed point. Every summary starts empty ("no
//! value seen to come back yet") and only ever gains bits, so the iteration
//! ends.

use std::collections::{HashMap, HashSet};

use interpreter_ir::function::IIRFunction;
use interpreter_ir::module::IIRModule;
use interpreter_ir::{IIRInstr, Operand};

/// The value may be an integer.
pub const KIND_INT: u8 = 1;
/// The value may be a boolean.
pub const KIND_BOOL: u8 = 2;
/// The value may be something no compiled register holds.
pub const KIND_OTHER: u8 = 4;
const ANY: u8 = KIND_INT | KIND_BOOL | KIND_OTHER;

/// More distinct (function, argument kinds) pairs than this and the rest are
/// assumed to return anything: a bound on compile time for untrusted IIR.
const MAX_SUMMARIES: usize = 256;

/// The facts about other functions that compiling a `call` needs.
pub trait Callees {
    /// The kinds `callee` may return when called with arguments of these
    /// kinds. `0` means it never returns.
    fn return_kinds(&mut self, callee: &str, args: &[u8]) -> u8;

    /// May a call to `callee` read or write the VM's flat memory? A compiled
    /// function with a tape of its own must not call one that does.
    fn may_touch_memory(&mut self, callee: &str) -> bool;
}

/// [`Callees`] read from the module the function is compiled from.
pub struct ModuleCallees<'m> {
    module: &'m IIRModule,
    /// `(function, argument kinds) → return kinds`, growing to a fixed point.
    summaries: HashMap<(&'m str, Vec<u8>), u8>,
    /// What each global may hold; computed at the first `global_load`.
    globals: Option<HashMap<&'m str, u8>>,
}

impl<'m> ModuleCallees<'m> {
    /// Facts about the functions of `module`.
    pub fn new(module: &'m IIRModule) -> Self {
        ModuleCallees { module, summaries: HashMap::new(), globals: None }
    }

    /// The summary for one call, adding it (empty) if it is new.
    fn summary(&mut self, callee: &str, args: &[u8]) -> u8 {
        // A call of a name the module does not define fails in the VM; say it
        // may give anything, so nothing is built on it.
        let Some(function) = self.module.get_function(callee) else { return ANY };
        let key = (function.name.as_str(), args.to_vec());
        if let Some(&kinds) = self.summaries.get(&key) {
            return kinds;
        }
        if self.summaries.len() >= MAX_SUMMARIES {
            return ANY;
        }
        self.summaries.insert(key, 0);
        0
    }

    /// One abstract run of `function`, using the summaries so far.
    fn evaluate(&mut self, function: &IIRFunction, args: &[u8]) -> u8 {
        let mut regs: HashMap<&str, u8> = HashMap::new();
        for (i, (name, _)) in function.params.iter().enumerate() {
            // A parameter with no argument holds `Null`.
            regs.insert(name, args.get(i).copied().unwrap_or(KIND_OTHER));
        }
        // Flow-insensitive: a register may hold anything any instruction
        // writes to it. Repeat until no set grows.
        while self.sweep(function, &mut regs) {}
        let mut returned = 0;
        for instr in &function.instructions {
            match instr.op.as_str() {
                "ret" => {
                    returned |= instr.srcs.first().map_or(KIND_OTHER, |v| operand(v, &regs));
                }
                "ret_void" => returned |= KIND_OTHER,
                _ => {}
            }
        }
        // Running off the end leaves the caller's register as it was.
        let ends = function.instructions.last().map(|i| i.op.as_str());
        if !matches!(ends, Some("ret" | "ret_void" | "jmp" | "trap")) {
            returned |= KIND_OTHER;
        }
        returned
    }

    /// Add to `regs` what each instruction of `function` may write. True if
    /// a set grew.
    fn sweep<'f>(&mut self, function: &'f IIRFunction, regs: &mut HashMap<&'f str, u8>) -> bool {
        let mut changed = false;
        for instr in &function.instructions {
            let Some(dest) = instr.dest.as_deref() else { continue };
            let written = self.written(instr, regs);
            let kinds = regs.entry(dest).or_insert(0);
            changed |= *kinds | written != *kinds;
            *kinds |= written;
        }
        changed
    }

    /// The kinds global `name` may hold.
    fn global(&mut self, name: &str) -> u8 {
        if self.globals.is_none() {
            self.globals = Some(global_kinds(self.module));
        }
        let stored = self.globals.as_ref().and_then(|g| g.get(name).copied());
        KIND_INT | stored.unwrap_or(0)
    }

    /// What `instr` may write to its `dest`, after vm-core's handler for it.
    fn written(&mut self, instr: &IIRInstr, regs: &HashMap<&str, u8>) -> u8 {
        let src = |i: usize| instr.srcs.get(i).map_or(KIND_OTHER, |o| operand(o, regs));
        let both = src(0) | src(1);
        match instr.op.as_str() {
            "const" | "mov" => src(0),
            "global_load" => match instr.srcs.first() {
                Some(Operand::Str(name)) => self.global(name),
                _ => ANY,
            },
            "cmp_eq" | "cmp_ne" | "cmp_lt" | "cmp_le" | "cmp_gt" | "cmp_ge" => KIND_BOOL,
            // A float operand (or an `f64` hint) computes a float.
            "add" | "sub" | "mul" | "div" | "mod" => {
                if instr.type_hint == "f64" || both & KIND_OTHER != 0 {
                    KIND_INT | KIND_OTHER
                } else {
                    KIND_INT
                }
            }
            "neg" if src(0) & KIND_OTHER != 0 => KIND_INT | KIND_OTHER,
            "neg" | "not" | "and" | "or" | "xor" | "shl" | "shr" | "i64_div_floor"
            | "i64_mod_floor" | "i64_add_ovf" | "i64_sub_ovf" | "i64_mul_ovf" | "i64_neg_ovf"
            | "str_len" | "str_index" | "array_len" | "host_read_byte" | "f64_class" | "f64_signbit"
            | "f64_digits" | "f64_exp10" => KIND_INT,
            "call" => {
                let Some(Operand::Var(callee)) = instr.srcs.first() else { return ANY };
                let args: Vec<u8> = (1..instr.srcs.len()).map(src).collect();
                // An argument with no kind yet: nothing to ask this round.
                if args.contains(&0) {
                    0
                } else {
                    self.summary(callee, &args)
                }
            }
            _ => ANY,
        }
    }
}

/// What every global of `module` may be given by a `global_store`, assuming
/// nothing about parameters or calls. Sets start empty and only grow, so a
/// global stored from another global settles too.
fn global_kinds(module: &IIRModule) -> HashMap<&str, u8> {
    let mut globals: HashMap<&str, u8> = HashMap::new();
    loop {
        let mut changed = false;
        for function in &module.functions {
            // `written` with the globals found so far. A `call` may give
            // anything: nothing is summarised here.
            let mut local = ModuleCallees {
                module,
                summaries: HashMap::new(),
                globals: Some(globals.clone()),
            };
            let mut regs: HashMap<&str, u8> = function
                .params
                .iter()
                .map(|(name, _)| (name.as_str(), ANY))
                .collect();
            for instr in &function.instructions {
                if instr.op == "call" {
                    if let Some(dest) = instr.dest.as_deref() {
                        regs.insert(dest, ANY);
                    }
                }
            }
            // Call results are already `ANY`, the top: the sweep cannot
            // change them, so it asks nothing about any callee.
            while local.sweep(function, &mut regs) {}
            for instr in &function.instructions {
                if instr.op != "global_store" {
                    continue;
                }
                let (Some(Operand::Str(name)), Some(value)) =
                    (instr.srcs.first(), instr.srcs.get(1))
                else {
                    continue;
                };
                let kinds = globals.entry(name).or_insert(0);
                let stored = operand(value, &regs);
                changed |= *kinds | stored != *kinds;
                *kinds |= stored;
            }
        }
        if !changed {
            return globals;
        }
    }
}

/// The kinds of an operand. A register not written yet has none.
fn operand(op: &Operand, regs: &HashMap<&str, u8>) -> u8 {
    match op {
        Operand::Int(_) => KIND_INT,
        Operand::Bool(_) => KIND_BOOL,
        Operand::Var(name) => regs.get(name.as_str()).copied().unwrap_or(0),
        _ => KIND_OTHER,
    }
}

impl Callees for ModuleCallees<'_> {
    fn return_kinds(&mut self, callee: &str, args: &[u8]) -> u8 {
        // Every summary left by an earlier query is already at its fixed
        // point (the sweep below covers all of them), so only a new one needs
        // work. Compiling a module asks the same questions many times.
        let known = self.summaries.len();
        let kinds = self.summary(callee, args);
        if self.summaries.len() == known {
            return kinds;
        }
        loop {
            let mut changed = false;
            // A summary added during a sweep has not been evaluated yet.
            let known = self.summaries.len();
            let keys: Vec<_> = self.summaries.keys().cloned().collect();
            for key in keys {
                let Some(function) = self.module.get_function(key.0) else { continue };
                let found = self.evaluate(function, &key.1);
                let kinds = self.summaries.entry(key).or_insert(0);
                changed |= *kinds | found != *kinds;
                *kinds |= found;
            }
            if !changed && known == self.summaries.len() {
                break;
            }
        }
        self.summary(callee, args)
    }

    fn may_touch_memory(&mut self, callee: &str) -> bool {
        let mut seen: HashSet<&str> = HashSet::new();
        let mut pending = vec![callee];
        while let Some(name) = pending.pop() {
            let Some(function) = self.module.get_function(name) else { return true };
            if !seen.insert(function.name.as_str()) {
                continue;
            }
            for instr in &function.instructions {
                match instr.op.as_str() {
                    "load_mem" | "store_mem" | "io_in" | "io_out" | "call_builtin" => return true,
                    "call" => match instr.srcs.first() {
                        Some(Operand::Var(next)) => pending.push(next),
                        _ => return true,
                    },
                    _ => {}
                }
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn var(n: &str) -> Operand {
        Operand::Var(n.into())
    }

    fn function(name: &str, params: &[&str], body: Vec<IIRInstr>) -> IIRFunction {
        let params = params.iter().map(|p| (p.to_string(), "i64".to_string())).collect();
        IIRFunction::new(name, params, "i64", body)
    }

    fn ret(v: Operand) -> IIRInstr {
        IIRInstr::new("ret", None, vec![v], "i64")
    }

    fn call(dest: &str, callee: &str, args: Vec<Operand>) -> IIRInstr {
        let mut srcs = vec![var(callee)];
        srcs.extend(args);
        IIRInstr::new("call", Some(dest.into()), srcs, "i64")
    }

    fn module(functions: Vec<IIRFunction>) -> IIRModule {
        let mut m = IIRModule::new("m", "test");
        for f in functions {
            m.add_or_replace(f);
        }
        m
    }

    /// The same function returns what it was given, whatever its types say.
    #[test]
    fn the_result_follows_the_argument_kinds() {
        let m = module(vec![function("id", &["x"], vec![ret(var("x"))])]);
        let mut callees = ModuleCallees::new(&m);
        assert_eq!(callees.return_kinds("id", &[KIND_INT]), KIND_INT);
        assert_eq!(callees.return_kinds("id", &[KIND_BOOL]), KIND_BOOL);
        assert_eq!(callees.return_kinds("id", &[]), KIND_OTHER);
        assert_eq!(callees.return_kinds("missing", &[]), ANY);
    }

    /// Mutual recursion reaches its fixed point: `even` and `odd` only ever
    /// return the booleans of their base cases.
    #[test]
    fn mutual_recursion_is_a_fixed_point() {
        let side = |name: &str, other: &str, base: bool| {
            function(
                name,
                &["n"],
                vec![
                    IIRInstr::new("cmp_eq", Some("z".into()), vec![var("n"), Operand::Int(0)], "bool"),
                    IIRInstr::new("jmp_if_false", None, vec![var("z"), var("more")], "void"),
                    ret(Operand::Bool(base)),
                    IIRInstr::new("label", None, vec![var("more")], "void"),
                    IIRInstr::new("sub", Some("m".into()), vec![var("n"), Operand::Int(1)], "i64"),
                    call("r", other, vec![var("m")]),
                    ret(var("r")),
                ],
            )
        };
        let m = module(vec![side("even", "odd", true), side("odd", "even", false)]);
        assert_eq!(ModuleCallees::new(&m).return_kinds("even", &[KIND_INT]), KIND_BOOL);
    }

    #[test]
    fn memory_use_is_found_through_calls() {
        let store = IIRInstr::new("store_mem", None, vec![Operand::Int(0), Operand::Int(1)], "void");
        let m = module(vec![
            function("pure", &[], vec![ret(Operand::Int(0))]),
            function("writes", &[], vec![store, ret(Operand::Int(0))]),
            function("indirect", &[], vec![call("r", "writes", vec![]), ret(var("r"))]),
        ]);
        let mut callees = ModuleCallees::new(&m);
        assert!(!callees.may_touch_memory("pure"));
        assert!(callees.may_touch_memory("indirect"));
        assert!(callees.may_touch_memory("missing"));
    }

    /// A global holds what the module stores in it, or `Int(0)`.
    #[test]
    fn a_global_holds_only_what_is_stored_in_it() {
        let load = |name: &str| {
            let g = Operand::Str("g".into());
            function(
                name,
                &[],
                vec![
                    IIRInstr::new("global_load", Some("v".into()), vec![g], "i64"),
                    IIRInstr::new("ret", None, vec![var("v")], "i64"),
                ],
            )
        };
        let store = |value: Operand| {
            function(
                "s",
                &[],
                vec![IIRInstr::new(
                    "global_store",
                    None,
                    vec![Operand::Str("g".into()), value],
                    "void",
                )],
            )
        };
        let kinds = |functions: Vec<IIRFunction>| {
            let mut module = IIRModule::new("m", "test");
            for f in functions {
                module.add_or_replace(f);
            }
            ModuleCallees::new(&module).return_kinds("f", &[])
        };
        assert_eq!(kinds(vec![load("f")]), KIND_INT);
        assert_eq!(kinds(vec![load("f"), store(Operand::Bool(true))]), KIND_INT | KIND_BOOL);
        assert_eq!(kinds(vec![load("f"), store(Operand::Float(1.5))]), KIND_INT | KIND_OTHER);
    }
}
