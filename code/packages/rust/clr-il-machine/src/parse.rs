//! The loader's first half: Partition II text to [`ast::Module`].
//!
//! Only the shapes the back end writes are accepted:
//!
//! ```text
//! .assembly extern System.Runtime { .ver 9:0:0:0 }
//! .assembly Name { }
//! .module Name.dll
//! .class public auto ansi abstract sealed beforefieldinit C extends [..]System.Object {
//!   .field public|private static T f
//!   .method public|private static T m(T a, …) cil managed {
//!     .entrypoint  .maxstack N  .locals init (T x, …)
//!     label:  instruction operand
//!   }
//! }
//! ```
//!
//! Member references are resolved after the whole class is read, so forward
//! calls work, as with `ilasm`.

use crate::ast::*;
use crate::error::{LoadCode, LoadError};
use crate::lex::{lex, Tok};
use crate::shims::{spell, SHIMS};
use std::collections::HashMap;

/// Every instruction form the machine models (SM12). A test checks that each
/// has a unit test (SM22).
pub const FORMS: &[&str] = &[
    "add",
    "add.ovf",
    "and",
    "beq",
    "bge",
    "bgt.un",
    "ble.un",
    "blt",
    "blt.un",
    "bne.un",
    "box",
    "br",
    "brfalse",
    "brtrue",
    "call",
    "callvirt",
    "castclass",
    "ceq",
    "cgt",
    "cgt.un",
    "clt",
    "conv.i4",
    "conv.i8",
    "conv.ovf.i4",
    "conv.ovf.i8",
    "conv.r8",
    "conv.u1",
    "conv.u2",
    "div",
    "isinst",
    "ldarg",
    "ldc.i4",
    "ldc.i4.0",
    "ldc.i4.1",
    "ldc.i4.2",
    "ldc.i4.m1",
    "ldc.i4.s",
    "ldc.i8",
    "ldc.r4",
    "ldc.r8",
    "ldelem.i4",
    "ldelem.i8",
    "ldelem.r4",
    "ldelem.r8",
    "ldelem.ref",
    "ldelem.u1",
    "ldlen",
    "ldloc",
    "ldloca",
    "ldnull",
    "ldsfld",
    "ldstr",
    "mul",
    "mul.ovf",
    "neg",
    "newarr",
    "newobj",
    "not",
    "or",
    "pop",
    "rem",
    "ret",
    "shl",
    "shr",
    "shr.un",
    "starg",
    "stelem.i1",
    "stelem.i4",
    "stelem.i8",
    "stelem.r4",
    "stelem.r8",
    "stelem.ref",
    "stind.i4",
    "stloc",
    "stsfld",
    "sub",
    "sub.ovf",
    "throw",
    "unbox.any",
    "xor",
];

/// Bare words `ilasm` would not read as a member name. Not the whole keyword
/// list: it is the instruction mnemonics and the type and method keywords.
const KEYWORDS: &[&str] = &[
    "add", "and", "box", "br", "call", "ceq", "cgt", "clt", "div", "dup", "jmp", "mul", "neg",
    "nop", "not", "or", "pop", "rem", "ret", "shl", "shr", "sub", "switch", "throw", "xor",
    "unbox", "arglist", "int", "int8", "int16", "int32", "int64", "float32", "float64", "string",
    "object", "void", "bool", "char", "class", "value", "method", "field", "static", "public",
    "private", "instance", "init", "handler", "filter", "finally", "fault", "catch", "vararg",
    "native", "unsigned",
];

/// Field and method attributes of Partition II that `ilasm` accepts and the
/// back end never writes. Meeting one is `Unmodelled`, not a syntax error.
const ATTRIBUTES: &[&str] = &[
    "hidebysig",
    "specialname",
    "rtspecialname",
    "virtual",
    "instance",
    "final",
    "newslot",
    "abstract",
    "strict",
    "assembly",
    "family",
    "famandassem",
    "famorassem",
    "privatescope",
    "compilercontrolled",
    "pinvokeimpl",
    "unmanagedexp",
    "reqsecobj",
    "literal",
    "initonly",
    "notserialized",
    "marshal",
    "explicit",
    "vararg",
    "native",
    "runtime",
    "unmanaged",
];

const MAX_LOCALS: usize = 4096;
const MAX_MAXSTACK: usize = 4096;

/// A call or field use waiting for every definition to be read.
struct Fixup {
    method: usize,
    instr: usize,
    owner: String,
    name: String,
    instance: bool,
    ret: Ty,
    /// `None` for a field reference.
    params: Option<Vec<Ty>>,
    line: u32,
}

/// A branch waiting for its method's labels.
struct Branch {
    instr: usize,
    label: String,
    line: u32,
}

struct Parser {
    toks: Vec<(Tok, u32)>,
    pos: usize,
    method: String,
    class: String,
    externs: Vec<String>,
    fixups: Vec<Fixup>,
}

pub(crate) fn parse(source: &str) -> Result<Module, LoadError> {
    let mut p = Parser {
        toks: lex(source)?,
        pos: 0,
        method: String::new(),
        class: String::new(),
        externs: Vec::new(),
        fixups: Vec::new(),
    };
    p.file()
}

impl Parser {
    fn line(&self) -> u32 {
        self.toks
            .get(self.pos)
            .or_else(|| self.toks.last())
            .map_or(1, |t| t.1)
    }

    fn reject(&self, code: LoadCode, line: u32, detail: impl Into<String>) -> LoadError {
        LoadError::Rejected {
            code,
            method: self.method.clone(),
            line,
            detail: detail.into(),
        }
    }

    fn syntax(&self, detail: impl Into<String>) -> LoadError {
        self.reject(LoadCode::Syntax, self.line(), detail)
    }

    fn unmodelled(&self, what: impl Into<String>) -> LoadError {
        LoadError::Unmodelled {
            what: what.into(),
            method: self.method.clone(),
            line: self.line(),
        }
    }

    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos).map(|t| &t.0)
    }

    fn next(&mut self) -> Result<Tok, LoadError> {
        let t = self
            .peek()
            .cloned()
            .ok_or_else(|| self.syntax("unexpected end of file"))?;
        self.pos += 1;
        Ok(t)
    }

    fn eat(&mut self, punct: &str) -> bool {
        let hit = matches!(self.peek(), Some(Tok::Punct(p)) if *p == punct);
        if hit {
            self.pos += 1;
        }
        hit
    }

    fn eat_word(&mut self, word: &str) -> bool {
        let hit = matches!(self.peek(), Some(Tok::Word(w)) if w == word);
        if hit {
            self.pos += 1;
        }
        hit
    }

    fn expect(&mut self, punct: &str) -> Result<(), LoadError> {
        if self.eat(punct) {
            Ok(())
        } else {
            Err(self.syntax(format!("expected `{punct}`")))
        }
    }

    fn expect_word(&mut self, word: &str) -> Result<(), LoadError> {
        if self.eat_word(word) {
            Ok(())
        } else {
            Err(self.syntax(format!("expected `{word}`")))
        }
    }

    /// Refuse, as unmodelled, an attribute the grammar allows here.
    fn no_attribute(&self) -> Result<(), LoadError> {
        match self.peek() {
            Some(Tok::Word(w)) if ATTRIBUTES.contains(&w.as_str()) => {
                Err(self.unmodelled(format!("attribute `{w}`")))
            }
            _ => Ok(()),
        }
    }

    fn word(&mut self) -> Result<String, LoadError> {
        match self.next()? {
            Tok::Word(w) => Ok(w),
            _ => {
                self.pos -= 1;
                Err(self.syntax("expected a word"))
            }
        }
    }

    /// A member or label name: quoted, or a bare word that is not a keyword.
    fn name(&mut self) -> Result<String, LoadError> {
        match self.next()? {
            Tok::Quoted(s) => Ok(s),
            Tok::Word(w) if !KEYWORDS.contains(&w.as_str()) => Ok(w),
            _ => {
                self.pos -= 1;
                Err(self.syntax("expected a name (keywords must be quoted)"))
            }
        }
    }

    fn integer(&mut self) -> Result<i64, LoadError> {
        let w = self.word()?;
        let parsed = match w.strip_prefix("0x") {
            Some(hex) => u64::from_str_radix(hex, 16).ok().map(|v| v as i64),
            None => w.parse::<i64>().ok(),
        };
        parsed.ok_or_else(|| self.syntax(format!("`{w}` is not an integer")))
    }

    // ── the file ────────────────────────────────────────────────────────────

    fn file(&mut self) -> Result<Module, LoadError> {
        let mut module = None;
        let mut assembly = None;
        while let Some(tok) = self.peek().cloned() {
            let Tok::Word(word) = tok else {
                return Err(self.syntax("expected a directive"));
            };
            self.pos += 1;
            match word.as_str() {
                ".assembly" => {
                    if self.eat_word("extern") {
                        let name = self.word()?;
                        self.expect("{")?;
                        if self.eat_word(".ver") {
                            self.integer()?;
                            for _ in 0..3 {
                                self.expect(":")?;
                                self.integer()?;
                            }
                        }
                        self.expect("}")?;
                        self.externs.push(name);
                    } else {
                        assembly = Some(self.word()?);
                        self.expect("{")?;
                        self.expect("}")?;
                    }
                }
                ".module" => {
                    self.word()?;
                }
                ".class" if module.is_none() => module = Some(self.class_body()?),
                other => return Err(self.unmodelled(format!("top-level `{other}`"))),
            }
        }
        if assembly.is_none() {
            return Err(self.syntax("no `.assembly` declaration"));
        }
        module.ok_or_else(|| self.syntax("no `.class`"))
    }

    fn class_body(&mut self) -> Result<Module, LoadError> {
        for flag in [
            "public",
            "auto",
            "ansi",
            "abstract",
            "sealed",
            "beforefieldinit",
        ] {
            if !self.eat_word(flag) {
                return Err(self.unmodelled(format!("class without `{flag}`")));
            }
        }
        self.class = self.name()?;
        self.expect_word("extends")?;
        if self.external_name()? != "System.Object" {
            return Err(self.unmodelled("a base class other than System.Object"));
        }
        self.expect("{")?;

        let mut fields: Vec<(String, Ty)> = Vec::new();
        let mut methods: Vec<Method> = Vec::new();
        let mut entry = None;
        while !self.eat("}") {
            match self.word()?.as_str() {
                ".field" => {
                    self.no_attribute()?;
                    if !self.eat_word("public") {
                        self.expect_word("private")?;
                    }
                    self.no_attribute()?;
                    self.expect_word("static")?;
                    self.no_attribute()?;
                    let ty = self.ty()?;
                    self.storable(&ty, "a field")?;
                    let name = self.name()?;
                    if fields.iter().any(|f| f.0 == name) {
                        return Err(self.reject(
                            LoadCode::Duplicate,
                            self.line(),
                            format!("field {name}"),
                        ));
                    }
                    fields.push((name, ty));
                }
                ".method" => {
                    let index = methods.len();
                    let (method, is_entry) = self.method_body(index)?;
                    let same = |m: &Method| m.name == method.name && m.params == method.params;
                    if methods.iter().any(same) {
                        return Err(self.reject(
                            LoadCode::Duplicate,
                            method.line,
                            format!("method {}", method.name),
                        ));
                    }
                    if is_entry {
                        // ECMA-335 II §15.4.1.2: an entry point may also
                        // return `int32` and take `string[]`. Valid, but not
                        // what the back end writes.
                        let args = Ty::Array(Box::new(Ty::String));
                        let valid_ret = matches!(method.ret, Ty::Void | Ty::Int32);
                        let valid_args = method.params.is_empty() || method.params == [args];
                        let plain = method.ret == Ty::Void && method.params.is_empty();
                        if entry.is_none() && valid_ret && valid_args && !plain {
                            return Err(LoadError::Unmodelled {
                                what: "an entry point other than `static void()`".into(),
                                method: method.name,
                                line: method.line,
                            });
                        }
                        if entry.is_some() || !plain {
                            return Err(self.reject(
                                LoadCode::BadEntryPoint,
                                method.line,
                                "one `static void()` only",
                            ));
                        }
                        entry = Some(index);
                    }
                    methods.push(method);
                    self.method.clear();
                }
                other => return Err(self.unmodelled(format!("class member `{other}`"))),
            }
        }
        let entry = entry
            .ok_or_else(|| self.reject(LoadCode::BadEntryPoint, self.line(), "no `.entrypoint`"))?;
        self.resolve(&fields, &mut methods)?;
        Ok(Module {
            fields: fields.into_iter().map(|f| f.1).collect(),
            methods,
            entry,
        })
    }

    /// Turn every by-name reference into an index, or refuse it.
    fn resolve(
        &mut self,
        fields: &[(String, Ty)],
        methods: &mut [Method],
    ) -> Result<(), LoadError> {
        for fix in std::mem::take(&mut self.fixups) {
            self.method = methods[fix.method].name.clone();
            let shown = format!("{}::{}", fix.owner, fix.name);
            let unknown = |p: &Parser| p.reject(LoadCode::UnknownMember, fix.line, shown.clone());
            let resolved = if fix.owner == self.class {
                match &fix.params {
                    None => {
                        let i = fields
                            .iter()
                            .position(|f| f.0 == fix.name && f.1 == fix.ret)
                            .ok_or_else(|| unknown(self))?;
                        Err(i)
                    }
                    Some(params) => {
                        let i = methods
                            .iter()
                            .position(|m| {
                                m.name == fix.name && &m.params == params && m.ret == fix.ret
                            })
                            .filter(|_| !fix.instance)
                            .ok_or_else(|| unknown(self))?;
                        Ok(Callee::Method(i))
                    }
                }
            } else {
                let params = fix.params.as_deref().unwrap_or_default();
                let spelled = format!(
                    "{}{} {shown}({})",
                    if fix.instance { "instance " } else { "" },
                    spell(&fix.ret),
                    params.iter().map(spell).collect::<Vec<_>>().join(",")
                );
                match SHIMS.iter().find(|s| s.1 == spelled) {
                    Some((shim, _)) => Ok(Callee::Shim(*shim)),
                    None => {
                        return Err(LoadError::Unmodelled {
                            what: format!("library member `{spelled}`"),
                            method: self.method.clone(),
                            line: fix.line,
                        })
                    }
                }
            };
            let op = &mut methods[fix.method].code[fix.instr].op;
            match (resolved, op) {
                (Ok(callee), Op::Call(slot)) => *slot = callee,
                (Err(field), Op::LdSFld(slot) | Op::StSFld(slot)) => *slot = field,
                _ => return Err(self.reject(LoadCode::UnknownMember, fix.line, shown)),
            }
        }
        self.method.clear();
        Ok(())
    }

    // ── types and names ─────────────────────────────────────────────────────

    /// `[Assembly]Namespace.Type`, with the assembly declared `extern`.
    fn external_name(&mut self) -> Result<String, LoadError> {
        self.expect("[")?;
        let assembly = self.word()?;
        if !self.externs.contains(&assembly) {
            return Err(self.reject(
                LoadCode::UnknownMember,
                self.line(),
                format!("undeclared assembly {assembly}"),
            ));
        }
        self.expect("]")?;
        self.word()
    }

    fn named_type(&mut self, name: &str) -> Result<Ty, LoadError> {
        Ok(match name {
            "System.Byte" => Ty::UInt8,
            "System.Int32" => Ty::Int32,
            "System.Int64" => Ty::Int64,
            "System.Single" => Ty::Float32,
            "System.Double" => Ty::Float64,
            "System.String" => Ty::String,
            "System.Object" => Ty::Object,
            "System.IO.TextWriter" => Ty::Class(Class::TextWriter),
            "System.IO.TextReader" => Ty::Class(Class::TextReader),
            "System.IO.Stream" => Ty::Class(Class::Stream),
            "System.Globalization.CultureInfo" => Ty::Class(Class::CultureInfo),
            "System.IFormatProvider" => Ty::Class(Class::FormatProvider),
            "System.Text.Encoding" => Ty::Class(Class::Encoding),
            "System.Exception" => Ty::Class(Class::Exception),
            other => return Err(self.unmodelled(format!("type `{other}`"))),
        })
    }

    /// A managed pointer may only live where it cannot outlive its frame: in
    /// an argument or on the evaluation stack. A static field or a return
    /// value would carry `ldloca`'s address out, and a later `stind.i4` would
    /// write into whatever frame then sits there. (ECMA-335 III §1.8.1.2.1;
    /// CoreCLR refuses byref static fields.)
    ///
    /// With no byref fields or returns, `stsfld`, `ret`, `stelem` and `box`
    /// of a pointer are all type mismatches in the verifier.
    fn storable(&self, ty: &Ty, place: &str) -> Result<(), LoadError> {
        if matches!(ty, Ty::ByRef(_) | Ty::Void) {
            return Err(self.reject(
                LoadCode::BadType,
                self.line(),
                format!("{ty:?} as {place}"),
            ));
        }
        Ok(())
    }

    /// An instruction's type operand. Here, and only here, `ilasm` also takes
    /// a bare `[A]T`; it takes no `[]` after one (that needs `class [A]T[]`).
    fn type_spec(&mut self) -> Result<Ty, LoadError> {
        if !matches!(self.peek(), Some(Tok::Punct("["))) {
            return self.ty();
        }
        let name = self.external_name()?;
        let ty = self.named_type(&name)?;
        if matches!(self.peek(), Some(Tok::Punct("[" | "&"))) {
            return Err(self.syntax("`[A]T[]` and `[A]T&` need `class`"));
        }
        Ok(ty)
    }

    fn ty(&mut self) -> Result<Ty, LoadError> {
        let mut ty = if matches!(self.peek(), Some(Tok::Punct("["))) {
            // A signature names a library class as `class [A]T`; `ilasm`
            // rejects the bare form.
            return Err(self.syntax("a library type here needs `class`"));
        } else {
            match self.word()?.as_str() {
                "void" => Ty::Void,
                "bool" => Ty::Bool,
                "char" => Ty::Char,
                "uint8" => Ty::UInt8,
                "unsigned" => {
                    self.expect_word("int8")?;
                    Ty::UInt8
                }
                "int32" => Ty::Int32,
                "int64" => Ty::Int64,
                "float32" => Ty::Float32,
                "float64" => Ty::Float64,
                "string" => Ty::String,
                "object" => Ty::Object,
                "class" => {
                    let name = self.external_name()?;
                    self.named_type(&name)?
                }
                other => return Err(self.unmodelled(format!("type `{other}`"))),
            }
        };
        // `void` is only ever a whole type: no `void[]` and no `void&`.
        if ty == Ty::Void && matches!(self.peek(), Some(Tok::Punct("[" | "&"))) {
            let next_closes = matches!(self.toks.get(self.pos + 1), Some((Tok::Punct("]"), _)));
            if next_closes || matches!(self.peek(), Some(Tok::Punct("&"))) {
                return Err(self.reject(LoadCode::BadType, self.line(), "void[] or void&"));
            }
        }
        let mut depth = 0;
        // `T[]` is an array; `T [Assembly]…` is a type followed by an owner.
        while matches!(self.peek(), Some(Tok::Punct("[")))
            && matches!(self.toks.get(self.pos + 1), Some((Tok::Punct("]"), _)))
        {
            self.pos += 2;
            depth += 1;
            if depth > 2 {
                return Err(self.unmodelled("arrays nested more than twice"));
            }
            ty = Ty::Array(Box::new(ty));
        }
        if self.eat("&") {
            ty = Ty::ByRef(Box::new(ty));
        }
        Ok(ty)
    }

    /// `(T [name], …)`. Returns types and the names given.
    fn declarations(&mut self) -> Result<Vec<(Ty, Option<String>)>, LoadError> {
        self.expect("(")?;
        let mut out = Vec::new();
        if self.eat(")") {
            return Ok(out);
        }
        loop {
            let ty = self.ty()?;
            if ty == Ty::Void {
                return Err(self.syntax("a parameter or local cannot be void"));
            }
            let named = matches!(self.peek(), Some(Tok::Word(_) | Tok::Quoted(_)));
            let name = if named { Some(self.name()?) } else { None };
            out.push((ty, name));
            if out.len() > MAX_LOCALS {
                return Err(self.unmodelled("more than 4096 parameters or locals"));
            }
            if self.eat(")") {
                return Ok(out);
            }
            self.expect(",")?;
        }
    }

    // ── methods ─────────────────────────────────────────────────────────────

    fn method_body(&mut self, index: usize) -> Result<(Method, bool), LoadError> {
        let line = self.line();
        self.no_attribute()?;
        if !self.eat_word("public") {
            self.expect_word("private")?;
        }
        self.no_attribute()?;
        self.expect_word("static")?;
        self.no_attribute()?;
        let ret = self.ty()?;
        if ret != Ty::Void {
            self.storable(&ret, "a method return")?;
        }
        let name = self.name()?;
        self.method = name.clone();
        let params = self.declarations()?;
        self.no_attribute()?;
        self.expect_word("cil")?;
        self.no_attribute()?;
        self.expect_word("managed")?;
        self.expect("{")?;

        // `ilasm` defaults: a method with no `.maxstack` gets 8.
        let mut method = Method {
            name,
            ret,
            params: params.iter().map(|p| p.0.clone()).collect(),
            locals: Vec::new(),
            maxstack: 8,
            code: Vec::new(),
            line,
        };
        let mut local_names: HashMap<String, usize> = HashMap::new();
        let mut labels: HashMap<String, usize> = HashMap::new();
        let mut branches = Vec::new();
        let mut entry = false;
        loop {
            if self.eat("}") {
                break;
            }
            let line = self.line();
            // `name:` is a label; anything else is a directive or mnemonic.
            if matches!(self.toks.get(self.pos + 1), Some((Tok::Punct(":"), _))) {
                let label = self.name()?;
                self.expect(":")?;
                if labels.insert(label.clone(), method.code.len()).is_some() {
                    return Err(self.reject(LoadCode::Duplicate, line, format!("label {label}")));
                }
                continue;
            }
            let word = self.word()?;
            match word.as_str() {
                ".entrypoint" => entry = true,
                ".maxstack" => {
                    let n = self.integer()?;
                    method.maxstack = usize::try_from(n)
                        .ok()
                        .filter(|&n| n <= MAX_MAXSTACK)
                        .ok_or_else(|| self.unmodelled(format!(".maxstack {n}")))?;
                }
                ".locals" => {
                    if !self.eat_word("init") {
                        return Err(self.reject(
                            LoadCode::UninitialisedLocals,
                            line,
                            ".locals without init",
                        ));
                    }
                    if !method.locals.is_empty() {
                        return Err(self.unmodelled("a second .locals"));
                    }
                    for (slot, (ty, name)) in self.declarations()?.into_iter().enumerate() {
                        if matches!(ty, Ty::ByRef(_)) {
                            return Err(self.unmodelled("a byref local"));
                        }
                        if let Some(name) = name {
                            if local_names.insert(name.clone(), slot).is_some() {
                                return Err(self.reject(
                                    LoadCode::Duplicate,
                                    line,
                                    format!("local {name}"),
                                ));
                            }
                        }
                        method.locals.push(ty);
                    }
                }
                d if d.starts_with('.') => return Err(self.unmodelled(format!("directive `{d}`"))),
                mnemonic => {
                    let at = method.code.len();
                    let op = self.instruction(
                        mnemonic,
                        line,
                        (index, at),
                        &method,
                        &local_names,
                        &mut branches,
                    )?;
                    method.code.push(Instr { op, line });
                }
            }
        }
        for branch in branches {
            let Some(&target) = labels.get(&branch.label) else {
                return Err(self.reject(LoadCode::UnknownLabel, branch.line, branch.label));
            };
            match &mut method.code[branch.instr].op {
                Op::Br(t) | Op::BrTrue(t) | Op::BrFalse(t) | Op::BrCmp(_, t) => *t = target,
                _ => return Err(self.reject(LoadCode::Syntax, branch.line, "not a branch")),
            }
        }
        // A label at the very end names no instruction.
        if labels.values().any(|&t| t >= method.code.len()) {
            return Err(self.reject(
                LoadCode::FallsOffEnd,
                self.line(),
                "a label ends the method",
            ));
        }
        Ok((method, entry))
    }

    /// `ldloc V_0`, `ldloc bytes`, `ldloc 0`.
    fn local(
        &mut self,
        method: &Method,
        names: &HashMap<String, usize>,
    ) -> Result<usize, LoadError> {
        let line = self.line();
        let slot = match self.peek() {
            Some(Tok::Word(w)) if w.starts_with(|c: char| c.is_ascii_digit()) => {
                usize::try_from(self.integer()?).ok()
            }
            _ => names.get(&self.name()?).copied(),
        };
        slot.filter(|&s| s < method.locals.len())
            .ok_or_else(|| self.reject(LoadCode::BadIndex, line, "undeclared local"))
    }

    fn argument(&mut self, method: &Method) -> Result<usize, LoadError> {
        let line = self.line();
        let n = self.integer()?;
        usize::try_from(n)
            .ok()
            .filter(|&s| s < method.params.len())
            .ok_or_else(|| self.reject(LoadCode::BadIndex, line, format!("argument {n}")))
    }

    /// `(AA BB …)`: exactly `n` little-endian bytes.
    fn bytes(&mut self, n: Option<usize>) -> Result<Vec<u8>, LoadError> {
        self.expect("(")?;
        let mut out = Vec::new();
        while !self.eat(")") {
            let w = self.word()?;
            let byte = u8::from_str_radix(&w, 16).ok().filter(|_| w.len() <= 2);
            out.push(byte.ok_or_else(|| self.syntax(format!("`{w}` is not a hex byte")))?);
        }
        if n.is_some_and(|n| n != out.len()) {
            return Err(self.syntax("wrong number of bytes"));
        }
        Ok(out)
    }

    /// `ilasm` also takes `ldc.r8 1.5` and `float64(0x…)`; only the byte
    /// form, which the back end writes, is modelled.
    fn float_bytes(&mut self, n: usize) -> Result<Vec<u8>, LoadError> {
        if matches!(self.peek(), Some(Tok::Word(_))) {
            return Err(self.unmodelled("a floating-point literal not written as bytes"));
        }
        self.bytes(Some(n))
    }

    /// `[instance] ret Owner::name(params)`, or a field reference without
    /// the parameter list.
    fn member(&mut self, at: (usize, usize), call: bool, line: u32) -> Result<(), LoadError> {
        let instance = self.eat_word("instance");
        let ret = self.ty()?;
        let owner = if matches!(self.peek(), Some(Tok::Punct("["))) {
            self.external_name()?
        } else {
            self.name()?
        };
        self.expect("::")?;
        let name = match self.peek() {
            Some(Tok::Word(w)) if w == ".ctor" => self.word()?,
            _ => self.name()?,
        };
        let params = if call {
            Some(self.declarations()?.into_iter().map(|d| d.0).collect())
        } else {
            None
        };
        self.fixups.push(Fixup {
            method: at.0,
            instr: at.1,
            owner,
            name,
            instance,
            ret,
            params,
            line,
        });
        Ok(())
    }

    fn instruction(
        &mut self,
        mnemonic: &str,
        line: u32,
        at: (usize, usize),
        method: &Method,
        names: &HashMap<String, usize>,
        branches: &mut Vec<Branch>,
    ) -> Result<Op, LoadError> {
        if !FORMS.contains(&mnemonic) {
            return Err(LoadError::Unmodelled {
                what: format!("instruction `{mnemonic}`"),
                method: self.method.clone(),
                line,
            });
        }
        let mut branch = |p: &mut Parser| -> Result<usize, LoadError> {
            let label = p.name()?;
            branches.push(Branch {
                instr: at.1,
                label,
                line,
            });
            Ok(0)
        };
        Ok(match mnemonic {
            "ldarg" => Op::LdArg(self.argument(method)?),
            "starg" => Op::StArg(self.argument(method)?),
            "ldloc" => Op::LdLoc(self.local(method, names)?),
            "stloc" => Op::StLoc(self.local(method, names)?),
            "ldloca" => Op::LdLocA(self.local(method, names)?),
            "ldc.i4" => {
                // `0xFFFFFFFF` is a legal int32 spelling; -1 and 2³²-1 both are.
                let n = self.integer()?;
                let ok = (i64::from(i32::MIN)..=i64::from(u32::MAX)).contains(&n);
                Op::LdcI4(if ok {
                    n as i32
                } else {
                    return Err(self.syntax("ldc.i4 out of range"));
                })
            }
            "ldc.i4.s" => {
                let n = self.integer()?;
                Op::LdcI4(i32::from(
                    i8::try_from(n).map_err(|_| self.syntax("ldc.i4.s out of range"))?,
                ))
            }
            "ldc.i4.0" => Op::LdcI4(0),
            "ldc.i4.1" => Op::LdcI4(1),
            "ldc.i4.2" => Op::LdcI4(2),
            "ldc.i4.m1" => Op::LdcI4(-1),
            "ldc.i8" => Op::LdcI8(self.integer()?),
            "ldc.r4" => {
                let b = self.float_bytes(4)?;
                Op::LdcR4(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            }
            "ldc.r8" => {
                let b = self.float_bytes(8)?;
                Op::LdcR8(f64::from_le_bytes([
                    b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
                ]))
            }
            "ldstr" => {
                if self.eat_word("bytearray") {
                    let b = self.bytes(None)?;
                    if b.len() % 2 != 0 {
                        return Err(self.syntax("ldstr bytearray needs UTF-16 code units"));
                    }
                    Op::LdStr(
                        b.as_chunks::<2>()
                            .0
                            .iter()
                            .map(|&c| u16::from_le_bytes(c))
                            .collect(),
                    )
                } else {
                    match self.next()? {
                        Tok::Str(s) => Op::LdStr(s.encode_utf16().collect()),
                        _ => return Err(self.syntax("ldstr needs a string")),
                    }
                }
            }
            "ldnull" => Op::LdNull,
            "add" => Op::Bin(BinOp::Add),
            "sub" => Op::Bin(BinOp::Sub),
            "mul" => Op::Bin(BinOp::Mul),
            "div" => Op::Bin(BinOp::Div),
            "rem" => Op::Bin(BinOp::Rem),
            "and" => Op::Bin(BinOp::And),
            "or" => Op::Bin(BinOp::Or),
            "xor" => Op::Bin(BinOp::Xor),
            "add.ovf" => Op::Bin(BinOp::AddOvf),
            "sub.ovf" => Op::Bin(BinOp::SubOvf),
            "mul.ovf" => Op::Bin(BinOp::MulOvf),
            "shl" => Op::Shift(ShiftOp::Shl),
            "shr" => Op::Shift(ShiftOp::Shr),
            "shr.un" => Op::Shift(ShiftOp::ShrUn),
            "neg" => Op::Neg,
            "not" => Op::Not,
            "ceq" => Op::Compare(Cmp::Eq),
            "cgt" => Op::Compare(Cmp::Gt),
            "cgt.un" => Op::Compare(Cmp::GtUn),
            "clt" => Op::Compare(Cmp::Lt),
            "br" => Op::Br(branch(self)?),
            "brtrue" => Op::BrTrue(branch(self)?),
            "brfalse" => Op::BrFalse(branch(self)?),
            "beq" => Op::BrCmp(Cmp::Eq, branch(self)?),
            "bge" => Op::BrCmp(Cmp::Ge, branch(self)?),
            "bgt.un" => Op::BrCmp(Cmp::GtUn, branch(self)?),
            "ble.un" => Op::BrCmp(Cmp::LeUn, branch(self)?),
            "blt" => Op::BrCmp(Cmp::Lt, branch(self)?),
            "blt.un" => Op::BrCmp(Cmp::LtUn, branch(self)?),
            "bne.un" => Op::BrCmp(Cmp::NeUn, branch(self)?),
            "conv.i4" => Op::Conv(Conv::I4),
            "conv.i8" => Op::Conv(Conv::I8),
            "conv.u1" => Op::Conv(Conv::U1),
            "conv.u2" => Op::Conv(Conv::U2),
            "conv.r8" => Op::Conv(Conv::R8),
            "conv.ovf.i4" => Op::Conv(Conv::OvfI4),
            "conv.ovf.i8" => Op::Conv(Conv::OvfI8),
            "pop" => Op::Pop,
            "ret" => Op::Ret,
            "throw" => Op::Throw,
            "call" | "callvirt" => {
                self.member(at, true, line)?;
                // `callvirt` needs an object to dispatch on.
                if mnemonic == "callvirt" && !self.fixups.last().is_some_and(|f| f.instance) {
                    return Err(self.reject(LoadCode::Syntax, line, "callvirt of a static method"));
                }
                Op::Call(Callee::Method(0))
            }
            "newobj" => {
                self.expect_word("instance")?;
                self.expect_word("void")?;
                if self.external_name()? != "System.Exception" {
                    return Err(self.unmodelled("newobj of a type other than System.Exception"));
                }
                self.expect("::")?;
                self.expect_word(".ctor")?;
                let params = self.declarations()?;
                if !matches!(params.as_slice(), [(Ty::String, None)]) {
                    return Err(self.unmodelled("an Exception constructor other than (string)"));
                }
                Op::NewException
            }
            "box" | "unbox.any" => {
                let ty = self.type_spec()?;
                if ty != Ty::Int32 {
                    return Err(
                        self.unmodelled(format!("{mnemonic} of a type other than System.Int32"))
                    );
                }
                if mnemonic == "box" {
                    Op::Box(ty)
                } else {
                    Op::UnboxAny(ty)
                }
            }
            "castclass" | "isinst" => {
                let ty = self.type_spec()?;
                if ty != Ty::Array(Box::new(Ty::Object)) {
                    return Err(
                        self.unmodelled(format!("{mnemonic} to a type other than object[]"))
                    );
                }
                if mnemonic == "isinst" {
                    Op::IsInst(ty)
                } else {
                    Op::CastClass(ty)
                }
            }
            "newarr" => {
                let ty = self.type_spec()?;
                if matches!(ty, Ty::Void | Ty::ByRef(_) | Ty::Class(_)) {
                    return Err(self.unmodelled("newarr of this type"));
                }
                Op::NewArr(ty)
            }
            "ldlen" => Op::LdLen,
            "ldelem.ref" => Op::LdElem(Elem::Ref),
            "ldelem.u1" => Op::LdElem(Elem::U1),
            "ldelem.i4" => Op::LdElem(Elem::I4),
            "ldelem.i8" => Op::LdElem(Elem::I8),
            "ldelem.r4" => Op::LdElem(Elem::R4),
            "ldelem.r8" => Op::LdElem(Elem::R8),
            "stelem.ref" => Op::StElem(Elem::Ref),
            "stelem.i1" => Op::StElem(Elem::I1),
            "stelem.i4" => Op::StElem(Elem::I4),
            "stelem.i8" => Op::StElem(Elem::I8),
            "stelem.r4" => Op::StElem(Elem::R4),
            "stelem.r8" => Op::StElem(Elem::R8),
            "stind.i4" => Op::StIndI4,
            "ldsfld" => {
                self.member(at, false, line)?;
                Op::LdSFld(0)
            }
            "stsfld" => {
                self.member(at, false, line)?;
                Op::StSFld(0)
            }
            other => return Err(self.unmodelled(format!("instruction `{other}`"))),
        })
    }
}
