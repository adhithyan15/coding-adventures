//! The checker: turns a parsed program into a [`TypedProgram`] or refuses it
//! with a catalogue id.  This is where NIB00 sections N1 and N5 to N12 live.
//!
//! ## Shape of the algorithm
//!
//! 1. **Collect** every `fn`, `const` and `static` into one global namespace
//!    (E11), find `main` (E20, E21), total the statics (E17).
//! 2. **Initialisers**: type each `const` and `static` initialiser in
//!    *initialiser mode*, where only earlier consts may be named (E24).
//! 3. **Bodies**: type every function body, dead code included (N10), resolving
//!    every name to a frame slot or a global and every call to a function index.
//! 4. **Call graph**: any cycle is E15; otherwise the longest path from `main`
//!    must be at most 2 edges (E16).  E15 wins (N10).
//!
//! The first violation found is the one reported.  NIB00 says tests use
//! single-violation programs, and for those the id is unique (N1 "id
//! precedence"); the code below is organised so that each of those rules is one
//! visible decision, with a comment naming it.
//!
//! ## Literal typing (N1) in this code
//!
//! The parser marks every expression `lit` when it is *literal-only*.  A
//! maximal literal-only subexpression (MLS) is then simply a `lit` node met
//! where the checker decides a type for it: [`Checker::expr`] sees a `lit` node
//! together with a [`Want`] (what the position expects) and applies the three
//! steps of N1: choose T, give T to the whole subtree, range-check each token.
//! A sibling operand (rule 1) is handled in [`Checker::combine`], which is the
//! only place that has both operands of a binary operator in hand.
//!
//! ## No deep recursion
//!
//! Operator chains are left-deep trees.  [`Checker::bin_chain`] follows the
//! left spine with a loop and combines bottom-up, so a chain of any length uses
//! constant stack.  Recursion happens only through right operands, unary
//! operands, call arguments and nested blocks, all bounded by the parser's
//! nesting limit.  Literal-only subtrees are walked with an explicit stack.
//!
//! ## N17: built-ins (14a) and mixed precedence (14b)
//!
//! * **14a, conversion built-ins** (`lo hi widen digit`) live in the global
//!   function namespace.  `collect` refuses a `fn`, `const` or `static` of that
//!   name (E11), `declare_local` refuses a local of that name (E12), a name used
//!   as a value is E09 because variable lookup never sees them, and
//!   `start_call` resolves a call to one of them (E07 arity, E08 argument type)
//!   when no user function has the name.  A built-in call is not an edge of the
//!   call graph.  Search for `N17-14A`.
//! * **14b, mixed precedence (E28)** is a property of the *shape* of the tree
//!   (which operator is a direct, unparenthesised child of which), not of any
//!   types, so [`check_mixed_precedence`] decides it in one linear scan over the
//!   whole expression arena before any typing.  That also covers literal-only
//!   expressions, which the typing walk never takes apart.  Search for
//!   `N17-14B`.

use std::collections::{BTreeSet, HashMap};

use crate::ast::*;
use crate::limits::*;
use crate::refusal::{Refusal, RefusalId};
use RefusalId::*;

type CResult<T> = Result<T, Refusal>;

/// A program that passed every check of NIB00 (E01 to E28).  Input to `run`.
#[derive(Debug)]
pub struct TypedProgram {
    pub(crate) exprs: Vec<Expr>,
    pub(crate) globals: Vec<Global>,
    pub(crate) fns: Vec<Function>,
    pub(crate) main: usize,
    /// For each function, the number of edges on the longest call path that
    /// starts at it (0 for a function that calls nothing).  The graph is
    /// acyclic, so this is well defined for every function, reachable from
    /// `main` or not.  `run` needs only `depths[main] <= 2` (proved by E16);
    /// `call` uses it to refuse starting inside a deep dead chain.
    pub(crate) depths: Vec<usize>,
}

impl TypedProgram {
    /// Names of all functions, in declaration order.
    pub fn function_names(&self) -> Vec<&str> {
        self.fns.iter().map(|f| f.name.as_str()).collect()
    }

    /// Names and types of all statics, in declaration order.
    pub fn statics(&self) -> Vec<(&str, Ty)> {
        self.globals
            .iter()
            .filter(|g| !g.is_const)
            .map(|g| (g.name.as_str(), g.ty))
            .collect()
    }

    /// Parameter types and return type (`None` is void) of a function.
    pub fn signature(&self, name: &str) -> Option<(Vec<Ty>, Option<Ty>)> {
        self.fns
            .iter()
            .find(|f| f.name == name)
            .map(|f| (f.params.iter().map(|p| p.ty).collect(), f.ret))
    }
}

/// What a position expects of an expression (N1, "Step 1" and the id table).
#[derive(Clone, Copy, Debug)]
enum Want {
    /// A value of exactly this type; a mismatch is refused with this id.
    /// Used for initialisers and assignments (E02), conditions (E04), returns
    /// (E05), arguments (E08), and `&&`/`||`/`!` operands (E03).
    Value(Ty, RefusalId),
    /// The value of a `return` in a void function.  Always E05.
    VoidReturn,
    /// A value of any type; a literal-only expression defaults to `u8`.
    Any,
    /// An expression statement: like `Any`, but a void call is allowed.
    Statement,
}

/// One side of a binary operator after the checker looked at it.
#[derive(Clone, Copy)]
enum Side {
    /// Already typed (not literal-only).
    Typed(Ty),
    /// A literal-only subexpression still waiting for a type (an MLS).
    Lit(ExprId),
}

/// A result on the typing stack.
#[derive(Clone, Copy)]
enum Res {
    Ty(Ty),
    /// A void call (only under `Want::Statement`).
    Void,
    /// A literal-only operand still waiting for its sibling.
    Lit(ExprId),
}

/// A job on the typing work stack (see [`Checker::expr`]).
enum Work {
    Eval(ExprId, Want),
    Operand(ExprId),
    Combine(ExprId),
    BinFinish(ExprId, Want),
    NotFinish(ExprId, Want),
    BitNotFinish(ExprId, Want),
    CallFinish(ExprId, Want),
}

/// Pop an operand result as a [`Side`].  Operands never carry `Res::Void`
/// (`Want::Any` refuses a void call), so anything not a literal is a type.
fn pop_side(results: &mut Vec<Res>) -> Side {
    match results.pop() {
        Some(Res::Lit(m)) => Side::Lit(m),
        Some(Res::Ty(t)) => Side::Typed(t),
        _ => unreachable!("operand results are types or literal-only subtrees"),
    }
}

/// Pop a result that must be a type.
fn pop_side_ty(results: &mut Vec<Res>) -> Ty {
    match results.pop() {
        Some(Res::Ty(t)) => t,
        _ => unreachable!("this result is always a type"),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LocalKind {
    Param,
    Let,
    Loop,
}

#[derive(Clone, Copy)]
struct Local {
    slot: u32,
    ty: Ty,
    kind: LocalKind,
}

struct Sig {
    params: Vec<Ty>,
    ret: Option<Ty>,
}

struct Checker {
    exprs: Vec<Expr>,
    /// `fn` name -> index.
    fn_by_name: HashMap<String, usize>,
    /// `const`/`static` name -> index into `globals`.
    global_by_name: HashMap<String, usize>,
    globals: Vec<Global>,
    sigs: Vec<Sig>,
    // ---- per-function state ----
    scopes: Vec<HashMap<String, Local>>,
    nslots: u32,
    cur_fn: usize,
    edges: Vec<BTreeSet<usize>>,
    /// `Some(i)` while typing the initialiser of global `i` (N9).
    init_of: Option<usize>,
}

fn err(id: RefusalId, pos: u32, msg: impl Into<String>) -> Refusal {
    Refusal::new(id, msg, pos as usize)
}

/// The operator domain of N2 to N5: may `op` be applied to operands of type `t`?
fn in_domain(op: BinOp, t: Ty) -> bool {
    use BinOp::*;
    match op {
        // `+` and `+?` exist on u4, u8 and bcd (N2, N3).
        Add | AddSat => t != Ty::Bool,
        // Everything arithmetic or bitwise that is not on bcd (N3, N4).
        Sub | AddWrap | And | Or | Xor | Shl | Shr => matches!(t, Ty::U4 | Ty::U8),
        // `==` and `!=` accept all four types (N5).
        Eq | Ne => true,
        // Ordering comparisons: numbers and bcd, never bool (N5).  `&&` and
        // `||` never reach this function (`combine` handles them first); if
        // they did, "not a bool" is the right answer for them as well.
        Lt | Gt | Le | Ge | LogAnd | LogOr => t != Ty::Bool,
    }
}

fn is_comparison(op: BinOp) -> bool {
    use BinOp::*;
    matches!(op, Eq | Ne | Lt | Gt | Le | Ge)
}

/// N6 / N17 (14b): E28, mixed precedence.
///
/// The levels are 5 additive (`+ - +% +?`), 6 shift (`<< >>`) and 7 bitwise
/// (`& | ^`).  A binary node whose operator is on one of those levels is refused
/// when one of its two operands is an *unparenthesised* binary node on a
/// *different* one of the three levels.  Everything else is accepted:
///
/// | shape                      | verdict | why                                  |
/// |----------------------------|---------|--------------------------------------|
/// | `a + b - c`, `a & b \| c`  | accepted| same level                           |
/// | `(a + b) & c`, `a + (b & c)`| accepted| the child is parenthesised           |
/// | `~a & b`, `a + ~b`         | accepted| a unary child is not a binary level  |
/// | `a + b < c & d`            | accepted| the parent `<` is not one of the three|
/// | `a + b & c`, `a & b + c`   | E28     | levels 5 and 7                       |
/// | `a << 1 + b`, `a & b << 1` | E28     | levels 6 and 5, 7 and 6              |
///
/// Only *direct* children matter: `a + (b * ...)` style nesting through some
/// other operator (`a + b < c & d` again) is never a parent/child pair of two
/// of the three levels.  Because the arena stores every expression node once, a
/// plain loop over it visits every parent/child pair without recursion.
fn check_mixed_precedence(exprs: &[Expr]) -> CResult<()> {
    for e in exprs {
        let ExprKind::Bin(op, l, r) = e.kind else {
            continue;
        };
        let Some(level) = mixable_level(op) else {
            continue;
        };
        for child in [l, r] {
            let c = &exprs[child as usize];
            if c.parens {
                continue;
            }
            if let ExprKind::Bin(cop, _, _) = c.kind {
                if mixable_level(cop).is_some_and(|cl| cl != level) {
                    return Err(err(
                        E28MixedPrecedence,
                        e.pos,
                        "operators of the additive, shift and bitwise levels cannot be \
                         mixed without parentheses",
                    ));
                }
            }
        }
    }
    Ok(())
}

/// Check a parsed program.
pub(crate) fn check_program(prog: crate::ast::Program) -> CResult<TypedProgram> {
    let crate::ast::Program { exprs, items } = prog;
    let mut c = Checker {
        exprs,
        fn_by_name: HashMap::new(),
        global_by_name: HashMap::new(),
        globals: Vec::new(),
        sigs: Vec::new(),
        scopes: Vec::new(),
        nslots: 0,
        cur_fn: 0,
        edges: Vec::new(),
        init_of: None,
    };

    // ---- 1. collect (E11, E20, E21, E17) --------------------------------
    // One global namespace for fn, const and static (N7).  The first
    // declaration of a name wins; a second of any kind is E11.
    let mut taken: HashMap<String, ()> = HashMap::new();
    let mut fns: Vec<Function> = Vec::new();
    for item in items {
        let (name, pos) = match &item {
            Item::Fn(f) => (f.name.clone(), f.pos),
            Item::Global(g) => (g.name.clone(), g.pos),
        };
        // N17-14A: the built-ins occupy the global function namespace, so a
        // user declaration of any kind with one of their names is E11.
        if Builtin::from_name(&name).is_some()
            || PortOp::from_name(&name).is_some()
            || taken.insert(name.clone(), ()).is_some()
        {
            return Err(err(
                E11DuplicateGlobal,
                pos,
                format!("`{name}` is declared twice"),
            ));
        }
        match item {
            Item::Fn(f) => {
                c.fn_by_name.insert(name, fns.len());
                c.sigs.push(Sig {
                    params: f.params.iter().map(|p| p.ty).collect(),
                    ret: f.ret,
                });
                fns.push(f);
            }
            Item::Global(g) => {
                c.global_by_name.insert(name, c.globals.len());
                c.globals.push(g);
            }
        }
    }

    // N11: exactly one `main` (two is E11, caught above), no parameters.
    let Some(&main) = c.fn_by_name.get("main") else {
        return Err(Refusal::no_pos(E20NoMain, "the program has no `main`"));
    };
    if !fns[main].params.is_empty() {
        return Err(err(
            E21MainSignature,
            fns[main].pos,
            "`main` takes no parameters",
        ));
    }

    // N12: statics total at most 256 nibbles (128 bytes).
    let nibbles: usize = c
        .globals
        .iter()
        .filter(|g| !g.is_const)
        .map(|g| g.ty.nibbles())
        .sum();
    if nibbles > 256 {
        return Err(Refusal::no_pos(
            E17StaticRam,
            format!("statics need {nibbles} nibbles; the limit is 256"),
        ));
    }

    // ---- 1b. mixed precedence (E28, N17 14b) -----------------------------
    // Syntactic, so decided before any typing: it wins over type errors in the
    // same program (single-violation programs, the only ones with a fixed id,
    // are unaffected).
    check_mixed_precedence(&c.exprs)?;

    // ---- 2. initialisers (N9) -------------------------------------------
    for gi in 0..c.globals.len() {
        let (ty, init) = (c.globals[gi].ty, c.globals[gi].init);
        c.init_of = Some(gi);
        c.expr(init, Want::Value(ty, E02TypeMismatch))?;
    }
    c.init_of = None;

    // ---- 3. function bodies (N7, N8, N10) -------------------------------
    c.edges = vec![BTreeSet::new(); fns.len()];
    for (fi, f) in fns.iter_mut().enumerate() {
        c.cur_fn = fi;
        let mut body = std::mem::take(&mut f.body);
        c.check_function(f, &mut body)?;
        f.body = body;
    }

    // ---- 4. call graph (E15, E16) ---------------------------------------
    let depths = c.check_call_graph(main, fns.len())?;

    Ok(TypedProgram {
        exprs: c.exprs,
        globals: c.globals,
        fns,
        main,
        depths,
    })
}

impl Checker {
    // =====================================================================
    // Functions and statements
    // =====================================================================

    fn check_function(&mut self, f: &mut Function, body: &mut [Stmt]) -> CResult<()> {
        self.scopes.clear();
        self.scopes.push(HashMap::new());
        self.nslots = 0;
        for p in &f.params {
            self.declare_local(&p.name, p.ty, LocalKind::Param, f.pos)?;
        }
        self.check_stmts(body, f.ret)?;
        // N10: every path of a non-void function must return.
        if f.ret.is_some() && !definitely_returns(body) {
            return Err(err(
                E06MissingReturn,
                f.pos,
                format!("function `{}` can finish without returning a value", f.name),
            ));
        }
        f.nslots = self.nslots;
        Ok(())
    }

    /// Declare a local in the innermost scope and give it the next frame slot.
    fn declare_local(&mut self, name: &str, ty: Ty, kind: LocalKind, pos: u32) -> CResult<u32> {
        // N7: a local may not take the name of a function, built-ins included
        // (N17-14A), nor repeat a name of its own scope.
        if self.fn_by_name.contains_key(name)
            || Builtin::from_name(name).is_some()
            || PortOp::from_name(name).is_some()
        {
            return Err(err(
                E12DuplicateLocal,
                pos,
                format!("local `{name}` has the name of a function"),
            ));
        }
        if self.scopes.last().is_some_and(|s| s.contains_key(name)) {
            return Err(err(
                E12DuplicateLocal,
                pos,
                format!("`{name}` is declared twice in one scope"),
            ));
        }
        if self.nslots as usize >= MAX_LOCALS {
            return Err(err(E27Limit, pos, format!("more than {MAX_LOCALS} locals")));
        }
        let slot = self.nslots;
        self.nslots += 1;
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name.to_string(), Local { slot, ty, kind });
        }
        Ok(slot)
    }

    fn check_stmts(&mut self, stmts: &mut [Stmt], ret: Option<Ty>) -> CResult<()> {
        for s in stmts.iter_mut() {
            self.check_stmt(s, ret)?;
        }
        Ok(())
    }

    /// One statement.  Only dispatches: each kind has its own small function so
    /// that the recursive path (`check_stmt` -> `check_if` -> `check_stmts` ->
    /// `check_stmt`) carries small debug-build frames, once per nesting level.
    fn check_stmt(&mut self, s: &mut Stmt, ret: Option<Ty>) -> CResult<()> {
        match s {
            Stmt::Let {
                name,
                ty,
                init,
                slot,
                pos,
            } => {
                // The initialiser is checked *before* the name is declared, so
                // `let x: u8 = x;` sees an outer `x` or is E09 (N7).
                self.expr(*init, Want::Value(*ty, E02TypeMismatch))?;
                *slot = self.declare_local(name, *ty, LocalKind::Let, *pos)?;
                Ok(())
            }
            Stmt::Assign {
                name,
                value,
                var,
                pos,
            } => self.check_assign(name, *value, var, *pos),
            Stmt::Return { value } => {
                match ret {
                    Some(t) => self.expr(*value, Want::Value(t, E05ReturnType))?,
                    None => self.expr(*value, Want::VoidReturn)?,
                };
                Ok(())
            }
            Stmt::For {
                name,
                ty,
                lo,
                hi,
                slot,
                body,
                pos,
            } => self.check_for(name, *ty, [*lo, *hi], slot, body, *pos, ret),
            Stmt::If {
                cond,
                then_block,
                else_block,
            } => self.check_if(*cond, then_block, else_block.as_deref_mut(), ret),
            Stmt::Expr { value } => self.check_expr_stmt(*value),
        }
    }

    fn check_assign(&mut self, name: &str, value: ExprId, var: &mut Var, pos: u32) -> CResult<()> {
        // Variables only: a function name is E09 here (N7).
        let Some((v, ty, kind)) = self.lookup_var(name) else {
            return Err(err(E09UnknownName, pos, format!("unknown name `{name}`")));
        };
        match kind {
            VarKind::Const => return Err(err(E13AssignConst, pos, format!("`{name}` is a const"))),
            VarKind::Local(LocalKind::Loop) => {
                return Err(err(
                    E14AssignLoopVar,
                    pos,
                    format!("`{name}` is a `for` variable"),
                ))
            }
            _ => {}
        }
        *var = v;
        self.expr(value, Want::Value(ty, E02TypeMismatch))?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn check_for(
        &mut self,
        name: &str,
        ty: Ty,
        bounds: [ExprId; 2],
        slot: &mut u32,
        body: &mut [Stmt],
        pos: u32,
        ret: Option<Ty>,
    ) -> CResult<()> {
        // N8: a `bool` loop variable is the only violation; the bounds are not
        // looked at.
        if ty == Ty::Bool {
            return Err(err(E19ForVarType, pos, "a `for` variable cannot be bool"));
        }
        // Bounds are typed T (literals by N1) in the *outer* scope, so the loop
        // variable is not visible in them.
        for b in bounds {
            self.expr(b, Want::Value(ty, E02TypeMismatch))?;
            if !self.is_constant(b) {
                return Err(err(
                    E18ForBoundNonconst,
                    self.exprs[b as usize].pos,
                    "a `for` bound must be a constant expression",
                ));
            }
        }
        // The loop variable lives in the top scope of its own body block,
        // together with the body's top-level `let`s (N7).
        self.scopes.push(HashMap::new());
        let r = self
            .declare_local(name, ty, LocalKind::Loop, pos)
            .and_then(|sl| {
                *slot = sl;
                self.check_stmts(body, ret)
            });
        self.scopes.pop();
        r
    }

    fn check_if(
        &mut self,
        cond: ExprId,
        then_block: &mut [Stmt],
        else_block: Option<&mut [Stmt]>,
        ret: Option<Ty>,
    ) -> CResult<()> {
        self.expr(cond, Want::Value(Ty::Bool, E04ConditionNotBool))?;
        self.scopes.push(HashMap::new());
        let r = self.check_stmts(then_block, ret);
        self.scopes.pop();
        r?;
        if let Some(eb) = else_block {
            self.scopes.push(HashMap::new());
            let r = self.check_stmts(eb, ret);
            self.scopes.pop();
            r?;
        }
        Ok(())
    }

    fn check_expr_stmt(&mut self, value: ExprId) -> CResult<()> {
        let t = self.expr(value, Want::Statement)?;
        // NIB00 0.2.3: a void call is only a statement when written as one.
        // `(g());` parenthesises it into a value position.
        let e = &self.exprs[value as usize];
        if t.is_none() && e.parens {
            return Err(err(
                E23VoidValue,
                e.pos,
                "a parenthesised void call is not a statement",
            ));
        }
        Ok(())
    }

    // =====================================================================
    // Names
    // =====================================================================

    /// Resolve a name among *variables only* (N7, two namespaces): locals from
    /// the innermost scope outwards, then globals.
    fn lookup_var(&self, name: &str) -> Option<(Var, Ty, VarKind)> {
        for scope in self.scopes.iter().rev() {
            if let Some(l) = scope.get(name) {
                return Some((Var::Local(l.slot), l.ty, VarKind::Local(l.kind)));
            }
        }
        let &gi = self.global_by_name.get(name)?;
        let g = &self.globals[gi];
        let kind = if g.is_const {
            VarKind::Const
        } else {
            VarKind::Static
        };
        Some((Var::Global(gi as u32), g.ty, kind))
    }

    /// A constant expression (N1): literals, `true`/`false`, `const` names and
    /// operators over them.  Run after typing, so names are resolved.
    fn is_constant(&self, root: ExprId) -> bool {
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            match &self.exprs[id as usize].kind {
                ExprKind::Int(_) | ExprKind::Bool(_) => {}
                ExprKind::Name { var, .. } => match var {
                    Var::Global(g) if self.globals[*g as usize].is_const => {}
                    _ => return false,
                },
                ExprKind::Call { .. } => return false,
                ExprKind::Not(x) | ExprKind::BitNot(x) => stack.push(*x),
                ExprKind::Bin(_, l, r) => {
                    stack.push(*l);
                    stack.push(*r);
                }
            }
        }
        true
    }

    // =====================================================================
    // Expressions
    // =====================================================================

    /// Type expression `id` in a position that wants `want`.  Returns the type,
    /// or `None` for a void call (only possible under `Want::Statement`).
    ///
    /// ## An explicit work stack, not recursion
    ///
    /// The walk is a post-order traversal driven by a `Vec<Work>` of jobs and a
    /// `Vec<Res>` of results, so the host stack cost of typing does not grow
    /// with the nesting of the expression (a debug build overflowed a 2 MiB
    /// stack on a worst-case nest when this was recursive).  Every non-literal
    /// child's `Want` is fixed by its parent alone (`!` wants a bool, an
    /// argument wants its parameter type, an operator operand wants "any"), and
    /// literal-only operands are deferred to [`Checker::combine`], which is
    /// where N1's sibling rule needs both sides.  So a node needs nothing from
    /// its siblings until its own finishing job runs.
    ///
    /// Jobs are pushed in reverse so they pop in execution order; results are
    /// pushed as children finish and popped by the parent's finishing job.
    fn expr(&mut self, id: ExprId, want: Want) -> CResult<Option<Ty>> {
        let mut work: Vec<Work> = vec![Work::Eval(id, want)];
        let mut results: Vec<Res> = Vec::new();
        while let Some(job) = work.pop() {
            match job {
                Work::Eval(id, want) => self.eval_node(id, want, &mut work, &mut results)?,
                // An operator operand: a literal-only one waits for its sibling.
                Work::Operand(id) => {
                    if self.exprs[id as usize].lit {
                        results.push(Res::Lit(id));
                    } else {
                        work.push(Work::Eval(id, Want::Any));
                    }
                }
                Work::Combine(nid) => {
                    let right = pop_side(&mut results);
                    let left = pop_side(&mut results);
                    let op = match self.exprs[nid as usize].kind {
                        ExprKind::Bin(op, _, _) => op,
                        _ => unreachable!("Combine is only scheduled for binary nodes"),
                    };
                    let t = self.combine(nid, op, left, right)?;
                    self.exprs[nid as usize].ty = Some(t);
                    results.push(Res::Ty(t));
                }
                // The root of a binary chain: its type is already on the
                // results stack; apply what the position wants of it.
                Work::BinFinish(id, want) => {
                    let t = pop_side_ty(&mut results);
                    self.finish(id, Some(t), want, &mut results)?;
                }
                Work::NotFinish(id, want) => {
                    results.pop(); // the operand was checked to be a bool
                    self.finish(id, Some(Ty::Bool), want, &mut results)?;
                }
                Work::BitNotFinish(id, want) => {
                    let t = pop_side_ty(&mut results);
                    if !matches!(t, Ty::U4 | Ty::U8) {
                        let pos = self.exprs[id as usize].pos;
                        return Err(err(E03OperatorType, pos, "`~` needs a u4 or u8 operand"));
                    }
                    self.finish(id, Some(t), want, &mut results)?;
                }
                Work::CallFinish(id, want) => {
                    let (fi, ret) = self.finish_call(id, &mut results);
                    // A built-in is not a call-graph edge (N10, N17).
                    if let Some(fi) = fi {
                        self.edges[self.cur_fn].insert(fi);
                    }
                    self.finish(id, ret, want, &mut results)?;
                }
            }
        }
        Ok(match results.pop() {
            Some(Res::Ty(t)) => Some(t),
            _ => None,
        })
    }

    /// Start typing one node: finish it at once if it is a leaf, otherwise
    /// schedule its children and its finishing job.
    fn eval_node(
        &mut self,
        id: ExprId,
        want: Want,
        work: &mut Vec<Work>,
        results: &mut Vec<Res>,
    ) -> CResult<()> {
        let pos = self.exprs[id as usize].pos;

        // A literal-only subexpression: N1 steps 1 to 3.
        if self.exprs[id as usize].lit {
            let t = match want {
                Want::Value(Ty::Bool, eid) => {
                    // No integer type: refused with the position's id, and no
                    // token is range-checked.
                    return Err(err(eid, pos, "a number where a bool is required"));
                }
                Want::Value(t, _) => t,
                Want::VoidReturn => {
                    return Err(err(E05ReturnType, pos, "a void function returns no value"));
                }
                // Default rule: u8 (an expression statement, or a comparison
                // whose two operands are both literal-only).
                Want::Any | Want::Statement => Ty::U8,
            };
            self.type_mls(id, t)?;
            results.push(Res::Ty(t));
            return Ok(());
        }

        match &self.exprs[id as usize].kind {
            ExprKind::Bool(_) => self.finish(id, Some(Ty::Bool), want, results),
            // Integer literals are always literal-only and never get here; the
            // arm exists so the match is exhaustive and answers sensibly.
            ExprKind::Int(_) => self.finish(id, Some(Ty::U8), want, results),
            ExprKind::Name { name, .. } => {
                let name = name.clone();
                let Some((v, ty, kind)) = self.lookup_var(&name) else {
                    return Err(err(E09UnknownName, pos, format!("unknown name `{name}`")));
                };
                if let Some(gi) = self.init_of {
                    // N9: only consts declared earlier may be used here.
                    let ok =
                        matches!(v, Var::Global(g) if (g as usize) < gi) && kind == VarKind::Const;
                    if !ok {
                        return Err(err(
                            E24NonconstInit,
                            pos,
                            format!("`{name}` is not an earlier const"),
                        ));
                    }
                }
                if let ExprKind::Name { var, .. } = &mut self.exprs[id as usize].kind {
                    *var = v;
                }
                self.finish(id, Some(ty), want, results)
            }
            ExprKind::Call { .. } => {
                let args = self.start_call(id)?;
                work.push(Work::CallFinish(id, want));
                // Arguments are typed in order; each must be exactly the
                // parameter type (E08).  Pushed last-first so the first pops first.
                for (a, p) in args.into_iter().rev() {
                    work.push(Work::Eval(a, Want::Value(p, E08ArgType)));
                }
                Ok(())
            }
            // `!` takes a bool.  The operand is checked as "a bool value, else
            // E03", which also makes `!5` and `!x` (x a number) E03 (N5).
            ExprKind::Not(x) => {
                let x = *x;
                work.push(Work::NotFinish(id, want));
                work.push(Work::Eval(x, Want::Value(Ty::Bool, E03OperatorType)));
                Ok(())
            }
            // A non-literal `~e` has a non-literal operand.
            ExprKind::BitNot(x) => {
                let x = *x;
                work.push(Work::BitNotFinish(id, want));
                work.push(Work::Eval(x, Want::Any));
                Ok(())
            }
            ExprKind::Bin(..) => {
                // Follow the left spine with a loop; a literal-only left child
                // ends it (it is an MLS and becomes a deferred operand).
                let mut spine: Vec<(ExprId, ExprId)> = Vec::new(); // (node, right)
                let mut cur = id;
                loop {
                    let n = &self.exprs[cur as usize];
                    match n.kind {
                        ExprKind::Bin(_, l, r) if !n.lit => {
                            spine.push((cur, r));
                            cur = l;
                        }
                        _ => break,
                    }
                }
                // Execution order: leaf, then for each node bottom-up its right
                // operand and its combine, then the root's finish.
                work.push(Work::BinFinish(id, want));
                for &(nid, r) in &spine {
                    work.push(Work::Combine(nid));
                    work.push(Work::Operand(r));
                }
                work.push(Work::Operand(cur));
                Ok(())
            }
        }
    }

    /// Apply what a position wants to a node whose own type is `ty`, record the
    /// type, and push the result.  This is the tail of N1's id precedence: a
    /// void call is E23 in every value position, and a wrong type is refused
    /// with the id the position gives.
    fn finish(
        &mut self,
        id: ExprId,
        ty: Option<Ty>,
        want: Want,
        results: &mut Vec<Res>,
    ) -> CResult<()> {
        let pos = self.exprs[id as usize].pos;
        self.exprs[id as usize].ty = ty;
        match (want, ty) {
            (Want::Statement, None) => results.push(Res::Void),
            (_, None) => return Err(err(E23VoidValue, pos, "a void call has no value")),
            (Want::Value(t, eid), Some(x)) => {
                if x != t {
                    return Err(err(
                        eid,
                        pos,
                        format!("expected {}, found {}", t.name(), x.name()),
                    ));
                }
                results.push(Res::Ty(x));
            }
            (Want::VoidReturn, Some(_)) => {
                return Err(err(E05ReturnType, pos, "a void function returns no value"));
            }
            (Want::Any | Want::Statement, Some(x)) => results.push(Res::Ty(x)),
        }
        Ok(())
    }

    /// The checks of a call that come before its arguments are typed.  Returns
    /// each argument with its parameter type.
    fn start_call(&mut self, id: ExprId) -> CResult<Vec<(ExprId, Ty)>> {
        let pos = self.exprs[id as usize].pos;
        let (name, args) = match &self.exprs[id as usize].kind {
            ExprKind::Call { name, args, .. } => (name.clone(), args.clone()),
            _ => unreachable!("start_call is only called on calls"),
        };
        // N9: a call is never constant, whatever it calls (even `main()` or a
        // function that does not exist): E24 in every initialiser.
        if self.init_of.is_some() {
            return Err(err(
                E24NonconstInit,
                pos,
                "a call cannot appear in a const or static initialiser",
            ));
        }
        // N17-14A: the built-ins `lo hi widen digit`.  No user function can have
        // one of these names (E11), so the order of the two lookups is not
        // observable.  Same call rules as any function: exactly one argument
        // (else E07), of exactly the parameter type (else E08, or E01 for a
        // literal that does not fit it).
        if let Some(b) = Builtin::from_name(&name) {
            if args.len() != 1 {
                return Err(err(
                    E07Arity,
                    pos,
                    format!("`{name}` takes 1 argument, got {}", args.len()),
                ));
            }
            if let ExprKind::Call { callee, .. } = &mut self.exprs[id as usize].kind {
                *callee = b.callee_code();
            }
            return Ok(vec![(args[0], b.param())]);
        }
        // N18: the port built-ins.  Arity (E07), then the selector (E29): it
        // names a port, so only an in-range literal will do.  The arguments are
        // then typed `u4`, which the checked selector always satisfies.
        if let Some(port) = PortOp::from_name(&name) {
            if args.len() != port.arity() {
                return Err(err(
                    E07Arity,
                    pos,
                    format!(
                        "`{name}` takes {} arguments, got {}",
                        port.arity(),
                        args.len()
                    ),
                ));
            }
            let selector = &self.exprs[args[0] as usize];
            if !matches!(selector.kind, ExprKind::Int(n) if n <= port.max_selector()) {
                return Err(err(
                    E29PortSelector,
                    selector.pos,
                    format!(
                        "the port of `{name}` must be an integer literal from 0 to {}",
                        port.max_selector()
                    ),
                ));
            }
            if let ExprKind::Call { callee, .. } = &mut self.exprs[id as usize].kind {
                *callee = port.callee_code();
            }
            return Ok(args.into_iter().map(|a| (a, Ty::U4)).collect());
        }
        // Functions only: a const or static called like a function is E10 (N7).
        let Some(&fi) = self.fn_by_name.get(&name) else {
            return Err(err(
                E10UnknownFunction,
                pos,
                format!("unknown function `{name}`"),
            ));
        };
        // N10: any call of `main`, from anywhere, is E22.
        if name == "main" {
            return Err(err(E22CallMain, pos, "`main` cannot be called"));
        }
        let params = &self.sigs[fi].params;
        if args.len() != params.len() {
            return Err(err(
                E07Arity,
                pos,
                format!(
                    "`{name}` takes {} arguments, got {}",
                    params.len(),
                    args.len()
                ),
            ));
        }
        if let ExprKind::Call { callee, .. } = &mut self.exprs[id as usize].kind {
            *callee = fi as u32;
        }
        Ok(args.into_iter().zip(params.iter().copied()).collect())
    }

    /// After a call's arguments: discard their results and report the callee
    /// and its return type.
    fn finish_call(&mut self, id: ExprId, results: &mut Vec<Res>) -> (Option<usize>, Option<Ty>) {
        let (callee, nargs) = match &self.exprs[id as usize].kind {
            ExprKind::Call { callee, args, .. } => (*callee, args.len()),
            _ => unreachable!("CallFinish is only scheduled for calls"),
        };
        results.truncate(results.len() - nargs);
        if let Some(port) = PortOp::from_callee(callee) {
            return (None, port.ret());
        }
        match Builtin::from_callee(callee) {
            Some(b) => (None, Some(b.ret())),
            None => (Some(callee as usize), self.sigs[callee as usize].ret),
        }
    }

    /// Decide the type of `op` applied to two sides, applying the id precedence
    /// of N1: operator domain before operand pair, sibling typing for literals.
    fn combine(&mut self, nid: ExprId, op: BinOp, left: Side, right: Side) -> CResult<Ty> {
        let pos = self.exprs[nid as usize].pos;

        // `&&` and `||` take two bools.  A number on either side, literal or
        // not, is an operator-domain error (E03), never E02 (N5).
        if matches!(op, BinOp::LogAnd | BinOp::LogOr) {
            for side in [left, right] {
                match side {
                    Side::Typed(Ty::Bool) => {}
                    _ => {
                        return Err(err(
                            E03OperatorType,
                            pos,
                            "`&&` and `||` take two bool operands",
                        ))
                    }
                }
            }
            return Ok(Ty::Bool);
        }

        let operand_ty = match (left, right) {
            (Side::Typed(a), Side::Typed(b)) => {
                // Domain of each operand first (E03), then the pair (E02).
                for t in [a, b] {
                    if !in_domain(op, t) {
                        return Err(err(
                            E03OperatorType,
                            pos,
                            format!("operator not defined on {}", t.name()),
                        ));
                    }
                }
                if a != b {
                    return Err(err(
                        E02TypeMismatch,
                        pos,
                        format!("operands differ: {} and {}", a.name(), b.name()),
                    ));
                }
                a
            }
            // One literal-only operand: it takes the type of its sibling (N1
            // rule 1) after the sibling passed the operator's domain.
            (Side::Typed(t), Side::Lit(m)) | (Side::Lit(m), Side::Typed(t)) => {
                if !in_domain(op, t) {
                    return Err(err(
                        E03OperatorType,
                        pos,
                        format!("operator not defined on {}", t.name()),
                    ));
                }
                // `==` and `!=` accept bool, but an integer literal is not one:
                // an operand-pair mismatch, E02 (N1 derived table).
                if t == Ty::Bool {
                    return Err(err(E02TypeMismatch, pos, "a number compared with a bool"));
                }
                self.type_mls(m, t)?;
                t
            }
            // Two literal-only operands: only a comparison gets here (an
            // arithmetic node of two literal-only operands is itself
            // literal-only).  Neither gives the other a type: both default to
            // u8 (N1 rule 3).
            (Side::Lit(l), Side::Lit(r)) => {
                self.type_mls(l, Ty::U8)?;
                self.type_mls(r, Ty::U8)?;
                Ty::U8
            }
        };
        Ok(if is_comparison(op) {
            Ty::Bool
        } else {
            operand_ty
        })
    }

    /// N1 steps 2 and 3 for a literal-only subtree: give type `t` to every node
    /// of it, check each operator is defined on `t` (E03, e.g. `~0` as bcd) and
    /// each literal token fits `t` (E01).  Iterative: a literal-only chain may
    /// be as long as the operator limit.
    fn type_mls(&mut self, root: ExprId, t: Ty) -> CResult<()> {
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            let node = &mut self.exprs[id as usize];
            node.ty = Some(t);
            let pos = node.pos;
            match node.kind {
                ExprKind::Int(v) => {
                    if v > u64::from(t.max()) {
                        return Err(err(
                            E01LiteralRange,
                            pos,
                            format!("literal {} does not fit {}", saturated(v), t.name()),
                        ));
                    }
                }
                ExprKind::BitNot(x) => {
                    if !matches!(t, Ty::U4 | Ty::U8) {
                        return Err(err(E03OperatorType, pos, "`~` is not defined on bcd"));
                    }
                    stack.push(x);
                }
                ExprKind::Bin(op, l, r) => {
                    if !in_domain(op, t) {
                        return Err(err(
                            E03OperatorType,
                            pos,
                            format!("operator not defined on {}", t.name()),
                        ));
                    }
                    // Push right first so the left operand is examined first.
                    stack.push(r);
                    stack.push(l);
                }
                // Literal-only subtrees contain nothing else.
                _ => unreachable!("a literal-only subtree holds only literals, ~ and operators"),
            }
        }
        Ok(())
    }

    // =====================================================================
    // Call graph (N10)
    // =====================================================================

    fn check_call_graph(&self, main: usize, n: usize) -> CResult<Vec<usize>> {
        // Iterative depth-first search with three colours.  `order` collects
        // functions in post-order (callees before callers).
        let adj: Vec<Vec<usize>> = self
            .edges
            .iter()
            .map(|s| s.iter().copied().collect())
            .collect();
        let mut colour = vec![0u8; n]; // 0 white, 1 on the stack, 2 done
        let mut order: Vec<usize> = Vec::with_capacity(n);
        for start in 0..n {
            if colour[start] != 0 {
                continue;
            }
            let mut stack: Vec<(usize, usize)> = vec![(start, 0)];
            colour[start] = 1;
            while let Some(&mut (f, ref mut next)) = stack.last_mut() {
                if *next < adj[f].len() {
                    let g = adj[f][*next];
                    *next += 1;
                    match colour[g] {
                        0 => {
                            colour[g] = 1;
                            stack.push((g, 0));
                        }
                        // A back edge: any cycle, reachable from `main` or not,
                        // is E15 (N10), and then E16 is not reported.
                        1 => {
                            return Err(Refusal::no_pos(E15Recursion, "the call graph has a cycle"))
                        }
                        _ => {}
                    }
                } else {
                    colour[f] = 2;
                    order.push(f);
                    stack.pop();
                }
            }
        }
        // Longest path in edges from each function, callees first.
        let mut longest = vec![0usize; n];
        for &f in &order {
            longest[f] = adj[f].iter().map(|&g| longest[g] + 1).max().unwrap_or(0);
        }
        if longest[main] > 2 {
            return Err(Refusal::no_pos(
                E16CallDepth,
                format!("call depth {} exceeds 2", longest[main]),
            ));
        }
        Ok(longest)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum VarKind {
    Const,
    Static,
    Local(LocalKind),
}

/// Printable form of a saturated literal value.
fn saturated(v: u64) -> String {
    if v == u64::MAX {
        "(too large)".to_string()
    } else {
        v.to_string()
    }
}

/// N10: a statement list *definitely returns* if one of its statements is a
/// `return`, or an `if` with an `else` whose two blocks both definitely
/// return.  A `for` never counts.  The rule is purely syntactic.
fn definitely_returns(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|s| match s {
        Stmt::Return { .. } => true,
        Stmt::If {
            then_block,
            else_block: Some(eb),
            ..
        } => definitely_returns(then_block) && definitely_returns(eb),
        _ => false,
    })
}
