//! A hand-written recursive-descent parser for Nib (NIB00 grammar, section
//! "Grammar Reference"), plus the token-level E25 scan of section N13.
//!
//! ## Why not `nib-parser`?
//!
//! `nib-parser` is generated from `nib.grammar`; the NIB00 "Implementation
//! status" table records that it still accepts `while`, `*`, `/` and `print`
//! (S19) and that its lexer panics on bad bytes (S10).  Its AST is a generic
//! grammar tree whose parenthesised expressions were once mis-typed (S1).  An
//! independent oracle should not inherit any of that, and the whole grammar is
//! about 30 lines of EBNF, so a private parser is both smaller than adapting
//! theirs and fully under this crate's control (explicit nesting counter,
//! iterative operator chains, no panics).
//!
//! ## How hostile input is bounded
//!
//! * `depth` counts blocks, parentheses, prefix operators and call argument
//!   lists together.  Reaching `MAX_NESTING` is `E27`, so recursion is bounded.
//! * Binary operator chains are parsed with a loop (precedence climbing), so a
//!   chain of any length uses a constant number of stack frames.  The operator
//!   count per expression is also limited (`MAX_OPERATORS_PER_EXPR`).
//!
//! ## Precedence (N6), lowest to highest
//!
//! ```text
//! 1  ||          2  &&          3  == !=       4  < > <= >=
//! 5  + - +% +?   6  << >>       7  & | ^       8  ! ~ (prefix)
//! ```
//!
//! Note that `& | ^` bind tighter than `+` and shifts, unlike C.  All binary
//! levels are left-associative.

use crate::ast::*;
use crate::lexer::{Tk, Token};
use crate::limits::*;
use crate::refusal::{Refusal, RefusalId};

type PResult<T> = Result<T, Refusal>;

/// The E25 scan of N13.  It runs on the token stream, before parsing, so that
/// E25 wins over a plain syntax error (`return 2 *;` is E25).  The list is
/// closed: exactly these three things, nothing else.
pub(crate) fn scan_not_in_v1(src: &str, toks: &[Token]) -> Option<Refusal> {
    let mut brace_depth: usize = 0;
    for (i, t) in toks.iter().enumerate() {
        match t.kind {
            Tk::LBrace => brace_depth += 1,
            Tk::RBrace => brace_depth = brace_depth.saturating_sub(1),
            // Rule 2: any STAR, SLASH or PERCENT token, anywhere.
            Tk::Star | Tk::Slash | Tk::Percent => {
                return Some(Refusal::new(
                    RefusalId::E25NotInV1,
                    "`*`, `/` and `%` are not in Nib v1",
                    t.start as usize,
                ));
            }
            // Rule 1: `while` at the start of a statement, inside a function
            // body (previous token is `{`, `;` or `}`).
            Tk::While if brace_depth > 0 && i > 0 => {
                if matches!(toks[i - 1].kind, Tk::LBrace | Tk::Semi | Tk::RBrace) {
                    return Some(Refusal::new(
                        RefusalId::E25NotInV1,
                        "`while` is not in Nib v1",
                        t.start as usize,
                    ));
                }
            }
            // Rule 3: `let`, the name `mut`, then another name.
            Tk::Let => {
                if let (Some(a), Some(b)) = (toks.get(i + 1), toks.get(i + 2)) {
                    if a.kind == Tk::Name
                        && &src[a.start as usize..a.end as usize] == "mut"
                        && b.kind == Tk::Name
                    {
                        return Some(Refusal::new(
                            RefusalId::E25NotInV1,
                            "`let mut` is not in Nib v1",
                            t.start as usize,
                        ));
                    }
                }
            }
            _ => {}
        }
    }
    None
}

pub(crate) struct Parser<'s> {
    src: &'s str,
    toks: &'s [Token],
    pos: usize,
    depth: usize,
    ops: usize,
    exprs: Vec<Expr>,
}

/// Binary operator for a token with its precedence level (N6), if any.
fn binary_op(k: Tk) -> Option<(BinOp, u8)> {
    Some(match k {
        Tk::OrOr => (BinOp::LogOr, 1),
        Tk::AndAnd => (BinOp::LogAnd, 2),
        Tk::EqEq => (BinOp::Eq, 3),
        Tk::Ne => (BinOp::Ne, 3),
        Tk::Lt => (BinOp::Lt, 4),
        Tk::Gt => (BinOp::Gt, 4),
        Tk::Le => (BinOp::Le, 4),
        Tk::Ge => (BinOp::Ge, 4),
        Tk::Plus => (BinOp::Add, 5),
        Tk::Minus => (BinOp::Sub, 5),
        Tk::PlusWrap => (BinOp::AddWrap, 5),
        Tk::PlusSat => (BinOp::AddSat, 5),
        Tk::Shl => (BinOp::Shl, 6),
        Tk::Shr => (BinOp::Shr, 6),
        Tk::Amp => (BinOp::And, 7),
        Tk::Pipe => (BinOp::Or, 7),
        Tk::Caret => (BinOp::Xor, 7),
        _ => return None,
    })
}

pub(crate) fn parse(src: &str, toks: &[Token]) -> PResult<Program> {
    let mut p = Parser {
        src,
        toks,
        pos: 0,
        depth: 0,
        ops: 0,
        exprs: Vec::new(),
    };
    let mut items = Vec::new();
    let (mut n_fns, mut n_consts, mut n_statics) = (0usize, 0usize, 0usize);
    while p.pos < p.toks.len() {
        let item = p.top_decl()?;
        match &item {
            Item::Fn(_) => n_fns += 1,
            Item::Global(g) if g.is_const => n_consts += 1,
            Item::Global(_) => n_statics += 1,
        }
        if n_fns > MAX_FUNCTIONS
            || n_consts > MAX_GLOBALS_PER_KIND
            || n_statics > MAX_GLOBALS_PER_KIND
        {
            return Err(Refusal::no_pos(
                RefusalId::E27Limit,
                "too many functions, consts or statics",
            ));
        }
        items.push(item);
    }
    Ok(Program {
        exprs: p.exprs,
        items,
    })
}

impl<'s> Parser<'s> {
    // ---- token helpers -------------------------------------------------

    fn peek(&self) -> Option<Tk> {
        self.toks.get(self.pos).map(|t| t.kind)
    }

    fn peek_at(&self, ahead: usize) -> Option<Tk> {
        self.toks.get(self.pos + ahead).map(|t| t.kind)
    }

    /// Byte offset of the current token (or the end of the source).
    fn here(&self) -> usize {
        self.toks
            .get(self.pos)
            .map_or(self.src.len(), |t| t.start as usize)
    }

    fn syntax<T>(&self, what: &str) -> PResult<T> {
        let found = match self.toks.get(self.pos) {
            Some(t) => format!("`{}`", &self.src[t.start as usize..t.end as usize]),
            None => "end of input".to_string(),
        };
        Err(Refusal::new(
            RefusalId::E26Syntax,
            format!("expected {what}, found {found}"),
            self.here(),
        ))
    }

    fn expect(&mut self, k: Tk, what: &str) -> PResult<Token> {
        match self.toks.get(self.pos) {
            Some(t) if t.kind == k => {
                self.pos += 1;
                Ok(*t)
            }
            _ => self.syntax(what),
        }
    }

    fn eat(&mut self, k: Tk) -> bool {
        if self.peek() == Some(k) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn name(&mut self) -> PResult<String> {
        let t = self.expect(Tk::Name, "a name")?;
        Ok(self.src[t.start as usize..t.end as usize].to_string())
    }

    fn ty(&mut self) -> PResult<Ty> {
        let ty = match self.peek() {
            Some(Tk::TyU4) => Ty::U4,
            Some(Tk::TyU8) => Ty::U8,
            Some(Tk::TyBcd) => Ty::Bcd,
            Some(Tk::TyBool) => Ty::Bool,
            _ => return self.syntax("a type (u4, u8, bcd or bool)"),
        };
        self.pos += 1;
        Ok(ty)
    }

    fn enter(&mut self) -> PResult<()> {
        self.depth += 1;
        if self.depth > MAX_NESTING {
            return Err(Refusal::new(
                RefusalId::E27Limit,
                format!("syntactic nesting deeper than {MAX_NESTING}"),
                self.here(),
            ));
        }
        Ok(())
    }

    fn leave(&mut self) {
        self.depth -= 1;
    }

    // ---- declarations --------------------------------------------------

    fn top_decl(&mut self) -> PResult<Item> {
        let pos = self.here() as u32;
        match self.peek() {
            Some(k @ (Tk::Const | Tk::Static)) => {
                self.pos += 1;
                let name = self.name()?;
                self.expect(Tk::Colon, "`:`")?;
                let ty = self.ty()?;
                self.expect(Tk::Assign, "`=`")?;
                let init = self.expression()?;
                self.expect(Tk::Semi, "`;`")?;
                Ok(Item::Global(Global {
                    name,
                    ty,
                    is_const: k == Tk::Const,
                    init,
                    pos,
                }))
            }
            Some(Tk::Fn) => {
                self.pos += 1;
                let name = self.name()?;
                self.expect(Tk::LParen, "`(`")?;
                let mut params = Vec::new();
                if self.peek() != Some(Tk::RParen) {
                    loop {
                        let pname = self.name()?;
                        self.expect(Tk::Colon, "`:`")?;
                        let pty = self.ty()?;
                        params.push(Param {
                            name: pname,
                            ty: pty,
                        });
                        if params.len() > MAX_LOCALS {
                            return Err(Refusal::new(
                                RefusalId::E27Limit,
                                "too many parameters",
                                self.here(),
                            ));
                        }
                        if !self.eat(Tk::Comma) {
                            break;
                        }
                    }
                }
                self.expect(Tk::RParen, "`)`")?;
                let ret = if self.eat(Tk::Arrow) {
                    Some(self.ty()?)
                } else {
                    None
                };
                let body = self.block()?;
                Ok(Item::Fn(Function {
                    name,
                    params,
                    ret,
                    body,
                    nslots: 0,
                    pos,
                }))
            }
            _ => self.syntax("`const`, `static` or `fn`"),
        }
    }

    // ---- statements ----------------------------------------------------

    fn block(&mut self) -> PResult<Vec<Stmt>> {
        self.expect(Tk::LBrace, "`{`")?;
        self.enter()?;
        let mut stmts = Vec::new();
        while self.peek() != Some(Tk::RBrace) {
            if self.peek().is_none() {
                return self.syntax("`}`");
            }
            stmts.push(self.stmt()?);
            if stmts.len() > MAX_STATEMENTS_PER_BLOCK {
                return Err(Refusal::new(
                    RefusalId::E27Limit,
                    "too many statements in one block",
                    self.here(),
                ));
            }
        }
        self.pos += 1; // the `}`
        self.leave();
        Ok(stmts)
    }

    /// One statement.  This function only dispatches: each statement kind has
    /// its own small function, because in a debug build every local of every
    /// match arm gets its own stack slot, and `stmt` sits on the recursive path
    /// (`stmt` -> `if_stmt` -> `block` -> `stmt`), where a big frame is paid for
    /// once per nesting level.
    fn stmt(&mut self) -> PResult<Stmt> {
        match self.peek() {
            Some(Tk::Let) => self.let_stmt(),
            Some(Tk::Return) => self.return_stmt(),
            Some(Tk::For) => self.for_stmt(),
            Some(Tk::If) => self.if_stmt(),
            // `NAME = expr ;` versus an expression statement that starts with a
            // name: one token of lookahead decides (`=` is not `==`).
            Some(Tk::Name) if self.peek_at(1) == Some(Tk::Assign) => self.assign_stmt(),
            _ => self.expr_stmt(),
        }
    }

    fn let_stmt(&mut self) -> PResult<Stmt> {
        let pos = self.here() as u32;
        self.pos += 1;
        let name = self.name()?;
        self.expect(Tk::Colon, "`:`")?;
        let ty = self.ty()?;
        self.expect(Tk::Assign, "`=`")?;
        let init = self.expression()?;
        self.expect(Tk::Semi, "`;`")?;
        Ok(Stmt::Let {
            name,
            ty,
            init,
            slot: 0,
            pos,
        })
    }

    fn return_stmt(&mut self) -> PResult<Stmt> {
        self.pos += 1;
        let value = self.expression()?;
        self.expect(Tk::Semi, "`;`")?;
        Ok(Stmt::Return { value })
    }

    fn for_stmt(&mut self) -> PResult<Stmt> {
        let pos = self.here() as u32;
        self.pos += 1;
        let name = self.name()?;
        self.expect(Tk::Colon, "`:`")?;
        let ty = self.ty()?;
        self.expect(Tk::In, "`in`")?;
        let lo = self.expression()?;
        self.expect(Tk::DotDot, "`..`")?;
        let hi = self.expression()?;
        let body = self.block()?;
        Ok(Stmt::For {
            name,
            ty,
            lo,
            hi,
            slot: 0,
            body,
            pos,
        })
    }

    fn if_stmt(&mut self) -> PResult<Stmt> {
        self.pos += 1;
        let cond = self.expression()?;
        let then_block = self.block()?;
        // The grammar has `else` followed by a block only: `else if` fails in
        // `block()` with E26, as the spec requires.
        let else_block = if self.eat(Tk::Else) {
            Some(self.block()?)
        } else {
            None
        };
        Ok(Stmt::If {
            cond,
            then_block,
            else_block,
        })
    }

    fn assign_stmt(&mut self) -> PResult<Stmt> {
        let pos = self.here() as u32;
        let name = self.name()?;
        self.pos += 1; // `=`
        let value = self.expression()?;
        self.expect(Tk::Semi, "`;`")?;
        Ok(Stmt::Assign {
            name,
            value,
            var: Var::Unresolved,
            pos,
        })
    }

    fn expr_stmt(&mut self) -> PResult<Stmt> {
        let value = self.expression()?;
        self.expect(Tk::Semi, "`;`")?;
        Ok(Stmt::Expr { value })
    }

    // ---- expressions ---------------------------------------------------

    fn mk(&mut self, kind: ExprKind, lit: bool, pos: u32) -> ExprId {
        self.exprs.push(Expr {
            kind,
            lit,
            parens: false,
            ty: None,
            pos,
        });
        (self.exprs.len() - 1) as ExprId
    }

    /// A whole expression in a statement or declaration position.  Resets the
    /// per-expression operator count (N16: "operators in one expression").
    fn expression(&mut self) -> PResult<ExprId> {
        self.ops = 0;
        self.binary()
    }

    /// An expression nested inside parentheses or an argument list: it shares
    /// the enclosing expression's operator count.
    fn nested_expression(&mut self) -> PResult<ExprId> {
        self.binary()
    }

    /// Parse a chain of binary operators with an operator-precedence loop.
    ///
    /// This does not recurse for the right operand of an operator.  Recursion
    /// would cost one stack frame per precedence level for every nesting level
    /// (a worst case of `a || b && c == d < e + f << g & (` repeated), which in
    /// a debug build overflowed a 2 MiB stack inside the documented limits.
    /// Instead, operands and pending operators live in two small vectors, and an
    /// operator is reduced as soon as a later operator of the same or lower level
    /// arrives (all levels are left-associative, N6).  The only recursion left
    /// is through `unary`/`primary`, once per syntactic nesting level.
    fn binary(&mut self) -> PResult<ExprId> {
        let mut operands: Vec<ExprId> = vec![self.unary()?];
        let mut pending: Vec<(BinOp, u8)> = Vec::new();
        while let Some((op, level)) = self.peek().and_then(binary_op) {
            self.ops += 1;
            if self.ops > MAX_OPERATORS_PER_EXPR {
                return Err(Refusal::new(
                    RefusalId::E27Limit,
                    format!("more than {MAX_OPERATORS_PER_EXPR} operators in one expression"),
                    self.here(),
                ));
            }
            self.pos += 1;
            // Left associativity: an earlier operator of the same or a higher
            // level binds first, so reduce it before pushing this one.
            while pending.last().is_some_and(|&(_, top)| top >= level) {
                self.reduce(&mut operands, &mut pending);
            }
            pending.push((op, level));
            operands.push(self.unary()?);
        }
        while !pending.is_empty() {
            self.reduce(&mut operands, &mut pending);
        }
        Ok(operands[0])
    }

    /// Pop one operator and its two operands and push the combined node.
    fn reduce(&mut self, operands: &mut Vec<ExprId>, pending: &mut Vec<(BinOp, u8)>) {
        let (op, _) = pending
            .pop()
            .expect("reduce is called with a pending operator");
        let rhs = operands.pop().expect("an operator has a right operand");
        let lhs = operands.pop().expect("an operator has a left operand");
        let lit = op.is_literal_operator()
            && self.exprs[lhs as usize].lit
            && self.exprs[rhs as usize].lit;
        let pos = self.exprs[lhs as usize].pos;
        operands.push(self.mk(ExprKind::Bin(op, lhs, rhs), lit, pos));
    }

    fn unary(&mut self) -> PResult<ExprId> {
        let pos = self.here() as u32;
        match self.peek() {
            Some(Tk::Bang) => {
                self.pos += 1;
                self.enter()?;
                let e = self.unary()?;
                self.leave();
                Ok(self.mk(ExprKind::Not(e), false, pos))
            }
            Some(Tk::Tilde) => {
                self.pos += 1;
                self.enter()?;
                let e = self.unary()?;
                self.leave();
                let lit = self.exprs[e as usize].lit;
                Ok(self.mk(ExprKind::BitNot(e), lit, pos))
            }
            _ => self.primary(),
        }
    }

    fn primary(&mut self) -> PResult<ExprId> {
        let pos = self.here() as u32;
        match self.peek() {
            Some(Tk::Num) => {
                let v = self.toks[self.pos].val;
                self.pos += 1;
                Ok(self.mk(ExprKind::Int(v), true, pos))
            }
            Some(Tk::True) => {
                self.pos += 1;
                Ok(self.mk(ExprKind::Bool(true), false, pos))
            }
            Some(Tk::False) => {
                self.pos += 1;
                Ok(self.mk(ExprKind::Bool(false), false, pos))
            }
            Some(Tk::Name) => {
                let name = self.name()?;
                if self.peek() == Some(Tk::LParen) {
                    self.pos += 1;
                    self.enter()?;
                    let mut args = Vec::new();
                    if self.peek() != Some(Tk::RParen) {
                        loop {
                            args.push(self.nested_expression()?);
                            if !self.eat(Tk::Comma) {
                                break;
                            }
                        }
                    }
                    self.expect(Tk::RParen, "`)`")?;
                    self.leave();
                    Ok(self.mk(
                        ExprKind::Call {
                            name,
                            args,
                            callee: NO_CALLEE,
                        },
                        false,
                        pos,
                    ))
                } else {
                    Ok(self.mk(
                        ExprKind::Name {
                            name,
                            var: Var::Unresolved,
                        },
                        false,
                        pos,
                    ))
                }
            }
            Some(Tk::LParen) => {
                self.pos += 1;
                self.enter()?;
                let e = self.nested_expression()?;
                self.expect(Tk::RParen, "`)`")?;
                self.leave();
                // Parentheses only group: the node is the inner node, marked.
                self.exprs[e as usize].parens = true;
                Ok(e)
            }
            _ => self.syntax("an expression"),
        }
    }
}
