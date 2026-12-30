//! # Which table columns are still taken by a cell from an earlier row
//!
//! A cell with `rowspan` keeps its columns for the rows below it, so the next
//! row's cells start after them:
//!
//! ```text
//!              column 0      column 1      column 2
//!   row 0   ┌─ a ─────────┬─ b ─────────┐
//!   row 1   │ (still a)   │ c           │            rowspan=2 on a
//!   row 2   │ d           │
//! ```
//!
//! Remembering one entry per column is the obvious way, and it is costly: one
//! short tag may span a thousand columns, and finding the first free column
//! then steps over them one at a time, again in every row. This keeps
//! *ranges* instead:
//!
//! * `runs` are disjoint ranges of columns, each taken until some row.
//! * `blocks` are the same columns with touching ranges joined, so that the
//!   first free column is one lookup away.
//! * `expiry` hands back each run when its last row has passed.
//!
//! A cell adds at most a few runs more than the runs it lies across, and it
//! lies across no more runs than it is wide, which `colspan`'s clamp limits.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};
use std::ops::Bound::{Excluded, Included};

/// The taken columns of one table, row by row.
#[derive(Default)]
pub(crate) struct ColumnOccupancy {
    /// Start of a run to its end (exclusive) and the first row free of it.
    runs: BTreeMap<usize, (usize, usize)>,
    /// Start of a joined block to its end (exclusive).
    blocks: BTreeMap<usize, usize>,
    /// The first free row and the start of each run, soonest first.
    expiry: BinaryHeap<Reverse<(usize, usize)>>,
}

impl ColumnOccupancy {
    /// Free the columns whose cells ended before `row`. Rows must be given in
    /// rising order.
    pub(crate) fn advance_to(&mut self, row: usize) {
        while let Some(&Reverse((until, start))) = self.expiry.peek() {
            if until > row {
                break;
            }
            self.expiry.pop();
            // A later cell may have replaced the run this entry was made for.
            if let Some(&(end, until)) = self.runs.get(&start) {
                if until <= row {
                    self.runs.remove(&start);
                    self.uncover(start, end);
                }
            }
        }
    }

    /// The first free column at or after `column`.
    pub(crate) fn first_free(&self, column: usize) -> usize {
        match self.blocks.range(..=column).next_back() {
            Some((_, &end)) if end > column => end,
            _ => column,
        }
    }

    /// Take the columns `start..end` for the rows before `until`. `start` must
    /// be free, as [`Self::first_free`] answers it; later columns may not be,
    /// when cells overlap, and then each stays taken as long as either cell
    /// wants it.
    pub(crate) fn occupy(&mut self, start: usize, end: usize, until: usize) {
        let across: Vec<(usize, (usize, usize))> = self
            .runs
            .range(start..end)
            .map(|(&from, &run)| (from, run))
            .collect();
        // The first column not yet accounted for.
        let mut next = start;
        for (from, (to, other)) in across {
            if other >= until {
                // The older cell outlasts this one: fill up to it.
                self.add_run(next, from, until);
                next = to;
            } else {
                self.runs.remove(&from);
                // What sticks out past this cell is still the older one's.
                self.add_run(end, to, other);
            }
        }
        self.add_run(next, end, until);
        self.cover(start, end);
    }

    /// Record a run, unless it is empty.
    fn add_run(&mut self, start: usize, end: usize, until: usize) {
        if start < end {
            self.runs.insert(start, (end, until));
            self.expiry.push(Reverse((until, start)));
        }
    }

    /// Join `start..end` into the blocks; `start` is in none of them.
    fn cover(&mut self, mut start: usize, mut end: usize) {
        if let Some((&before, &before_end)) = self.blocks.range(..start).next_back() {
            if before_end == start {
                start = before;
            }
        }
        let within = (Excluded(start), Included(end));
        while let Some((&from, &to)) = self.blocks.range(within).next() {
            self.blocks.remove(&from);
            end = end.max(to);
        }
        self.blocks.insert(start, end);
    }

    /// Take `start..end`, one run, out of the block that holds it.
    fn uncover(&mut self, start: usize, end: usize) {
        let (from, to) = self
            .blocks
            .range(..=start)
            .next_back()
            .map_or((start, end), |(&from, &to)| (from, to));
        self.blocks.remove(&from);
        if from < start {
            self.blocks.insert(from, start);
        }
        if end < to {
            self.blocks.insert(end, to);
        }
    }
}

#[cfg(test)]
#[path = "table_columns_tests.rs"]
mod tests;
