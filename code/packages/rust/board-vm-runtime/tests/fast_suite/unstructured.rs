//! BVM25 verification 1, programs without structure: jumps go wherever the
//! stack's types match, so values are kept **across joins**, loops are
//! entered with constants and locals still unread on the stack, and dead code
//! follows code that left the picture full.
//!
//! The structured generator in `common` leaves the stack empty at every join,
//! which is what compilers do and therefore says nothing about the two places
//! the translator must do something at a join: make every entry home on the
//! way in, and forget the picture after code that cannot fall through.
//!
//! The generator is adopted from the review of the first implementation.

use board_vm_asm::{Assembler, Label};
use board_vm_ir::signature::{call_signature, CallResult, TypeSet};
use board_vm_ir::*;
use board_vm_runtime::HalError;

use super::common::*;

#[derive(Clone, Copy, PartialEq, Debug)]
enum T {
    /// An integer of any width.
    I,
    /// A bool.
    B,
    /// A handle, kept in this local.
    H(u8),
    /// Nothing stored yet.
    U,
}

/// The generator's idea of the program so far.
struct G {
    rng: Rng,
    asm: Assembler,
    stack: Vec<T>,
    pending: Vec<(Label, Vec<T>)>,
    anchors: Vec<(Label, Vec<T>)>,
    locals: [T; 8],
    dead: bool,
    n: usize,
    wild: u64,
}

const CALLS: &[u16] = &[
    CAP_GPIO_OPEN,
    CAP_GPIO_WRITE,
    CAP_GPIO_READ,
    CAP_GPIO_CLOSE,
    CAP_TIME_SLEEP_MS,
    CAP_TIME_NOW_MS,
    CAP_GPIO_WRITE,
    CAP_GPIO_READ,
    CAP_GPIO_OPEN,
    CAP_GPIO_CLOSE,
    CAP_PWM_WRITE,
    CAP_ADC_READ,
    CAP_NETWORK_TCP_OPEN,
    CAP_NETWORK_TCP_CONNECTED,
    CAP_NETWORK_TCP_WRITE,
    CAP_NETWORK_TCP_CLOSE,
    CAP_UART_OPEN,
    CAP_UART_WRITE,
    CAP_UART_READ,
    CAP_RTC_NOW,
    CAP_STORAGE_SIZE,
    CAP_NETWORK_WIFI_STATUS,
    CAP_WATCHDOG_KICK,
    CAP_NETWORK_UDP_OPEN,
    CAP_NETWORK_UDP_CLOSE,
];

fn hlocal(id: u16) -> u8 {
    match id {
        CAP_GPIO_OPEN | CAP_GPIO_WRITE | CAP_GPIO_READ | CAP_GPIO_CLOSE => 4,
        CAP_NETWORK_TCP_OPEN
        | CAP_NETWORK_TCP_CONNECTED
        | CAP_NETWORK_TCP_WRITE
        | CAP_NETWORK_TCP_CLOSE => 6,
        CAP_NETWORK_UDP_OPEN | CAP_NETWORK_UDP_CLOSE => 5,
        _ => 7,
    }
}

impl G {
    fn op(&mut self, op: Op) {
        self.asm.op(op);
        self.n += 1;
    }
    fn push_int(&mut self) {
        let v = self.rng.next() as u32;
        match self.rng.below(8) {
            0..=3 => self.op(Op::PushU8((v % 6) as u8)),
            4 => self.op(Op::PushU8(v as u8)),
            5 => self.op(Op::PushU16(v as u16)),
            6 => self.op(Op::PushU32(if v & 1 == 0 { v } else { 300 + (v % 3) })),
            _ => {
                if self.rng.chance(self.wild) {
                    self.op(Op::PushI16(v as i16))
                } else {
                    self.op(Op::PushU8(1))
                }
            }
        }
        self.stack.push(T::I);
    }
    fn top(&self, k: usize) -> Option<T> {
        self.stack.len().checked_sub(k + 1).map(|i| self.stack[i])
    }
    fn want(&mut self, t: T) {
        // push something of type t (mostly)
        if self.rng.chance(self.wild) {
            self.push_int();
            return;
        }
        match t {
            T::I => {
                if self.rng.chance(40) {
                    let l = self.rng.below(3) as u8;
                    if self.locals[l as usize] == T::I || self.rng.chance(self.wild) {
                        self.op(Op::LocalGet(l));
                        self.stack.push(self.locals[l as usize]);
                        return;
                    }
                }
                self.push_int();
            }
            T::B => {
                if self.locals[3] == T::B && self.rng.chance(40) {
                    self.op(Op::LocalGet(3));
                } else if self.rng.chance(50) {
                    self.op(Op::PushTrue)
                } else {
                    self.op(Op::PushFalse)
                }
                self.stack.push(T::B);
            }
            T::H(l) => {
                self.op(Op::LocalGet(l));
                self.stack.push(self.locals[l as usize]);
            }
            T::U => self.push_int(),
        }
    }
    fn call(&mut self) {
        let id = CALLS[self.rng.below(CALLS.len() as u64) as usize];
        let row = call_signature(id).unwrap();
        if row.operands.contains(&TypeSet::BYTES) {
            return;
        }
        if self.stack.len() + row.operands.len() + 2 > MAX_STACK {
            return;
        }
        let hl = hlocal(id);
        if row.handle.is_some()
            && self.locals[hl as usize] != T::H(hl)
            && !self.rng.chance(self.wild)
        {
            return;
        }
        if id == CAP_GPIO_OPEN {
            let pin = [2u8, 4, 9][self.rng.below(3) as usize];
            self.op(Op::PushU8(pin));
            let m = self.rng.below(4) as u8;
            self.op(Op::PushU8(m));
            self.stack.push(T::I);
            self.stack.push(T::I);
        } else {
            for set in row.operands.iter().rev() {
                if *set == TypeSet::HANDLE {
                    self.want(T::H(hl));
                } else if *set == TypeSet::BOOL {
                    self.want(T::B);
                } else {
                    self.want(T::I);
                }
            }
        }
        self.op(Op::CallU8(id as u8));
        for _ in row.operands {
            self.stack.pop();
        }
        match row.result {
            Some(CallResult::Handle(_)) => {
                self.stack.push(T::H(hl));
                if self.rng.chance(85) {
                    self.set(hl);
                }
            }
            Some(CallResult::Value(s)) => {
                self.stack
                    .push(if s == TypeSet::BOOL { T::B } else { T::I });
            }
            None => {}
        }
    }
    fn set(&mut self, l: u8) {
        let t = self.stack.pop().unwrap();
        self.op(Op::LocalSet(l));
        self.locals[l as usize] = t;
    }
    fn branch(&mut self, kind: u8) {
        // kind 0 jump, 1 if_false, 2 if_true
        if kind != 0 {
            self.stack.pop();
        }
        let st = self.stack.clone();
        let back: Vec<Label> = self
            .anchors
            .iter()
            .filter(|(_, s)| *s == st || (s.len() == st.len() && self.rng.chance(self.wild)))
            .map(|(l, _)| *l)
            .collect();
        let label = if !back.is_empty() && self.rng.chance(45) {
            back[self.rng.below(back.len() as u64) as usize]
        } else {
            let same: Vec<Label> = self
                .pending
                .iter()
                .filter(|(_, s)| *s == st)
                .map(|(l, _)| *l)
                .collect();
            if !same.is_empty() && self.rng.chance(30) {
                same[self.rng.below(same.len() as u64) as usize]
            } else {
                let l = self.asm.label();
                self.pending.push((l, st));
                l
            }
        };
        match kind {
            0 => self.asm.jump(label),
            1 => self.asm.jump_if_false(label),
            _ => self.asm.jump_if_true(label),
        };
        self.n += 1;
        if kind == 0 {
            self.dead = true;
        }
    }
    fn bind_some(&mut self, force: bool) {
        let mut i = 0;
        while i < self.pending.len() {
            let ok = self.dead
                || self.pending[i].1 == self.stack
                || (self.pending[i].1.len() == self.stack.len() && self.rng.chance(self.wild));
            if ok && (force || self.dead || self.rng.chance(35)) {
                let (l, s) = self.pending.remove(i);
                if self.dead {
                    self.stack = s.clone();
                    self.dead = false;
                }
                self.asm.bind(l);
                self.anchors.push((l, s));
            } else {
                i += 1;
            }
        }
    }
    fn step(&mut self) {
        self.bind_some(false);
        if self.dead && self.rng.chance(90) {
            self.bind_some(true);
        }
        if self.rng.chance(12) {
            let l = self.asm.label();
            self.asm.bind(l);
            self.anchors.push((l, self.stack.clone()));
        }
        let d = self.stack.len();
        let c = self.rng.below(100);
        match c {
            0..=11 => {
                if d < MAX_STACK - 4 {
                    self.push_int()
                }
            }
            12..=14 => {
                if d < MAX_STACK - 4 {
                    self.want(T::B)
                }
            }
            15..=24 => {
                if d < MAX_STACK - 4 {
                    let l = self.rng.below(8) as u8;
                    if self.locals[l as usize] != T::U || self.rng.chance(self.wild) {
                        self.op(Op::LocalGet(l));
                        self.stack.push(self.locals[l as usize]);
                    }
                }
            }
            25..=36 => {
                if let Some(t) = self.top(0) {
                    let l = match t {
                        T::I => self.rng.below(3) as u8,
                        T::B => 3,
                        T::H(l) => l,
                        T::U => 2,
                    };
                    let l = if self.rng.chance(self.wild) {
                        self.rng.below(8) as u8
                    } else {
                        l
                    };
                    self.set(l);
                }
            }
            37..=40 => {
                if (1..MAX_STACK - 4).contains(&d) {
                    self.op(Op::Dup);
                    let t = self.top(0).unwrap();
                    self.stack.push(t);
                }
            }
            41..=43 => {
                if (2..MAX_STACK - 4).contains(&d) {
                    self.op(Op::Over);
                    let t = self.top(1).unwrap();
                    self.stack.push(t);
                }
            }
            44..=47 => {
                if d >= 2 {
                    self.op(Op::Swap);
                    let n = self.stack.len();
                    self.stack.swap(n - 1, n - 2);
                }
            }
            48..=50 => {
                if d >= 1 {
                    self.op(Op::Drop);
                    self.stack.pop();
                }
            }
            51..=62 => {
                if d >= 2
                    && ((self.top(0) == Some(T::I) && self.top(1) == Some(T::I))
                        || self.rng.chance(self.wild))
                {
                    const OPS: [Op; 10] = [
                        Op::AddU32,
                        Op::SubU32,
                        Op::MulU32,
                        Op::AndU32,
                        Op::OrU32,
                        Op::XorU32,
                        Op::ShlU32,
                        Op::ShrU32,
                        Op::EqU32,
                        Op::LtU32,
                    ];
                    let k = self.rng.below(10) as usize;
                    self.op(OPS[k]);
                    self.stack.pop();
                    self.stack.pop();
                    self.stack.push(if k >= 8 { T::B } else { T::I });
                }
            }
            63..=66 => {
                if self.top(0) == Some(T::I) || (d >= 1 && self.rng.chance(self.wild)) {
                    self.op(Op::NezU32);
                    self.stack.pop();
                    self.stack.push(T::B);
                }
            }
            67..=69 => {
                if self.top(0) == Some(T::B) || (d >= 1 && self.rng.chance(self.wild)) {
                    self.op(Op::BoolToU32);
                    self.stack.pop();
                    self.stack.push(T::I);
                }
            }
            70..=79 => {
                if self.top(0) == Some(T::B) || (d >= 1 && self.rng.chance(self.wild)) {
                    let k = 1 + self.rng.below(2) as u8;
                    self.branch(k);
                }
            }
            80..=83 => self.branch(0),
            84..=97 => self.call(),
            98 => {
                self.op(Op::Halt);
                self.dead = true;
            }
            _ => {
                if d >= 1 {
                    self.op(Op::ReturnTop);
                    self.stack.pop();
                    self.dead = true;
                }
            }
        }
    }
}

/// One unstructured program, or `None` if it does not validate.
pub fn unstructured(seed: u64) -> Option<Vec<u8>> {
    let mut rng = Rng::new(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1);
    let wild = [0u64, 0, 2, 6][rng.below(4) as usize];
    let len = 6 + rng.below(40) as usize;
    let mut g = G {
        rng,
        asm: Assembler::new(),
        stack: vec![],
        pending: vec![],
        anchors: vec![],
        locals: [T::U; 8],
        dead: false,
        n: 0,
        wild,
    };
    while g.n < len {
        g.step();
    }
    // bind what is left
    while !g.pending.is_empty() {
        let (l, s) = g.pending.remove(0);
        if !g.dead {
            while g.stack.len() > s.len() {
                g.asm.op(Op::Drop);
                g.stack.pop();
            }
            while g.stack.len() < s.len() {
                g.asm.op(Op::PushU8(0));
                g.stack.push(T::I);
            }
        }
        g.stack = s;
        g.dead = false;
        g.asm.bind(l);
    }
    let code = g.asm.assemble_code().ok()?;
    checked(wrap(MAX_STACK as u8, 0, &code, POOL))
}

/// Whether some jump target is reached with operands on the stack: in the
/// image, a jump landing where the final state is not the initial one is
/// hard to see, so this asks the source.
fn joins_with_a_stack(module: &Module<'_>) -> bool {
    let mut depth = 0i32;
    let mut at = 0;
    let mut targets = Vec::new();
    let mut depths = std::collections::BTreeMap::new();
    while let Ok((op, next)) = decode_next(module.code, at) {
        depths.insert(at, depth);
        match op {
            Op::JumpS8(o) | Op::JumpIfFalseS8(o) | Op::JumpIfTrueS8(o) => {
                targets.push(next.wrapping_add_signed(isize::from(o)));
            }
            _ => {}
        }
        let (pops, pushes) = stack_effect(op);
        depth += i32::from(pushes) - i32::from(pops);
        at = next;
    }
    targets
        .iter()
        .any(|t| depths.get(t).is_some_and(|&d| d > 0))
}

/// Every plan the review ran: budgets, slicings and injected HAL errors.
fn plans(length: u32, calls: u32) -> Vec<Plan> {
    let mut plans = vec![Plan::budget(3000), Plan::kept(3000)];
    for quantum in [1u32, 2, 3, 5, 17] {
        plans.push(Plan::sliced(quantum, 400));
    }
    for budget in 0..=length.min(40) {
        plans.push(Plan::budget(budget));
        plans.push(Plan::sliced(budget, 1));
    }
    for at in 0..calls.min(4) {
        for error in [HalError::BoardFault, HalError::ResourceBusy] {
            let mut plan = Plan::budget(3000);
            plan.fail_at = Some((at, error));
            plans.push(plan);
            let mut kept = Plan::kept(3000);
            kept.fail_at = Some((at, error));
            kept.fail_close = true;
            plans.push(kept);
        }
    }
    plans
}

#[test]
fn unstructured_programs_agree() {
    let mut bench = Bench::new();
    let (mut valid, mut fast, mut joined, mut runs) = (0u32, 0u32, 0u32, 0u32);
    for seed in 0..4000 {
        let Some(bytes) = unstructured(seed) else {
            continue;
        };
        valid += 1;
        let module = parse(&bytes);
        if bench.translate(&module).is_err() {
            continue;
        }
        fast += 1;
        joined += u32::from(joins_with_a_stack(&module));
        let reference = run_stack(&module, Plan::budget(3000));
        let length = reference.reports[0].map_or(60, |r| r.instructions_executed);
        for plan in plans(length, reference.events.len() as u32) {
            runs += u32::from(bench.compare(&bytes, plan).expect("translated"));
        }
    }
    println!("valid {valid}, fast {fast}, joining with a stack {joined}, runs {runs}");
    assert!(valid > 2000 && fast > 500, "valid {valid}, fast {fast}");
    assert!(
        joined > 200,
        "no longer keeps values across joins: {joined}"
    );
}

/// Take each program down other paths, by changing what the HAL reads. A
/// module with an image must never fault on a type, on any of them.
#[test]
fn no_path_of_a_translated_program_faults_on_a_type() {
    let mut bench = Bench::new();
    let mut runs = 0u32;
    for seed in 0..1500u64 {
        let Some(bytes) = unstructured(seed ^ 0x5555_0000_0000) else {
            continue;
        };
        let module = parse(&bytes);
        if bench.translate(&module).is_err() {
            continue;
        }
        for salt in 0..8 {
            let base = Plan {
                salt,
                ..Plan::budget(2000)
            };
            if let Err(error) = run_stack(&module, base).reports[0] {
                assert_ne!(
                    error.kind,
                    board_vm_runtime::RuntimeErrorKind::TypeMismatch,
                    "an image for a module that faults on a type: {bytes:02X?}"
                );
            }
            let kept = Plan {
                salt,
                ..Plan::kept(2000)
            };
            let sliced = Plan {
                salt,
                ..Plan::sliced(3, 700)
            };
            for plan in [base, kept, sliced] {
                runs += u32::from(bench.compare(&bytes, plan).expect("translated"));
            }
        }
    }
    assert!(runs > 5_000, "{runs}");
}
