//! Terms, the heap they live on, and Erlang's equality and order.
//!
//! A [`Term`] is a small `Copy` value. Lists and tuples live in arenas and are
//! named by index, so no list is ever copied or dropped recursively. Nothing is
//! collected: the memory limit bounds everything a run ever allocates.

use std::cmp::Ordering;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Term {
    Int(i128),
    Float(f64),
    /// Index into the atom table.
    Atom(u32),
    Nil,
    Cons(u32),
    Tuple(u32),
    /// An `atomics` or `ets` reference.
    Ref(u32),
    /// The map `atomics:info/1` returns; only `size` is modelled.
    AtomicsInfo(i128),
}

#[derive(Debug, Default)]
pub(crate) struct Heap {
    pub conses: Vec<(Term, Term)>,
    pub tuples: Vec<Vec<Term>>,
}

/// Why two terms could not be compared here.
pub(crate) enum Incomparable {
    /// The caller's step budget ran out.
    Steps,
    Unmodelled,
}

impl Heap {
    /// `=:=`: the same type and value. Since OTP 27, `-0.0` and `0.0` differ.
    pub(crate) fn exact_eq(&self, a: Term, b: Term, steps: &mut u64) -> Result<bool, Incomparable> {
        let mut todo = vec![(a, b)];
        while let Some((a, b)) = todo.pop() {
            *steps = steps.checked_sub(1).ok_or(Incomparable::Steps)?;
            let same = match (a, b) {
                (Term::Int(x), Term::Int(y)) => x == y,
                (Term::Float(x), Term::Float(y)) => x.to_bits() == y.to_bits(),
                (Term::Atom(x), Term::Atom(y)) | (Term::Ref(x), Term::Ref(y)) => x == y,
                (Term::Nil, Term::Nil) => true,
                (Term::Cons(x), Term::Cons(y)) => {
                    let ((h1, t1), (h2, t2)) = (self.conses[x as usize], self.conses[y as usize]);
                    todo.extend([(t1, t2), (h1, h2)]);
                    true
                }
                (Term::Tuple(x), Term::Tuple(y)) => {
                    let (x, y) = (&self.tuples[x as usize], &self.tuples[y as usize]);
                    // Queueing the pairs is work of its own.
                    *steps = steps.checked_sub(x.len() as u64).ok_or(Incomparable::Steps)?;
                    todo.extend(x.iter().copied().zip(y.iter().copied()));
                    x.len() == y.len()
                }
                (Term::AtomicsInfo(_), _) | (_, Term::AtomicsInfo(_)) => return Err(Incomparable::Unmodelled),
                _ => false,
            };
            if !same {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// The standard term order, for what our code compares: numbers (by value,
    /// across integer and float), atoms (by text) and lists (element by
    /// element, `[]` first). `number < atom < [] < [_|_]`.
    pub(crate) fn order(
        &self,
        a: Term,
        b: Term,
        atoms: &[String],
        steps: &mut u64,
    ) -> Result<Ordering, Incomparable> {
        let rank = |t: Term| match t {
            Term::Int(_) | Term::Float(_) => Ok(0),
            Term::Atom(_) => Ok(1),
            Term::Nil => Ok(2),
            Term::Cons(_) => Ok(3),
            _ => Err(Incomparable::Unmodelled),
        };
        let mut todo = vec![(a, b)];
        while let Some((a, b)) = todo.pop() {
            *steps = steps.checked_sub(1).ok_or(Incomparable::Steps)?;
            let next = match (a, b) {
                (Term::Int(x), Term::Int(y)) => x.cmp(&y),
                (Term::Float(x), Term::Float(y)) => x.partial_cmp(&y).ok_or(Incomparable::Unmodelled)?,
                (Term::Int(x), Term::Float(y)) => int_float(x, y),
                (Term::Float(x), Term::Int(y)) => int_float(y, x).reverse(),
                (Term::Atom(x), Term::Atom(y)) => atoms[x as usize].cmp(&atoms[y as usize]),
                (Term::Cons(x), Term::Cons(y)) => {
                    let ((h1, t1), (h2, t2)) = (self.conses[x as usize], self.conses[y as usize]);
                    // Heads first: the stack pops the last pushed.
                    todo.extend([(t1, t2), (h1, h2)]);
                    Ordering::Equal
                }
                _ => rank(a)?.cmp(&rank(b)?),
            };
            if next != Ordering::Equal {
                return Ok(next);
            }
        }
        Ok(Ordering::Equal)
    }
}

/// Compare an integer with a finite float exactly, without rounding the integer.
fn int_float(i: i128, f: f64) -> Ordering {
    // 2^127, the first float above every i128.
    const LIMIT: f64 = 170_141_183_460_469_231_731_687_303_715_884_105_728.0;
    if f >= LIMIT {
        return Ordering::Less;
    }
    if f < -LIMIT {
        return Ordering::Greater;
    }
    let floor = f.floor();
    i.cmp(&(floor as i128)).then(if f > floor { Ordering::Less } else { Ordering::Equal })
}
