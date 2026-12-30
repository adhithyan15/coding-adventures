//! # Lists written out by hand (SAFEX20 §7.5)
//!
//! `H, any number of (S, H)` **is** `H, repeated, separated by S`: the same
//! texts, read the same way, and the same IR. A check that only looked for
//! `separated by` could be turned off by writing the list out, so the shape is
//! looked for where it cannot be disguised by syntax: in the **lowered IR**,
//! after snippets are expanded.
//!
//! ```text
//!   H (S H)*        forward: the body of a repetition ends in what precedes it
//!   (H S)* H        mirrored: the body begins with what follows it
//!   └──┬──┘
//!      └─ either one, with more copies written out before or after it,
//!         counts them all
//! ```
//!
//! ## The canonical form
//!
//! Two pieces of IR that say the same thing in different shapes must compare
//! equal, so the IR is first rewritten:
//!
//! | IR | canonical |
//! |---|---|
//! | `Seq` inside `Seq` | one flat sequence |
//! | `Capture` | its child (captures do not change what matches) |
//! | `Literal "a"` | `Set [a]` (a longer literal is kept whole) |
//! | a choice of single characters | one `Set` |
//! | `Repeat{1,1}` | its child |
//! | a repetition of a repetition of B | one repetition of B |
//! | `optional (B, any number of B)` | `any number of B` |
//! | `Nested` | one opaque element, equal to another of the same group |
//!
//! Spans are kept for the diagnostic and ignored by `==`.
//!
//! A longer literal is **not** cut into characters. If it were, the end of one
//! literal would be taken for an item: in a list whose separator is `",ba"`,
//! an item holding `optional (word, "ba")` would look like a second list of
//! `"ba"`, and a list that splits one way would be refused.
//!
//! ## Which part is the item
//!
//! A body `S H` does not say where `S` ends and `H` starts, and grouping,
//! which would say, is gone in the IR. `H` can be any run that the body
//! shares with its neighbour, with at least one element left over for `S`,
//! and `S` must be more than copies of `H`. So:
//!
//! - Both sides are looked at, forward and mirrored.
//! - Whole copies of the body are first taken off a side. If what is left is
//!   **exactly** the run, as in `H (S H)*`, the run is the item.
//! - Otherwise something else stands beyond the run, and the run may have
//!   taken the end of `S` with it (`S H (S H)*` is the plain case). Then
//!   **every** shorter run is judged too.
//!
//! All of them must split one way. So a list is refused if **any** of these
//! readings splits two ways, though the reading meant may not: `H (S H)* S`
//! is also `(H S)+`. In `"a=", x, any number of ("&a=", x)` the longest run
//! makes the item `a=x` and the separator `&`.
//!
//! The reading the diagnostic names as *the* list is the one whose separator
//! looks most like one: punctuation before other fixed text, fixed text
//! before anything else.
//!
//! What is not recognized is listed in SAFEX20 §7.5.

use crate::lower::ListNodes;
use crate::sets;
use crate::split::{Budget, Done, Exhausted};
use safex_vm::ir::{
    CaseMode, Extent, Node, NodeId, NodeKind, Pattern, Policies, PositionKind, Span, IR_VERSION,
};
use std::collections::HashMap;

/// One element of a canonical sequence.
#[derive(Clone, Debug)]
struct El {
    kind: Kind,
    span: Span,
}

#[derive(Clone, Debug, PartialEq)]
enum Kind {
    Set(Vec<(u32, u32)>),
    /// A literal of two characters or more, kept whole.
    Text(String),
    Choice(Vec<Vec<El>>),
    Repeat {
        min: u32,
        max: Option<u32>,
        body: Vec<El>,
    },
    Position(PositionKind),
    Context {
        behind: bool,
        negated: bool,
        body: Vec<El>,
    },
    /// A `separated by` list, kept whole: its insides are never matched
    /// against what stands beside it. It is judged as written.
    List {
        item: Vec<El>,
        separator: Vec<El>,
        bounds: (u32, Option<u32>),
    },
    Scan {
        stops: Vec<String>,
        include: bool,
    },
    /// A balanced group. The list search cannot read one, so this element
    /// only has to keep its place: a list that does not use it in its item or
    /// separator is judged as usual, and one that does cannot be built, which
    /// refuses the pattern.
    Nested {
        open: String,
        close: String,
        depth: u32,
        content: Vec<(u32, u32)>,
    },
}

/// Equality is of what is matched: neither the span nor how it was written.
impl PartialEq for El {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind
    }
}

/// A hand-written list, ready to be judged.
pub(crate) struct Found {
    pub item: Pattern,
    pub separator: Pattern,
    pub bounds: (u32, Option<u32>),
    /// The repetition, the item and the separator.
    pub span: Span,
    pub item_span: Span,
    pub separator_span: Span,
    /// Set if this is **another** reading of a repetition than the one named
    /// as the list: the item and separator of that one.
    pub named: Option<(Span, Span)>,
    /// The list is one item, then perhaps a run that only fills and one more
    /// item: see [`filling`].
    fills: bool,
}

impl Found {
    /// Is this the shape the filling-run exemption is for, `X, optional
    /// (S, X)`? At most **two** items. With no bound there may be three, and
    /// then a run that can be an item moves them about: `digit, any number of
    /// (between 0 and 3 of (digit or ","), digit)` reads `0000` two ways.
    ///
    /// A terminator that could itself hold the second item, as in `X,
    /// optional (S, X), S`, needs no rule here: the same steps are then also
    /// read as runs parted by `X`, and that reading is judged and refused.
    fn fills_between_two(&self) -> bool {
        self.fills && self.bounds.1.is_some_and(|max| max <= 2)
    }
}

/// Deeper than any IR the VM accepts.
const DEPTH: usize = 1024;

/// What one canonical element is charged in memory.
const ELEMENT: usize = 96;

struct Reader<'a> {
    pattern: &'a Pattern,
    /// The `separated by` lists, by the sequence each lowers to.
    declared: HashMap<usize, ListNodes>,
    budget: &'a mut Budget,
}

impl Reader<'_> {
    fn push(&mut self, out: &mut Vec<El>, kind: Kind, span: Span) -> Done<()> {
        self.budget.step(1)?;
        self.budget.keep(ELEMENT)?;
        out.push(El { kind, span });
        Ok(())
    }

    fn sequence(&mut self, id: NodeId, depth: usize) -> Done<Vec<El>> {
        let mut out = Vec::new();
        self.node(id, &mut out, depth)?;
        Ok(out)
    }

    /// Append node `id` to `out`, in canonical form.
    fn node(&mut self, id: NodeId, out: &mut Vec<El>, depth: usize) -> Done<()> {
        let pattern = self.pattern;
        let node = pattern.nodes.get(id.0).ok_or(Exhausted)?;
        let depth = depth.checked_sub(1).ok_or(Exhausted)?;
        let span = node.span;
        self.budget.step(1)?;
        match &node.kind {
            NodeKind::Literal { text, case } => {
                // SafeX lowers `ignoring case` to sets.
                if *case != CaseMode::Exact {
                    return Err(Exhausted);
                }
                let mut chars = text.chars();
                match (chars.next(), chars.next()) {
                    (None, _) => {}
                    // One character is the set of that character.
                    (Some(c), None) => {
                        self.push(out, Kind::Set(vec![(c.into(), c.into())]), span)?;
                    }
                    _ => {
                        self.budget.keep(text.len())?;
                        self.push(out, Kind::Text(text.clone()), span)?;
                    }
                }
            }
            NodeKind::Set { ranges } => {
                self.budget.keep(8 * ranges.len())?;
                self.push(out, Kind::Set(ranges.clone()), span)?;
            }
            NodeKind::Seq(_) if self.declared.contains_key(&id.0) => {
                let list = self.declared[&id.0];
                let kind = Kind::List {
                    item: self.sequence(list.item, depth)?,
                    separator: self.sequence(list.separator, depth)?,
                    bounds: list.bounds,
                };
                self.push(out, kind, span)?;
            }
            NodeKind::Seq(children) => {
                for &child in children {
                    self.node(child, out, depth)?;
                }
            }
            NodeKind::Capture { child, .. } => self.node(*child, out, depth)?,
            NodeKind::Choice(children) => {
                let mut branches = Vec::with_capacity(children.len());
                for &child in children {
                    branches.push(self.sequence(child, depth)?);
                }
                self.choice(out, branches, span)?;
            }
            NodeKind::Repeat {
                child, min, max, ..
            } => {
                let body = self.sequence(*child, depth)?;
                self.repeat(out, body, (*min, *max), span)?;
            }
            NodeKind::Position(kind) => self.push(out, Kind::Position(*kind), span)?,
            NodeKind::Context {
                behind,
                negated,
                child,
            } => {
                let body = self.sequence(*child, depth)?;
                let kind = Kind::Context {
                    behind: *behind,
                    negated: *negated,
                    body,
                };
                self.push(out, kind, span)?;
            }
            NodeKind::ScanUpTo { stops, include } => {
                self.budget.keep(stops.iter().map(String::len).sum())?;
                let kind = Kind::Scan {
                    stops: stops.clone(),
                    include: *include,
                };
                self.push(out, kind, span)?;
            }
            NodeKind::Nested {
                open,
                close,
                depth,
                content,
            } => {
                let content = match &pattern.nodes.get(content.0).ok_or(Exhausted)?.kind {
                    NodeKind::Set { ranges } => ranges.clone(),
                    NodeKind::Literal { text, .. } => {
                        text.chars().map(|c| (u32::from(c), u32::from(c))).collect()
                    }
                    _ => return Err(Exhausted),
                };
                self.budget
                    .keep(open.len() + close.len() + 8 * content.len())?;
                let kind = Kind::Nested {
                    open: open.clone(),
                    close: close.clone(),
                    depth: *depth,
                    content,
                };
                self.push(out, kind, span)?;
            }
            // This front end lowers to neither of these. Failing the list
            // check is an error (`SFX-LIM-007`), so a list holding one is
            // refused rather than passed unjudged.
            NodeKind::SameText { .. } | NodeKind::NotInM1(_) => return Err(Exhausted),
        }
        Ok(())
    }

    fn choice(&mut self, out: &mut Vec<El>, mut branches: Vec<Vec<El>>, span: Span) -> Done<()> {
        if branches.len() == 1 {
            out.append(&mut branches[0]);
            return Ok(());
        }
        // `either "a" or "b"` is the set `"a" or "b"`.
        let mut union = Vec::new();
        for branch in &branches {
            match branch.as_slice() {
                [El {
                    kind: Kind::Set(ranges),
                    ..
                }] => {
                    self.budget.step(ranges.len())?;
                    union.extend_from_slice(ranges);
                }
                _ => return self.push(out, Kind::Choice(branches), span),
            }
        }
        self.push(out, Kind::Set(sets::normalize(union)), span)
    }

    fn repeat(
        &mut self,
        out: &mut Vec<El>,
        mut body: Vec<El>,
        (mut min, mut max): (u32, Option<u32>),
        span: Span,
    ) -> Done<()> {
        // A repetition of a repetition. With an inner minimum of at most one,
        // the counts it can reach have no gap.
        while let [El {
            kind: Kind::Repeat { min: inner, .. },
            ..
        }] = body.as_slice()
        {
            if *inner > 1 {
                break;
            }
            let Some(El {
                kind:
                    Kind::Repeat {
                        min: c,
                        max: d,
                        body: deeper,
                    },
                ..
            }) = body.pop()
            else {
                return Err(Exhausted);
            };
            min = min.saturating_mul(c);
            max = max.zip(d).map(|(a, b)| a.saturating_mul(b));
            body = deeper;
        }
        // `optional (B, at most k of B)` is `at most k + 1 of B`, and the
        // same with the copy written after.
        if (min, max) == (0, Some(1)) {
            if let Some((more, at_start)) = self.one_more(&body)? {
                let mut taken = body.remove(if at_start { 0 } else { body.len() - 1 });
                let Kind::Repeat {
                    body: ref mut deeper,
                    ..
                } = taken.kind
                else {
                    return Err(Exhausted);
                };
                body = std::mem::take(deeper);
                max = more.map(|k| k.saturating_add(1));
            }
        }
        if max == Some(0) || body.is_empty() {
            return Ok(());
        }
        if (min, max) == (1, Some(1)) {
            out.append(&mut body);
            return Ok(());
        }
        self.push(out, Kind::Repeat { min, max, body }, span)
    }

    /// Is `body` a repetition of B from zero, beside exactly one copy of B?
    /// If so, its maximum, and whether the repetition comes first.
    fn one_more(&mut self, body: &[El]) -> Done<Option<(Option<u32>, bool)>> {
        for (at_start, repeat, copy) in [
            (false, body.last(), body.get(..body.len().saturating_sub(1))),
            (true, body.first(), body.get(1..)),
        ] {
            let (
                Some(El {
                    kind:
                        Kind::Repeat {
                            min: 0,
                            max,
                            body: deeper,
                        },
                    ..
                }),
                Some(copy),
            ) = (repeat, copy)
            else {
                continue;
            };
            self.budget.step(size(copy))?;
            if copy == deeper.as_slice() {
                return Ok(Some((*max, at_start)));
            }
        }
        Ok(None)
    }

    /// Every list in `seq` and inside it.
    fn lists(&mut self, seq: &[El], found: &mut Vec<Found>) -> Done<()> {
        let mut stack = vec![seq];
        while let Some(seq) = stack.pop() {
            self.budget.step(seq.len())?;
            // **Every** repetition is judged from its own side, also one an
            // earlier repetition counted as more of the same. What stands
            // beside a later one is not what stands beside the first:
            //
            //   R(X S), R(X S), X, S      only the second one touches `X, S`,
            //                             so only its view shows the cut
            //                             that splits
            //
            // Skipping it hid lists that split two ways. The cost is one
            // more look per repetition, all paid from the budget.
            for (i, el) in seq.iter().enumerate() {
                match &el.kind {
                    Kind::Choice(branches) => stack.extend(branches.iter().map(Vec::as_slice)),
                    Kind::Context { body, .. } => stack.push(body),
                    Kind::List {
                        item, separator, ..
                    } => stack.extend([item.as_slice(), separator]),
                    Kind::Repeat { body, .. } => {
                        stack.push(body);
                        let extended = self.extended(seq, i, found)?;
                        if !extended && body.len() > 1 {
                            self.around(seq, i, found)?;
                        }
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }

    /// Is the repetition at `seq[i]` more of a `separated by` list beside
    /// it? `(X, repeated, separated by S), any number of (S, X)`.
    fn extended(&mut self, seq: &[El], i: usize, found: &mut Vec<Found>) -> Done<bool> {
        let Kind::Repeat { min, max, body } = &seq[i].kind else {
            return Ok(false);
        };
        let mut extended = false;
        for (beside, after) in [(i.checked_sub(1), true), (Some(i + 1), false)] {
            let Some(El {
                kind:
                    Kind::List {
                        item,
                        separator,
                        bounds,
                    },
                ..
            }) = beside.and_then(|at| seq.get(at))
            else {
                continue;
            };
            self.budget.step(size(body))?;
            let (first, second) = if after {
                (separator, item)
            } else {
                (item, separator)
            };
            if body.len() != first.len() + second.len()
                || !body.starts_with(first)
                || !body.ends_with(second)
            {
                continue;
            }
            let bounds = (
                bounds.0.saturating_add(*min),
                bounds.1.zip(*max).map(|(a, b)| a.saturating_add(b)),
            );
            let list = self.found(item, separator, bounds, seq[i].span)?;
            found.push(list);
            extended = true;
        }
        Ok(extended)
    }

    fn found(
        &mut self,
        item: &[El],
        separator: &[El],
        bounds: (u32, Option<u32>),
        span: Span,
    ) -> Done<Found> {
        Ok(Found {
            bounds,
            span,
            item_span: hull(item),
            separator_span: hull(separator),
            item: self.build(item)?,
            separator: self.build(separator)?,
            named: None,
            fills: false,
        })
    }

    /// Is the repetition at `seq[i]` the tail of a list? Every reading of
    /// it as one is added to `found`, the one to name first.
    fn around(&mut self, seq: &[El], i: usize, found: &mut Vec<Found>) -> Done<()> {
        let Kind::Repeat { body, .. } = &seq[i].kind else {
            return Ok(());
        };
        let (n, cost) = (body.len(), size(body));
        // At least one element of the body is left for the separator.
        let most = n - 1;
        // Where the whole copies of the body beside the repetition end.
        let mut before = i;
        while before >= n && seq[before - n..before] == body[..] {
            self.budget.step(cost)?;
            before -= n;
        }
        let mut after = i + 1;
        while seq.get(after..after + n) == Some(&body[..]) {
            self.budget.step(cost)?;
            after += n;
        }
        self.budget.step(4 * cost)?;
        let forward = |upto: usize| {
            body.iter()
                .rev()
                .zip(seq[..upto].iter().rev())
                .take(most)
                .take_while(|(a, b)| a == b)
                .count()
        };
        let mirrored = |from: usize| {
            body.iter()
                .zip(&seq[from..])
                .take(most)
                .take_while(|(a, b)| a == b)
                .count()
        };
        // The runs to judge on one side: `left` elements stand there once
        // the copies are off, and the longest run is judged first.
        let runs = |peeled: usize, left: usize, whole: usize| {
            if peeled > 0 && peeled == left {
                (peeled..=peeled).rev()
            } else {
                (1..=peeled.max(whole)).rev()
            }
        };
        // Whole copies of the body written beside the repetition, with
        // nothing further that goes on in step: `X, S, any number of (X, S)`.
        // The list may then as well be `(X S)+`, terminated, whose item is at
        // the **other** end of the body from the one the runs of this side
        // try. Every cut is judged that way round too.
        let ended_before = before < i && forward(before) == 0 && mirrored(i + 1) == 0;
        let ended_after = after > i + 1 && mirrored(after) == 0 && forward(i) == 0;
        let forwards = if ended_after {
            (1..=most).rev()
        } else {
            runs(forward(before), before, forward(i))
        };
        let mirrors = if ended_before {
            (1..=most).rev()
        } else {
            runs(mirrored(after), seq.len() - after, mirrored(i + 1))
        };

        // (how much the separator looks like one, mirrored, run)
        let mut readings = Vec::new();
        for (flip, k) in forwards
            .map(|k| (false, k))
            .chain(mirrors.map(|k| (true, k)))
        {
            self.budget.step(2 * cost)?;
            let (item, separator) = split_body(body, k, flip);
            if self.may_be_list(item, separator)? {
                let likeness =
                    i16::from(separator_like(separator)) - i16::from(separator_like(item));
                readings.push((likeness, flip, k));
            }
        }
        // Stable: among equals, forward before mirrored, long before short.
        readings.sort_by_key(|r| -r.0);
        let mut lists = Vec::with_capacity(readings.len());
        for (_, flip, k) in readings {
            self.list(seq, i, k, flip, &mut lists)?;
        }
        // After them, so that a list the body itself shows is named first.
        self.region(seq, i, &mut lists)?;
        let mut named = None;
        for mut list in lists {
            if list.fills_between_two() {
                continue;
            }
            match named {
                None => named = Some((list.item_span, list.separator_span)),
                Some(spans) => list.named = Some(spans),
            }
            found.push(list);
        }
        Ok(())
    }

    /// Can `item` and `separator` be read as the parts of a list? An item
    /// reads something, and a "separator" that is only more of the item is no
    /// separator: `digit, optional (digit, digit)` is one digit or three.
    fn may_be_list(&mut self, item: &[El], separator: &[El]) -> Done<bool> {
        self.budget.step(size(item) + size(separator))?;
        Ok(reads(item) && !copies(separator, item))
    }

    /// The repetition at `seq[i]` with everything beside it that goes on in
    /// step with its body, read as a list **whatever element the body was
    /// written to start at**.
    ///
    /// ```text
    ///   "a", any number of ("b", ",", "a"), "b"
    ///   └──────── one region: a b , a b ────────┘     is  X (S X)*, X = a b
    /// ```
    ///
    /// The body of a repetition can be written starting at any of its
    /// elements, and the region does not move when it is. Call the body,
    /// started where the region starts, `C`, of `n` elements. The region is
    /// whole copies of `C` and then its first `r`. When `r` is not 0 the
    /// region says for itself where the item ends: it is `X (S X)*`, `X` the
    /// first `r` elements of `C` and `S` the rest.
    ///
    /// When `r` is 0 (a terminator, or a separator before the first item) it
    /// does not, and this adds nothing: the runs of [`Reader::around`] judge
    /// the cuts that fall where the steps were written.
    fn region(&mut self, seq: &[El], i: usize, found: &mut Vec<Found>) -> Done<()> {
        let Kind::Repeat { min, max, body } = &seq[i].kind else {
            return Ok(());
        };
        let (n, cost) = (body.len(), size(body));
        let (mut min, mut max) = (*min, *max);
        let mut count = |times: (u32, Option<u32>)| {
            min = min.saturating_add(times.0);
            max = max.zip(times.1).map(|(a, b)| a.saturating_add(b));
        };
        // Another repetition of the same body, between two whole copies.
        let again = |el: &El| match &el.kind {
            Kind::Repeat {
                min,
                max,
                body: other,
            } if other == body => Some((*min, *max)),
            _ => None,
        };
        // How many elements go on in step before the repetition, and after.
        let (mut before, mut after) = (0usize, 0usize);
        for el in seq[..i].iter().rev() {
            self.budget.step(cost)?;
            let at = before % n;
            if let Some(times) = again(el).filter(|_| at == 0) {
                count(times);
            } else if *el == body[n - 1 - at] {
                before += 1;
            } else {
                break;
            }
        }
        for el in &seq[i + 1..] {
            self.budget.step(cost)?;
            let at = after % n;
            if let Some(times) = again(el).filter(|_| at == 0) {
                count(times);
            } else if *el == body[at] {
                after += 1;
            } else {
                break;
            }
        }
        let written = before + after;
        let rest = written % n;
        if rest == 0 {
            return Ok(());
        }
        // The partial copy is one more item.
        let copies = u32::try_from(written / n + 1).unwrap_or(u32::MAX);
        count((copies, Some(copies)));
        self.budget.step(cost)?;
        self.budget.keep(cost * ELEMENT)?;
        let mut turned = body.clone();
        turned.rotate_left((n - before % n) % n);
        let (item, separator) = turned.split_at(rest);
        if self.may_be_list(item, separator)? {
            let mut list = self.found(item, separator, (min, max), seq[i].span)?;
            list.fills = filling(separator, item, self.budget)?;
            found.push(list);
        }
        Ok(())
    }

    /// Count the copies around `seq[i]`, whose item is the `h` elements at
    /// the end of its body, or (`mirrored`) at the start.
    fn list(
        &mut self,
        seq: &[El],
        i: usize,
        h: usize,
        mirrored: bool,
        found: &mut Vec<Found>,
    ) -> Done<()> {
        let Kind::Repeat { min, max, body } = &seq[i].kind else {
            return Ok(());
        };
        let (n, cost) = (body.len(), size(body));
        let (item, separator) = split_body(body, h, mirrored);
        // The item beside the repetition, and the repetition itself.
        let (mut min, mut max) = (min.saturating_add(1), max.map(|m| m.saturating_add(1)));
        // More of the same: a copy written out counts one, another
        // repetition of the same body its own bounds.
        let mut count = |times: (u32, Option<u32>)| {
            min = min.saturating_add(times.0);
            max = max.zip(times.1).map(|(a, b)| a.saturating_add(b));
        };
        let again = |at: usize| match seq.get(at).map(|el| &el.kind) {
            Some(Kind::Repeat {
                min,
                max,
                body: other,
            }) if other == body => Some((*min, *max)),
            _ => None,
        };
        // Before the repetition.
        let mut from = i;
        while from > 0 {
            self.budget.step(cost)?;
            // Mirrored, an earlier repetition is one more of `H S`.
            if let Some(times) = again(from - 1).filter(|_| mirrored) {
                from -= 1;
                count(times);
            } else {
                let Some(start) = from.checked_sub(n) else {
                    break;
                };
                // Forward, an item must still stand before the copy.
                if seq[start..from] != body[..] || !(mirrored || seq[..start].ends_with(item)) {
                    break;
                }
                from = start;
                count((1, Some(1)));
            }
        }
        // After it.
        let mut to = i + 1;
        while to < seq.len() {
            self.budget.step(cost)?;
            // Forward, a later repetition is one more of `S H`.
            if let Some(times) = again(to).filter(|_| !mirrored) {
                count(times);
                to += 1;
            } else {
                // Mirrored, an item must still follow the copy.
                if seq.get(to..to + n) != Some(&body[..])
                    || (mirrored && !seq[to + n..].starts_with(item))
                {
                    break;
                }
                to += n;
                count((1, Some(1)));
            }
        }
        let mut list = self.found(item, separator, (min, max), seq[i].span)?;
        // Its bounds say whether it can hold more than two items.
        list.fills = filling(separator, item, self.budget)?;
        found.push(list);
        Ok(())
    }

    /// A canonical sequence as IR.
    fn build(&mut self, seq: &[El]) -> Done<Pattern> {
        let mut nodes = Vec::new();
        let root = self.emit(&mut nodes, seq)?;
        Ok(Pattern {
            ir_version: IR_VERSION,
            extent: Extent::WholeText,
            policies: Policies::default(),
            nodes,
            root,
        })
    }

    fn add(&mut self, nodes: &mut Vec<Node>, kind: NodeKind, span: Span) -> Done<NodeId> {
        self.budget.step(1)?;
        self.budget.keep(ELEMENT)?;
        nodes.push(Node { span, kind });
        Ok(NodeId(nodes.len() - 1))
    }

    fn emit(&mut self, nodes: &mut Vec<Node>, seq: &[El]) -> Done<NodeId> {
        let mut children = Vec::with_capacity(seq.len());
        for el in seq {
            let kind = match &el.kind {
                Kind::Set(ranges) => {
                    self.budget.keep(8 * ranges.len())?;
                    NodeKind::Set {
                        ranges: ranges.clone(),
                    }
                }
                Kind::Text(text) => {
                    self.budget.keep(text.len())?;
                    NodeKind::Literal {
                        text: text.clone(),
                        case: CaseMode::Exact,
                    }
                }
                Kind::Choice(branches) => {
                    let mut made = Vec::with_capacity(branches.len());
                    for branch in branches {
                        made.push(self.emit(nodes, branch)?);
                    }
                    NodeKind::Choice(made)
                }
                Kind::Repeat { min, max, body } => NodeKind::Repeat {
                    child: self.emit(nodes, body)?,
                    min: *min,
                    max: *max,
                    lazy: false,
                },
                Kind::Position(kind) => NodeKind::Position(*kind),
                Kind::Context {
                    behind,
                    negated,
                    body,
                } => NodeKind::Context {
                    behind: *behind,
                    negated: *negated,
                    child: self.emit(nodes, body)?,
                },
                // Rounds after the first, as the list was lowered.
                Kind::List {
                    item,
                    separator,
                    bounds,
                } => {
                    let head = self.emit(nodes, item)?;
                    let next = self.emit(nodes, separator)?;
                    let again = self.emit(nodes, item)?;
                    let round = self.add(nodes, NodeKind::Seq(vec![next, again]), el.span)?;
                    let rest = NodeKind::Repeat {
                        child: round,
                        min: bounds.0.saturating_sub(1),
                        max: bounds.1.map(|m| m.saturating_sub(1)),
                        lazy: false,
                    };
                    let rest = self.add(nodes, rest, el.span)?;
                    NodeKind::Seq(vec![head, rest])
                }
                Kind::Scan { stops, include } => {
                    self.budget.keep(stops.iter().map(String::len).sum())?;
                    NodeKind::ScanUpTo {
                        stops: stops.clone(),
                        include: *include,
                    }
                }
                // Fail closed: an item or separator that holds a balanced
                // group is not judged, so the pattern is refused.
                Kind::Nested { .. } => return Err(Exhausted),
            };
            children.push(self.add(nodes, kind, el.span)?);
        }
        let span = hull(seq);
        self.add(nodes, NodeKind::Seq(children), span)
    }
}

/// The elements in `seq`, however deep.
fn size(seq: &[El]) -> usize {
    seq.iter()
        .map(|el| {
            1 + match &el.kind {
                Kind::Set(ranges) => ranges.len(),
                Kind::Text(text) => text.len(),
                Kind::Choice(branches) => branches.iter().map(|b| size(b)).sum(),
                Kind::Repeat { body, .. } | Kind::Context { body, .. } => size(body),
                Kind::List {
                    item, separator, ..
                } => size(item) + size(separator),
                Kind::Scan { stops, .. } => stops.iter().map(String::len).sum(),
                Kind::Position(_) => 0,
                Kind::Nested { content, .. } => content.len(),
            }
        })
        .sum()
}

/// The item and the separator of `body`, the item being the `h` elements at
/// its end, or (`mirrored`) at its start.
fn split_body(body: &[El], h: usize, mirrored: bool) -> (&[El], &[El]) {
    if mirrored {
        body.split_at(h)
    } else {
        let (s, x) = body.split_at(body.len() - h);
        (x, s)
    }
}

/// How much `seq` looks like a separator. It only chooses which reading a
/// diagnostic names.
///
/// | 3 | punctuation and spaces only |
/// | 2 | bounded text from small sets, some of it punctuation or space |
/// | 1 | other bounded text from small sets |
/// | 0 | anything else |
fn separator_like(seq: &[El]) -> u8 {
    /// A set of more characters than this is not punctuation.
    const FEW: u32 = 64;
    let mark = |c: char| !c.is_alphanumeric();
    let text_like = |all: bool, any: bool| 1 + u8::from(any) + u8::from(all);
    let each: Vec<u8> = seq
        .iter()
        .map(|el| match &el.kind {
            Kind::Set(ranges) => {
                if ranges.iter().map(|&(a, b)| b - a + 1).sum::<u32>() > FEW {
                    0
                } else {
                    let marks =
                        |&(a, b): &(u32, u32)| (a..=b).all(|c| char::from_u32(c).is_some_and(mark));
                    let all = ranges.iter().all(marks);
                    text_like(all, all)
                }
            }
            Kind::Text(text) => text_like(text.chars().all(mark), text.chars().any(mark)),
            Kind::Choice(branches) => branches
                .iter()
                .map(|b| separator_like(b))
                .min()
                .unwrap_or(0),
            Kind::Repeat { max, body, .. } => {
                let inner = separator_like(body);
                if max.is_none() && inner < 3 {
                    0
                } else {
                    inner
                }
            }
            Kind::Position(_) | Kind::Context { .. } => 3,
            Kind::List { .. } | Kind::Scan { .. } | Kind::Nested { .. } => 0,
        })
        .collect();
    match (each.iter().min(), each.iter().max()) {
        (Some(3), _) | (None, _) => 3,
        (Some(0), _) => 0,
        (_, Some(&most)) => most.min(2),
        _ => 0,
    }
}

/// Is `seq` nothing but copies of `of`?
fn copies(seq: &[El], of: &[El]) -> bool {
    !of.is_empty() && seq.len().is_multiple_of(of.len()) && seq.chunks(of.len()).all(|c| c == of)
}

/// Is `seq` a run that only fills out `of`: it may be nothing, and it may be
/// more of the same characters? Then, between **two** items, it parts
/// nothing.
///
/// ```text
///   alnum, optional (between 0 and 61 of (alnum or "-"), alnum)   a DNS label
///                    └────────── fills ────────┘
/// ```
///
/// Read as `H (S H)*` this is a list of letters parted by runs of letters,
/// which would "split two ways" at every letter. Nobody can cut a text at
/// something that may be empty and may be the item itself, so no consumer
/// reads it so.
///
/// The exemption is only for a list of at most two items
/// ([`Found::fills_between_two`]). Its items are of a fixed length (sets and
/// literals), one at each end of the text, so one text has one reading. With
/// a third item that is no longer so: the middle item can stand in more than
/// one place, and the list is judged like any other.
///
/// All of these are needed: a run (a maximum of at least two, so that an
/// optional mark is still a separator), a minimum of zero, and one set that
/// holds every character `of` may be.
fn filling(seq: &[El], of: &[El], budget: &mut Budget) -> Done<bool> {
    let [El {
        kind: Kind::Repeat {
            min: 0, max, body, ..
        },
        ..
    }] = seq
    else {
        return Ok(false);
    };
    let [El {
        kind: Kind::Set(run),
        ..
    }] = body.as_slice()
    else {
        return Ok(false);
    };
    // Every range or character of `of` is looked for among the run's ranges.
    // `run` is sorted and merged (`sets::normalize`), so each is found by
    // halving, in at most `log2(run) + 1` looks: that, and not the whole run,
    // is what is charged. Charging the product of the two counts refused a
    // few copies of a DNS-like label of `letter`, which has hundreds of
    // ranges, for work that was never done.
    let parts: usize = of
        .iter()
        .map(|el| match &el.kind {
            Kind::Set(ranges) => ranges.len(),
            Kind::Text(text) => text.len(),
            _ => 1,
        })
        .sum();
    let looks = run.len().max(1).ilog2() as usize + 1;
    budget.step(parts.saturating_mul(looks))?;
    // `run` is sorted and merged, so a range is held whole by one of its
    // ranges or not at all, and that one is the last to start at or before it.
    let holds = |&(low, high): &(u32, u32)| {
        let upto = run.partition_point(|&(a, _)| a <= low);
        upto > 0 && high <= run[upto - 1].1
    };
    let held = |c: u32| holds(&(c, c));
    Ok(*max != Some(1)
        && !of.is_empty()
        && of.iter().all(|el| match &el.kind {
            Kind::Set(ranges) => ranges.iter().all(holds),
            Kind::Text(text) => text.chars().all(|c| held(c.into())),
            _ => false,
        }))
}

/// Can some part of `seq` take a character?
fn reads(seq: &[El]) -> bool {
    seq.iter().any(|el| match &el.kind {
        Kind::Set(_) | Kind::Text(_) | Kind::Scan { .. } | Kind::Nested { .. } => true,
        Kind::Choice(branches) => branches.iter().any(|b| reads(b)),
        Kind::Repeat { body, .. } => reads(body),
        Kind::List {
            item, separator, ..
        } => reads(item) || reads(separator),
        Kind::Position(_) | Kind::Context { .. } => false,
    })
}

/// From the start of the first to the end of the last.
fn hull(seq: &[El]) -> Span {
    Span {
        start: seq.iter().map(|el| el.span.start).min().unwrap_or(0),
        end: seq.iter().map(|el| el.span.end).max().unwrap_or(0),
    }
}

/// The lists of `pattern` that were not written with `separated by`, or that
/// extend one. `declared` holds the ones that were.
pub(crate) fn hand_written(
    pattern: &Pattern,
    declared: &[ListNodes],
    budget: &mut Budget,
) -> Done<Vec<Found>> {
    let mut reader = Reader {
        pattern,
        declared: declared.iter().map(|list| (list.whole, *list)).collect(),
        budget,
    };
    let root = reader.sequence(pattern.root, DEPTH)?;
    let mut found = Vec::new();
    reader.lists(&root, &mut found)?;
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each of `of`'s ranges is searched for among the run's by halving, so
    /// the charge is one look per level for each, and it is enough for the
    /// deepest search: the run has 200 ranges, so at most 8 looks.
    #[test]
    fn filling_charges_each_range_one_search_of_the_run() {
        let span = Span { start: 0, end: 0 };
        let ranges = |n: u32| -> Vec<(u32, u32)> { (0..n).map(|i| (3 * i, 3 * i)).collect() };
        let element = |kind| El { kind, span };
        let run = |n| {
            [element(Kind::Repeat {
                min: 0,
                max: None,
                body: vec![element(Kind::Set(ranges(n)))],
            })]
        };
        let of = [element(Kind::Set(ranges(100)))];
        let mut budget = Budget {
            steps: 100 * 8,
            bytes: 0,
        };
        assert!(filling(&run(200), &of, &mut budget).expect("just enough"));
        assert_eq!(budget.steps, 0);
        budget.steps = 100 * 8 - 1;
        assert!(filling(&run(200), &of, &mut budget).is_err());
    }

    /// The halving search says what a look at every range would say, at both
    /// ends of each range, between ranges and outside them all.
    #[test]
    fn filling_finds_what_a_search_of_every_range_finds() {
        let span = Span { start: 0, end: 0 };
        let element = |kind| El { kind, span };
        let held: [(u32, u32); 3] = [(2, 4), (7, 7), (10, 12)];
        for n in 0..=held.len() {
            let run = [element(Kind::Repeat {
                min: 0,
                max: None,
                body: vec![element(Kind::Set(held[..n].to_vec()))],
            })];
            for low in 0..15 {
                for high in low..15 {
                    let of = [element(Kind::Set(vec![(low, high)]))];
                    let mut budget = Budget {
                        steps: 100,
                        bytes: 0,
                    };
                    assert_eq!(
                        filling(&run, &of, &mut budget).expect("enough"),
                        held[..n].iter().any(|&(a, b)| a <= low && high <= b),
                        "{n} ranges, {low}..={high}"
                    );
                }
            }
        }
    }
}
