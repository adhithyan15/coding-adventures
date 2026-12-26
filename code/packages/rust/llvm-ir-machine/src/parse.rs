//! The `.ll` reader for exactly the subset `iir-to-llvm` writes (LANG110
//! SM28).
//!
//! # Shape
//!
//! The text is read **one line at a time, twice**, and nothing recurses, so
//! no input can exhaust the stack:
//!
//! 1. *Headers.* The triple, every global, every `declare`, every `define`
//!    line, so a call or an address may name something written later.
//! 2. *Bodies.* One instruction per line. Values and labels are interned the
//!    first time they are named; a name that is never defined is found at the
//!    end of its function.
//!
//! A construct outside the grammar is refused: [`LoadError::Unmodelled`] when
//! it is LLVM this machine does not model (`nsw`, `switch`, `undef`, …), and
//! [`LoadCode::Syntax`] when it is not a line at all.

use std::collections::HashMap;

use crate::error::{LoadCode, LoadError};
use crate::ir::*;
use crate::lex::{tokenize, LexError, Tok};
use crate::shims::{signature_of, SHIMS};
use crate::types::*;
use crate::LoadLimits;

/// The one triple the machine reads (SM03a).
pub const PINNED_TRIPLE: &str = "x86_64-unknown-linux-gnu";

/// Longest line, in tokens. Far above anything the back end writes.
const MAX_TOKENS: usize = 4096;
/// Deepest `[N x { … }]` nesting.
const MAX_TYPE_DEPTH: usize = 8;

/// A named thing at module level.
#[derive(Clone, Copy)]
enum Symbol {
    Global(u32),
    Function(u32),
    Extern(u32),
}

/// The tokens of one line, consumed left to right.
struct Cur<'a> {
    toks: Vec<Tok<'a>>,
    at: usize,
    line: u32,
}

impl<'a> Cur<'a> {
    fn new(text: &'a str, line: u32) -> Result<Self, LoadError> {
        let toks = tokenize(text, MAX_TOKENS).map_err(|e| match e {
            LexError::Bad(why) => reject(LoadCode::Syntax, "", line, why),
            LexError::TooMany => LoadError::Limit { what: "tokens in a line", line },
        })?;
        Ok(Cur { toks, at: 0, line })
    }

    fn peek(&self) -> Option<&Tok<'a>> {
        self.toks.get(self.at)
    }

    fn next(&mut self) -> Option<Tok<'a>> {
        let t = self.toks.get(self.at).cloned();
        self.at += 1;
        t
    }

    fn err(&self, detail: &str) -> LoadError {
        reject(LoadCode::Syntax, "", self.line, detail)
    }

    fn unmodelled(&self, what: impl Into<String>) -> LoadError {
        LoadError::Unmodelled { what: what.into(), line: self.line }
    }

    fn word(&mut self) -> Result<&'a str, LoadError> {
        match self.next() {
            Some(Tok::Word(w)) => Ok(w),
            _ => Err(self.err("expected a word")),
        }
    }

    fn keyword(&mut self, want: &str) -> Result<(), LoadError> {
        if self.word()? == want {
            Ok(())
        } else {
            Err(self.err(&format!("expected `{want}`")))
        }
    }

    /// The one float type; a fast-math flag or `float` here is unmodelled.
    fn double(&mut self) -> Result<(), LoadError> {
        match self.word()? {
            "double" => Ok(()),
            other => Err(self.unmodelled(format!("`{}` where `double` goes", clip(other)))),
        }
    }

    fn eat_word(&mut self, want: &str) -> bool {
        let hit = matches!(self.peek(), Some(Tok::Word(w)) if *w == want);
        self.at += usize::from(hit);
        hit
    }

    fn eat(&mut self, p: char) -> bool {
        let hit = self.peek() == Some(&Tok::Punct(p));
        self.at += usize::from(hit);
        hit
    }

    fn punct(&mut self, p: char) -> Result<(), LoadError> {
        if self.eat(p) {
            Ok(())
        } else {
            Err(self.err(&format!("expected `{p}`")))
        }
    }

    fn end(&self) -> Result<(), LoadError> {
        if self.at >= self.toks.len() {
            Ok(())
        } else {
            Err(self.unmodelled(format!("trailing syntax {:?}", self.toks[self.at])))
        }
    }

    fn local(&mut self) -> Result<String, LoadError> {
        match self.next() {
            Some(Tok::Local(n)) => Ok(n),
            _ => Err(self.err("expected a %name")),
        }
    }

    fn global(&mut self) -> Result<String, LoadError> {
        match self.next() {
            Some(Tok::Global(n)) => Ok(n),
            _ => Err(self.err("expected an @name")),
        }
    }

    /// A type. Aggregates are opened on an explicit stack and closed as their
    /// members arrive.
    fn ty(&mut self, types: &mut Types) -> Result<TyId, LoadError> {
        enum Open {
            Array(u64),
            Struct(Vec<TyId>),
        }
        let mut stack: Vec<Open> = Vec::new();
        loop {
            if stack.len() > MAX_TYPE_DEPTH {
                return Err(LoadError::Limit { what: "type nesting", line: self.line });
            }
            let mut done = match self.next() {
                Some(Tok::Punct('[')) => {
                    let n = integer(self.word()?).ok_or_else(|| self.err("bad array length"))?;
                    self.keyword("x")?;
                    stack.push(Open::Array(n));
                    continue;
                }
                Some(Tok::Punct('{')) => {
                    stack.push(Open::Struct(Vec::new()));
                    continue;
                }
                Some(Tok::Word(w)) => match w {
                    "void" => VOID,
                    "i1" => I1,
                    "i8" => I8,
                    "i16" => types.intern(Ty::Int(16)).ok_or_else(|| self.err("type"))?,
                    "i32" => I32,
                    "i64" => I64,
                    "double" => DOUBLE,
                    "ptr" => PTR,
                    other => return Err(self.unmodelled(format!("type `{other}`"))),
                },
                _ => return Err(self.err("expected a type")),
            };
            // Fold the finished type into whatever is open around it.
            loop {
                let line = self.line;
                // LLVM has no array or struct of `void`.
                if done == VOID && !stack.is_empty() {
                    return Err(reject(LoadCode::Type, "", line, "void inside an aggregate"));
                }
                let too_big = || LoadError::Limit { what: "type size", line };
                match stack.pop() {
                    None => return Ok(done),
                    Some(Open::Array(n)) => {
                        self.punct(']')?;
                        done = types.intern(Ty::Array(n, done)).ok_or_else(too_big)?;
                    }
                    Some(Open::Struct(mut members)) => {
                        members.push(done);
                        if members.len() > 8 {
                            return Err(self.unmodelled("a struct of more than 8 members"));
                        }
                        if self.eat(',') {
                            stack.push(Open::Struct(members));
                            break;
                        }
                        self.punct('}')?;
                        done = types.intern(Ty::Struct(members)).ok_or_else(too_big)?;
                    }
                }
            }
        }
    }
}

pub(crate) fn reject(code: LoadCode, function: &str, line: u32, detail: &str) -> LoadError {
    LoadError::Rejected { code, function: function.to_string(), line, detail: detail.to_string() }
}

/// A decimal integer as LLVM writes one: Rust would also take `+5`.
fn integer<T: std::str::FromStr>(w: &str) -> Option<T> {
    if w.starts_with('+') {
        return None;
    }
    w.parse().ok()
}

/// A `0x…` or decimal `double` literal as its bits.
fn double_bits(w: &str) -> Option<u64> {
    if let Some(hex) = w.strip_prefix("0x") {
        return (hex.len() == 16).then(|| u64::from_str_radix(hex, 16).ok()).flatten();
    }
    // LLVM only reads a decimal literal with a point, and `inf`/`nan` are
    // not spellings it has.
    let ok = w.contains('.') && w.bytes().all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'e' | b'+' | b'-'));
    ok.then(|| w.parse::<f64>().ok().map(f64::to_bits)).flatten()
}

/// Read a module.
pub(crate) fn parse(text: &str, limits: &LoadLimits) -> Result<Module, LoadError> {
    if text.len() > limits.text {
        return Err(LoadError::Limit { what: "text size", line: 0 });
    }
    let mut module = Module::default();
    let mut symbols: HashMap<String, Symbol> = HashMap::new();
    // (function index, first body line, the lines of the body)
    let mut bodies: Vec<(usize, Vec<(u32, &str)>)> = Vec::new();
    let mut params: Vec<Vec<String>> = Vec::new();
    let mut triple_seen = false;
    let mut lines = text.lines().enumerate().map(|(i, l)| (i as u32 + 1, l));
    let mut total_lines = 0usize;

    while let Some((line, text)) = lines.next() {
        let mut cur = Cur::new(text, line)?;
        match cur.next() {
            None => {}
            Some(Tok::Word("target")) => {
                cur.keyword("triple")?;
                cur.punct('=')?;
                let Some(Tok::Str(triple)) = cur.next() else {
                    return Err(cur.err("expected a triple"));
                };
                cur.end()?;
                if triple != PINNED_TRIPLE.as_bytes() || triple_seen {
                    return Err(reject(LoadCode::Triple, "", line, "not the one pinned triple (SM03a)"));
                }
                triple_seen = true;
            }
            Some(Tok::Global(name)) => {
                let global = parse_global(&mut cur, &mut module.types)?;
                define_symbol(&mut symbols, name, Symbol::Global(module.globals.len() as u32), line)?;
                module.globals.push(global);
            }
            Some(Tok::Word("declare")) => {
                let ext = parse_declare(&mut cur, &mut module.types)?;
                define_symbol(&mut symbols, ext.name.clone(), Symbol::Extern(module.externs.len() as u32), line)?;
                module.externs.push(ext);
            }
            Some(Tok::Word("define")) => {
                let (function, names) = parse_define(&mut cur, &mut module.types)?;
                let index = module.functions.len();
                if index >= limits.functions {
                    return Err(LoadError::Limit { what: "functions", line });
                }
                define_symbol(&mut symbols, function.name.clone(), Symbol::Function(index as u32), line)?;
                module.functions.push(function);
                params.push(names);
                let mut body = Vec::new();
                loop {
                    let Some((n, l)) = lines.next() else {
                        return Err(reject(LoadCode::Syntax, "", line, "function has no closing brace"));
                    };
                    if l == "}" {
                        break;
                    }
                    total_lines += 1;
                    if total_lines > limits.instructions {
                        return Err(LoadError::Limit { what: "instructions", line: n });
                    }
                    body.push((n, l));
                }
                bodies.push((index, body));
            }
            Some(_) => return Err(cur.unmodelled(format!("module-level line `{}`", clip(text)))),
        }
    }
    if !triple_seen {
        return Err(reject(LoadCode::Triple, "", 1, "no target triple (SM03a)"));
    }

    for (index, body) in bodies {
        let names = std::mem::take(&mut params[index]);
        parse_body(&mut module, &symbols, index, names, &body)?;
    }
    Ok(module)
}

/// At most 80 bytes of a line, for an error message.
fn clip(s: &str) -> &str {
    let mut end = s.len().min(80);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn define_symbol(
    symbols: &mut HashMap<String, Symbol>,
    name: String,
    symbol: Symbol,
    line: u32,
) -> Result<(), LoadError> {
    if symbols.insert(name.clone(), symbol).is_some() {
        return Err(reject(LoadCode::Redefinition, "", line, &format!("@{} defined twice", clip(&name))));
    }
    Ok(())
}

/// `@x = [private|internal|linkonce_odr] [unnamed_addr] (constant|global) T init [, align 8]`
fn parse_global(cur: &mut Cur<'_>, types: &mut Types) -> Result<Global, LoadError> {
    cur.punct('=')?;
    let mut private = false;
    let constant = loop {
        match cur.word()? {
            "private" => private = true,
            "internal" | "linkonce_odr" | "unnamed_addr" => {}
            "constant" => break true,
            "global" => break false,
            other => return Err(cur.unmodelled(format!("global linkage `{other}`"))),
        }
    };
    let ty = cur.ty(types)?;
    let (size, mut align) = (types.size(ty), types.align(ty));
    let init = parse_init(cur, types, ty)?;
    if cur.eat(',') {
        cur.keyword("align")?;
        // SM29a: only on the string literals, and only 8.
        if !(private && constant) || cur.word()? != "8" {
            return Err(cur.unmodelled("`align` anywhere but `align 8` on a private constant"));
        }
        align = align.max(8);
    }
    cur.end()?;
    Ok(Global { size, align, init, constant })
}

/// A global's initial bytes. Aggregates are one level deep, which is all the
/// back end writes.
fn parse_init(cur: &mut Cur<'_>, types: &mut Types, ty: TyId) -> Result<Vec<u8>, LoadError> {
    let Ty::Struct(members) = types.get(ty).clone() else {
        return parse_scalar_init(cur, types, ty);
    };
    cur.punct('{')?;
    let mut out = Vec::new();
    for (i, member) in members.iter().enumerate() {
        if i > 0 {
            cur.punct(',')?;
        }
        let written = cur.ty(types)?;
        if written != *member {
            return Err(reject(LoadCode::Type, "", cur.line, "initialiser member has another type"));
        }
        let bytes = parse_scalar_init(cur, types, written)?;
        out.resize((out.len() as u64).next_multiple_of(types.align(written)) as usize, 0);
        out.extend_from_slice(&bytes);
        // A zero scalar is written out in full here: a member has a place.
        out.resize(out.len() + types.size(written) as usize - bytes.len(), 0);
    }
    cur.punct('}')?;
    out.resize(types.size(ty) as usize, 0);
    Ok(out)
}

/// A non-struct initialiser. Returns no bytes for an all-zero value.
fn parse_scalar_init(cur: &mut Cur<'_>, types: &Types, ty: TyId) -> Result<Vec<u8>, LoadError> {
    let bad = |cur: &Cur<'_>| reject(LoadCode::Type, "", cur.line, "initialiser does not fit its type");
    match (types.get(ty).clone(), cur.next()) {
        (Ty::Array(n, I8), Some(Tok::Bytes(bytes))) => {
            if bytes.len() as u64 != n {
                return Err(bad(cur));
            }
            Ok(bytes)
        }
        (Ty::Int(bits), Some(Tok::Word(w))) => {
            let v: i128 = integer(w).ok_or_else(|| bad(cur))?;
            if !fits(v, bits) {
                return Err(bad(cur));
            }
            Ok((v as u64).to_le_bytes()[..types.size(ty) as usize].to_vec())
        }
        (Ty::Double, Some(Tok::Word(w))) => Ok(double_bits(w).ok_or_else(|| bad(cur))?.to_le_bytes().to_vec()),
        (Ty::Ptr, Some(Tok::Word("null"))) => Ok(Vec::new()),
        _ => Err(cur.unmodelled("this global initialiser")),
    }
}

/// Whether the literal `v` is a value of `iBITS`, read signed or unsigned.
pub(crate) fn fits(v: i128, bits: u8) -> bool {
    v >= -(1i128 << (bits - 1)) && v < (1i128 << bits)
}

/// `declare [linkage] T @f(T, …) [noreturn]`
fn parse_declare(cur: &mut Cur<'_>, types: &mut Types) -> Result<Extern, LoadError> {
    let ret = cur.ty(types)?;
    let name = cur.global()?;
    cur.punct('(')?;
    let (mut params, mut variadic) = (Vec::new(), false);
    if !cur.eat(')') {
        loop {
            if cur.peek() == Some(&Tok::Ellipsis) {
                cur.next();
                variadic = true;
                cur.punct(')')?;
                break;
            }
            params.push(cur.ty(types)?);
            if params.len() > 16 {
                return Err(cur.unmodelled("more than 16 parameters in a declaration"));
            }
            if !cur.eat(',') {
                cur.punct(')')?;
                break;
            }
        }
    }
    let noreturn = cur.eat_word("noreturn");
    cur.end()?;
    let Some(shim) = SHIMS.iter().position(|row| row.name == name) else {
        return Err(cur.unmodelled(format!("external function @{}", clip(&name))));
    };
    let got = signature_of(types, ret, &params, variadic, noreturn);
    if got != SHIMS[shim].signature {
        return Err(reject(
            LoadCode::Signature,
            "",
            cur.line,
            &format!("@{name} declared {got}, the runtime has {}", SHIMS[shim].signature),
        ));
    }
    Ok(Extern { name, ret, params, variadic, noreturn, shim })
}

/// `define [linkage] T @f(T %a, …) [noreturn] {`; also the parameter names.
fn parse_define(cur: &mut Cur<'_>, types: &mut Types) -> Result<(Function, Vec<String>), LoadError> {
    if !cur.eat_word("internal") {
        cur.eat_word("linkonce_odr");
    }
    let ret = cur.ty(types)?;
    let name = cur.global()?;
    cur.punct('(')?;
    let (mut values, mut names) = (Vec::new(), Vec::new());
    if !cur.eat(')') {
        loop {
            let ty = cur.ty(types)?;
            if !types.is_scalar(ty) {
                return Err(cur.unmodelled("a non-scalar parameter"));
            }
            values.push(ty);
            names.push(cur.local()?);
            if names.len() > 256 {
                return Err(cur.unmodelled("more than 256 parameters"));
            }
            if !cur.eat(',') {
                cur.punct(')')?;
                break;
            }
        }
    }
    let noreturn = cur.eat_word("noreturn");
    cur.punct('{')?;
    cur.end()?;
    let params = names.len();
    Ok((
        Function { name, line: cur.line, ret, noreturn, params, values, value_names: names.clone(), blocks: Vec::new() },
        names,
    ))
}

/// Per-function name tables, and the function being built.
struct Body<'m> {
    module: &'m mut Module,
    symbols: &'m HashMap<String, Symbol>,
    values: HashMap<String, u32>,
    /// The type of each value, once it has a definition.
    types: Vec<Option<TyId>>,
    names: Vec<String>,
    labels: HashMap<String, u32>,
    blocks: Vec<Block>,
    defined: Vec<bool>,
    /// Some block has no label.
    unlabelled: bool,
    max_values: usize,
    max_blocks: usize,
}

impl Body<'_> {
    fn value(&mut self, name: String, line: u32) -> Result<u32, LoadError> {
        if let Some(&v) = self.values.get(&name) {
            return Ok(v);
        }
        if self.names.len() >= self.max_values {
            return Err(LoadError::Limit { what: "values in a function", line });
        }
        let v = self.names.len() as u32;
        self.values.insert(name.clone(), v);
        self.names.push(name);
        self.types.push(None);
        Ok(v)
    }

    fn block(&mut self, label: String, line: u32) -> Result<u32, LoadError> {
        if let Some(&b) = self.labels.get(&label) {
            return Ok(b);
        }
        if self.blocks.len() >= self.max_blocks {
            return Err(LoadError::Limit { what: "blocks in a function", line });
        }
        let b = self.blocks.len() as u32;
        self.labels.insert(label.clone(), b);
        self.blocks.push(Block { label, insts: Vec::new() });
        self.defined.push(false);
        Ok(b)
    }

    /// The block that a terminator not followed by a label opens.
    fn unlabelled_block(&mut self, line: u32) -> Result<usize, LoadError> {
        if self.blocks.len() >= self.max_blocks {
            return Err(LoadError::Limit { what: "blocks in a function", line });
        }
        self.blocks.push(Block::default());
        self.defined.push(true);
        self.unlabelled = true;
        Ok(self.blocks.len() - 1)
    }

    fn label_ref(&mut self, cur: &mut Cur<'_>) -> Result<u32, LoadError> {
        let name = cur.local()?;
        self.block(name, cur.line)
    }

    fn operand(&mut self, cur: &mut Cur<'_>) -> Result<Operand, LoadError> {
        match cur.next() {
            Some(Tok::Local(n)) => Ok(Operand::Local(self.value(n, cur.line)?)),
            Some(Tok::Global(n)) => match self.symbols.get(&n) {
                Some(Symbol::Global(g)) => Ok(Operand::Global(*g)),
                Some(_) => Err(cur.unmodelled("the address of a function")),
                None => Err(reject(LoadCode::UndefinedValue, "", cur.line, &format!("@{}", clip(&n)))),
            },
            Some(Tok::Word("null")) => Ok(Operand::Null),
            Some(Tok::Word(w)) => {
                if let Some(v) = integer::<i128>(w) {
                    Ok(Operand::Int(v))
                } else if let Some(bits) = double_bits(w) {
                    Ok(Operand::Double(bits))
                } else if w.starts_with('+') {
                    Err(cur.err("`+` on an integer"))
                } else {
                    Err(cur.unmodelled(format!("constant `{}`", clip(w))))
                }
            }
            _ => Err(cur.err("expected an operand")),
        }
    }

    /// `T a` — a typed operand.
    fn typed(&mut self, cur: &mut Cur<'_>) -> Result<(TyId, Operand), LoadError> {
        let ty = cur.ty(&mut self.module.types)?;
        Ok((ty, self.operand(cur)?))
    }

    /// `ptr p`
    fn pointer(&mut self, cur: &mut Cur<'_>) -> Result<Operand, LoadError> {
        cur.keyword("ptr")?;
        self.operand(cur)
    }

    /// The instruction after any `%dst =`; also the type of its result.
    fn instruction(&mut self, cur: &mut Cur<'_>) -> Result<(Op, Option<TyId>), LoadError> {
        let opcode = cur.word()?;
        let bin = |op| Some(op);
        let int_op = match opcode {
            "add" => bin(BinOp::Add),
            "sub" => bin(BinOp::Sub),
            "mul" => bin(BinOp::Mul),
            "udiv" => bin(BinOp::UDiv),
            "sdiv" => bin(BinOp::SDiv),
            "urem" => bin(BinOp::URem),
            "srem" => bin(BinOp::SRem),
            "shl" => bin(BinOp::Shl),
            "lshr" => bin(BinOp::LShr),
            "ashr" => bin(BinOp::AShr),
            "and" => bin(BinOp::And),
            "or" => bin(BinOp::Or),
            "xor" => bin(BinOp::Xor),
            _ => None,
        };
        if let Some(op) = int_op {
            // `nsw`, `nuw` and `exact` land in the type position and are
            // refused there as unmodelled.
            let (ty, a) = self.typed(cur)?;
            cur.punct(',')?;
            let b = self.operand(cur)?;
            return Ok((Op::Bin { op, ty, a, b }, Some(ty)));
        }
        let float_op = match opcode {
            "fadd" => Some(FBinOp::Add),
            "fsub" => Some(FBinOp::Sub),
            "fmul" => Some(FBinOp::Mul),
            "fdiv" => Some(FBinOp::Div),
            "frem" => Some(FBinOp::Rem),
            _ => None,
        };
        if let Some(op) = float_op {
            cur.double()?;
            let a = self.operand(cur)?;
            cur.punct(',')?;
            let b = self.operand(cur)?;
            return Ok((Op::FBin { op, a, b }, Some(DOUBLE)));
        }
        let cast = match opcode {
            "trunc" => Some(CastOp::Trunc),
            "zext" => Some(CastOp::Zext),
            "sext" => Some(CastOp::Sext),
            "bitcast" => Some(CastOp::Bitcast),
            "ptrtoint" => Some(CastOp::PtrToInt),
            "inttoptr" => Some(CastOp::IntToPtr),
            "sitofp" => Some(CastOp::SiToFp),
            "fptosi" => Some(CastOp::FpToSi),
            _ => None,
        };
        if let Some(op) = cast {
            let (from, a) = self.typed(cur)?;
            cur.keyword("to")?;
            let to = cur.ty(&mut self.module.types)?;
            return Ok((Op::Cast { op, from, to, a }, Some(to)));
        }
        Ok(match opcode {
            "fneg" => {
                cur.double()?;
                (Op::FNeg { a: self.operand(cur)? }, Some(DOUBLE))
            }
            "icmp" => {
                let pred = match cur.word()? {
                    "eq" => ICmp::Eq,
                    "ne" => ICmp::Ne,
                    "slt" => ICmp::Slt,
                    "sle" => ICmp::Sle,
                    "sgt" => ICmp::Sgt,
                    "sge" => ICmp::Sge,
                    "ult" => ICmp::Ult,
                    "ule" => ICmp::Ule,
                    "ugt" => ICmp::Ugt,
                    "uge" => ICmp::Uge,
                    other => return Err(cur.unmodelled(format!("icmp {other}"))),
                };
                let (ty, a) = self.typed(cur)?;
                cur.punct(',')?;
                let b = self.operand(cur)?;
                (Op::ICmp { pred, ty, a, b }, Some(I1))
            }
            "fcmp" => {
                let pred = match cur.word()? {
                    "oeq" => FCmp::Oeq,
                    "one" => FCmp::One,
                    "olt" => FCmp::Olt,
                    "ole" => FCmp::Ole,
                    "ogt" => FCmp::Ogt,
                    "oge" => FCmp::Oge,
                    other => return Err(cur.unmodelled(format!("fcmp {other}"))),
                };
                cur.double()?;
                let a = self.operand(cur)?;
                cur.punct(',')?;
                let b = self.operand(cur)?;
                (Op::FCmp { pred, a, b }, Some(I1))
            }
            "alloca" => (Op::Alloca { ty: cur.ty(&mut self.module.types)? }, Some(PTR)),
            "load" => {
                let ty = cur.ty(&mut self.module.types)?;
                cur.punct(',')?;
                (Op::Load { ty, ptr: self.pointer(cur)? }, Some(ty))
            }
            "store" => {
                let (ty, value) = self.typed(cur)?;
                cur.punct(',')?;
                (Op::Store { ty, value, ptr: self.pointer(cur)? }, None)
            }
            "getelementptr" => {
                let inbounds = cur.eat_word("inbounds");
                let elem = cur.ty(&mut self.module.types)?;
                cur.punct(',')?;
                let ptr = self.pointer(cur)?;
                cur.punct(',')?;
                let (index_ty, index) = self.typed(cur)?;
                (Op::Gep { inbounds, elem, ptr, index_ty, index }, Some(PTR))
            }
            "select" => {
                cur.keyword("i1")?;
                let cond = self.operand(cur)?;
                cur.punct(',')?;
                let (ty, a) = self.typed(cur)?;
                cur.punct(',')?;
                let (ty_b, b) = self.typed(cur)?;
                if ty != ty_b {
                    return Err(reject(LoadCode::Type, "", cur.line, "select arms differ in type"));
                }
                (Op::Select { cond, ty, a, b }, Some(ty))
            }
            "phi" => {
                let ty = cur.ty(&mut self.module.types)?;
                let mut incoming = Vec::new();
                loop {
                    cur.punct('[')?;
                    let value = self.operand(cur)?;
                    cur.punct(',')?;
                    let from = self.label_ref(cur)?;
                    cur.punct(']')?;
                    incoming.push((value, from));
                    if !cur.eat(',') {
                        break;
                    }
                }
                // By predecessor, for the interpreter's search.
                incoming.sort_by_key(|(_, from)| *from);
                (Op::Phi { ty, incoming }, Some(ty))
            }
            "extractvalue" => {
                let (agg_ty, agg) = self.typed(cur)?;
                cur.punct(',')?;
                let index: u32 = integer(cur.word()?).ok_or_else(|| cur.err("bad index"))?;
                let member = match self.module.types.get(agg_ty) {
                    Ty::Struct(m) => m.get(index as usize).copied(),
                    _ => None,
                };
                let Some(member) = member else {
                    return Err(reject(LoadCode::Type, "", cur.line, "extractvalue index out of the aggregate"));
                };
                (Op::ExtractValue { agg_ty, agg, index }, Some(member))
            }
            "call" => self.call(cur)?,
            "br" => {
                if cur.eat_word("label") {
                    (Op::Br { target: self.label_ref(cur)? }, None)
                } else {
                    cur.keyword("i1")?;
                    let cond = self.operand(cur)?;
                    cur.punct(',')?;
                    cur.keyword("label")?;
                    let then = self.label_ref(cur)?;
                    cur.punct(',')?;
                    cur.keyword("label")?;
                    let otherwise = self.label_ref(cur)?;
                    (Op::CondBr { cond, then, otherwise }, None)
                }
            }
            "ret" => {
                if cur.eat_word("void") {
                    (Op::Ret { value: None }, None)
                } else {
                    (Op::Ret { value: Some(self.typed(cur)?) }, None)
                }
            }
            "unreachable" => (Op::Unreachable, None),
            other => return Err(cur.unmodelled(format!("instruction `{}`", clip(other)))),
        })
    }

    /// `call T [(T, …)] @f(T a, …)`, checked against the callee's signature.
    fn call(&mut self, cur: &mut Cur<'_>) -> Result<(Op, Option<TyId>), LoadError> {
        let ret = cur.ty(&mut self.module.types)?;
        // The written function type of a variadic call.
        let written = if cur.eat('(') {
            let (mut params, mut variadic) = (Vec::new(), false);
            if !cur.eat(')') {
                loop {
                    // `...` is last, and types are separated by commas.
                    if cur.peek() == Some(&Tok::Ellipsis) {
                        cur.next();
                        variadic = true;
                        cur.punct(')')?;
                        break;
                    }
                    params.push(cur.ty(&mut self.module.types)?);
                    if !cur.eat(',') {
                        cur.punct(')')?;
                        break;
                    }
                }
            }
            Some((params, variadic))
        } else {
            None
        };
        let name = cur.global()?;
        cur.punct('(')?;
        let mut args = Vec::new();
        if !cur.eat(')') {
            loop {
                args.push(self.typed(cur)?);
                if !cur.eat(',') {
                    cur.punct(')')?;
                    break;
                }
            }
        }
        let line = cur.line;
        let bad = |why: &str| reject(LoadCode::Signature, "", line, &format!("call of @{}: {why}", clip(&name)));
        let (callee, want_ret, want, variadic) = match self.symbols.get(&name) {
            Some(Symbol::Function(f)) => {
                let target = &self.module.functions[*f as usize];
                (Callee::Function(*f), target.ret, target.values[..target.params].to_vec(), false)
            }
            Some(Symbol::Extern(e)) => {
                let target = &self.module.externs[*e as usize];
                (Callee::Extern(*e), target.ret, target.params.clone(), target.variadic)
            }
            _ => return Err(bad("neither defined nor declared")),
        };
        if ret != want_ret {
            return Err(bad("return type differs"));
        }
        if written.as_ref().is_some_and(|(p, v)| *p != want || *v != variadic) || (variadic && written.is_none()) {
            return Err(bad("function type differs"));
        }
        let count_ok = if variadic { args.len() >= want.len() } else { args.len() == want.len() };
        if !count_ok || args.iter().zip(&want).any(|((got, _), want)| got != want) {
            return Err(bad("arguments differ"));
        }
        Ok((Op::Call { callee, args }, (ret != VOID).then_some(ret)))
    }
}

fn parse_body(
    module: &mut Module,
    symbols: &HashMap<String, Symbol>,
    index: usize,
    param_names: Vec<String>,
    body: &[(u32, &str)],
) -> Result<(), LoadError> {
    let name = module.functions[index].name.clone();
    let line0 = module.functions[index].line;
    let param_types = module.functions[index].values.clone();
    let mut b = Body {
        module,
        symbols,
        values: HashMap::new(),
        types: Vec::new(),
        names: Vec::new(),
        labels: HashMap::new(),
        // Block 0 is the entry, unnamed unless the body starts with a label.
        blocks: vec![Block::default()],
        defined: vec![true],
        unlabelled: false,
        max_values: 1 << 16,
        max_blocks: 1 << 13,
    };
    let with_name = |e: LoadError| match e {
        LoadError::Rejected { code, line, detail, .. } => LoadError::Rejected { code, function: name.clone(), line, detail },
        other => other,
    };
    for (pname, ty) in param_names.into_iter().zip(param_types) {
        let v = b.value(pname, line0).map_err(with_name)?;
        if b.types[v as usize].replace(ty).is_some() {
            return Err(reject(LoadCode::Redefinition, &name, line0, "two parameters share a name"));
        }
    }
    let mut here = 0usize;
    for &(line, text) in body {
        let step = (|| -> Result<(), LoadError> {
            let mut cur = Cur::new(text, line)?;
            if cur.toks.is_empty() {
                return Ok(());
            }
            // A label line: `name:`.
            if cur.toks.len() == 2 && cur.toks[1] == Tok::Punct(':') {
                let Tok::Word(label) = cur.toks[0] else {
                    return Err(cur.err("bad label"));
                };
                // A label before any instruction names the entry block.
                if b.blocks.len() == 1 && b.blocks[0].insts.is_empty() && b.blocks[0].label.is_empty() {
                    b.blocks[0].label = label.to_string();
                    b.labels.insert(label.to_string(), 0);
                    return Ok(());
                }
                let block = b.block(label.to_string(), line)?;
                if std::mem::replace(&mut b.defined[block as usize], true) {
                    return Err(reject(LoadCode::Redefinition, "", line, "label defined twice"));
                }
                here = block as usize;
                return Ok(());
            }
            let dst = match cur.peek() {
                Some(Tok::Local(_)) => {
                    let n = cur.local()?;
                    cur.punct('=')?;
                    Some(n)
                }
                _ => None,
            };
            let (op, result) = b.instruction(&mut cur)?;
            cur.end()?;
            let dst = match (dst, result) {
                (Some(n), Some(ty)) => {
                    let v = b.value(n, line)?;
                    if b.types[v as usize].replace(ty).is_some() {
                        return Err(reject(LoadCode::Redefinition, "", line, "value defined twice"));
                    }
                    Some(v)
                }
                (Some(_), None) => return Err(reject(LoadCode::Type, "", line, "a void instruction has no name")),
                // Only a call's result may be dropped.
                (None, Some(_)) if !matches!(op, Op::Call { .. }) => {
                    return Err(reject(LoadCode::Syntax, "", line, "result is not named"))
                }
                (None, _) => None,
            };
            // LLVM: a block need not be labelled, and a terminator ends it.
            // So an instruction after one starts the next, implicitly
            // numbered block (LangRef, "Functions"). No text can name it
            // here, so nothing branches to it.
            if b.blocks[here].insts.last().is_some_and(|last| last.op.is_terminator()) {
                here = b.unlabelled_block(line)?;
            }
            b.blocks[here].insts.push(Inst { dst, op, line });
            Ok(())
        })();
        step.map_err(with_name)?;
    }
    // An unlabelled block takes the next number of the unnamed values, so
    // beside written numbers it would need LLVM's numbering rules.
    let numbered = |n: &String| n.bytes().all(|c| c.is_ascii_digit()) && !n.is_empty();
    if b.unlabelled && (b.labels.keys().any(numbered) || b.values.keys().any(numbered)) {
        let what = "an unlabelled block in a function with numbered names".to_string();
        return Err(LoadError::Unmodelled { what, line: line0 });
    }
    // LLVM keeps values and labels in one namespace.
    if b.labels.keys().any(|l| b.values.contains_key(l)) {
        return Err(reject(LoadCode::Redefinition, &name, line0, "a label and a value share a name"));
    }
    if let Some(i) = b.defined.iter().position(|d| !d) {
        let detail = format!("branch to missing label %{}", clip(&b.blocks[i].label));
        return Err(reject(LoadCode::Label, &name, line0, &detail));
    }
    let mut types = Vec::with_capacity(b.types.len());
    for (v, ty) in b.types.iter().enumerate() {
        let Some(ty) = ty else {
            let detail = format!("%{} is used and never defined", clip(&b.names[v]));
            return Err(reject(LoadCode::UndefinedValue, &name, line0, &detail));
        };
        types.push(*ty);
    }
    let Body { module, names, blocks, .. } = b;
    let function = &mut module.functions[index];
    function.values = types;
    function.value_names = names;
    function.blocks = blocks;
    Ok(())
}
