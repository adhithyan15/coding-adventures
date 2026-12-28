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
//! A global may also be left over from an earlier run on the same VM, so
//! compiled code resting on these bounds checks them on entry
//! ([`global_admits`]).
//!
//! Recursion is solved as a fixed point. Every summary starts empty ("no
//! value seen to come back yet") and only ever gains bits, so the iteration
//! ends.

use std::collections::{HashMap, HashSet};

use vm_core::Value;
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
const MAX_SUMMARIES: usize = 1024;

/// The most instruction visits one [`ModuleCallees`] makes. Fixed points are
/// quadratic on a chain written backwards, so hostile IIR must be cut off;
/// past this every answer is "anything", which only refuses compilation.
const MAX_VISITS: usize = 4_000_000;

/// The facts about other functions that compiling a `call` needs.
pub trait Callees {
    /// The kinds `callee` may return when called with arguments of these
    /// kinds. `0` means it never returns.
    fn return_kinds(&mut self, callee: &str, args: &[u8]) -> u8;

    /// May a call to `callee` read or write the VM's flat memory? A compiled
    /// function with a tape of its own must not call one that does.
    fn may_touch_memory(&mut self, callee: &str) -> bool;

    /// The globals the answers given so far rest on, each with the kinds it
    /// may hold. Compiled code built on them must run only when the VM's
    /// globals agree ([`global_admits`]).
    fn global_assumptions(&self) -> Vec<(String, u8)> {
        Vec::new()
    }
}

/// [`Callees`] read from the module the functions are compiled from.
///
/// One value serves a whole compilation pass over a module: what it learns
/// about one function is reused for the next, and its work is bounded once.
///
/// # What the answers assume
///
/// * The module that runs is the module analysed. A call result that breaks
///   this is refused at run time, never converted.
/// * No host JIT handler (`VMCore::register_jit_handler`) stands in for a
///   module function with different result kinds. vm-core's `perform_call`
///   gives such a handler priority over the function analysed here. A result
///   of another kind fails closed with `VMError::CompiledKindMismatch`.
/// * The VM has no opcode extensions, which may redefine any op (`JITCore`
///   compiles no `call` on a VM that has one).
/// * Each global holds, on entry to compiled code, a kind this module could
///   have stored ([`Callees::global_assumptions`]). `VMCore` keeps globals
///   between runs, so this is checked each time, not assumed.
pub struct ModuleCallees<'m> {
    module: &'m IIRModule,
    /// `(function, argument kinds) → return kinds`, growing to a fixed point.
    summaries: HashMap<(&'m str, Vec<u8>), u8>,
    /// Summaries added since the last fixed point. Settled ones never change:
    /// they depend only on each other.
    unsettled: Vec<(&'m str, Vec<u8>)>,
    /// What each global may hold; computed at the first `global_load`.
    globals: Option<HashMap<&'m str, u8>>,
    /// Instruction visits left. At zero every answer is "anything".
    budget: usize,
}

impl<'m> ModuleCallees<'m> {
    /// Facts about the functions of `module`.
    pub fn new(module: &'m IIRModule) -> Self {
        Self::with_budget(module, MAX_VISITS)
    }

    /// [`Self::new`] with its own bound on instruction visits.
    pub fn with_budget(module: &'m IIRModule, budget: usize) -> Self {
        ModuleCallees {
            module,
            summaries: HashMap::new(),
            unsettled: Vec::new(),
            globals: None,
            budget,
        }
    }

    /// Spend `visits` of the budget. False once it is gone.
    fn spend(&mut self, visits: usize) -> bool {
        self.budget = self.budget.saturating_sub(visits);
        self.budget > 0
    }

    /// The summary for one call, adding it (empty) if it is new.
    fn summary(&mut self, callee: &str, args: &[u8]) -> u8 {
        // A call of a name the module does not define fails in the VM; say it
        // may give anything, so nothing is built on it.
        let module: &'m IIRModule = self.module;
        if !self.spend(1 + args.len() + module.functions.len()) {
            return ANY;
        }
        let Some(function) = module.get_function(callee) else { return ANY };
        let key = (function.name.as_str(), args.to_vec());
        if let Some(&kinds) = self.summaries.get(&key) {
            return kinds;
        }
        if self.summaries.len() >= MAX_SUMMARIES {
            return ANY;
        }
        self.unsettled.push(key.clone());
        self.summaries.insert(key, 0);
        0
    }

    /// One abstract run of `function`, using the summaries so far.
    fn evaluate(&mut self, function: &'m IIRFunction, args: &[u8]) -> u8 {
        // Charged first: the look for `store_reg` below reads the whole
        // function too, and with no budget left nothing is read at all.
        if !self.spend(function.instructions.len()) {
            return ANY;
        }
        // `store_reg` writes a register by number, so any name may hold
        // anything, a returned one included.
        if writes_by_index(function) {
            return ANY;
        }
        let mut regs: HashMap<&str, u8> = HashMap::new();
        for (i, (name, _)) in function.params.iter().enumerate() {
            // A parameter with no argument holds `Null`.
            regs.insert(name, args.get(i).copied().unwrap_or(KIND_OTHER));
        }
        // Flow-insensitive: a register may hold anything any instruction
        // writes to it. Repeat until no set grows.
        while self.sweep(function, &mut regs) {}
        if !self.spend(function.instructions.len()) {
            return ANY;
        }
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
    /// a set grew; false too once the budget is gone.
    fn sweep<'f>(&mut self, function: &'f IIRFunction, regs: &mut HashMap<&'f str, u8>) -> bool {
        if !self.spend(function.instructions.len()) {
            return false;
        }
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
            let found = self.global_kinds();
            self.globals = Some(found);
        }
        let known = self.globals.as_ref().and_then(|g| g.get(name).copied());
        known.unwrap_or(ANY)
    }

    /// What every global the module names may hold: `Int(0)` if never
    /// written, or what some `global_store` writes, assuming nothing about
    /// parameters or calls. Sets only grow, so a global stored from another
    /// settles too. Without the budget to finish, anything.
    fn global_kinds(&mut self) -> HashMap<&'m str, u8> {
        let module: &'m IIRModule = self.module;
        let mut globals: HashMap<&str, u8> = HashMap::new();
        for instr in module.functions.iter().flat_map(|f| &f.instructions) {
            if let ("global_load" | "global_store", Some(Operand::Str(name))) =
                (instr.op.as_str(), instr.srcs.first())
            {
                globals.insert(name, KIND_INT);
            }
        }
        let mut changed = true;
        while changed {
            changed = false;
            for function in &module.functions {
                // `written` with the globals found so far.
                let mut local = ModuleCallees::with_budget(module, self.budget);
                local.globals = Some(globals.clone());
                let by_index = writes_by_index(function);
                let mut regs: HashMap<&str, u8> = function
                    .params
                    .iter()
                    .map(|(name, _)| (name.as_str(), ANY))
                    .collect();
                // A call result starts at `ANY`, the top. The sweep still
                // asks `local.summary` about each call, which spends budget,
                // but the answer is discarded: nothing can add to `ANY`.
                for instr in &function.instructions {
                    if let (true, Some(dest)) = (instr.op == "call", instr.dest.as_deref()) {
                        regs.insert(dest, ANY);
                    }
                }
                while local.sweep(function, &mut regs) {}
                self.budget = local.budget;
                if !self.spend(function.instructions.len() + globals.len()) {
                    return globals.into_keys().map(|name| (name, ANY)).collect();
                }
                for instr in &function.instructions {
                    if instr.op != "global_store" {
                        continue;
                    }
                    let (Some(Operand::Str(name)), Some(value)) =
                        (instr.srcs.first(), instr.srcs.get(1))
                    else {
                        continue;
                    };
                    let kinds = globals.entry(name).or_insert(KIND_INT);
                    let stored = match value {
                        Operand::Var(_) if by_index => ANY,
                        value => operand(value, &regs),
                    };
                    changed |= *kinds | stored != *kinds;
                    *kinds |= stored;
                }
            }
        }
        globals
    }

    /// What `instr` may write to its `dest`, after vm-core's handler for it.
    fn written(&mut self, instr: &IIRInstr, regs: &HashMap<&str, u8>) -> u8 {
        let src = |i: usize| instr.srcs.get(i).map_or(KIND_OTHER, |o| operand(o, regs));
        let both = src(0) | src(1);
        // vm-core computes in floating point for either float hint.
        let float_hint = matches!(instr.type_hint.as_str(), "f64" | "f32");
        match instr.op.as_str() {
            "const" | "mov" => src(0),
            "global_load" => match instr.srcs.first() {
                Some(Operand::Str(name)) => self.global(name),
                _ => ANY,
            },
            "cmp_eq" | "cmp_ne" | "cmp_lt" | "cmp_le" | "cmp_gt" | "cmp_ge" => KIND_BOOL,
            "add" | "sub" | "mul" | "div" | "mod" => {
                if float_hint || both & KIND_OTHER != 0 {
                    KIND_INT | KIND_OTHER
                } else {
                    KIND_INT
                }
            }
            "neg" if float_hint || src(0) & KIND_OTHER != 0 => KIND_INT | KIND_OTHER,
            "neg" | "not" | "and" | "or" | "xor" | "shl" | "shr" | "i64_div_floor"
            | "i64_mod_floor" | "i64_add_ovf" | "i64_sub_ovf" | "i64_mul_ovf" | "i64_neg_ovf"
            | "str_len" | "str_index" | "array_len" | "host_read_byte" | "f64_class"
            | "f64_signbit" | "f64_digits" | "f64_exp10" => KIND_INT,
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

/// May a global holding `value` (`None`: never written) be trusted to stay
/// within `kinds`?
pub fn global_admits(kinds: u8, value: Option<&Value>) -> bool {
    let held = match value {
        None | Some(Value::Int(_)) => KIND_INT,
        Some(Value::Bool(_)) => KIND_BOOL,
        Some(_) => KIND_OTHER,
    };
    kinds & held != 0
}

/// Does `function` write registers by number?
fn writes_by_index(function: &IIRFunction) -> bool {
    function.instructions.iter().any(|i| i.op == "store_reg")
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
        let kinds = self.summary(callee, args);
        let module = self.module;
        while !self.unsettled.is_empty() {
            let mut changed = false;
            // A summary added during a sweep has not been evaluated yet.
            let known = self.unsettled.len();
            for at in 0..known {
                let key = self.unsettled[at].clone();
                let Some(function) = module.get_function(key.0) else { continue };
                let found = self.evaluate(function, &key.1);
                let kinds = self.summaries.entry(key).or_insert(0);
                changed |= *kinds | found != *kinds;
                *kinds |= found;
            }
            // Out of budget every evaluation is `ANY`, so this still ends.
            if !changed && known == self.unsettled.len() {
                self.unsettled.clear();
            }
        }
        if self.budget == 0 {
            return ANY;
        }
        if kinds == ANY {
            return ANY;
        }
        self.summary(callee, args)
    }

    fn may_touch_memory(&mut self, callee: &str) -> bool {
        let module = self.module;
        let mut seen: HashSet<&str> = HashSet::new();
        let mut pending = vec![callee];
        while let Some(name) = pending.pop() {
            if !self.spend(1 + module.functions.len()) {
                return true;
            }
            let Some(function) = module.get_function(name) else { return true };
            if !seen.insert(function.name.as_str()) {
                continue;
            }
            if !self.spend(function.instructions.len()) {
                return true;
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

    fn global_assumptions(&self) -> Vec<(String, u8)> {
        let Some(globals) = &self.globals else { return Vec::new() };
        let mut assumed: Vec<(String, u8)> = globals
            .iter()
            .filter(|(_, &kinds)| kinds != ANY)
            .map(|(name, &kinds)| (name.to_string(), kinds))
            .collect();
        assumed.sort();
        assumed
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

    fn instr(op: &str, dest: &str, srcs: Vec<Operand>, ty: &str) -> IIRInstr {
        IIRInstr::new(op, Some(dest.into()), srcs, ty)
    }

    fn returns(body: Vec<IIRInstr>) -> u8 {
        let mut module = IIRModule::new("m", "test");
        module.add_or_replace(function("f", &[], body));
        ModuleCallees::new(&module).return_kinds("f", &[])
    }

    /// vm-core computes a float for either float hint, `neg` included.
    #[test]
    fn a_float_hint_of_either_width_may_give_a_float() {
        let one = || instr("const", "a", vec![Operand::Int(1)], "i64");
        let ret = || IIRInstr::new("ret", None, vec![var("b")], "i64");
        for ty in ["f32", "f64"] {
            let add = instr("add", "b", vec![var("a"), var("a")], ty);
            assert_eq!(returns(vec![one(), add, ret()]), KIND_INT | KIND_OTHER, "add {ty}");
            let neg = instr("neg", "b", vec![var("a")], ty);
            assert_eq!(returns(vec![one(), neg, ret()]), KIND_INT | KIND_OTHER, "neg {ty}");
        }
        // Negative control: integer hints stay `Int`.
        let neg = instr("neg", "b", vec![var("a")], "i32");
        assert_eq!(returns(vec![one(), neg, ret()]), KIND_INT);
    }

    #[test]
    fn a_write_by_register_number_makes_everything_unknown() {
        let mut body = vec![
            instr("const", "a", vec![Operand::Int(1)], "i64"),
            IIRInstr::new("ret", None, vec![var("a")], "i64"),
        ];
        assert_eq!(returns(body.clone()), KIND_INT);
        let store = vec![Operand::Int(0), Operand::Bool(true)];
        body.insert(1, IIRInstr::new("store_reg", None, store, "any"));
        assert_eq!(returns(body), ANY);
        // ... and a global stored from a register of such a function.
        let g = || Operand::Str("g".into());
        let mut module = IIRModule::new("m", "test");
        module.add_or_replace(function(
            "f",
            &[],
            vec![
                instr("global_load", "v", vec![g()], "i64"),
                IIRInstr::new("ret", None, vec![var("v")], "i64"),
            ],
        ));
        module.add_or_replace(function(
            "s",
            &[],
            vec![
                instr("const", "a", vec![Operand::Int(1)], "i64"),
                IIRInstr::new("store_reg", None, vec![Operand::Int(0), var("a")], "any"),
                IIRInstr::new("global_store", None, vec![g(), var("a")], "void"),
            ],
        ));
        assert_eq!(ModuleCallees::new(&module).return_kinds("f", &[]), ANY);
    }

    /// Reading a function is paid for before it is read, `store_reg` or not.
    #[test]
    fn evaluating_a_function_charges_the_budget_before_reading_it() {
        let mut module = IIRModule::new("m", "test");
        let mut body = vec![instr("const", "a", vec![Operand::Int(1)], "i64"); 99];
        let store = vec![Operand::Int(0), var("a")];
        body.push(IIRInstr::new("store_reg", None, store, "any"));
        module.add_or_replace(function("f", &[], body));
        let f = module.get_function("f").unwrap();
        let mut callees = ModuleCallees::with_budget(&module, 1000);
        assert_eq!(callees.evaluate(f, &[]), ANY);
        assert_eq!(callees.budget, 900);
        let mut broke = ModuleCallees::with_budget(&module, 0);
        assert_eq!(broke.evaluate(f, &[]), ANY);
        assert_eq!(broke.budget, 0);
    }

    /// `x0 = x1; x1 = x2; …; xn = 1`: one sweep settles one register.
    #[test]
    fn a_chain_written_backwards_is_cut_off_by_the_budget() {
        let chain = |n: usize| {
            let mut body: Vec<IIRInstr> = (0..n)
                .map(|i| instr("mov", &format!("x{i}"), vec![var(&format!("x{}", i + 1))], "i64"))
                .collect();
            body.push(instr("const", &format!("x{n}"), vec![Operand::Int(1)], "i64"));
            body.push(IIRInstr::new("ret", None, vec![var("x0")], "i64"));
            returns(body)
        };
        // Negative control: a short chain is solved exactly.
        assert_eq!(chain(20), KIND_INT);
        let start = std::time::Instant::now();
        assert_eq!(chain(50_000), ANY);
        assert!(start.elapsed().as_secs() < 30, "{:?}", start.elapsed());
    }

    /// Every argument-kind combination of a wide function, all calling each
    /// other: the summaries and the work are both bounded.
    #[test]
    fn summaries_of_hostile_recursion_are_bounded() {
        let names: Vec<String> = (0..24).map(|i| format!("p{i}")).collect();
        let params: Vec<&str> = names.iter().map(String::as_str).collect();
        let body: Vec<IIRInstr> = (0..24)
            .map(|flip| {
                let mut srcs = vec![var("f")];
                for (i, name) in params.iter().enumerate() {
                    srcs.push(if i == flip { Operand::Bool(true) } else { var(name) });
                }
                instr("call", "r", srcs, "i64")
            })
            .collect();
        let mut module = IIRModule::new("m", "test");
        module.add_or_replace(function("f", &params, body));
        let mut callees = ModuleCallees::new(&module);
        callees.return_kinds("f", &[KIND_INT; 24]);
        assert!(callees.summaries.len() <= MAX_SUMMARIES);
        // Out of budget, everything is unknown, settled or not.
        let mut broke = ModuleCallees::with_budget(&module, 1);
        assert_eq!(broke.return_kinds("f", &[KIND_INT; 24]), ANY);
        assert!(broke.may_touch_memory("f"));
    }
}
