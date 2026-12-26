//! # The graph the search walks: keyword lists merged into a trie
//!
//! Comparing every pair of branches of a `one of` list costs the square of
//! its length, although almost no two keywords have anything in common. So the
//! search does not walk the program itself but a copy in which the **literal**
//! branches of each choice share their prefixes:
//!
//! ```text
//! either "car", "cat", "dog"          c - a - r        (end)
//!                                    /     \
//!                                 start      t         (end)
//!                                    \
//!                                     d - o - g        (end)
//! ```
//!
//! Two readers that consume the same characters are now at the **same**
//! instruction, so the pair of readers explores the trie once, not every pair
//! of keywords.
//!
//! ## Why this changes no answer
//!
//! A literal branch matches exactly one text and saves nothing. So each path
//! through the trie to an end stands for exactly one branch, and the set of
//! readings (text and captures) is the same as before. Two branches of one
//! choice can only be reported as overlapping if they match the same text,
//! which for literals means they are **equal**. Equal keywords are therefore
//! *not* merged: the first joins the trie, the second stays a branch of its
//! own beside it, and the ordinary overlap search finds the pair. Third and
//! later copies are dropped: they could only report the same overlap again,
//! and pairing 500 copies of one word would run out of budget instead of
//! saying `SFX-AMBIG-002`.
//!
//! Branches that are not literals (a set, a capture, a nested choice) stay
//! beside the trie too.
//!
//! The witness is still confirmed against the **original** program, so a
//! mistake here can lose an ambiguity (the property tests look for that) but
//! can never invent one.

use super::search::{Budget, Exhausted, Overlap, Rules, GROWTH};
use crate::lower::{Layout, Site};
use crate::program::{Inst, Program};
use std::collections::BTreeMap;
use std::mem::size_of;

/// A choice as the search sees it.
pub(super) struct GraphSite {
    /// Reaching this instruction is reaching the choice.
    pub start: usize,
    /// Where every branch leads.
    pub end: usize,
    /// The first instruction of each branch.
    pub entries: Vec<usize>,
    /// The index of the choice in [`Layout::sites`].
    origin: usize,
    /// For each entry, the branch of the original choice; `None` for the trie.
    branches: Vec<Option<usize>>,
}

/// The instructions and choices the search walks.
pub(super) struct Graph {
    pub insts: Vec<Inst>,
    pub sites: Vec<GraphSite>,
}

#[derive(Default)]
struct TrieNode {
    next: BTreeMap<char, usize>,
    end: bool,
    /// A second copy of this keyword is already beside the trie.
    repeated: bool,
}

/// The instructions of branch `index` of a lowered choice: every branch but
/// the last is followed by a `Jmp`, and every branch but the first and the
/// last is preceded by a `Split`.
fn body(site: &Site, index: usize) -> std::ops::Range<usize> {
    let count = site.entries.len();
    let stop = if index + 1 == count {
        site.end
    } else if index + 2 == count {
        site.entries[index + 1] - 1
    } else {
        site.entries[index + 1] - 2
    };
    site.entries[index]..stop
}

fn is_literal(program: &Program, range: std::ops::Range<usize>) -> bool {
    program.insts[range]
        .iter()
        .all(|i| matches!(i, Inst::Char(_)))
}

fn push_inst(insts: &mut Vec<Inst>, inst: Inst, budget: &mut Budget) -> Result<(), Exhausted> {
    budget.charge(1)?;
    budget.keep(GROWTH * size_of::<Inst>())?;
    insts.try_reserve(1).map_err(|_| Exhausted)?;
    insts.push(inst);
    Ok(())
}

/// `Split` to each target in turn, the last by `Jmp`, written over the
/// `targets.len()` instructions reserved at `chain`.
fn write_chain(insts: &mut [Inst], chain: usize, targets: &[usize]) {
    for (k, &target) in targets.iter().enumerate() {
        insts[chain + k] = if k + 1 == targets.len() {
            Inst::Jmp(target)
        } else {
            Inst::Split(target, chain + k + 1)
        };
    }
}

/// Append the code of a trie whose ends jump to `exit`; returns its first
/// instruction. An explicit stack: keywords can be long.
fn emit(
    insts: &mut Vec<Inst>,
    trie: &[TrieNode],
    exit: usize,
    budget: &mut Budget,
) -> Result<usize, Exhausted> {
    let root = insts.len();
    // A trie node still to be written, and the `Jmp` that must point to it.
    let mut pending: Vec<(usize, Option<usize>)> = vec![(0, None)];
    while let Some((mut node, patch)) = pending.pop() {
        if let Some(at) = patch {
            insts[at] = Inst::Jmp(insts.len());
        }
        // A run with nothing to decide is just its characters.
        while !trie[node].end && trie[node].next.len() == 1 {
            for (&c, &child) in &trie[node].next {
                push_inst(insts, Inst::Char(c), budget)?;
                node = child;
            }
        }
        let TrieNode { next, end, .. } = &trie[node];
        let options = next.len() + usize::from(*end);
        let chain = insts.len();
        for _ in 0..options {
            push_inst(insts, Inst::Jmp(exit), budget)?;
        }
        budget.keep(GROWTH * options * size_of::<usize>())?;
        let mut targets = Vec::new();
        targets.try_reserve_exact(options).map_err(|_| Exhausted)?;
        if *end {
            targets.push(exit);
        }
        for (&c, &child) in next {
            let at = insts.len();
            push_inst(insts, Inst::Char(c), budget)?;
            push_inst(insts, Inst::Jmp(0), budget)?;
            budget.keep(GROWTH * size_of::<(usize, Option<usize>)>())?;
            pending.try_reserve(1).map_err(|_| Exhausted)?;
            pending.push((child, Some(at + 1)));
            targets.push(at);
        }
        write_chain(insts, chain, &targets);
    }
    Ok(root)
}

impl Graph {
    pub(super) fn build(
        program: &Program,
        layout: &Layout,
        budget: &mut Budget,
        rules: Rules,
    ) -> Result<Self, Exhausted> {
        let length = program.insts.len();
        budget.charge(length as u64)?;
        // With headroom: the first appended instruction doubles the vector,
        // and then the old copy and the new one are both live.
        budget.keep(length.saturating_mul(GROWTH * size_of::<Inst>()))?;
        let mut insts = Vec::new();
        insts.try_reserve_exact(length).map_err(|_| Exhausted)?;
        insts.extend_from_slice(&program.insts);
        let mut graph = Self {
            insts,
            sites: Vec::new(),
        };
        for (origin, site) in layout.sites.iter().enumerate() {
            graph.add(program, origin, site, budget, rules)?;
        }
        Ok(graph)
    }

    /// Add one choice, merging its literal branches if at least two differ.
    fn add(
        &mut self,
        program: &Program,
        origin: usize,
        site: &Site,
        budget: &mut Budget,
        rules: Rules,
    ) -> Result<(), Exhausted> {
        let count = site.entries.len();
        budget.charge(count as u64)?;
        // The branch lists, each at most one entry per branch.
        budget.keep(
            GROWTH * size_of::<GraphSite>() + GROWTH * count * 2 * size_of::<Option<usize>>(),
        )?;
        let mut trie = vec![TrieNode::default()];
        let mut beside: Vec<usize> = Vec::new();
        beside.try_reserve_exact(count).map_err(|_| Exhausted)?;
        let mut distinct = 0_usize;
        let mut duplicates = false;
        for index in 0..count {
            let range = body(site, index);
            budget.charge(1 + range.len() as u64)?;
            if !is_literal(program, range.clone()) {
                beside.push(index);
                continue;
            }
            let mut node = 0;
            for inst in &program.insts[range] {
                let Inst::Char(c) = *inst else { continue };
                node = match trie[node].next.get(&c) {
                    Some(&child) => child,
                    None => {
                        let child = trie.len();
                        // The node, and its entry in the parent's map.
                        budget.keep(
                            GROWTH * size_of::<TrieNode>()
                                + GROWTH * size_of::<(char, usize)>() * 4,
                        )?;
                        trie.try_reserve(1).map_err(|_| Exhausted)?;
                        trie.push(TrieNode::default());
                        trie[node].next.insert(c, child);
                        child
                    }
                };
            }
            if !trie[node].end {
                trie[node].end = true;
                distinct += 1;
            } else if rules.keep_duplicates && !trie[node].repeated {
                // One extra copy is enough to show the overlap. Keeping all
                // of them would pair every copy with every other.
                trie[node].repeated = true;
                duplicates = true;
                beside.push(index);
            }
        }
        let mut entries = Vec::new();
        let mut branches = Vec::new();
        entries.try_reserve_exact(count).map_err(|_| Exhausted)?;
        branches.try_reserve_exact(count).map_err(|_| Exhausted)?;
        if distinct < 2 && !duplicates {
            entries.extend_from_slice(&site.entries);
            branches.extend((0..count).map(Some));
        } else {
            entries.push(emit(&mut self.insts, &trie, site.end, budget)?);
            branches.push(None);
            for index in beside {
                entries.push(site.entries[index]);
                branches.push(Some(index));
            }
            // The new way into the choice replaces the old chain of splits.
            let chain = self.insts.len();
            if entries.len() == 1 {
                self.insts[site.start] = Inst::Jmp(entries[0]);
                return Ok(());
            }
            for _ in 0..entries.len() {
                push_inst(&mut self.insts, Inst::Jmp(site.end), budget)?;
            }
            write_chain(&mut self.insts, chain, &entries);
            self.insts[site.start] = Inst::Jmp(chain);
        }
        self.sites.try_reserve(1).map_err(|_| Exhausted)?;
        self.sites.push(GraphSite {
            start: site.start,
            end: site.end,
            entries,
            origin,
            branches,
        });
        Ok(())
    }

    /// An overlap the search found here, said in terms of the original
    /// choices. A reading that went through the trie took the branch spelled
    /// by the characters it consumed.
    pub(super) fn original(
        &self,
        program: &Program,
        layout: &Layout,
        overlap: Overlap,
        witness: &str,
        budget: &mut Budget,
    ) -> Result<Option<Overlap>, Exhausted> {
        let graph_site = &self.sites[overlap.site];
        let site = &layout.sites[graph_site.origin];
        // The characters the trie reading consumed, cut out of the witness
        // once: finding where they start walks the witness, and doing that
        // for every branch would cost branches x witness, uncharged.
        budget.charge(1 + witness.len() as u64)?;
        let at = |n: usize| {
            witness
                .char_indices()
                .nth(n)
                .map_or(witness.len(), |(i, _)| i)
        };
        let text = witness.get(at(overlap.from)..at(overlap.to)).unwrap_or("");
        let mut resolve = |entry: usize| -> Result<Option<usize>, Exhausted> {
            if let Some(branch) = graph_site.branches[entry] {
                return Ok(Some(branch));
            }
            for index in 0..site.entries.len() {
                let range = body(site, index);
                budget.charge(1 + range.len() as u64)?;
                let spelled = program.insts[range.clone()].iter().map(|i| match i {
                    Inst::Char(c) => Some(*c),
                    _ => None,
                });
                if is_literal(program, range) && spelled.eq(text.chars().map(Some)) {
                    return Ok(Some(index));
                }
            }
            Ok(None)
        };
        let (Some(a), Some(b)) = (resolve(overlap.branches.0)?, resolve(overlap.branches.1)?)
        else {
            return Ok(None);
        };
        Ok(Some(Overlap {
            site: graph_site.origin,
            branches: (a.min(b), a.max(b)),
            ..overlap
        }))
    }
}
