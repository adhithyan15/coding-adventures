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
//! ## N17 extension points (not implemented)
//!
//! * **14a, conversion built-ins** (`lo hi widen digit`): they would be
//!   resolved in [`Checker::call_expr`] after user functions, be added to the
//!   global function namespace in `collect`, and be refused as local names in
//!   `declare_local`.  Search for `N17-14A`.
//! * **14b, mixed precedence (E28)**: it needs the `parens` flag on each
//!   expression, which the parser already records.  The rule would be a check
//!   in [`Checker::combine`].  Search for `N17-14B`.

use std::collections::{BTreeSet, HashMap};

use crate::ast::*;
use crate::limits::*;
use crate::refusal::{Refusal, RefusalId};
use RefusalId::*;

type CResult<T> = Result<T, Refusal>;

/// A program that passed every check of NIB00 (E01 to E27).  Input to `run`.
#[derive(Debug)]
pub struct TypedProgram {
    pub(crate) exprs: Vec<Expr>,
    pub(crate) globals: Vec<Global>,
    pub(crate) fns: Vec<Function>,
    pub(crate) main: usize,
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
        // N17-14A: a built-in's name would be pre-seeded into `taken` here.
        if taken.insert(name.clone(), ()).is_some() {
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
    c.check_call_graph(main, fns.len())?;

    Ok(TypedProgram {
        exprs: c.exprs,
        globals: c.globals,
        fns,
        main,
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
        // N7: a local may not take the name of a function (N17-14A would add
        // the built-ins to this test), nor repeat a name of its own scope.
        if self.fn_by_name.contains_key(name) {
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
            }
            Stmt::Assign {
                name,
                value,
                var,
                pos,
            } => {
                // Variables only: a function name is E09 here (N7).
                let Some((v, ty, kind)) = self.lookup_var(name) else {
                    return Err(err(E09UnknownName, *pos, format!("unknown name `{name}`")));
                };
                match kind {
                    VarKind::Const => {
                        return Err(err(E13AssignConst, *pos, format!("`{name}` is a const")))
                    }
                    VarKind::Local(LocalKind::Loop) => {
                        return Err(err(
                            E14AssignLoopVar,
                            *pos,
                            format!("`{name}` is a `for` variable"),
                        ))
                    }
                    _ => {}
                }
                *var = v;
                self.expr(*value, Want::Value(ty, E02TypeMismatch))?;
            }
            Stmt::Return { value, .. } => match ret {
                Some(t) => {
                    self.expr(*value, Want::Value(t, E05ReturnType))?;
                }
                None => {
                    self.expr(*value, Want::VoidReturn)?;
                }
            },
            Stmt::For {
                name,
                ty,
                lo,
                hi,
                slot,
                body,
                pos,
            } => {
                // N8: a `bool` loop variable is the only violation; the bounds
                // are not looked at.
                if *ty == Ty::Bool {
                    return Err(err(E19ForVarType, *pos, "a `for` variable cannot be bool"));
                }
                // Bounds are typed T (literals by N1) in the *outer* scope, so
                // the loop variable is not visible in them.
                for b in [*lo, *hi] {
                    self.expr(b, Want::Value(*ty, E02TypeMismatch))?;
                    if !self.is_constant(b) {
                        return Err(err(
                            E18ForBoundNonconst,
                            self.exprs[b as usize].pos,
                            "a `for` bound must be a constant expression",
                        ));
                    }
                }
                // The loop variable lives in the top scope of its own body
                // block, together with the body's top-level `let`s (N7).
                self.scopes.push(HashMap::new());
                let r = self
                    .declare_local(name, *ty, LocalKind::Loop, *pos)
                    .and_then(|sl| {
                        *slot = sl;
                        self.check_stmts(body, ret)
                    });
                self.scopes.pop();
                r?;
            }
            Stmt::If {
                cond,
                then_block,
                else_block,
                ..
            } => {
                self.expr(*cond, Want::Value(Ty::Bool, E04ConditionNotBool))?;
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
            }
            Stmt::Expr { value, .. } => {
                self.expr(*value, Want::Statement)?;
            }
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
    fn expr(&mut self, id: ExprId, want: Want) -> CResult<Option<Ty>> {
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
            return Ok(Some(t));
        }

        let ty = self.expr_nonlit(id)?;
        self.exprs[id as usize].ty = ty;

        match (want, ty) {
            (Want::Statement, _) => Ok(ty),
            // N1: a void call is E23 in every value position.
            (_, None) => Err(err(E23VoidValue, pos, "a void call has no value")),
            (Want::Value(t, eid), Some(x)) => {
                if x == t {
                    Ok(ty)
                } else {
                    Err(err(
                        eid,
                        pos,
                        format!("expected {}, found {}", t.name(), x.name()),
                    ))
                }
            }
            (Want::VoidReturn, Some(_)) => {
                Err(err(E05ReturnType, pos, "a void function returns no value"))
            }
            (Want::Any, Some(_)) => Ok(ty),
        }
    }

    /// Type an operand that must have a value of any type.  `Want::Any`
    /// already refuses a void call (E23), so the `None` case cannot happen;
    /// it is mapped to the same refusal rather than to a panic.
    fn value(&mut self, id: ExprId) -> CResult<Ty> {
        let pos = self.exprs[id as usize].pos;
        self.expr(id, Want::Any)?
            .ok_or_else(|| err(E23VoidValue, pos, "a void call has no value"))
    }

    /// A node that is not literal-only.
    fn expr_nonlit(&mut self, id: ExprId) -> CResult<Option<Ty>> {
        let pos = self.exprs[id as usize].pos;
        // Pull out what we need so the arena can be mutated below.
        enum Shape {
            Constant(Ty),
            Name(String),
            Call,
            Not(ExprId),
            BitNot(ExprId),
            Bin,
        }
        let shape = match &self.exprs[id as usize].kind {
            // Integer literals are always literal-only and never get here; the
            // arm exists so the match is exhaustive and answers sensibly.
            ExprKind::Bool(_) => Shape::Constant(Ty::Bool),
            ExprKind::Int(_) => Shape::Constant(Ty::U8),
            ExprKind::Name { name, .. } => Shape::Name(name.clone()),
            ExprKind::Call { .. } => Shape::Call,
            ExprKind::Not(x) => Shape::Not(*x),
            ExprKind::BitNot(x) => Shape::BitNot(*x),
            ExprKind::Bin(..) => Shape::Bin,
        };
        match shape {
            Shape::Constant(t) => Ok(Some(t)),
            Shape::Name(name) => {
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
                Ok(Some(ty))
            }
            Shape::Call => self.call_expr(id),
            // `!` takes a bool.  The operand is checked as "a bool value, else
            // E03", which also makes `!5` and `!x` (x a number) E03 (N5).
            Shape::Not(x) => {
                self.expr(x, Want::Value(Ty::Bool, E03OperatorType))?;
                Ok(Some(Ty::Bool))
            }
            // A non-literal `~e` has a non-literal operand.
            Shape::BitNot(x) => {
                let t = self.expr(x, Want::Any)?;
                match t {
                    Some(t @ (Ty::U4 | Ty::U8)) => Ok(Some(t)),
                    _ => Err(err(E03OperatorType, pos, "`~` needs a u4 or u8 operand")),
                }
            }
            Shape::Bin => self.bin_chain(id),
        }
    }

    fn call_expr(&mut self, id: ExprId) -> CResult<Option<Ty>> {
        let pos = self.exprs[id as usize].pos;
        let (name, args) = match &self.exprs[id as usize].kind {
            ExprKind::Call { name, args, .. } => (name.clone(), args.clone()),
            _ => unreachable!("call_expr is only called on calls"),
        };
        // N9: a call is never constant.
        if self.init_of.is_some() {
            return Err(err(
                E24NonconstInit,
                pos,
                "a call cannot appear in a const or static initialiser",
            ));
        }
        // N17-14A: the built-ins `lo hi widen digit` would be resolved here.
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
        let (params, ret) = (self.sigs[fi].params.clone(), self.sigs[fi].ret);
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
        // Arguments are typed in order; each must be exactly the parameter type
        // (E08), and a void call as an argument is E23 (checked inside `expr`).
        for (a, p) in args.iter().zip(params.iter()) {
            self.expr(*a, Want::Value(*p, E08ArgType))?;
        }
        self.edges[self.cur_fn].insert(fi);
        if let ExprKind::Call { callee, .. } = &mut self.exprs[id as usize].kind {
            *callee = fi as u32;
        }
        Ok(ret)
    }

    /// Type a chain of binary operators without recursing down its left spine.
    ///
    /// `a + b + c + d` is `(((a + b) + c) + d)`.  We walk down the left edge
    /// collecting the nodes, type the leftmost operand, then combine upwards.
    /// A literal-only left child ends the walk (it is an MLS and becomes a
    /// [`Side::Lit`]).
    fn bin_chain(&mut self, top: ExprId) -> CResult<Option<Ty>> {
        let mut spine: Vec<ExprId> = Vec::new();
        let mut cur = top;
        loop {
            let n = &self.exprs[cur as usize];
            match n.kind {
                ExprKind::Bin(_, l, _) if !n.lit => {
                    spine.push(cur);
                    cur = l;
                }
                _ => break,
            }
        }
        let mut left = if self.exprs[cur as usize].lit {
            Side::Lit(cur)
        } else {
            // `Want::Any` rejects a void call here (E23): `g() + 1` is E23 and
            // the literal is not reported (N1).
            Side::Typed(self.value(cur)?)
        };
        let mut result = None;
        for &nid in spine.iter().rev() {
            let (op, r) = match self.exprs[nid as usize].kind {
                ExprKind::Bin(op, _, r) => (op, r),
                _ => unreachable!("the spine holds only binary nodes"),
            };
            let right = if self.exprs[r as usize].lit {
                Side::Lit(r)
            } else {
                Side::Typed(self.value(r)?)
            };
            let t = self.combine(nid, op, left, right)?;
            self.exprs[nid as usize].ty = Some(t);
            left = Side::Typed(t);
            result = Some(t);
        }
        Ok(result)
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

        // N17-14B: the mixed-precedence rule (E28) would be checked here.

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

    fn check_call_graph(&self, main: usize, n: usize) -> CResult<()> {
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
        Ok(())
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
