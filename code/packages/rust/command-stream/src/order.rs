//! Which command may follow which, written as data.
//!
//! A small automaton. Each [`Transition`] says "in state `from`, command `id`
//! is allowed and leads to `to`", with actions on a few counter registers. That
//! is enough for "the header says N lines; exactly N must follow":
//!
//! ```text
//!   0 --header / load r0 = lines, clear r1--> 1 --line / count r1--> 1
//!                                             1 --end / require r0==r1--> 2
//! ```
//!
//! A pair `(state, id)` with no row is `WrongOrder`. No ordering rule lives in
//! the parser's code.

use crate::record::{uint_at, Value};
use crate::ErrorKind;

/// Number of counter registers.
pub const REGISTERS: usize = 4;

#[derive(Clone, Copy, Debug)]
pub enum Action {
    /// Register := integer field of this command.
    Load {
        reg: u8,
        field: u8,
    },
    /// Register := register + 1.
    Count(u8),
    Clear(u8),
    /// Fail unless the two registers are equal (expected, got).
    Require(u8, u8),
}

#[derive(Clone, Copy, Debug)]
pub struct Transition {
    pub from: u8,
    pub id: u16,
    pub to: u8,
    pub actions: &'static [Action],
}

#[derive(Clone, Copy, Debug)]
pub struct Order {
    pub start: u8,
    pub accepting: &'static [u8],
    pub transitions: &'static [Transition],
}

/// The automaton's running state.
#[derive(Clone, Debug)]
pub struct Machine {
    order: &'static Order,
    state: u8,
    regs: [u64; REGISTERS],
}

impl Order {
    /// At most one transition per `(state, id)`, and registers in range.
    pub fn check(&self) -> bool {
        let reg = |r: u8| usize::from(r) < REGISTERS;
        self.transitions.iter().enumerate().all(|(i, t)| {
            !self
                .transitions
                .iter()
                .skip(i.saturating_add(1))
                .any(|u| u.from == t.from && u.id == t.id)
                && t.actions.iter().all(|a| match *a {
                    Action::Load { reg: r, .. } | Action::Count(r) | Action::Clear(r) => reg(r),
                    Action::Require(a, b) => reg(a) && reg(b),
                })
        })
    }
}

impl Machine {
    pub fn new(order: &'static Order) -> Self {
        Machine {
            order,
            state: order.start,
            regs: [0; REGISTERS],
        }
    }

    pub fn state(&self) -> u8 {
        self.state
    }

    pub fn register(&self, reg: u8) -> u64 {
        self.regs.get(usize::from(reg)).copied().unwrap_or(0)
    }

    /// Applies command `id`. On error nothing changes.
    pub fn step(&mut self, id: u16, values: &[Value<'_>]) -> Result<(), ErrorKind> {
        let t = self
            .order
            .transitions
            .iter()
            .find(|t| t.from == self.state && t.id == id)
            .ok_or(ErrorKind::WrongOrder { id })?;
        // Each action sees what the ones before it wrote. The copy is committed
        // only if all of them succeed.
        let mut regs = self.regs;
        for action in t.actions {
            let get = |r: u8| regs.get(usize::from(r)).copied().unwrap_or(0);
            let (target, value) = match *action {
                Action::Load { reg, field } => {
                    (reg, uint_at(values, field).ok_or(ErrorKind::BadSchema)?)
                }
                Action::Count(reg) => (reg, get(reg).saturating_add(1)),
                Action::Clear(reg) => (reg, 0),
                Action::Require(a, b) => {
                    let (expected, got) = (get(a), get(b));
                    if expected != got {
                        return Err(ErrorKind::CountMismatch { expected, got });
                    }
                    continue;
                }
            };
            *regs
                .get_mut(usize::from(target))
                .ok_or(ErrorKind::BadSchema)? = value;
        }
        self.regs = regs;
        self.state = t.to;
        Ok(())
    }

    /// Has the input reached a state where it may end?
    pub fn is_complete(&self) -> bool {
        self.order.accepting.contains(&self.state)
    }

    pub fn reset(&mut self) {
        self.state = self.order.start;
        self.regs = [0; REGISTERS];
    }
}
