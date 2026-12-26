//! A small class-file writer for tests, written from JVMS §4 and independent of
//! the back end.  Every test class has the same constant pool, so test code can
//! name pool entries as constants.
#![allow(dead_code)] // each test binary uses a subset

use jvm_class_machine::{load, Class, Host, Limits, LoadError, Report, Value};

pub const LIMITS: Limits = Limits { steps: 100_000, memory: 1 << 20, frames: 64 };

/// A constant pool under construction. Indices are 1-based.
#[derive(Default)]
pub struct Pool {
    bytes: Vec<u8>,
    next: u16,
}

impl Pool {
    pub fn new() -> Self {
        Pool { bytes: Vec::new(), next: 1 }
    }
    fn add(&mut self, tag: u8, body: &[u8], slots: u16) -> u16 {
        let index = self.next;
        self.bytes.push(tag);
        self.bytes.extend_from_slice(body);
        self.next += slots;
        index
    }
    pub fn utf8(&mut self, s: &str) -> u16 {
        // Modified UTF-8 (§4.4.7): each UTF-16 unit is encoded on its own, and
        // U+0000 takes two bytes.
        let mut text = Vec::new();
        for unit in s.encode_utf16() {
            let [low, mid, high] = [unit & 0x3F, (unit >> 6) & 0x3F, unit >> 12].map(|v| v as u8);
            match unit {
                0x01..=0x7F => text.push(unit as u8),
                0x00 | 0x80..=0x7FF => text.extend_from_slice(&[0xC0 | (unit >> 6) as u8, 0x80 | low]),
                _ => text.extend_from_slice(&[0xE0 | high, 0x80 | mid, 0x80 | low]),
            }
        }
        let mut body = (text.len() as u16).to_be_bytes().to_vec();
        body.extend_from_slice(&text);
        self.add(1, &body, 1)
    }
    pub fn int(&mut self, v: i32) -> u16 {
        self.add(3, &v.to_be_bytes(), 1)
    }
    pub fn long(&mut self, v: i64) -> u16 {
        self.add(5, &v.to_be_bytes(), 2)
    }
    pub fn double(&mut self, v: f64) -> u16 {
        self.add(6, &v.to_bits().to_be_bytes(), 2)
    }
    pub fn class(&mut self, name: &str) -> u16 {
        let n = self.utf8(name);
        self.add(7, &n.to_be_bytes(), 1)
    }
    pub fn name_and_type(&mut self, name: &str, descriptor: &str) -> u16 {
        let n = self.utf8(name);
        let d = self.utf8(descriptor);
        self.add(12, &[n.to_be_bytes(), d.to_be_bytes()].concat(), 1)
    }
    pub fn string(&mut self, s: &str) -> u16 {
        let n = self.utf8(s);
        self.add(8, &n.to_be_bytes(), 1)
    }
    fn member(&mut self, tag: u8, class: &str, name: &str, descriptor: &str) -> u16 {
        let c = self.class(class);
        let nt = self.name_and_type(name, descriptor);
        self.add(tag, &[c.to_be_bytes(), nt.to_be_bytes()].concat(), 1)
    }
    pub fn field(&mut self, class: &str, name: &str, descriptor: &str) -> u16 {
        self.member(9, class, name, descriptor)
    }
    pub fn method(&mut self, class: &str, name: &str, descriptor: &str) -> u16 {
        self.member(10, class, name, descriptor)
    }
}

pub struct Method {
    pub name: &'static str,
    pub descriptor: String,
    pub max_stack: u16,
    pub max_locals: u16,
    pub code: Vec<u8>,
    /// `(start, end, handler, catch class index)`
    pub handlers: Vec<[u16; 4]>,
}

impl Method {
    pub fn new(name: &'static str, descriptor: &str, code: &[u8]) -> Self {
        Method { name, descriptor: descriptor.to_string(), max_stack: 8, max_locals: 8, code: code.to_vec(), handlers: Vec::new() }
    }
}

/// Write class `T`, version 49, with static `fields` and `methods`.
pub fn class_bytes(mut pool: Pool, fields: &[(&str, &str)], methods: &[Method]) -> Vec<u8> {
    let this = pool.class("T");
    let object = pool.class("java/lang/Object");
    let code_name = pool.utf8("Code");
    let fields: Vec<(u16, u16)> = fields.iter().map(|(n, d)| (pool.utf8(n), pool.utf8(d))).collect();
    let names: Vec<(u16, u16)> = methods.iter().map(|m| (pool.utf8(m.name), pool.utf8(&m.descriptor))).collect();
    let mut out = Vec::new();
    let u2 = |out: &mut Vec<u8>, v: u16| out.extend_from_slice(&v.to_be_bytes());
    out.extend_from_slice(&[0xCA, 0xFE, 0xBA, 0xBE, 0, 0, 0, 49]);
    u2(&mut out, pool.next);
    out.extend_from_slice(&pool.bytes);
    for v in [0x0021, this, object, 0, fields.len() as u16] {
        u2(&mut out, v);
    }
    for (n, d) in fields {
        for v in [0x0009, n, d, 0] {
            u2(&mut out, v);
        }
    }
    u2(&mut out, methods.len() as u16);
    for (m, (n, d)) in methods.iter().zip(names) {
        for v in [0x0009, n, d, 1, code_name] {
            u2(&mut out, v);
        }
        let length = 2 + 2 + 4 + m.code.len() + 2 + 8 * m.handlers.len() + 2;
        out.extend_from_slice(&(length as u32).to_be_bytes());
        u2(&mut out, m.max_stack);
        u2(&mut out, m.max_locals);
        out.extend_from_slice(&(m.code.len() as u32).to_be_bytes());
        out.extend_from_slice(&m.code);
        u2(&mut out, m.handlers.len() as u16);
        for h in &m.handlers {
            for v in h {
                u2(&mut out, *v);
            }
        }
        u2(&mut out, 0);
    }
    u2(&mut out, 0);
    out
}

/// What a run produced.
pub struct Ran {
    pub report: Report,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

pub fn run_class(class: &Class, name: &str, args: &[Value], input: &[u8], limits: Limits) -> Ran {
    let (mut input, mut stdout, mut stderr): (&[u8], Vec<u8>, Vec<u8>) = (input, Vec::new(), Vec::new());
    let descriptor = class.descriptor_of(name).expect("one method of that name").to_string();
    let report = class.run(
        name,
        &descriptor,
        args,
        Host { stdin: &mut input, stdout: &mut stdout, stderr: &mut stderr },
        limits,
    );
    Ran { report, stdout, stderr }
}

pub fn must_load(bytes: &[u8]) -> Class {
    load(bytes).unwrap_or_else(|e| panic!("{e}"))
}

pub fn load_error(bytes: &[u8]) -> LoadError {
    match load(bytes) {
        Ok(_) => panic!("the class loaded"),
        Err(e) => e,
    }
}
