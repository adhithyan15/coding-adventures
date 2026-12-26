//! A tiny `.beam` writer for tests, written from the file layout, not borrowed
//! from the back end: the machine's tests must not share its encoder's bugs.
#![allow(dead_code)]

use beam_strict_machine::{load, Host, Limits, LoadCode, LoadError, Outcome, Report, Value};

pub const LABEL: u8 = 1;
pub const FUNC_INFO: u8 = 2;
pub const INT_CODE_END: u8 = 3;
pub const CALL: u8 = 4;
pub const CALL_EXT: u8 = 7;
pub const ALLOCATE: u8 = 12;
pub const TEST_HEAP: u8 = 16;
pub const DEALLOCATE: u8 = 18;
pub const RETURN: u8 = 19;
pub const IS_LT: u8 = 39;
pub const IS_GE: u8 = 40;
pub const IS_EQ_EXACT: u8 = 43;
pub const IS_NE_EXACT: u8 = 44;
pub const IS_INTEGER: u8 = 45;
pub const IS_NIL: u8 = 52;
pub const IS_NONEMPTY_LIST: u8 = 56;
pub const JUMP: u8 = 61;
pub const MOVE: u8 = 64;
pub const GET_LIST: u8 = 65;
pub const GET_TUPLE_ELEMENT: u8 = 66;
pub const PUT_LIST: u8 = 69;
pub const GC_BIF1: u8 = 124;
pub const GC_BIF2: u8 = 125;

/// Label numbers tests may use for their own branches.
pub const LABELS: u32 = 1000;

/// One compact-term operand, already encoded.
#[derive(Clone)]
pub struct Op(pub Vec<u8>);

fn compact(tag: u8, value: i128) -> Vec<u8> {
    if (0..16).contains(&value) {
        return vec![(value as u8) << 4 | tag];
    }
    if (16..2048).contains(&value) {
        return vec![((value >> 8) as u8) << 5 | 0x08 | tag, value as u8];
    }
    // Big-endian two's complement, at least two bytes.
    let all = value.to_be_bytes();
    let mut start = 0;
    while start < 14 && (all[start] == if value < 0 { 0xff } else { 0 }) && (all[start + 1] >= 0x80) == (value < 0) {
        start += 1;
    }
    let bytes = &all[start..];
    let mut out = if bytes.len() <= 8 {
        vec![((bytes.len() - 2) as u8) << 5 | 0x18 | tag]
    } else {
        let mut head = vec![0xf8 | tag];
        head.extend(compact(0, bytes.len() as i128 - 9));
        head
    };
    out.extend_from_slice(bytes);
    out
}

pub fn u(v: u32) -> Op {
    Op(compact(0, v.into()))
}
pub fn i(v: i128) -> Op {
    Op(compact(1, v))
}
pub fn x(v: u32) -> Op {
    Op(compact(3, v.into()))
}
pub fn y(v: u32) -> Op {
    Op(compact(4, v.into()))
}
pub fn f(v: u32) -> Op {
    Op(compact(5, v.into()))
}
/// `[]`.
pub fn nil() -> Op {
    Op(compact(2, 0))
}
/// Literal table entry `index`.
pub fn lit(index: u32) -> Op {
    let mut b = compact(7, 4);
    b.extend(compact(0, index.into()));
    Op(b)
}

/// A module under construction. Atom 1 is the module name, `t`.
pub struct Beam {
    pub atoms: Vec<String>,
    pub code: Vec<u8>,
    pub imports: Vec<[u32; 3]>,
    pub exports: Vec<[u32; 3]>,
    pub literals: Vec<Vec<u8>>,
    pub functions: u32,
    pub label_count: u32,
    pub max_opcode: u32,
    /// Extra or replacement chunks, applied last.
    pub chunks: Vec<(&'static str, Vec<u8>)>,
    next_label: u32,
    ended: bool,
}

impl Default for Beam {
    fn default() -> Self {
        Beam {
            atoms: vec!["t".into()],
            code: Vec::new(),
            imports: Vec::new(),
            exports: Vec::new(),
            literals: Vec::new(),
            functions: 0,
            label_count: LABELS * 2,
            max_opcode: 177,
            chunks: Vec::new(),
            next_label: LABELS,
            ended: false,
        }
    }
}

impl Beam {
    pub fn new() -> Self {
        Beam::default()
    }

    fn index(&mut self, name: &str) -> u32 {
        if let Some(i) = self.atoms.iter().position(|a| a == name) {
            return i as u32 + 1;
        }
        self.atoms.push(name.into());
        self.atoms.len() as u32
    }

    /// The operand for atom `name`.
    pub fn a(&mut self, name: &str) -> Op {
        let index = self.index(name);
        Op(compact(2, index.into()))
    }

    pub fn op(&mut self, opcode: u8, operands: &[Op]) {
        self.code.push(opcode);
        for o in operands {
            self.code.extend_from_slice(&o.0);
        }
    }

    /// Start an exported function; returns its entry label.
    pub fn function(&mut self, name: &str, arity: u32) -> u32 {
        let atom = self.index(name);
        let (info, entry) = (self.next_label, self.next_label + 1);
        self.next_label += 2;
        self.functions += 1;
        self.op(LABEL, &[u(info)]);
        let n = self.a(name);
        let module = self.a("t");
        self.op(FUNC_INFO, &[module, n, u(arity)]);
        self.op(LABEL, &[u(entry)]);
        self.exports.push([atom, arity, entry]);
        entry
    }

    /// The import table index of `module:name/arity`.
    pub fn import(&mut self, module: &str, name: &str, arity: u32) -> u32 {
        let row = [self.index(module), self.index(name), arity];
        if let Some(i) = self.imports.iter().position(|r| *r == row) {
            return i as u32;
        }
        self.imports.push(row);
        self.imports.len() as u32 - 1
    }

    /// `call_ext` of `module:name/arity`.
    pub fn ext(&mut self, module: &str, name: &str, arity: u32) {
        let import = self.import(module, name, arity);
        self.op(CALL_EXT, &[u(arity), u(import)]);
    }

    /// `gc_bif1`/`gc_bif2` of `erlang:name`, with `live` registers.
    pub fn bif(&mut self, name: &str, live: u32, args: &[Op], dst: Op) {
        let import = self.import("erlang", name, args.len() as u32);
        let mut ops = vec![f(0), u(live), u(import)];
        ops.extend_from_slice(args);
        ops.push(dst);
        self.op(if args.len() == 1 { GC_BIF1 } else { GC_BIF2 }, &ops);
    }

    /// Add a literal term, given as its bytes after the version byte.
    pub fn literal(&mut self, term: &[u8]) -> Op {
        let mut t = vec![131];
        t.extend_from_slice(term);
        self.literals.push(t);
        lit(self.literals.len() as u32 - 1)
    }

    pub fn bytes(&mut self) -> Vec<u8> {
        if !self.ended {
            self.op(INT_CODE_END, &[]);
            self.ended = true;
        }
        let mut atoms = (self.atoms.len() as u32).to_be_bytes().to_vec();
        for a in &self.atoms {
            atoms.push(a.len() as u8);
            atoms.extend_from_slice(a.as_bytes());
        }
        let mut code = Vec::new();
        for word in [16, 0, self.max_opcode, self.label_count, self.functions] {
            code.extend_from_slice(&word.to_be_bytes());
        }
        code.extend_from_slice(&self.code);
        let table = |rows: &[[u32; 3]]| {
            let mut out = (rows.len() as u32).to_be_bytes().to_vec();
            rows.iter().flatten().for_each(|w| out.extend_from_slice(&w.to_be_bytes()));
            out
        };
        let mut chunks: Vec<(&str, Vec<u8>)> = vec![
            ("AtU8", atoms),
            ("Code", code),
            ("StrT", Vec::new()),
            ("ImpT", table(&self.imports)),
            ("ExpT", table(&self.exports)),
        ];
        if !self.literals.is_empty() {
            let mut plain = (self.literals.len() as u32).to_be_bytes().to_vec();
            for l in &self.literals {
                plain.extend_from_slice(&(l.len() as u32).to_be_bytes());
                plain.extend_from_slice(l);
            }
            chunks.push(("LitT", litt(&plain)));
        }
        for (tag, data) in &self.chunks {
            match chunks.iter_mut().find(|c| c.0 == *tag) {
                Some(c) => c.1 = data.clone(),
                None => chunks.push((tag, data.clone())),
            }
        }
        iff(&chunks)
    }
}

/// A `LitT` payload: the size, then a zlib stream of stored blocks.
pub fn litt(plain: &[u8]) -> Vec<u8> {
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in plain {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    let mut out = (plain.len() as u32).to_be_bytes().to_vec();
    out.extend_from_slice(&[0x78, 0x01]);
    // A stored block holds at most 65535 bytes.
    let blocks: Vec<&[u8]> = plain.chunks(0xffff).collect();
    for (at, block) in blocks.iter().enumerate() {
        out.push(u8::from(at + 1 == blocks.len()));
        out.extend_from_slice(&(block.len() as u16).to_le_bytes());
        out.extend_from_slice(&(!(block.len() as u16)).to_le_bytes());
        out.extend_from_slice(block);
    }
    out.extend_from_slice(&((b << 16) | a).to_be_bytes());
    out
}

pub fn iff(chunks: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut body = b"BEAM".to_vec();
    for (tag, data) in chunks {
        body.extend_from_slice(tag.as_bytes());
        body.extend_from_slice(&(data.len() as u32).to_be_bytes());
        body.extend_from_slice(data);
        body.resize(body.len().next_multiple_of(4), 0);
    }
    let mut out = b"FOR1".to_vec();
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    out.extend(body);
    out
}

/// A module whose only function is `main/0` with the given body.
pub fn main0(body: impl FnOnce(&mut Beam)) -> Vec<u8> {
    let mut m = Beam::new();
    m.function("main", 0);
    body(&mut m);
    m.bytes()
}

pub const LIMITS: Limits = Limits { steps: 100_000, memory: 1 << 20, frames: 256 };

/// Load and run `main`.
pub fn run_with(bytes: &[u8], args: &[Value], stdin: &[u8], limits: Limits) -> (Report, Vec<u8>) {
    let module = load(bytes).unwrap_or_else(|e| panic!("load: {e}"));
    let (mut input, mut out) = (stdin, Vec::new());
    let report = module.run("main", args, Host { stdin: &mut input, stdout: &mut out }, limits);
    (report, out)
}

pub fn run(bytes: &[u8]) -> Outcome {
    run_with(bytes, &[], b"", LIMITS).0.outcome
}

pub fn rejected(bytes: &[u8]) -> LoadCode {
    match load(bytes) {
        Err(LoadError::Rejected { code, .. }) => code,
        other => panic!("expected a rejection, got {other:?}"),
    }
}

pub fn unmodelled(bytes: &[u8]) -> String {
    match load(bytes) {
        Err(LoadError::Unmodelled { what, .. }) => what,
        other => panic!("expected unmodelled, got {other:?}"),
    }
}
