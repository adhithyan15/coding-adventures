//! # Confirming a witness, and naming the steps involved
//!
//! The search says "this text has two results". Before anyone is told, the
//! claim is checked by a **different method**: no pairs, no classes of
//! characters, just readers walking the real text with real offsets, using the
//! VM's own position tests. The VM itself is also run on it.
//!
//! - *Captures differ:* walk the text keeping up to two different capture
//!   vectors per instruction. Two of them must reach `Match`. (Two are enough:
//!   a slot already saved is never saved again, so different vectors stay
//!   different.)
//! - *Branches overlap:* walk it twice, once forced through each branch
//!   between the two positions. Both walks must reach `Match`.
//!
//! Each walk keeps its path, and the two paths give the diagnostic its kind:
//!
//! ```text
//! the readers part at a split, inside node N
//!   both leave N at the same position, N is a choice  -> SFX-AMBIG-002
//!   both leave N at the same position, N is a repeat,
//!       and saved different captures inside it        -> SFX-AMBIG-003
//!   they leave N at different positions               -> SFX-AMBIG-001
//! ```
//!
//! `SFX-AMBIG-004` (a separator that also occurs inside an item) is not
//! produced: the IR has no separated-repetition node to hang it on.

use super::search::{Budget, Exhausted, Found, Overlap, GROWTH};
use super::{Ambiguity, AmbiguousStep, Captures};
use crate::error::DiagnosticId;
use crate::ir::{NodeId, NodeKind, Pattern};
use crate::limits::Limits;
use crate::lower::Layout;
use crate::program::{Inst, Program};
use crate::validate::{children, path_to};
use crate::vm::{holds, Meters, Vm, Window, UNSET};
use std::collections::BTreeMap;
use std::mem::size_of;
use std::rc::Rc;

pub(super) enum Failure {
    OutOfBudget,
    Unconfirmed,
}

impl From<Exhausted> for Failure {
    fn from(_: Exhausted) -> Self {
        Self::OutOfBudget
    }
}

/// One instruction a reader executed, with the way back.
struct Visit {
    parent: usize,
    pc: usize,
    at: usize,
}

const NO_PARENT: usize = usize::MAX;

/// Keep a reader on a chosen branch between two byte offsets.
#[derive(Clone, Copy)]
struct Force {
    start: usize,
    entry: usize,
    end: usize,
    from: usize,
    to: usize,
}

#[derive(Clone)]
struct Reader {
    pc: usize,
    /// 0 before the forced choice, 1 inside it, 2 after.
    phase: u8,
    slots: Rc<Vec<usize>>,
    visit: usize,
}

/// An accepting reading: its captures, and its path as (instruction, byte
/// offset), first instruction first.
struct Reading {
    slots: Rc<Vec<usize>>,
    path: Vec<(usize, usize)>,
}

/// Walk `text` and return up to two readings with different captures that
/// run from `begin` and accept at `covered`. A `text up to` or a position test
/// may look at all of the text.
fn walk(
    program: &Program,
    text: &str,
    (begin, covered): (usize, usize),
    force: Option<Force>,
    budget: &mut Budget,
) -> Result<Vec<Reading>, Exhausted> {
    let mut visits: Vec<Visit> = Vec::new();
    let scratch = crate::look::Scratch::bytes(program).and_then(|n| usize::try_from(n).ok());
    budget.keep(scratch.ok_or(Exhausted)?)?;
    let mut looks = crate::look::Scratch::new(program).map_err(|_| Exhausted)?;
    // The first reader and its slots.
    budget.keep(size_of::<Reader>() + (program.slot_count + 5) * size_of::<usize>())?;
    let mut waiting = vec![Reader {
        pc: 0,
        phase: 0,
        slots: Rc::new(vec![UNSET; program.slot_count]),
        visit: NO_PARENT,
    }];
    let mut accepted: Vec<Reader> = Vec::new();
    let mut at = begin;
    // The most readers any position has had: what the per-position lists and
    // `seen` entries take is reused from position to position.
    let mut widest = 0;
    loop {
        let next = text.get(at..covered).and_then(|s| s.chars().next());
        let mut here = 0;
        let mut seen: BTreeMap<(usize, u8), Vec<Rc<Vec<usize>>>> = BTreeMap::new();
        let mut blocked: Vec<Reader> = Vec::new();
        let mut stack: Vec<Reader> = Vec::new();
        stack
            .try_reserve_exact(waiting.len())
            .map_err(|_| Exhausted)?;
        stack.extend(waiting.drain(..).rev());
        while let Some(mut reader) = stack.pop() {
            budget.charge(1 + program.slot_count as u64)?;
            if let Some(f) = force {
                if reader.phase == 1 && reader.pc == f.end {
                    if at != f.to {
                        continue;
                    }
                    reader.phase = 2;
                }
            }
            let known = seen.entry((reader.pc, reader.phase)).or_default();
            if known.len() >= 2 || known.contains(&reader.slots) {
                continue;
            }
            known.push(reader.slots.clone());
            // The visit is kept to the end. The `seen` entry, and the reader
            // in `blocked`, `waiting` or twice on the stack, are only kept
            // until the next position.
            budget.keep(GROWTH * size_of::<Visit>())?;
            here += 1;
            if here > widest {
                widest = here;
                budget.keep(4 * size_of::<usize>() + 4 * size_of::<Reader>())?;
            }
            visits.try_reserve(1).map_err(|_| Exhausted)?;
            visits.push(Visit {
                parent: reader.visit,
                pc: reader.pc,
                at,
            });
            reader.visit = visits.len() - 1;
            if let Some(f) = force {
                if reader.phase == 0 && reader.pc == f.start && at == f.from {
                    stack.push(Reader {
                        pc: f.entry,
                        phase: 1,
                        ..reader.clone()
                    });
                }
            }
            let go = |pc| Reader {
                pc,
                ..reader.clone()
            };
            match program.insts[reader.pc] {
                Inst::Char(_) | Inst::Class(_) => blocked.push(reader),
                // Not in the unshared program; a reader here simply dies.
                Inst::Switch(_) | Inst::Oblige(..) | Inst::EqualText(..) => {}
                // Asked directly, not through the automaton the search used.
                Inst::Scan(i) => {
                    let words = &program.scans[i].words;
                    budget.charge(words.iter().map(|w| 1 + w.len() as u64).sum())?;
                    let rest = text.get(at..).unwrap_or("");
                    if words.iter().any(|w| rest.starts_with(w.as_str())) {
                        stack.push(go(reader.pc + 1));
                    } else {
                        blocked.push(reader);
                    }
                }
                #[cfg(test)]
                Inst::RecallStart => {}
                Inst::Match => {
                    let done = force.is_none() || reader.phase == 2;
                    if at == covered && done && accepted.len() < 2 {
                        accepted.push(reader);
                    }
                }
                Inst::Jmp(target) => stack.push(go(target)),
                Inst::Split(first, second) => {
                    stack.push(go(second));
                    stack.push(go(first));
                }
                Inst::Assert(assertion) => {
                    if holds(assertion, text, at) {
                        stack.push(go(reader.pc + 1));
                    }
                }
                Inst::Look(window) => {
                    let passes = looks.test(program, &[], text, reader.pc, window, at, |cost| {
                        budget.charge(cost)
                    })?;
                    if passes {
                        stack.push(go(program.looks[window].exit));
                    }
                }
                Inst::Save(slot) => {
                    budget.keep((program.slot_count + 5) * size_of::<usize>())?;
                    let mut follow = go(reader.pc + 1);
                    Rc::make_mut(&mut follow.slots)[slot] = at;
                    stack.push(follow);
                }
            }
        }
        let Some(c) = next else { break };
        for reader in blocked {
            budget.charge(1)?;
            let consumes = match program.insts[reader.pc] {
                Inst::Char(expected) => c == expected,
                Inst::Class(i) => {
                    let ranges = &program.classes[i];
                    budget.charge(ranges.len() as u64)?;
                    ranges
                        .iter()
                        .any(|&(low, high)| (low..=high).contains(&u32::from(c)))
                }
                // It stays where it is.
                Inst::Scan(_) => true,
                _ => false,
            };
            if consumes {
                let stays = matches!(program.insts[reader.pc], Inst::Scan(_));
                waiting.push(Reader {
                    pc: reader.pc + usize::from(!stays),
                    ..reader
                });
            }
        }
        at += c.len_utf8();
    }
    let mut readings = Vec::with_capacity(accepted.len());
    for reader in accepted {
        let mut length = 0;
        let mut id = reader.visit;
        while id != NO_PARENT {
            length += 1;
            id = visits[id].parent;
        }
        // The path, and later the `saves` list made from a stretch of it.
        budget.charge(length as u64)?;
        budget.keep(2 * length * size_of::<(usize, usize)>())?;
        let mut path = Vec::new();
        path.try_reserve_exact(length).map_err(|_| Exhausted)?;
        let mut id = reader.visit;
        while id != NO_PARENT {
            path.push((visits[id].pc, visits[id].at));
            id = visits[id].parent;
        }
        path.reverse();
        readings.push(Reading {
            slots: reader.slots,
            path,
        });
    }
    Ok(readings)
}

/// The capture slots a stretch of path saved, with their offsets.
fn saves(program: &Program, path: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = path
        .iter()
        .filter_map(|&(pc, at)| match program.insts[pc] {
            Inst::Save(slot) => Some((slot, at)),
            _ => None,
        })
        .collect();
    out.sort_unstable();
    out
}

/// Where two readings part for a reason that matters: the diagnostic kind and
/// the step each one took.
pub(super) fn classify(
    pattern: &Pattern,
    program: &Program,
    layout: &Layout,
    a: &[(usize, usize)],
    b: &[(usize, usize)],
    budget: &mut Budget,
) -> Result<Option<(DiagnosticId, [usize; 2])>, Exhausted> {
    // The two paths are walked forward once: the loop below only ever moves
    // on from where it stopped.
    budget.charge((a.len() as u64).saturating_add(b.len() as u64))?;
    let (mut i, mut j) = (0, 0);
    loop {
        // Walk together until the next instruction differs.
        while i + 1 < a.len() && j + 1 < b.len() && a[i + 1] == b[j + 1] {
            i += 1;
            j += 1;
        }
        if i + 1 >= a.len() || j + 1 >= b.len() {
            return Ok(None);
        }
        let (node, exit) = layout.origin[a[i].0];
        let leave = |path: &[(usize, usize)], from: usize| {
            path[from..]
                .iter()
                .position(|&(pc, _)| pc == exit)
                .map(|n| from + n)
        };
        let (Some(leave_a), Some(leave_b)) = (leave(a, i), leave(b, j)) else {
            return Ok(None);
        };
        // What each reading did first after parting: the node of its next
        // consumed character, or else of the next instruction.
        let took = |path: &[(usize, usize)], from: usize| {
            let step = path[from + 1..]
                .iter()
                .find(|&&(pc, _)| {
                    matches!(
                        program.insts[pc],
                        Inst::Char(_) | Inst::Class(_) | Inst::Scan(_)
                    )
                })
                .unwrap_or(&path[from + 1]);
            layout.origin[step.0].0
        };
        let steps = [took(a, i), took(b, j)];
        if a[leave_a].1 != b[leave_b].1 {
            return Ok(Some((DiagnosticId::AmbiguousSteps, steps)));
        }
        if let NodeKind::Choice(c) = &pattern.nodes[node].kind {
            budget.charge(layout.sites.len() as u64)?;
            let Some(site) = layout
                .sites
                .iter()
                .find(|s| s.node == node && s.end == exit)
            else {
                return Ok(None);
            };
            // A choice's entries ascend, so a binary search finds which one a
            // path took without costing the number of branches per step.
            let branch = |path: &[(usize, usize)], from: usize| {
                let k = path[from + 1..]
                    .iter()
                    .find_map(|&(pc, _)| site.entries.binary_search(&pc).ok())?;
                c.get(k).map(|child| child.0)
            };
            return Ok(match (branch(a, i), branch(b, j)) {
                (Some(x), Some(y)) => Some((DiagnosticId::AmbiguousChoice, [x, y])),
                _ => None,
            });
        }
        if saves(program, &a[i..=leave_a]) != saves(program, &b[j..=leave_b]) {
            return Ok(Some((DiagnosticId::AmbiguousRepetition, [node, node])));
        }
        // A difference nothing can see. Carry on from where they rejoin.
        (i, j) = (leave_a, leave_b);
    }
}

/// The VM, run on the witness as a user would, must match all of it. The run
/// draws on what is left of the checker's two budgets, steps and bytes: if
/// either is not enough, the answer is "out of budget", not "the VM
/// disagrees".
fn vm_matches(
    program: &Program,
    text: &str,
    (begin, covered): (usize, usize),
    budget: &mut Budget,
) -> Result<(), Failure> {
    // The witness is already bounded by the check's budget, and the lists by
    // the program's length.
    let limits = Limits {
        max_match_steps: budget.left(),
        max_decode_steps: u64::MAX,
        max_live_threads: usize::MAX,
        max_vm_workspace_bytes: budget.bytes_left(),
        ..Limits::default()
    };
    let mut meters = Meters::new(&limits, false);
    let window = Window {
        from: begin,
        to: text.len(),
        unanchored: false,
        first_is_enough: false,
    };
    let found = Vm::new(program, text, &limits, &mut meters)
        .and_then(|mut vm| vm.search(&mut meters, &window))
        .map_err(|_| Failure::OutOfBudget)?;
    budget.charge(meters.usage.steps)?;
    budget
        .keep(usize::try_from(meters.usage.workspace_bytes).map_err(|_| Failure::OutOfBudget)?)?;
    match found {
        // With text past the covered part, the longest match may use it.
        Some(f) if f.start == begin && f.end >= covered => Ok(()),
        _ => Err(Failure::Unconfirmed),
    }
}

pub(super) fn step_of(pattern: &Pattern, node: usize) -> AmbiguousStep {
    let mut parent = vec![None; pattern.nodes.len()];
    for (index, n) in pattern.nodes.iter().enumerate() {
        for (position, child) in children(&n.kind).iter().enumerate() {
            parent[child.0] = Some((index, position));
        }
    }
    AmbiguousStep {
        node: NodeId(node),
        path: path_to(&parent, node),
        span: pattern.nodes[node].span,
    }
}

fn captures(slots: &[usize]) -> Captures {
    slots
        .chunks(2)
        .map(|pair| (pair[0] != UNSET && pair[1] != UNSET).then(|| pair[0]..pair[1]))
        .collect()
}

/// Check what the search found and describe it.
pub(super) fn confirm(
    pattern: &Pattern,
    program: &Program,
    layout: &Layout,
    found: &Found,
    budget: &mut Budget,
) -> Result<Ambiguity, Failure> {
    let text = found.witness.as_str();
    budget.charge(1 + text.len() as u64)?;
    let span = (found.begin, found.covered);
    vm_matches(program, text, span, budget)?;
    let (id, steps, a, b) = match found.overlap {
        None => {
            let mut readings = walk(program, text, span, None, budget)?.into_iter();
            let (Some(a), Some(b)) = (readings.next(), readings.next()) else {
                return Err(Failure::Unconfirmed);
            };
            if a.slots == b.slots {
                return Err(Failure::Unconfirmed);
            }
            let (id, steps) = classify(pattern, program, layout, &a.path, &b.path, budget)?
                .ok_or(Failure::Unconfirmed)?;
            (id, steps, a, b)
        }
        Some(Overlap {
            site,
            branches,
            from,
            to,
        }) => {
            let site = &layout.sites[site];
            // Character positions to byte offsets.
            let offset = |n: usize| text.char_indices().nth(n).map_or(text.len(), |(i, _)| i);
            let mut through = |branch: usize| {
                let force = Force {
                    start: site.start,
                    entry: site.entries[branch],
                    end: site.end,
                    from: offset(from),
                    to: offset(to),
                };
                walk(program, text, span, Some(force), budget)?
                    .into_iter()
                    .next()
                    .ok_or(Failure::Unconfirmed)
            };
            let (a, b) = (through(branches.0)?, through(branches.1)?);
            let NodeKind::Choice(c) = &pattern.nodes[site.node].kind else {
                return Err(Failure::Unconfirmed);
            };
            let steps = [c[branches.0].0, c[branches.1].0];
            (DiagnosticId::AmbiguousChoice, steps, a, b)
        }
    };
    Ok(Ambiguity {
        id,
        witness: found.witness.clone(),
        readings: [captures(&a.slots), captures(&b.slots)],
        steps: steps.map(|node| step_of(pattern, node)),
    })
}
