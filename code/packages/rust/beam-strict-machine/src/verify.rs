//! The register, frame and heap checker.
//!
//! A forward dataflow over each function. The state before an instruction is
//! what is **certainly** true on every path to it:
//!
//! ```text
//!   x     which X registers hold a live value
//!   frame the number of Y slots, and which have been written
//!   heap  list-cell words still reserved by `test_heap`
//! ```
//!
//! Where paths meet (at a label) the states are intersected: a register is
//! readable only if every way there wrote it.
//!
//! ## What a garbage collection may do
//!
//! `allocate`, `test_heap`, `gc_bif`, `call` and `call_ext` can all collect, so
//! each one has a rule about what survives it:
//!
//! | Instruction | X afterwards | heap |
//! |---|---|---|
//! | `gc_bif Live Dst` | `x0..Live-1` and `Dst` | 0 |
//! | `test_heap N Live` | `x0..Live-1` | N |
//! | `allocate N Live` | `x0..Live-1` | 0 |
//! | `call`, `call_ext` | `x0` (the result) | 0 |
//!
//! And every Y slot must be written before any of them (except `allocate`
//! itself), since the collector scans the whole frame.
//!
//! `erlang:error/1` never returns, so nothing flows past it.
//!
//! A body `call` without a stack frame is allowed: the emulator pushes the
//! return address itself, and `beam_validator` accepts it (OTP 27).

use crate::decode::{Insn, Reg, Src};
use crate::error::{reject, unmodelled, LoadCode, LoadError};
use crate::limits::Budget;
use crate::load::{Function, Module};
use crate::shims::Shim;
use std::collections::HashMap;

/// A set of registers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Set([u64; 4]);

impl Set {
    fn has(self, i: u32) -> bool {
        i < 256 && self.0[i as usize / 64] >> (i % 64) & 1 == 1
    }
    fn add(&mut self, i: u32) {
        self.0[i as usize / 64] |= 1 << (i % 64);
    }
    /// `0..n`.
    fn first(n: u32) -> Set {
        let mut s = Set::default();
        (0..n.min(256)).for_each(|i| s.add(i));
        s
    }
    fn and(self, o: Set) -> Set {
        Set([self.0[0] & o.0[0], self.0[1] & o.0[1], self.0[2] & o.0[2], self.0[3] & o.0[3]])
    }
    fn covers(self, o: Set) -> bool {
        self.and(o) == o
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct State {
    x: Set,
    /// `(slots, written)`.
    frame: Option<(u32, Set)>,
    heap: u32,
}

/// The most words one `test_heap` may ask for here.
const MAX_HEAP_WORDS: u32 = 1 << 20;

pub(crate) fn verify(module: &Module, budget: &mut Budget) -> Result<(), LoadError> {
    for f in &module.functions {
        function(module, f, budget).map_err(|e| e.in_function(&module.atoms.text[f.name as usize]))?;
    }
    Ok(())
}

fn function(module: &Module, f: &Function, budget: &mut Budget) -> Result<(), LoadError> {
    let entry = State { x: Set::first(f.arity), frame: None, heap: 0 };
    // States are kept only at labels; `work` holds labels to (re)walk.
    budget.entry::<usize, State>(module.offsets[f.entry()])?;
    let mut at_label = HashMap::from([(f.entry(), entry)]);
    let mut work = Vec::new();
    budget.push(&mut work, f.entry(), module.offsets[f.entry()])?;
    while let Some(leader) = work.pop() {
        let mut state = at_label[&leader];
        let mut pc = leader;
        loop {
            budget.charge_work(module.offsets[pc])?;
            let branch = step(module, pc, &mut state)?;
            if let Some(to) = branch.jump {
                merge(module, budget, &mut at_label, &mut work, to, state)?;
            }
            if !branch.falls {
                break;
            }
            pc += 1;
            if pc >= f.end {
                return reject(LoadCode::Label, module.offsets[pc - 1], "control runs off the end of the function");
            }
            if matches!(module.code[pc], Insn::Label(_)) {
                merge(module, budget, &mut at_label, &mut work, pc, state)?;
                break;
            }
        }
    }
    Ok(())
}

fn merge(
    module: &Module,
    budget: &mut Budget,
    at_label: &mut HashMap<usize, State>,
    work: &mut Vec<usize>,
    pc: usize,
    new: State,
) -> Result<(), LoadError> {
    let Some(old) = at_label.get_mut(&pc) else {
        budget.entry::<usize, State>(module.offsets[pc])?;
        at_label.insert(pc, new);
        return budget.push(work, pc, module.offsets[pc]);
    };
    let frame = match (old.frame, new.frame) {
        (None, None) => None,
        (Some((a, x)), Some((b, y))) if a == b => Some((a, x.and(y))),
        _ => return reject(LoadCode::Frame, module.offsets[pc], "paths meet with different stack frames"),
    };
    let met = State { x: old.x.and(new.x), frame, heap: old.heap.min(new.heap) };
    if met != *old {
        *old = met;
        budget.push(work, pc, module.offsets[pc])?;
    }
    Ok(())
}

/// Where control goes after one instruction.
struct Flow {
    falls: bool,
    jump: Option<usize>,
}

fn step(module: &Module, pc: usize, s: &mut State) -> Result<Flow, LoadError> {
    let at = module.offsets[pc];
    let next = Flow { falls: true, jump: None };
    let read = |s: &State, src: Src| -> Result<(), LoadError> {
        match src {
            Src::Reg(Reg::X(i)) if !s.x.has(u32::from(i)) => {
                reject(LoadCode::Register, at, format!("x{i} is read but not live"))
            }
            Src::Reg(Reg::Y(i)) if !s.frame.is_some_and(|(_, w)| w.has(u32::from(i))) => {
                reject(LoadCode::Frame, at, format!("y{i} is read but not written"))
            }
            _ => Ok(()),
        }
    };
    let write = |s: &mut State, reg: Reg| -> Result<(), LoadError> {
        match reg {
            Reg::X(i) => s.x.add(u32::from(i)),
            Reg::Y(i) => match &mut s.frame {
                Some((slots, written)) if u32::from(i) < *slots => written.add(u32::from(i)),
                _ => return reject(LoadCode::Frame, at, format!("y{i} is outside the stack frame")),
            },
        }
        Ok(())
    };
    // The first `live` X registers must hold values: the collector reads them.
    let live = |s: &State, n: u32| -> Result<(), LoadError> {
        if n > 255 || !s.x.covers(Set::first(n)) {
            return reject(LoadCode::Register, at, format!("{n} registers are declared live, some are not"));
        }
        Ok(())
    };
    let frame_written = |s: &State| -> Result<(), LoadError> {
        match s.frame {
            Some((n, w)) if !w.covers(Set::first(n)) => {
                reject(LoadCode::Frame, at, "a garbage collection could see an unwritten Y slot")
            }
            _ => Ok(()),
        }
    };

    Ok(match module.code[pc] {
        Insn::Label(_) => next,
        Insn::FuncInfo { .. } | Insn::IntCodeEnd => {
            return reject(LoadCode::Label, at, "control reaches func_info or int_code_end");
        }
        Insn::Move { src, dst } => {
            read(s, src)?;
            write(s, dst)?;
            next
        }
        Insn::Compare { a, b, fail, .. } => {
            read(s, a)?;
            read(s, b)?;
            Flow { falls: true, jump: Some(fail as usize) }
        }
        Insn::TypeTest { src, fail, .. } => {
            read(s, src)?;
            Flow { falls: true, jump: Some(fail as usize) }
        }
        Insn::Jump { target } => Flow { falls: false, jump: Some(target as usize) },
        Insn::GetList { src, head, tail } => {
            read(s, src)?;
            write(s, head)?;
            write(s, tail)?;
            next
        }
        Insn::GetTupleElement { src, dst, .. } => {
            read(s, src)?;
            write(s, dst)?;
            next
        }
        Insn::PutList { head, tail, dst } => {
            read(s, head)?;
            read(s, tail)?;
            let Some(left) = s.heap.checked_sub(2) else {
                return reject(LoadCode::Heap, at, "put_list without two words reserved by test_heap");
            };
            s.heap = left;
            write(s, dst)?;
            next
        }
        Insn::TestHeap { words, live: n } => {
            live(s, n)?;
            frame_written(s)?;
            if words > MAX_HEAP_WORDS {
                return unmodelled("a test_heap above a million words", at);
            }
            s.x = Set::first(n);
            s.heap = words;
            next
        }
        Insn::GcBif { live: n, arity, args, dst, .. } => {
            live(s, n)?;
            frame_written(s)?;
            for &a in args.iter().take(usize::from(arity)) {
                read(s, a)?;
            }
            s.x = s.x.and(Set::first(n));
            s.heap = 0;
            write(s, dst)?;
            next
        }
        Insn::Allocate { slots, live: n } => {
            if s.frame.is_some() {
                return reject(LoadCode::Frame, at, "allocate with a frame already there");
            }
            live(s, n)?;
            *s = State { x: Set::first(n), frame: Some((slots, Set::default())), heap: 0 };
            next
        }
        Insn::Deallocate { slots } => {
            if s.frame.map(|f| f.0) != Some(slots) {
                return reject(LoadCode::Frame, at, "deallocate does not match the frame");
            }
            s.frame = None;
            next
        }
        Insn::Return => {
            if s.frame.is_some() {
                return reject(LoadCode::Frame, at, "return with a stack frame still there");
            }
            live(s, 1)?;
            Flow { falls: false, jump: None }
        }
        Insn::Call { arity, .. } => {
            live(s, arity)?;
            frame_written(s)?;
            s.x = Set::first(1);
            s.heap = 0;
            next
        }
        Insn::CallExt { arity, import } => {
            live(s, arity)?;
            if module.shim(import) == Shim::Error {
                return Ok(Flow { falls: false, jump: None });
            }
            frame_written(s)?;
            s.x = Set::first(1);
            s.heap = 0;
            next
        }
    })
}
