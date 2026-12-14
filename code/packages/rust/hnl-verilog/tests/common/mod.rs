//! # Shared test support: parse, import, interpret
//!
//! Everything here is written **from the spec, not from the writer**. It
//! shares no code with `src/`: not the name spellings, not the templates, not
//! the section order. If the writer and this file both misread the spec in the
//! same way the tests could still agree, which is why slice 2 adds an external
//! tool; but a slip in only one of them is caught.
//!
//! Three pieces:
//!
//! * [`parse_module`]: text -> [`Module`], through the repository's own
//!   Verilog parser. That parser reads plain identifiers only, so a small
//!   scanner first replaces each escaped identifier by a plain one, **after
//!   checking the escaping rules itself** (see [`shim`]).
//! * [`import`]: [`Module`] -> `FlatNetlist`, the inverse of the writer.
//! * [`Interp`]: a glitch-free **settle-then-fire** evaluator of a
//!   [`Module`] (continuous assignments, `posedge` blocks, non-blocking
//!   assignment, three-valued logic), compared against `hnl_flat::Machine`
//!   by the simulation tests. It is one legal schedule of the IEEE 1364
//!   rules, not a model of zero-width pulses or of `x` propagation through
//!   races; an Icarus vote is planned for slice 2 (spec sections 7 and 10).
//!
//! The module also holds a seeded netlist generator ([`random_net`]) with
//! hostile names, used by the read-back, simulation and mutation tests.

#![allow(dead_code)]

use std::collections::HashMap;

use coding_adventures_verilog_parser::parse_verilog_with_version;
use hnl_flat::{Cell, CellKind, FlatNetlist, Flop, FlopKind, InputPort, OutputPort, Symbol};
use parser::grammar_parser::{ASTNodeOrToken, GrammarASTNode};

// ---------------------------------------------------------------- the shim

/// Replace every escaped identifier by a plain identifier `e<k>`.
///
/// The repository's Verilog parser has no rule for escaped identifiers (its
/// grammar says `NAME` where the standard says identifier), so the tests
/// translate them first. The translation is where the **escaping rules are
/// checked independently of the writer**:
///
/// * a backslash starts an escaped identifier and nothing else in the file may
///   contain a backslash;
/// * the identifier runs to the next whitespace byte, and that byte must be a
///   single space or the newline that ends the line;
/// * the identifier must be non-empty and made of bytes `0x21..=0x7E`.
///
/// Returns the plain text and the table `k -> original name`.
pub fn shim(src: &str) -> Result<(String, Vec<String>), String> {
    // The only plain words the writer may emit (spec 1).
    const KEYWORDS: [&str; 12] = [
        "module",
        "endmodule",
        "input",
        "output",
        "wire",
        "reg",
        "assign",
        "always",
        "posedge",
        "or",
        "if",
        "else",
    ];
    let bytes = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut table: Vec<String> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            // A comment runs to the end of the line and holds no backslash.
            let end = src[i..].find('\n').map_or(bytes.len(), |n| i + n);
            if src[i..end].contains('\\') {
                return Err("backslash in a comment".into());
            }
            out.push_str(&src[i..end]);
            i = end;
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let mut end = i;
            while end < bytes.len()
                && (bytes[end].is_ascii_alphanumeric() || matches!(bytes[end], b'_' | b'$'))
            {
                end += 1;
            }
            let word = &src[i..end];
            // `b0` in `1'b0` is the base letter of a sized literal.
            let literal_base = i > 0 && bytes[i - 1] == b'\'';
            if !literal_base && !KEYWORDS.contains(&word) {
                return Err(format!("unescaped identifier {word:?}"));
            }
            out.push_str(word);
            i = end;
            continue;
        }
        if b != b'\\' {
            out.push(b as char);
            i += 1;
            continue;
        }
        let start = i + 1;
        let mut end = start;
        while end < bytes.len() && !bytes[end].is_ascii_whitespace() {
            end += 1;
        }
        if end == start {
            return Err("empty escaped identifier".into());
        }
        if end == bytes.len() {
            return Err("escaped identifier without a terminator".into());
        }
        if !matches!(bytes[end], b' ' | b'\n') {
            return Err(format!("bad terminator byte {:#x}", bytes[end]));
        }
        let name = &src[start..end];
        if !name.bytes().all(|c| (0x21..=0x7E).contains(&c)) {
            return Err(format!("non-printable byte in escaped name {name:?}"));
        }
        if name.contains('\\') {
            return Err("backslash inside an escaped identifier".into());
        }
        let k = *index.entry(name.to_string()).or_insert_with(|| {
            table.push(name.to_string());
            table.len() - 1
        });
        out.push('e');
        out.push_str(&k.to_string());
        // The terminator itself stays (as a space or newline).
        i = end;
    }
    Ok((out, table))
}

// --------------------------------------------------------------------- AST

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    And,
    Or,
    Xor,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expr {
    Lit(bool),
    Name(String),
    Not(Box<Expr>),
    Bin(Op, Vec<Expr>),
    Tern(Box<Expr>, Box<Expr>, Box<Expr>),
    Concat(Vec<Expr>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stmt {
    Assign(String, Expr),
    If(Expr, Box<Stmt>, Option<Box<Stmt>>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lhs {
    Name(String),
    Concat(Vec<String>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Wire(String),
    Reg(String),
    Assign(Lhs, Expr),
    /// `(posedge signal)` list and the body.
    Always(Vec<String>, Stmt),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    In,
    Out,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Port {
    pub dir: Dir,
    pub width: u32,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Module {
    pub name: String,
    pub ports: Vec<Port>,
    pub items: Vec<Item>,
}

fn nodes(n: &GrammarASTNode) -> impl Iterator<Item = &GrammarASTNode> {
    n.children.iter().filter_map(|c| match c {
        ASTNodeOrToken::Node(x) => Some(x),
        ASTNodeOrToken::Token(_) => None,
    })
}

fn tokens(n: &GrammarASTNode) -> impl Iterator<Item = &str> {
    n.children.iter().filter_map(|c| match c {
        ASTNodeOrToken::Token(t) => Some(t.value.as_str()),
        ASTNodeOrToken::Node(_) => None,
    })
}

fn first_node<'a>(n: &'a GrammarASTNode, rule: &str) -> Option<&'a GrammarASTNode> {
    nodes(n).find(|x| x.rule_name == rule)
}

struct Conv<'a> {
    table: &'a [String],
}

impl Conv<'_> {
    /// A plain identifier `e<k>` back to the original name.
    fn name(&self, plain: &str) -> Result<String, String> {
        let k: usize = plain
            .strip_prefix('e')
            .and_then(|d| d.parse().ok())
            .ok_or_else(|| format!("not a shimmed identifier: {plain:?}"))?;
        self.table
            .get(k)
            .cloned()
            .ok_or_else(|| format!("identifier index {k} out of range"))
    }

    fn expr(&self, n: &GrammarASTNode) -> Result<Expr, String> {
        let ops: Vec<&GrammarASTNode> = nodes(n).collect();
        match n.rule_name.as_str() {
            "expression"
            | "or_expr"
            | "and_expr"
            | "equality_expr"
            | "relational_expr"
            | "shift_expr"
            | "additive_expr"
            | "multiplicative_expr"
            | "power_expr" => {
                if ops.len() == 1 && tokens(n).next().is_none() {
                    self.expr(ops[0])
                } else {
                    Err(format!("unsupported operator in {}", n.rule_name))
                }
            }
            "bit_or_expr" | "bit_xor_expr" | "bit_and_expr" => {
                if ops.len() == 1 {
                    return self.expr(ops[0]);
                }
                let op = match n.rule_name.as_str() {
                    "bit_or_expr" => Op::Or,
                    "bit_xor_expr" => Op::Xor,
                    _ => Op::And,
                };
                let args = ops
                    .iter()
                    .map(|x| self.expr(x))
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(Expr::Bin(op, args))
            }
            "ternary_expr" => {
                if ops.len() == 1 {
                    self.expr(ops[0])
                } else if ops.len() == 3 {
                    Ok(Expr::Tern(
                        Box::new(self.expr(ops[0])?),
                        Box::new(self.expr(ops[1])?),
                        Box::new(self.expr(ops[2])?),
                    ))
                } else {
                    Err("malformed ternary".into())
                }
            }
            "unary_expr" => {
                let toks: Vec<&str> = tokens(n).collect();
                match (toks.as_slice(), ops.as_slice()) {
                    ([], [one]) => self.expr(one),
                    (["~"], [one]) => Ok(Expr::Not(Box::new(self.expr(one)?))),
                    _ => Err(format!("unsupported unary form {toks:?}")),
                }
            }
            "primary" => {
                let toks: Vec<&str> = tokens(n).collect();
                match (toks.as_slice(), ops.as_slice()) {
                    (["(", ")"], [inner]) => self.expr(inner),
                    (["1'b0"], []) => Ok(Expr::Lit(false)),
                    (["1'b1"], []) => Ok(Expr::Lit(true)),
                    ([one], []) => Ok(Expr::Name(self.name(one)?)),
                    ([], [c]) if c.rule_name == "concatenation" => self.expr(c),
                    _ => Err(format!("unsupported primary {toks:?}")),
                }
            }
            "concatenation" => Ok(Expr::Concat(
                ops.iter()
                    .map(|x| self.expr(x))
                    .collect::<Result<Vec<_>, _>>()?,
            )),
            other => Err(format!("unexpected rule {other}")),
        }
    }

    fn lhs(&self, n: &GrammarASTNode) -> Result<Lhs, String> {
        if let Some(c) = first_node(n, "concatenation") {
            let mut names = Vec::new();
            for e in nodes(c) {
                match self.expr(e)? {
                    Expr::Name(x) => names.push(x),
                    other => return Err(format!("lhs element {other:?}")),
                }
            }
            Ok(Lhs::Concat(names))
        } else {
            let t = tokens(n).next().ok_or("empty lvalue")?;
            Ok(Lhs::Name(self.name(t)?))
        }
    }

    fn stmt(&self, n: &GrammarASTNode) -> Result<Stmt, String> {
        // statement -> if_statement | nonblocking_assignment ;
        let inner = nodes(n).next().ok_or("empty statement")?;
        match inner.rule_name.as_str() {
            "nonblocking_assignment" => {
                let l = first_node(inner, "lvalue").ok_or("no lvalue")?;
                let e = first_node(inner, "expression").ok_or("no rhs")?;
                match self.lhs(l)? {
                    Lhs::Name(q) => Ok(Stmt::Assign(q, self.expr(e)?)),
                    Lhs::Concat(_) => Err("concatenated flop target".into()),
                }
            }
            "if_statement" => {
                let cond = first_node(inner, "expression").ok_or("no condition")?;
                let arms: Vec<&GrammarASTNode> = nodes(inner)
                    .filter(|x| x.rule_name == "statement")
                    .collect();
                let then = Box::new(self.stmt(arms.first().ok_or("no then")?)?);
                let els = match arms.get(1) {
                    Some(e) => Some(Box::new(self.stmt(e)?)),
                    None => None,
                };
                Ok(Stmt::If(self.expr(cond)?, then, els))
            }
            other => Err(format!("unexpected statement {other}")),
        }
    }

    fn range_width(&self, r: &GrammarASTNode) -> Result<u32, String> {
        // [hi:0]
        let mut nums = Vec::new();
        fn collect(n: &GrammarASTNode, out: &mut Vec<u32>) {
            for c in &n.children {
                match c {
                    ASTNodeOrToken::Token(t) => {
                        if let Ok(v) = t.value.parse::<u32>() {
                            out.push(v);
                        }
                    }
                    ASTNodeOrToken::Node(x) => collect(x, out),
                }
            }
        }
        collect(r, &mut nums);
        match nums.as_slice() {
            [hi, 0] => Ok(hi + 1),
            other => Err(format!("unsupported range {other:?}")),
        }
    }

    fn module(&self, m: &GrammarASTNode) -> Result<Module, String> {
        let name = self.name(
            tokens(m)
                .nth(1)
                .ok_or_else(|| "module without a name".to_string())?,
        )?;
        let mut ports = Vec::new();
        if let Some(list) = first_node(m, "port_list") {
            for p in nodes(list).filter(|x| x.rule_name == "port") {
                let dir = match tokens(first_node(p, "port_direction").ok_or("no dir")?).next() {
                    Some("input") => Dir::In,
                    Some("output") => Dir::Out,
                    other => return Err(format!("direction {other:?}")),
                };
                let width = match first_node(p, "range") {
                    Some(r) => self.range_width(r)?,
                    None => 1,
                };
                let name = self.name(tokens(p).next().ok_or("port without a name")?)?;
                ports.push(Port { dir, width, name });
            }
        }
        let mut items = Vec::new();
        for it in nodes(m).filter(|x| x.rule_name == "module_item") {
            let inner = nodes(it).next().ok_or("empty item")?;
            match inner.rule_name.as_str() {
                "net_declaration" => {
                    let ty = tokens(first_node(inner, "net_type").ok_or("no net type")?)
                        .next()
                        .ok_or("no net type token")?
                        .to_string();
                    let list = first_node(inner, "name_list").ok_or("no names")?;
                    let names: Vec<String> = tokens(list)
                        .filter(|t| *t != ",")
                        .map(|t| self.name(t))
                        .collect::<Result<_, _>>()?;
                    if names.len() != 1 {
                        return Err("one name per declaration".into());
                    }
                    items.push(match ty.as_str() {
                        "wire" => Item::Wire(names[0].clone()),
                        "reg" => Item::Reg(names[0].clone()),
                        other => return Err(format!("net type {other}")),
                    });
                }
                "continuous_assign" => {
                    let a = first_node(inner, "assignment").ok_or("no assignment")?;
                    let l = first_node(a, "lvalue").ok_or("no lvalue")?;
                    let e = first_node(a, "expression").ok_or("no rhs")?;
                    items.push(Item::Assign(self.lhs(l)?, self.expr(e)?));
                }
                "always_construct" => {
                    let sens = first_node(inner, "sensitivity_list").ok_or("no sens")?;
                    let mut edges = Vec::new();
                    for s in nodes(sens).filter(|x| x.rule_name == "sensitivity_item") {
                        if tokens(s).next() != Some("posedge") {
                            return Err("only posedge is emitted".into());
                        }
                        match self.expr(first_node(s, "expression").ok_or("no sens expr")?)? {
                            Expr::Name(x) => edges.push(x),
                            other => return Err(format!("sensitivity {other:?}")),
                        }
                    }
                    let body = first_node(inner, "statement").ok_or("no body")?;
                    items.push(Item::Always(edges, self.stmt(body)?));
                }
                other => return Err(format!("unexpected module item {other}")),
            }
        }
        Ok(Module { name, ports, items })
    }
}

/// Text -> [`Module`]: shim, parse with the repository's parser, convert.
pub fn parse_module(src: &str) -> Result<Module, String> {
    let (plain, table) = shim(src)?;
    let ast = parse_verilog_with_version(&plain, "2001")?;
    let desc: Vec<&GrammarASTNode> = nodes(&ast).collect();
    if desc.len() != 1 {
        return Err(format!("expected one module, found {}", desc.len()));
    }
    let m = first_node(desc[0], "module_declaration").ok_or("no module")?;
    Conv { table: &table }.module(m)
}

// ------------------------------------------------------------------ importer

/// `name#<digits>` -> `(name, bit)`; the name part is non-empty.
fn split_symbol(s: &str) -> Option<(&str, u32)> {
    let (name, bit) = s.split_once('#')?;
    if name.is_empty() || !bit.bytes().all(|b| b.is_ascii_digit()) || bit.is_empty() {
        return None;
    }
    Some((name, bit.parse().ok()?))
}

/// `#<digits>` -> the number.
fn generated(s: &str) -> Option<u32> {
    let d = s.strip_prefix('#')?;
    if d.is_empty() || !d.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    d.parse().ok()
}

fn is_strobe(s: &str) -> bool {
    s.strip_prefix('#')
        .and_then(|d| d.strip_suffix('s'))
        .is_some_and(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
}

/// Rebuild a `FlatNetlist` from a parsed module, using only the rules of
/// spec sections 2, 3 and 4. Returns an error string naming the first thing
/// that does not look like writer output.
pub fn import(m: &Module) -> Result<FlatNetlist, String> {
    // ---- ports -----------------------------------------------------------
    let mut inputs: Vec<InputPort> = Vec::new();
    let mut out_ports: Vec<(String, u32)> = Vec::new();
    for p in &m.ports {
        match p.dir {
            Dir::In => inputs.push(InputPort {
                name: p.name.clone(),
                width: p.width,
            }),
            Dir::Out => out_ports.push((p.name.clone(), p.width)),
        }
    }
    let ib: u32 = inputs.iter().map(|p| p.width).sum();
    let q0 = 2 + ib;

    // name -> id for everything that is an input bit.
    let mut id_of: HashMap<String, u32> = HashMap::new();
    let mut next = 2u32;
    for p in &inputs {
        if p.width == 1 {
            id_of.insert(p.name.clone(), next);
        }
        next += p.width;
    }
    // Vector inputs: the unpack assigns give the bit names.
    let mut unpacked_names: Vec<String> = Vec::new();
    for item in &m.items {
        if let Item::Assign(Lhs::Concat(names), rhs) = item {
            // Fail closed: the only concatenation the writer puts on a
            // left-hand side is the unpacking of a vector input port.
            let Expr::Name(port) = rhs else {
                return Err("a concatenation on the left of something that is not a port".into());
            };
            let mut start = 2u32;
            let mut found = None;
            for p in &inputs {
                if &p.name == port {
                    found = Some((start, p.width));
                }
                start += p.width;
            }
            let (start, width) = found.ok_or("unpack of an unknown port")?;
            if names.iter().any(|n| id_of.contains_key(n)) {
                return Err("unpack of a bit that is already named".into());
            }
            if width < 2 || names.len() != width as usize {
                return Err("unpack width mismatch".into());
            }
            for (i, n) in names.iter().enumerate() {
                let bit = width - 1 - i as u32;
                if *n != format!("{port}@{bit}") {
                    return Err(format!("unpack bit {n:?} is not {port}@{bit}"));
                }
                id_of.insert(n.clone(), start + bit);
                unpacked_names.push(n.clone());
            }
        }
    }
    let vector_bits: u32 = inputs.iter().filter(|p| p.width > 1).map(|p| p.width).sum();
    if unpacked_names.len() as u32 != vector_bits {
        return Err("a vector input is not unpacked".into());
    }

    // ---- declarations ----------------------------------------------------
    let mut regs: Vec<String> = Vec::new();
    let mut cell_wires: Vec<String> = Vec::new();
    let mut tie_wires: Vec<String> = Vec::new();
    let mut strobes: Vec<String> = Vec::new();
    for item in &m.items {
        match item {
            Item::Reg(n) => regs.push(n.clone()),
            Item::Wire(n) => {
                if unpacked_names.contains(n) {
                    continue;
                }
                if n == "#0" || n == "#1" {
                    tie_wires.push(n.clone());
                } else if is_strobe(n) {
                    strobes.push(n.clone());
                } else {
                    cell_wires.push(n.clone());
                }
            }
            _ => {}
        }
    }
    let f = regs.len() as u32;
    let c0 = q0 + f;
    for (k, n) in regs.iter().enumerate() {
        if id_of.insert(n.clone(), q0 + k as u32).is_some() {
            return Err(format!("flop name {n:?} is reused"));
        }
    }
    for (j, n) in cell_wires.iter().enumerate() {
        if id_of.insert(n.clone(), c0 + j as u32).is_some() {
            return Err(format!("cell name {n:?} is reused"));
        }
    }

    // ---- assignments ------------------------------------------------------
    let operand = |e: &Expr| -> Result<u32, String> {
        match e {
            Expr::Lit(false) => Ok(0),
            Expr::Lit(true) => Ok(1),
            Expr::Name(n) => id_of
                .get(n)
                .copied()
                .ok_or_else(|| format!("unknown operand {n:?}")),
            other => Err(format!("operand is not a scalar: {other:?}")),
        }
    };
    let operands = |es: &[Expr]| -> Result<Vec<u32>, String> { es.iter().map(&operand).collect() };
    let mut cells: Vec<Cell> = Vec::new();
    let mut tie_values: HashMap<String, u32> = HashMap::new();
    let mut strobe_defs: HashMap<String, (String, String)> = HashMap::new();
    let mut out_bits: HashMap<String, Vec<u32>> = HashMap::new();
    for item in &m.items {
        let Item::Assign(Lhs::Name(l), rhs) = item else {
            continue;
        };
        if l == "#0" || l == "#1" {
            let v = match rhs {
                Expr::Lit(b) => u32::from(*b),
                _ => return Err("tie wire driven by a non-literal".into()),
            };
            if v != if l == "#1" { 1 } else { 0 } {
                return Err("tie wire has the wrong value".into());
            }
            tie_values.insert(l.clone(), v);
        } else if is_strobe(l) {
            // s & ~r, as two names.
            match rhs {
                Expr::Bin(Op::And, v) if v.len() == 2 => match (&v[0], &v[1]) {
                    (Expr::Name(s), Expr::Not(r)) => match &**r {
                        Expr::Name(r) => {
                            if strobe_defs
                                .insert(l.clone(), (s.clone(), r.clone()))
                                .is_some()
                            {
                                return Err(format!("strobe {l:?} is defined twice"));
                            }
                        }
                        _ => return Err("strobe reset operand".into()),
                    },
                    _ => return Err("strobe shape".into()),
                },
                _ => return Err("strobe is not s & ~r".into()),
            }
        } else if let Some(bits) = out_ports.iter().find(|(n, _)| n == l) {
            let list: Vec<u32> = match rhs {
                Expr::Concat(es) => operands(es)?.into_iter().rev().collect(),
                one => vec![operand(one)?],
            };
            if list.len() != bits.1 as usize {
                return Err(format!("output {l:?} has the wrong width"));
            }
            if out_bits.insert(l.clone(), list).is_some() {
                return Err(format!("output {l:?} is assigned twice"));
            }
        } else {
            // Fail closed: every other assignment must drive a cell wire.
            // An unknown name, an input bit or a `reg` on the left is not
            // something the writer emits, so it is an error and not a line
            // to skip.
            match id_of.get(l) {
                None => return Err(format!("assignment to unknown name {l:?}")),
                Some(&id) if id < q0 => {
                    return Err(format!("assignment to input bit {l:?}"));
                }
                Some(&id) if id < c0 => return Err(format!("assignment to reg {l:?}")),
                Some(&id) => {
                    let j = (id - c0) as usize;
                    if j != cells.len() {
                        return Err("cells are assigned out of declaration order".into());
                    }
                    cells.push(import_cell(rhs, &operands)?);
                }
            }
        }
    }
    if cells.len() != cell_wires.len() {
        return Err("a cell wire has no assignment".into());
    }

    // ---- flops ------------------------------------------------------------
    let async_id = |n: &str| -> Result<u32, String> {
        match n {
            "#0" if tie_values.contains_key("#0") => Ok(0),
            "#1" if tie_values.contains_key("#1") => Ok(1),
            other => id_of
                .get(other)
                .copied()
                .ok_or_else(|| format!("unknown async pin {other:?}")),
        }
    };
    let mut flops: Vec<Flop> = Vec::new();
    for item in &m.items {
        let Item::Always(sens, body) = item else {
            continue;
        };
        let k = flops.len();
        let q = regs.get(k).ok_or("more always blocks than regs")?;
        let clk = *id_of.get(&sens[0]).ok_or("unknown clock")?;
        let d_of = |s: &Stmt, want_q: &str| -> Result<Expr, String> {
            match s {
                Stmt::Assign(t, e) if t == want_q => Ok(e.clone()),
                _ => Err("flop assignment shape".into()),
            }
        };
        let lit = |s: &Stmt| -> Result<bool, String> {
            match d_of(s, q)? {
                Expr::Lit(b) => Ok(b),
                _ => Err("forced value is not a literal".into()),
            }
        };
        let fl = match (sens.len(), body) {
            (1, s) => Flop {
                kind: FlopKind::Dff,
                d: operand(&d_of(s, q)?)?,
                clk,
                r: None,
                s: None,
            },
            (2, Stmt::If(cond, then, Some(els))) => {
                let Expr::Name(c) = cond else {
                    return Err("condition is not a name".into());
                };
                if *c != sens[1] {
                    return Err("if condition differs from the sensitivity".into());
                }
                let pin = async_id(c)?;
                let d = operand(&d_of(els, q)?)?;
                if lit(then)? {
                    Flop {
                        kind: FlopKind::DffS,
                        d,
                        clk,
                        r: None,
                        s: Some(pin),
                    }
                } else {
                    Flop {
                        kind: FlopKind::DffR,
                        d,
                        clk,
                        r: Some(pin),
                        s: None,
                    }
                }
            }
            (3, Stmt::If(cond, then, Some(els))) => {
                let Stmt::If(cond2, then2, Some(els2)) = &**els else {
                    return Err("DFF_RS needs a second if".into());
                };
                let (Expr::Name(r), Expr::Name(h)) = (cond, cond2) else {
                    return Err("DFF_RS conditions".into());
                };
                if *r != sens[1] || *h != sens[2] {
                    return Err("DFF_RS conditions differ from the sensitivity".into());
                }
                if lit(then)? || !lit(then2)? {
                    return Err("DFF_RS forced values".into());
                }
                // The strobe's number is the Q id of the flop that uses it
                // (spec 3: `#ns`), and `k` is this flop's position.
                if *h != format!("#{}s", q0 + k as u32) {
                    return Err(format!(
                        "strobe {h:?} is not this flop's (Q id {})",
                        q0 + k as u32
                    ));
                }
                let (s, r2) = strobe_defs.get(h).ok_or("unknown strobe")?;
                if r2 != r {
                    return Err("strobe uses another reset".into());
                }
                Flop {
                    kind: FlopKind::DffRs,
                    d: operand(&d_of(els2, q)?)?,
                    clk,
                    r: Some(async_id(r)?),
                    s: Some(async_id(s)?),
                }
            }
            _ => return Err("unrecognised flop shape".into()),
        };
        flops.push(fl);
    }
    if flops.len() != regs.len() {
        return Err("a reg has no always block".into());
    }

    // ---- outputs ----------------------------------------------------------
    let outputs = out_ports
        .iter()
        .map(|(n, _)| {
            Ok(OutputPort {
                name: n.clone(),
                bits: out_bits.get(n).ok_or("an output is not assigned")?.clone(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;

    // ---- symbols ----------------------------------------------------------
    let mut symbols = Vec::new();
    for (i, n) in regs.iter().chain(cell_wires.iter()).enumerate() {
        let id = q0 + i as u32;
        if let Some(g) = generated(n) {
            if g != id {
                return Err(format!("{n:?} is at id {id}"));
            }
        } else if let Some((name, bit)) = split_symbol(n) {
            symbols.push(Symbol {
                id,
                name: name.to_string(),
                bit,
            });
        } else {
            return Err(format!("{n:?} is neither a symbol nor a generated wire"));
        }
    }
    Ok(FlatNetlist {
        top: m.name.clone(),
        inputs,
        outputs,
        flops,
        cells,
        symbols,
    })
}

/// How the importer turns operand expressions into ids.
type Operands<'a> = &'a dyn Fn(&[Expr]) -> Result<Vec<u32>, String>;

/// Classify one cell's right-hand side (spec 2.1).
fn import_cell(rhs: &Expr, operands: Operands<'_>) -> Result<Cell, String> {
    use CellKind::*;
    let pick = |ops: &[u32], kinds: [CellKind; 3]| -> Result<CellKind, String> {
        match ops.len() {
            2 => Ok(kinds[0]),
            3 => Ok(kinds[1]),
            4 => Ok(kinds[2]),
            n => Err(format!("{n} operands")),
        }
    };
    let single = |e: &Expr| operands(std::slice::from_ref(e));
    Ok(match rhs {
        Expr::Lit(_) | Expr::Name(_) => Cell {
            kind: Buf,
            ins: single(rhs)?,
        },
        Expr::Not(inner) => match &**inner {
            Expr::Bin(op, es) => {
                let ins = operands(es)?;
                let kind = match op {
                    Op::And => pick(&ins, [Nand2, Nand3, Nand4])?,
                    Op::Or => pick(&ins, [Nor2, Nor3, Nor4])?,
                    Op::Xor => match ins.len() {
                        2 => Xnor2,
                        3 => Xnor3,
                        n => return Err(format!("xnor with {n} operands")),
                    },
                };
                Cell { kind, ins }
            }
            e => Cell {
                kind: Not,
                ins: single(e)?,
            },
        },
        Expr::Bin(op, es) => {
            let ins = operands(es)?;
            let kind = match op {
                Op::And => pick(&ins, [And2, And3, And4])?,
                Op::Or => pick(&ins, [Or2, Or3, Or4])?,
                Op::Xor => match ins.len() {
                    2 => Xor2,
                    3 => Xor3,
                    n => return Err(format!("xor with {n} operands")),
                },
            };
            Cell { kind, ins }
        }
        Expr::Tern(s, b, a) => Cell {
            kind: Mux2,
            ins: operands(&[(**a).clone(), (**b).clone(), (**s).clone()])?,
        },
        Expr::Concat(_) => return Err("a cell cannot be a concatenation".into()),
    })
}

/// Parse and import in one step.
pub fn read_back(src: &str) -> Result<FlatNetlist, String> {
    import(&parse_module(src)?)
}

/// The HNLF identity of a value (via the canonical writer).
pub fn ident(net: &FlatNetlist) -> String {
    hnl_flat::identity(&hnl_flat::write(net).expect("valid value"))
}

// ------------------------------------------------------------- interpreter

/// Three-valued logic: `None` is `x`.
pub type V = Option<bool>;

fn v_not(a: V) -> V {
    a.map(|x| !x)
}
fn v_and(a: V, b: V) -> V {
    match (a, b) {
        (Some(false), _) | (_, Some(false)) => Some(false),
        (Some(true), Some(true)) => Some(true),
        _ => None,
    }
}
fn v_or(a: V, b: V) -> V {
    match (a, b) {
        (Some(true), _) | (_, Some(true)) => Some(true),
        (Some(false), Some(false)) => Some(false),
        _ => None,
    }
}
fn v_xor(a: V, b: V) -> V {
    match (a, b) {
        (Some(x), Some(y)) => Some(x ^ y),
        _ => None,
    }
}

/// A settle-then-fire evaluator of one [`Module`]: after every input change
/// all continuous assignments are settled *completely*, and only then are
/// the `always` blocks whose edge was seen fired, together. Real event
/// simulators interleave these, which is where zero-width pulses come from
/// (spec 2.2); this evaluator can never show one. Edges that exist at time
/// zero (`x -> 1`, `0 -> x`) are treated as present.
///
/// It knows exactly the constructs the writer emits and nothing else.
/// Semantics (IEEE 1364): nets and regs start at `x`; a continuous
/// assignment is re-evaluated until nothing changes; `posedge s` fires on
/// `x -> 1`, `0 -> 1` (and not on `x -> 0` or `1 -> 0`); the blocks fired by
/// one step all read the values from before the step and commit together
/// (non-blocking assignment).
pub struct Interp<'m> {
    m: &'m Module,
    val: HashMap<String, V>,
    watched: Vec<String>,
    prev: HashMap<String, V>,
}

impl<'m> Interp<'m> {
    pub fn new(m: &'m Module) -> Self {
        let mut watched: Vec<String> = Vec::new();
        for it in &m.items {
            if let Item::Always(sens, _) = it {
                for s in sens {
                    if !watched.contains(s) {
                        watched.push(s.clone());
                    }
                }
            }
        }
        Interp {
            m,
            val: HashMap::new(),
            watched,
            prev: HashMap::new(),
        }
    }

    pub fn get(&self, name: &str) -> V {
        self.val.get(name).copied().flatten()
    }

    pub fn set(&mut self, name: &str, v: V) {
        self.val.insert(name.to_string(), v);
    }

    fn eval(&self, e: &Expr) -> V {
        match e {
            Expr::Lit(b) => Some(*b),
            Expr::Name(n) => self.get(n),
            Expr::Not(a) => v_not(self.eval(a)),
            Expr::Bin(op, es) => {
                let mut it = es.iter().map(|x| self.eval(x));
                let first = it.next().expect("operands");
                it.fold(first, |a, b| match op {
                    Op::And => v_and(a, b),
                    Op::Or => v_or(a, b),
                    Op::Xor => v_xor(a, b),
                })
            }
            Expr::Tern(s, b, a) => {
                let (b, a) = (self.eval(b), self.eval(a));
                match self.eval(s) {
                    Some(true) => b,
                    Some(false) => a,
                    None if a == b => a,
                    None => None,
                }
            }
            Expr::Concat(_) => panic!("a concatenation is only a whole right-hand side"),
        }
    }

    /// Re-evaluate every continuous assignment until nothing changes.
    pub fn settle(&mut self) {
        for _ in 0..10_000 {
            let mut changed = false;
            for it in &self.m.items {
                let Item::Assign(l, rhs) = it else { continue };
                match (l, rhs) {
                    (Lhs::Name(n), Expr::Concat(es)) => {
                        // Output port: bits are the vector, MSB first. Store
                        // each bit as `n[i]`, and keep the port itself unset.
                        let w = es.len();
                        for (i, e) in es.iter().enumerate() {
                            let bit = format!("{n}[{}]", w - 1 - i);
                            let v = self.eval(e);
                            changed |= self.val.insert(bit, v) != Some(v);
                        }
                    }
                    (Lhs::Name(n), e) => {
                        let v = self.eval(e);
                        changed |= self.val.insert(n.clone(), v) != Some(v);
                    }
                    (Lhs::Concat(names), Expr::Name(port)) => {
                        // Unpack: `port[i]` is a bit of an input vector.
                        let w = names.len();
                        for (i, n) in names.iter().enumerate() {
                            let v = self.get(&format!("{port}[{}]", w - 1 - i));
                            changed |= self.val.insert(n.clone(), v) != Some(v);
                        }
                    }
                    (Lhs::Concat(_), _) => panic!("unsupported concatenated assignment"),
                }
            }
            if !changed {
                return;
            }
        }
        panic!("continuous assignments did not settle");
    }

    /// Run every `always` block whose `posedge` list saw a rising edge since
    /// the last snapshot, committing all non-blocking assignments together.
    /// The snapshot is refreshed *before* committing, so the next call sees
    /// edges relative to the values this call read. Returns true if any block
    /// ran.
    fn fire(&mut self) -> bool {
        // IEEE 1364 posedge: 0->1, 0->x and x->1 (not x->0, not 1->anything).
        let rose = |prev: V, now: V| {
            (prev != Some(true) && now == Some(true)) || (prev == Some(false) && now.is_none())
        };
        let mut commits: Vec<(String, V)> = Vec::new();
        let mut ran = false;
        for it in &self.m.items {
            let Item::Always(sens, body) = it else {
                continue;
            };
            if sens
                .iter()
                .any(|s| rose(self.prev.get(s).copied().flatten(), self.get(s)))
            {
                ran = true;
                self.exec(body, &mut commits);
            }
        }
        self.snapshot();
        for (n, v) in commits {
            self.val.insert(n, v);
        }
        ran
    }

    fn exec(&self, s: &Stmt, commits: &mut Vec<(String, V)>) {
        match s {
            Stmt::Assign(q, e) => commits.push((q.clone(), self.eval(e))),
            Stmt::If(c, t, e) => {
                // `if (x)` takes the else branch in Verilog.
                if self.eval(c) == Some(true) {
                    self.exec(t, commits);
                } else if let Some(e) = e {
                    self.exec(e, commits);
                }
            }
        }
    }

    /// Remember the watched signals' values (the "previous" for edges).
    pub fn snapshot(&mut self) {
        self.prev = self
            .watched
            .iter()
            .map(|w| (w.clone(), self.val.get(w).copied().flatten()))
            .collect();
    }

    /// Settle, fire the blocks that saw a rising edge, and repeat until quiet.
    pub fn run_events(&mut self) {
        for _ in 0..1_000 {
            self.settle();
            if !self.fire() {
                return;
            }
        }
        panic!("events did not quiesce");
    }
}

// ----------------------------------------------------------------- generator

/// A tiny deterministic generator (SplitMix64): no `rand` dependency.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    pub fn chance(&mut self, num: u64, den: u64) -> bool {
        self.below(den) < num
    }
}

/// Names that are legal in HNLF and awkward in Verilog.
pub const HOSTILE_NAMES: &[&str] = &[
    "wire",
    "reg",
    "input",
    "output",
    "module",
    "endmodule",
    "assign",
    "always",
    "begin",
    "end",
    "posedge",
    "or",
    "if",
    "else",
    "a.b",
    "x$y",
    "_",
    "A",
    "q",
    "n12",
    "hnlf_12",
    "e0",
    "s",
    "a.b.c",
    "u_x$1.y",
    "tt_um_ingot",
    "wire.",
    "z$",
    "I",
    "O",
    "K0",
    "k1",
    "e1",
];

/// A random valid netlist. `kinds` selects whether every cell and flop kind
/// is used; names come from [`HOSTILE_NAMES`] plus a counter.
pub fn random_net(seed: u64) -> FlatNetlist {
    let mut r = Rng(seed ^ 0xD1B5_4A32_D192_ED03);
    // ---- ports (names are unique across inputs and outputs) ---------------
    let mut pool: Vec<String> = HOSTILE_NAMES.iter().map(|s| s.to_string()).collect();
    for i in 0..40 {
        pool.push(format!("p{i}"));
    }
    // Shuffle (Fisher-Yates).
    for i in (1..pool.len()).rev() {
        pool.swap(i, r.below(i as u64 + 1) as usize);
    }
    fn take_name(pool: &mut Vec<String>) -> String {
        pool.pop().expect("name pool")
    }
    let n_in = 1 + r.below(4) as usize;
    let mut inputs: Vec<InputPort> = Vec::new();
    for i in 0..n_in {
        // Input 0 is the clock candidate and is always width 1 when there
        // are flops; other widths vary.
        let width = if i == 0 { 1 } else { 1 + r.below(5) as u32 };
        inputs.push(InputPort {
            name: take_name(&mut pool),
            width,
        });
    }
    let ib: u32 = inputs.iter().map(|p| p.width).sum();
    let has_flops = r.chance(5, 6);
    let n_flops = if has_flops { 1 + r.below(6) as u32 } else { 0 };
    let n_cells = r.below(30) as u32;
    let q0 = 2 + ib;
    let c0 = q0 + n_flops;
    let t = c0 + n_cells;
    let clock = if has_flops { Some(2u32) } else { None };

    // ---- cells ------------------------------------------------------------
    let mut indep: Vec<bool> = (0..t).map(|i| i < q0 && Some(i) != clock).collect();
    let mut cells = Vec::new();
    for j in 0..n_cells {
        let own = c0 + j;
        let kind = CellKind::ALL[r.below(CellKind::ALL.len() as u64) as usize];
        let mut ins = Vec::new();
        for _ in 0..kind.arity() {
            // Any id below `own` except the clock.
            loop {
                let id = r.below(u64::from(own)) as u32;
                if Some(id) != clock {
                    ins.push(id);
                    break;
                }
            }
        }
        indep[own as usize] = ins.iter().all(|&i| indep[i as usize]);
        cells.push(Cell { kind, ins });
    }
    // ---- flops ------------------------------------------------------------
    let indep_ids: Vec<u32> = (0..t).filter(|&i| indep[i as usize]).collect();
    let any_non_clock = |r: &mut Rng| loop {
        let id = r.below(u64::from(t)) as u32;
        if Some(id) != clock {
            return id;
        }
    };
    let mut flops = Vec::new();
    for _ in 0..n_flops {
        let kind = FlopKind::ALL[r.below(4) as usize];
        let pin = |r: &mut Rng| indep_ids[r.below(indep_ids.len() as u64) as usize];
        flops.push(Flop {
            kind,
            d: any_non_clock(&mut r),
            clk: 2,
            r: kind.has_r().then(|| pin(&mut r)),
            s: kind.has_s().then(|| pin(&mut r)),
        });
    }
    // ---- outputs ----------------------------------------------------------
    let n_out = 1 + r.below(3) as usize;
    let mut outputs = Vec::new();
    for _ in 0..n_out {
        let width = 1 + r.below(4) as usize;
        let bits = (0..width).map(|_| any_non_clock(&mut r)).collect();
        outputs.push(OutputPort {
            name: take_name(&mut pool),
            bits,
        });
    }
    // ---- symbols ----------------------------------------------------------
    let mut symbols = Vec::new();
    let mut bits_used: HashMap<String, u32> = HashMap::new();
    for id in q0..t {
        if r.chance(1, 2) {
            // Symbol names are a separate namespace: they may equal a port.
            let name = HOSTILE_NAMES[r.below(HOSTILE_NAMES.len() as u64) as usize].to_string();
            let bit = bits_used.entry(name.clone()).or_default();
            symbols.push(Symbol {
                id,
                name,
                bit: *bit,
            });
            *bit += 1;
        }
    }
    let top = HOSTILE_NAMES[r.below(HOSTILE_NAMES.len() as u64) as usize].to_string();
    let net = FlatNetlist {
        top,
        inputs,
        outputs,
        flops,
        cells,
        symbols,
    };
    net.validate().expect("generator makes valid netlists");
    net
}

// ------------------------------------------------------------ small helpers

/// Read an HNLF text (the spec's own format) into a value, at the ceilings.
pub fn net_from(hnlf: &str) -> FlatNetlist {
    hnl_flat::read(hnlf.as_bytes(), &hnl_flat::Limits::CEILING).expect("valid HNLF text")
}

/// The Ingot-4 top at width `w`, converted to HNLF by the normative
/// `from_netlist` (feature `hnl` of `hnl-flat`).
pub fn ingot4_top(w: usize) -> FlatNetlist {
    let nl = ingot4_netlist::build_top(w).expect("the top builds");
    hnl_flat::from_netlist(&nl).expect("the top converts")
}

/// A netlist holding **every** cell kind, one cell per kind, fed by a 4-bit
/// vector input `x` (ids 4..=7) and a clock `clk` (id 2) and `rst` (id 3).
/// Cell `j` has id `Q0 + F + j`; with no flops that is `8 + j`.
pub fn all_cells() -> FlatNetlist {
    let cells: Vec<Cell> = CellKind::ALL
        .iter()
        .map(|&kind| Cell {
            kind,
            ins: (4..4 + kind.arity() as u32).collect(),
        })
        .collect();
    let bits: Vec<u32> = (8..8 + cells.len() as u32).collect();
    FlatNetlist {
        top: "all_cells".into(),
        inputs: vec![
            InputPort {
                name: "clk".into(),
                width: 1,
            },
            InputPort {
                name: "rst".into(),
                width: 1,
            },
            InputPort {
                name: "x".into(),
                width: 4,
            },
        ],
        outputs: vec![
            OutputPort {
                name: "y".into(),
                bits: bits[..10].to_vec(),
            },
            OutputPort {
                name: "z".into(),
                bits: bits[10..].to_vec(),
            },
        ],
        flops: vec![],
        cells,
        symbols: vec![],
    }
}

/// A netlist holding every flop kind, with pins from inputs, from a cell,
/// and tied off. Inputs: `clk` (2), `rst` (3), `set` (4), `d` (5). Cell 0 is
/// `NOT rst`, a state-independent reset (the Tiny Tapeout `rst_n` shape).
pub fn all_flops() -> FlatNetlist {
    // Q0 = 6. Flops: ids 6..=15; cell ids start at 16.
    let nrst = 16u32;
    let f = |kind, d, r, s| Flop {
        kind,
        d,
        clk: 2,
        r,
        s,
    };
    let flops = vec![
        f(FlopKind::Dff, 5, None, None),            // 6
        f(FlopKind::DffR, 5, Some(3), None),        // 7
        f(FlopKind::DffS, 5, None, Some(4)),        // 8
        f(FlopKind::DffRs, 5, Some(3), Some(4)),    // 9
        f(FlopKind::DffR, 6, Some(nrst), None),     // 10: reset from a cell
        f(FlopKind::DffRs, 1, Some(0), Some(nrst)), // 11: R tied to 0
        f(FlopKind::DffR, 0, Some(1), None),        // 12: R tied to 1
        f(FlopKind::DffS, 0, None, Some(0)),        // 13: S tied to 0
        f(FlopKind::DffS, 7, None, Some(1)),        // 14: S tied to 1
        f(FlopKind::DffRs, 8, Some(3), Some(3)),    // 15: R and S the same id
    ];
    FlatNetlist {
        top: "all_flops".into(),
        inputs: vec![
            InputPort {
                name: "clk".into(),
                width: 1,
            },
            InputPort {
                name: "rst".into(),
                width: 1,
            },
            InputPort {
                name: "set".into(),
                width: 1,
            },
            InputPort {
                name: "d".into(),
                width: 1,
            },
        ],
        outputs: vec![OutputPort {
            name: "q".into(),
            bits: (6..16).collect(),
        }],
        flops,
        cells: vec![Cell {
            kind: CellKind::Not,
            ins: vec![3],
        }],
        symbols: (6..16)
            .map(|id| Symbol {
                id,
                name: "q".into(),
                bit: id - 6,
            })
            .collect(),
    }
}
