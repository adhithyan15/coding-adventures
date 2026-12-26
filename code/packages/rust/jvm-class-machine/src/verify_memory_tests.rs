//! What a loaded class and its type states really keep (LANG110 SM18).
//!
//! A budget only bounds memory if nothing copies what it does not charge for,
//! so these tests measure the allocations themselves: they add up the text
//! behind every **distinct** pointer reachable from the decoded instructions and
//! the verifier's states. A copy per instruction, or per local per state, shows
//! up as a new pointer each time and a total thousands of times the file.

use super::*;
use crate::testing::{class_bytes, Method as Written, Pool};
use crate::{classfile, decode, LoadLimits};
use std::collections::HashMap;

/// Distinct allocations: address to length in bytes.
#[derive(Default)]
struct Held(HashMap<usize, usize>);

impl Held {
    fn text(&mut self, s: &Rc<str>) {
        self.0.insert(Rc::as_ptr(s).cast::<u8>() as usize, s.len());
    }

    fn types(&mut self, types: &[Type]) {
        for t in types {
            if let Type::Ref(name) = t {
                self.text(name);
            }
        }
    }

    fn instruction(&mut self, insn: &Insn) {
        match insn {
            Insn::Str(s) => {
                self.0.insert(Rc::as_ptr(s).cast::<u16>() as usize, s.len() * 2);
            }
            Insn::New(c) | Insn::CheckCast(c) | Insn::InstanceOf(c) => self.text(c),
            Insn::NewArray(array, element) => {
                self.text(array);
                element.iter().for_each(|e| self.text(e));
            }
            Insn::InvokeStatic(call) | Insn::InvokeVirtual(call) | Insn::InvokeSpecial(call) => {
                self.text(&call.owner);
                self.text(&call.name);
                self.types(&call.sig.params);
            }
            _ => {}
        }
    }

    fn bytes(&self) -> usize {
        self.0.values().sum()
    }
}

/// Load `bytes` within the default limits and add up what is kept.
fn held_by(bytes: &[u8]) -> usize {
    let mut budget = Budget::new(LoadLimits::DEFAULT);
    let (file, mut names) = classfile::parse(bytes).expect("parse");
    let class = decode::decode(&file, &mut names, &mut budget).expect("decode");
    let mut held = Held::default();
    for method in &class.methods {
        held.text(&method.name);
        held.text(&method.descriptor);
        method.code.iter().for_each(|insn| held.instruction(insn));
        let states = infer(&class, method, &mut names, &mut budget).expect("verify");
        for state in states.into_iter().flatten() {
            for v in state.locals.iter().chain(&state.stack) {
                if let V::Ref(name) = v {
                    held.text(name);
                }
            }
        }
    }
    held.bytes()
}

/// Every instruction that names constant-pool text, thousands of times each,
/// over text as long as the format allows.
#[test]
fn many_instructions_naming_long_text_share_it() {
    let long = "a".repeat(60_000);
    let mut pool = Pool::new();
    let text = pool.string(&long).to_be_bytes();
    let class = pool.class(&long).to_be_bytes();
    let call = pool.method("T", &long, "()V").to_be_bytes();
    let mut code = Vec::new();
    for _ in 0..2_000 {
        // ldc_w; astore 0
        code.extend_from_slice(&[0x13, text[0], text[1], 0x3a, 0]);
        // aconst_null; checkcast; instanceof; astore is not needed for an int
        code.extend_from_slice(&[0x01, 0xc0, class[0], class[1], 0xc1, class[0], class[1], 0x3c]);
        // iconst_0; anewarray; astore 0
        code.extend_from_slice(&[0x03, 0xbd, class[0], class[1], 0x3a, 0]);
        // invokestatic
        code.extend_from_slice(&[0xb8, call[0], call[1]]);
    }
    code.push(0xb1);
    let callee: &'static str = Box::leak(long.clone().into_boxed_str());
    let methods = [Written::new("t", "()V", &code), Written::new(callee, "()V", &[0xb1])];
    let bytes = class_bytes(pool, &[], &methods);
    let held = held_by(&bytes);
    assert!(held <= 4 * bytes.len(), "{held} bytes held for a {} byte file", bytes.len());
}

/// Many locals holding a long class name, at many join points, plus elements
/// read out of an array of it.
#[test]
fn many_type_states_naming_a_long_class_share_it() {
    let long = "a".repeat(30_000);
    let descriptor = format!("(L{long};[L{long};)V");
    let mut code = Vec::new();
    for local in 2..100u8 {
        if local % 2 == 0 {
            code.extend_from_slice(&[0x19, 0, 0x3a, local]);
        } else {
            // aload 1; iconst_0; aaload; astore
            code.extend_from_slice(&[0x19, 1, 0x03, 0x32, 0x3a, local]);
        }
    }
    for _ in 0..100 {
        code.extend_from_slice(&[0x03, 0x99, 0, 3]); // iconst_0; ifeq next
    }
    code.push(0xb1);
    let mut method = Written::new("t", &descriptor, &code);
    method.max_locals = 100;
    let bytes = class_bytes(Pool::new(), &[], &[method]);
    let held = held_by(&bytes);
    assert!(held <= 4 * bytes.len(), "{held} bytes held for a {} byte file", bytes.len());
    assert!(crate::load(&bytes).is_ok());
}
