//! # The backtracking NFA
//!
//! A backtracking engine walks a pattern as a program: try the first branch,
//! and if that fails come back and try the next. This module compiles the
//! parsed pattern into that program (Thompson's construction, with the
//! branches kept in priority order) and then asks one question of it, many
//! times: **from here, by which ways can the next character be read?**
//!
//! ```text
//! (?:a?)+b     compiles to        a? ( enter  a?  leave )*  b
//!
//! from the start:  a(1) . . . . . one way to the first a
//!                  skip, a(2) . . one way to the a of a second round
//!                  skip, skip, b  one way to b (no empty second round)
//! ```
//!
//! The answers are a **position automaton**: one state per character or class
//! of the program, an edge `p -> q` for "after `p`, `q` can read next", and on
//! each edge the **number of different ways** to get there without reading.
//! Two ways are two paths, and a failing backtracking match tries both.
//!
//! ## The empty-iteration rules
//!
//! A round of a repetition that reads nothing could be repeated for ever, so
//! every engine stops it somehow, and they differ. This applies only to
//! **optional** rounds: the mandatory copies of `x{3}` or `x+` may be empty.
//!
//! - ECMAScript (`RepeatMatcher`, ECMA-262 22.2.2.3.1): an optional round
//!   that read nothing **fails**, and the engine backtracks into it.
//! - Rust `regex` does not backtrack at all, so its syntax may be moved to
//!   PCRE, Perl or another backtracker, and the Rust dialect follows PCRE2.
//!   There an empty round **leaves an unbounded loop** (`*`, `+`, `{m,}`).
//!   `{m,n}` is not a loop: PCRE2 writes it out as copies, and an empty copy
//!   **goes on to the next one**.
//!
//! ```text
//! (?:|a){0,2}b  =  (?: (?:|a) (?:|a)? )? b
//!                     ^ reads nothing, and the second copy is still tried:
//!                       ("", ""), ("", a), (a, "") ... up to 2^n ways
//! ```
//!
//!   Both rules of the Rust dialect have every path of the ECMAScript one.
//!
//! ## Assertions
//!
//! An assertion reads nothing and is passed like any other step, with two
//! exceptions that are exact: `^` (start of text) can only be passed before
//! the first character is read, and after `$` (end of text) nothing more can
//! be read. Every other test (`\b`, multi-line `^` and `$`) is assumed able
//! to pass. That only adds paths, so it can only add warnings.

use crate::ast::{Assertion, Ast, Kind};
use std::borrow::Cow;
use std::ops::Range;

/// Characters and classes written out, at most.
pub(crate) const MAX_POSITIONS: usize = 512;
/// Instructions of the program, at most.
const MAX_INSTRUCTIONS: usize = 32_768;
/// Elementary steps over one analysis.
const MAX_WORK: u64 = 4_000_000;
/// Counts up to this are written out even in the loop model.
const COPIES: u32 = 3;

/// The budget ran out.
#[derive(Debug)]
pub(crate) struct Out;

/// Work left.
pub(crate) struct Budget(u64);

impl Budget {
    pub(crate) fn new() -> Self {
        Self(MAX_WORK)
    }

    /// A budget of a chosen size, to make each stage run out in turn.
    #[cfg(test)]
    pub(crate) fn of(steps: u64) -> Self {
        Self(steps)
    }

    #[cfg(test)]
    pub(crate) fn left(&self) -> u64 {
        self.0
    }

    pub(crate) fn charge(&mut self, steps: usize) -> Result<(), Out> {
        match self.0.checked_sub(steps as u64) {
            Some(left) => {
                self.0 = left;
                Ok(())
            }
            None => {
                self.0 = 0;
                Err(Out)
            }
        }
    }
}

/// A zero-width test, as the analysis reads it.
#[derive(Clone, Copy)]
enum Test {
    TextStart,
    TextEnd,
    Other,
}

enum Instruction {
    /// Read one character of position `position`.
    Read {
        position: usize,
    },
    /// Try the targets in order.
    Split(Vec<usize>),
    /// A group or an empty branch: a step that does nothing.
    Pass(usize),
    Test(Test, usize),
    /// Begin optional round `round`.
    Enter {
        round: usize,
        next: usize,
    },
    /// End it: `again` if something was read, else what the dialect does.
    Leave {
        round: usize,
        again: usize,
        out: usize,
    },
    Accept,
}

/// The compiled pattern.
pub(crate) struct Program<'a> {
    code: Vec<Instruction>,
    entry: usize,
    rounds: usize,
    /// Per position: the set it reads, its span, and what follows it.
    /// Borrowed from the tree, so that copies of a large class cost nothing.
    pub(crate) sets: Vec<Cow<'a, [(u32, u32)]>>,
    pub(crate) spans: Vec<Range<usize>>,
    after: Vec<usize>,
    /// A large count was replaced by a loop.
    pub(crate) approximated: bool,
}

impl Program<'_> {
    /// Every node an attempt can walk: characters, branches, assertions,
    /// groups and empty branches.
    pub(crate) fn len(&self) -> usize {
        self.code.len()
    }
}

enum Task {
    /// Compile a node so that it continues at `next`; leaves its entry.
    Node {
        node: usize,
        next: usize,
    },
    /// The entry just made is what item `item` of a concatenation goes to.
    Before {
        node: usize,
        item: usize,
    },
    Group,
    Branches(usize),
    /// The body of an unbounded loop is done.
    Star {
        head: usize,
        round: usize,
        next: usize,
        child: usize,
        min: u32,
    },
    /// Optional rounds still to add in front of `cont`, then the mandatory
    /// copies.
    Rounds {
        child: usize,
        left: u32,
        cont: usize,
        next: usize,
        min: u32,
    },
    Round {
        round: usize,
    },
    Copies {
        child: usize,
        left: u32,
        cont: usize,
    },
}

struct Compiler<'a> {
    ast: &'a Ast,
    program: Program<'a>,
    tasks: Vec<Task>,
    done: Vec<usize>,
}

impl<'a> Compiler<'a> {
    fn emit(&mut self, instruction: Instruction) -> Result<usize, Out> {
        if self.program.code.len() >= MAX_INSTRUCTIONS {
            return Err(Out);
        }
        self.program.code.push(instruction);
        Ok(self.program.code.len() - 1)
    }

    fn read(
        &mut self,
        set: Cow<'a, [(u32, u32)]>,
        span: &Range<usize>,
        next: usize,
    ) -> Result<(), Out> {
        let position = self.program.sets.len();
        if position >= MAX_POSITIONS {
            return Err(Out);
        }
        self.program.sets.push(set);
        self.program.spans.push(span.clone());
        self.program.after.push(next);
        let at = self.emit(Instruction::Read { position })?;
        self.done.push(at);
        Ok(())
    }

    fn round(&mut self) -> usize {
        self.program.rounds += 1;
        self.program.rounds - 1
    }

    fn node(&mut self, index: usize, next: usize, loops: bool) -> Result<(), Out> {
        let ast = self.ast;
        let node = &ast.nodes[index];
        // What any engine might read here, where that is more than the
        // dialect reads (see `crate::readings`).
        if let Some(set) = ast.analysis_set(index) {
            return self.read(Cow::Borrowed(set), &node.span, next);
        }
        match &node.kind {
            Kind::Char(c) => {
                let c = u32::from(*c);
                self.read(Cow::Owned(vec![(c, c)]), &node.span, next)?;
            }
            Kind::Class(set) => self.read(Cow::Borrowed(set), &node.span, next)?,
            Kind::Assert(assertion) => {
                let test = match assertion {
                    Assertion::TextStart => Test::TextStart,
                    Assertion::TextEnd => Test::TextEnd,
                    _ => Test::Other,
                };
                let at = self.emit(Instruction::Test(test, next))?;
                self.done.push(at);
            }
            Kind::Capture { child, .. } => {
                self.tasks.push(Task::Group);
                self.tasks.push(Task::Node { node: *child, next });
            }
            Kind::Concat(items) => match items.len().checked_sub(1) {
                None => {
                    let at = self.emit(Instruction::Pass(next))?;
                    self.done.push(at);
                }
                // Right to left: each item continues at the one after it.
                Some(item) => {
                    self.tasks.push(Task::Before { node: index, item });
                    self.tasks.push(Task::Node {
                        node: items[item],
                        next,
                    });
                }
            },
            Kind::Alt(branches) => {
                self.tasks.push(Task::Branches(branches.len()));
                let each = branches.iter().rev();
                self.tasks
                    .extend(each.map(|&node| Task::Node { node, next }));
            }
            Kind::Repeat { child, min, max } => {
                let (child, mut min, mut max) = (*child, *min, *max);
                if loops && max.unwrap_or(min) > COPIES {
                    self.program.approximated = true;
                    (min, max) = (min.min(COPIES), None);
                }
                match max {
                    None => {
                        let head = self.emit(Instruction::Split(Vec::new()))?;
                        let round = self.round();
                        let leave = self.emit(Instruction::Leave {
                            round,
                            again: head,
                            out: next,
                        })?;
                        self.tasks.push(Task::Star {
                            head,
                            round,
                            next,
                            child,
                            min,
                        });
                        self.tasks.push(Task::Node {
                            node: child,
                            next: leave,
                        });
                    }
                    Some(max) => self.tasks.push(Task::Rounds {
                        child,
                        left: max.saturating_sub(min),
                        cont: next,
                        next,
                        min,
                    }),
                }
            }
        }
        Ok(())
    }

    fn step(&mut self, task: Task, loops: bool) -> Result<(), Out> {
        match task {
            Task::Node { node, next } => self.node(node, next, loops)?,
            Task::Before { node, item } => {
                if let (Some(item), Kind::Concat(items)) =
                    (item.checked_sub(1), &self.ast.nodes[node].kind)
                {
                    let next = self.done.pop().ok_or(Out)?;
                    self.tasks.push(Task::Before { node, item });
                    self.tasks.push(Task::Node {
                        node: items[item],
                        next,
                    });
                }
            }
            Task::Group => {
                let body = self.done.pop().ok_or(Out)?;
                let at = self.emit(Instruction::Pass(body))?;
                self.done.push(at);
            }
            Task::Branches(n) => {
                let first = self.done.len().checked_sub(n).ok_or(Out)?;
                // Compiled first to last, so they are in priority order.
                let targets = self.done.split_off(first);
                let at = self.emit(Instruction::Split(targets))?;
                self.done.push(at);
            }
            Task::Star {
                head,
                round,
                next,
                child,
                min,
            } => {
                let body = self.done.pop().ok_or(Out)?;
                let enter = self.emit(Instruction::Enter { round, next: body })?;
                self.program.code[head] = Instruction::Split(vec![enter, next]);
                self.tasks.push(Task::Copies {
                    child,
                    left: min,
                    cont: head,
                });
            }
            Task::Rounds {
                child,
                left,
                cont,
                next,
                min,
            } => match left.checked_sub(1) {
                None => self.tasks.push(Task::Copies {
                    child,
                    left: min,
                    cont,
                }),
                // Innermost (last) round first: (x (x)?)?
                Some(left) => {
                    let round = self.round();
                    // PCRE2 writes `{m,n}` out as copies, not as a loop:
                    // a copy that read nothing goes on to the next one, so
                    // both ways out lead there (it includes leaving).
                    let leave = self.emit(Instruction::Leave {
                        round,
                        again: cont,
                        out: cont,
                    })?;
                    self.tasks.push(Task::Rounds {
                        child,
                        left,
                        cont,
                        next,
                        min,
                    });
                    self.tasks.push(Task::Round { round });
                    self.tasks.push(Task::Node {
                        node: child,
                        next: leave,
                    });
                }
            },
            Task::Round { round } => {
                let body = self.done.pop().ok_or(Out)?;
                let enter = self.emit(Instruction::Enter { round, next: body })?;
                // The `Rounds` task below continues from this choice.
                let Some(Task::Rounds { cont, next, .. }) = self.tasks.last_mut() else {
                    return Err(Out);
                };
                let next = *next;
                let choice = self.program.code.len();
                *cont = choice;
                self.emit(Instruction::Split(vec![enter, next]))?;
            }
            Task::Copies { child, left, cont } => match left.checked_sub(1) {
                None => self.done.push(cont),
                Some(left) => {
                    // The copy's entry becomes what the next one goes to.
                    self.tasks.push(Task::Copies {
                        child,
                        left,
                        cont: usize::MAX,
                    });
                    self.tasks.push(Task::Node {
                        node: child,
                        next: cont,
                    });
                }
            },
        }
        Ok(())
    }
}

/// Compile the tree under `root` with an explicit stack. With `loops`, a
/// count over [`COPIES`] becomes a loop.
pub(crate) fn compile<'a>(
    ast: &'a Ast,
    root: usize,
    loops: bool,
    budget: &mut Budget,
) -> Result<Program<'a>, Out> {
    let mut compiler = Compiler {
        ast,
        program: Program {
            code: vec![Instruction::Accept],
            entry: 0,
            rounds: 0,
            sets: Vec::new(),
            spans: Vec::new(),
            after: Vec::new(),
            approximated: false,
        },
        tasks: vec![Task::Node {
            node: root,
            next: 0,
        }],
        done: Vec::new(),
    };
    while let Some(mut task) = compiler.tasks.pop() {
        budget.charge(1)?;
        if let Task::Copies { cont, .. } = &mut task {
            if *cont == usize::MAX {
                *cont = compiler.done.pop().ok_or(Out)?;
            }
        }
        compiler.step(task, loops)?;
    }
    compiler.program.entry = compiler.done.pop().ok_or(Out)?;
    Ok(compiler.program)
}

/// Everything reachable from one place without reading.
#[derive(Default)]
pub(crate) struct Closure {
    /// `(position, ways)`, sorted by position.
    pub(crate) reads: Vec<(usize, u64)>,
    /// The end is reachable without any test: a match is now certain.
    pub(crate) sure: bool,
    /// The end is reachable.
    pub(crate) accepts: bool,
    /// Steps a backtracking engine walks here, over every way.
    pub(crate) walked: u64,
}

/// A way being walked.
#[derive(Clone, Copy)]
struct Way {
    at: usize,
    /// The innermost round entered since the last character, in `entered`.
    entered: Option<usize>,
    tested: bool,
    ended: bool,
}

impl Program<'_> {
    /// The closure of the start of the program (`initial`: at offset 0 of the
    /// text) or of what follows position `after`.
    pub(crate) fn closure(
        &self,
        after: Option<usize>,
        initial: bool,
        ecmascript: bool,
        budget: &mut Budget,
    ) -> Result<Closure, Out> {
        let mut found = Closure::default();
        let mut reads = vec![0_u64; self.sets.len()];
        // Rounds entered along a way: (round, the one before it).
        let mut entered: Vec<(usize, Option<usize>)> = Vec::new();
        let mut open = vec![Way {
            at: after.map_or(self.entry, |p| self.after[p]),
            entered: None,
            tested: false,
            ended: false,
        }];
        budget.charge(self.sets.len())?;
        while let Some(mut way) = open.pop() {
            budget.charge(1)?;
            found.walked += 1;
            // The stack is last in, first out, so no way still waiting
            // refers past this one's rounds.
            entered.truncate(way.entered.map_or(0, |i| i + 1));
            way.at = match &self.code[way.at] {
                Instruction::Read { position } => {
                    if !way.ended {
                        reads[*position] = reads[*position].saturating_add(1);
                    }
                    continue;
                }
                Instruction::Accept => {
                    found.accepts = true;
                    found.sure |= !way.tested;
                    continue;
                }
                Instruction::Split(targets) => {
                    budget.charge(targets.len())?;
                    open.extend(targets.iter().rev().map(|&at| Way { at, ..way }));
                    continue;
                }
                Instruction::Pass(next) => *next,
                Instruction::Test(test, next) => {
                    match test {
                        Test::TextStart if !initial => continue,
                        Test::TextStart => {}
                        Test::TextEnd => (way.ended, way.tested) = (true, true),
                        Test::Other => way.tested = true,
                    }
                    *next
                }
                Instruction::Enter { round, next } => {
                    entered.push((*round, way.entered));
                    way.entered = Some(entered.len() - 1);
                    *next
                }
                Instruction::Leave { round, again, out } => {
                    let mut link = way.entered;
                    let mut empty = false;
                    while let Some(i) = link {
                        budget.charge(1)?;
                        if entered[i].0 == *round {
                            empty = true;
                            break;
                        }
                        link = entered[i].1;
                    }
                    match (empty, ecmascript) {
                        (false, _) => *again,
                        (true, false) => *out,
                        (true, true) => continue,
                    }
                }
            };
            open.push(way);
        }
        found.reads = reads
            .into_iter()
            .enumerate()
            .filter(|&(_, ways)| ways > 0)
            .collect();
        Ok(found)
    }
}
