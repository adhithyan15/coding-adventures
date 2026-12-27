//! # Remembering dead ends, so that iteration reads each stretch once
//!
//! `find_all` under leftmost-longest may read far past a match looking for a
//! longer one, and then read the same text again for the next match. On
//! `.*[^A-Z]|[A-Z]` and `AAAA…` every search reads to the end and reports one
//! letter: `N` searches of length `N`.
//!
//! The cure is Reps' ("Maximal-munch tokenization in linear time", TOPLAS
//! 1998): remember the places that led nowhere.
//!
//! ## Which states are dead
//!
//! A **state** is `(pc, p)`: an instruction and a byte offset. What a thread
//! can still do depends on nothing else (no instruction looks at its history,
//! and every search of one call ends its window at the end of the text).
//! Call a state **dead** if no path from it reaches `Match`.
//!
//! Say search `i` reports `[s, e)`. Then every state it visited at `p > e`
//! is dead:
//!
//! 1. Once search `i` has a match it starts no new thread, and drops the
//!    threads that started later than the recorded start. So every thread at
//!    `p > e` descends from a start `s' <= s`.
//! 2. Suppose such a state could reach `Match` at `q >= p`. The search follows
//!    every path (merging only threads with identical futures), so it would
//!    have recorded a match `[s', q)`.
//! 3. `s' < s` would beat `[s, e)` on leftmost, and `s' = s` with `q > e`
//!    would beat it on longest. Either contradicts `[s, e)` being the answer.
//!
//! Being dead is a fact about the state alone, so it holds for every later
//! search too, whatever its start: they drop any thread that would enter a
//! recorded state. Nothing reachable from a dead state is live, so pruning one
//! removes no path to any match and does not reorder the threads that remain.
//! Spans and captures are exactly those of the search without the memo.
//!
//! By induction this also holds for a search that itself pruned: what it
//! skipped was dead, so it still found the true answer.
//!
//! ## Why iteration is then linear (modelled)
//!
//! Search `i` covers the offsets from where it began to where its match ends,
//! and the next one begins there (or one scalar later), so an offset lies
//! within the covered stretch of at most two searches. Past the stretch a
//! state is visited once, recorded, and never visited again. So each
//! `(pc, p)` is visited at most three times, and a whole iteration takes at
//! most `3 × P × (N + 1)` steps, while the marks fit in memory.
//!
//! ## Provisional marks
//!
//! While a search runs, `e` is not yet known: a longer match may still turn
//! up. States past the best end so far are held as **pending**, thrown away
//! when the match gets longer, and made permanent when the search ends.
//!
//! ## Memory
//!
//! A lazily allocated buffer holds up to sixteen provisional state/offset
//! pairs. Most are invalidated by a longer candidate before any table is
//! needed. Its full retained capacity shares the memo's budget. Overflow
//! flushes in visit order and uses direct recording until the next extension;
//! commit flushes any remaining prefix before making marks permanent.
//!
//! A mark is one bit, in a word that covers one instruction at 64 consecutive
//! offsets; words are kept in a table per block of 64 offsets, so that marks
//! behind the next search can be dropped a block at a time. Each table entry
//! is charged, before it is made, against what the VM's fixed workspace left
//! of `max_vm_workspace_bytes`. When there is no room, the mark is simply
//! **not recorded**: every recorded mark is still true, the search just may
//! read some text again, and the step meter still bounds that.

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, VecDeque};
use std::hash::BuildHasherDefault;
use std::mem::size_of;

/// Fixed hash keys: no ambient randomness. The tables are never iterated in a
/// way that shows.
type Words = HashMap<u32, u64, BuildHasherDefault<DefaultHasher>>;

/// Offsets per block.
const BLOCK: usize = 64;

/// Charged per word: the key and value and its control byte, three times over
/// because a growing table holds the old and the new one at once.
const WORD_BYTES: u64 = 3 * (size_of::<(u32, u64)>() as u64 + 1);

/// Charged once per table that holds anything: a small table's smallest
/// allocation is larger than one entry.
const TABLE_BYTES: u64 = 128;

/// Charged per block position the queue of tables has **room** for (its
/// capacity, not its length: a queue keeps its buffer when entries leave), with
/// the same headroom.
const SLOT_BYTES: u64 = 3 * size_of::<Words>() as u64;

/// A small prefix is enough to avoid building tables for the provisional
/// states that a nearby, longer match will immediately invalidate. This one
/// buffer is reserved once and never grows; a long tail uses direct marks.
const STAGED: usize = 16;
const STAGED_BYTES: u64 = (STAGED * size_of::<(u32, usize)>()) as u64;
const MIN_MARK_BYTES: u64 = SLOT_BYTES + TABLE_BYTES + WORD_BYTES;

/// How the memo behaves. Iteration uses [`Rule::Sound`]; the other values
/// exist so that tests can compare against none, and against broken ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Rule {
    /// Remember nothing.
    Off,
    /// Remember the states past the match, which are dead.
    Sound,
    /// Broken on purpose: forget where a state was seen.
    #[cfg(test)]
    IgnorePosition,
    /// Broken on purpose: file a state one offset early.
    #[cfg(test)]
    OneEarly,
    /// Records the states **at** the match end too. Those are not all dead
    /// (they can match the empty text at `e`), but the only match that loses
    /// is one iteration skips anyway; a test shows no result changes.
    #[cfg(test)]
    AtTheEnd,
}

/// A set of `(pc, offset)`.
#[derive(Default)]
struct Marks {
    /// `tables[i]` covers the offsets of block `first + i`.
    tables: VecDeque<Words>,
    first: usize,
    /// What has been charged for what is held.
    bytes: u64,
}

fn table_bytes(table: &Words) -> u64 {
    if table.is_empty() {
        0
    } else {
        TABLE_BYTES + WORD_BYTES * table.len() as u64
    }
}

impl Marks {
    fn contains(&self, pc: u32, at: usize) -> bool {
        (at / BLOCK)
            .checked_sub(self.first)
            .and_then(|i| self.tables.get(i))
            .and_then(|table| table.get(&pc))
            .is_some_and(|word| word >> (at % BLOCK) & 1 == 1)
    }

    /// The position of `at`'s table in the queue, making it if `room` bytes
    /// allow.
    fn table(&mut self, at: usize, room: u64) -> Option<usize> {
        if self.tables.is_empty() {
            self.first = at / BLOCK;
        }
        let index = (at / BLOCK).checked_sub(self.first)?;
        let needed = index.checked_add(1)?;
        if needed > self.tables.len() {
            let capacity = self.tables.capacity();
            if needed > capacity {
                // Grow by doubling, chosen here so that the charge is known
                // before the allocation.
                let target = needed.max(capacity.saturating_mul(2));
                let cost = SLOT_BYTES.checked_mul((target - capacity) as u64)?;
                if cost > room
                    || self
                        .tables
                        .try_reserve_exact(target - self.tables.len())
                        .is_err()
                {
                    return None;
                }
                self.bytes += SLOT_BYTES * (self.tables.capacity() - capacity) as u64;
            }
            self.tables.resize_with(needed, Words::default);
        }
        Some(index)
    }

    /// Record a state, if there is room for it.
    fn insert(&mut self, pc: u32, at: usize, room: u64) {
        let before = self.bytes;
        let Some(index) = self.table(at, room) else {
            return;
        };
        let room = room.saturating_sub(self.bytes - before);
        let Some(table) = self.tables.get_mut(index) else {
            return;
        };
        let bit = 1_u64 << (at % BLOCK);
        if let Some(word) = table.get_mut(&pc) {
            *word |= bit;
            return;
        }
        let cost = WORD_BYTES + if table.is_empty() { TABLE_BYTES } else { 0 };
        if cost > room || table.try_reserve(1).is_err() {
            return;
        }
        self.bytes += cost;
        table.insert(pc, bit);
    }

    /// Drop the blocks that lie wholly before offset `at`.
    fn forget_before(&mut self, at: usize) {
        while self.first < at / BLOCK {
            let Some(table) = self.tables.pop_front() else {
                break;
            };
            self.bytes -= table_bytes(&table);
            self.first += 1;
        }
        // An empty queue gives its buffer back; otherwise it stays charged.
        if self.tables.is_empty() {
            self.bytes -= SLOT_BYTES * self.tables.capacity() as u64;
            self.tables = VecDeque::new();
        }
    }
}

/// The marks of one iteration.
pub(crate) struct Memo {
    rule: Rule,
    dead: Marks,
    pending: Marks,
    /// Owned scratch, allocated lazily on the first provisional visit.
    staged: Vec<(u32, usize)>,
    staged_bytes: u64,
    try_staging: bool,
    /// Buffer until it fills, then record directly until the match extends.
    buffering: bool,
    /// Room for mark tables, after the scratch buffer's reservation.
    limit: u64,
    /// Includes the scratch buffer, even when its length is zero.
    peak: u64,
}

impl Memo {
    /// A memo that may hold `limit` bytes.
    pub(crate) fn new(rule: Rule, limit: u64) -> Self {
        Self::with_staging(rule, limit, true)
    }

    /// Tests can select the original direct recorder as an independent
    /// control. Both implementations use the same mark table and budget.
    fn with_staging(rule: Rule, limit: u64, staging: bool) -> Self {
        Self {
            rule,
            dead: Marks::default(),
            pending: Marks::default(),
            staged: Vec::new(),
            staged_bytes: 0,
            try_staging: staging,
            buffering: false,
            limit,
            peak: 0,
        }
    }

    /// The most bytes charged at once.
    pub(crate) fn peak(&self) -> u64 {
        self.peak
    }

    /// Where a state is filed and looked up.
    fn file(&self, at: usize) -> usize {
        match self.rule {
            #[cfg(test)]
            Rule::IgnorePosition => 0,
            _ => at,
        }
    }

    #[inline]
    pub(crate) fn is_dead(&self, pc: u32, at: usize) -> bool {
        // Most searches have no committed dead states. Keep that check small
        // instead of calling the hash lookup for every ordinary instruction.
        !self.dead.tables.is_empty() && self.is_recorded(pc, at)
    }

    #[inline(never)]
    fn is_recorded(&self, pc: u32, at: usize) -> bool {
        self.dead.contains(pc, self.file(at))
    }

    /// May [`Self::is_dead`] answer yes for any instruction at `at` or later?
    ///
    /// The start skip ([`crate::skip`]) charges a position it passes as if
    /// every instruction of the start closure ran there, but a dead state is
    /// dropped without charge. So it does not skip while this is true. The
    /// answer is by block, and so may be yes where there is no mark: that
    /// only costs a skip. The dead marks do not change during a search.
    pub(crate) fn may_prune_from(&self, at: usize) -> bool {
        let tables = self.dead.tables.len();
        tables > 0 && self.file(at) / BLOCK < self.dead.first.saturating_add(tables)
    }

    /// The search visited `(pc, at)` while its best match ends at `end`.
    #[inline]
    pub(crate) fn visited(&mut self, pc: u32, at: usize, end: usize) {
        let past = at > end;
        #[cfg(test)]
        let past = past || (self.rule == Rule::AtTheEnd && at == end);
        if !past {
            return;
        }
        let at = self.file(at);
        #[cfg(test)]
        let at = if self.rule == Rule::OneEarly {
            at - 1
        } else {
            at
        };
        if self.try_staging {
            self.prepare_staging();
        }
        if self.buffering {
            if self.staged.len() < STAGED {
                // Capacity for all STAGED entries was admitted before the
                // allocation. This push cannot grow the buffer.
                self.staged.push((pc, at));
                return;
            }
            self.flush_staged();
            self.buffering = false;
        }
        self.record_pending(pc, at);
    }

    /// Try once, before using the buffer. Leave room for a minimum mark table
    /// too; tight budgets and allocation failure keep the original recorder.
    #[cold]
    #[inline(never)]
    fn prepare_staging(&mut self) {
        self.try_staging = false;
        let room = self
            .limit
            .saturating_sub(self.dead.bytes + self.pending.bytes);
        if room < STAGED_BYTES + MIN_MARK_BYTES || self.staged.try_reserve_exact(STAGED).is_err() {
            return;
        }
        let Some(bytes) = (self.staged.capacity() as u64)
            .checked_mul(size_of::<(u32, usize)>() as u64)
            .filter(|&bytes| bytes <= room - MIN_MARK_BYTES)
        else {
            self.staged = Vec::new();
            return;
        };
        self.staged_bytes = bytes;
        self.limit -= bytes;
        self.buffering = true;
        self.peak = self.peak.max(self.dead.bytes + self.pending.bytes + bytes);
    }

    #[inline(never)]
    fn record_pending(&mut self, pc: u32, at: usize) {
        let room = self
            .limit
            .saturating_sub(self.dead.bytes + self.pending.bytes);
        self.pending.insert(pc, at, room);
        self.peak = self
            .peak
            .max(self.dead.bytes + self.pending.bytes + self.staged_bytes);
    }

    /// Preserve visit order when the prefix is still needed. The buffer keeps
    /// its admitted capacity for the rest of this iteration call.
    #[inline(never)]
    fn flush_staged(&mut self) {
        for i in 0..self.staged.len() {
            let (pc, at) = self.staged[i];
            self.record_pending(pc, at);
        }
        self.staged.clear();
    }

    /// The match got longer: what was pending lay within it.
    pub(crate) fn extended(&mut self) {
        // Most short prefixes die here without ever allocating mark tables.
        self.staged.clear();
        self.buffering = self.staged_bytes != 0;
        // Dropping costs what was inserted, and frees the memory.
        self.pending = Marks::default();
    }

    /// A search begins at `from`; no search will look before it again.
    pub(crate) fn begin(&mut self, from: usize) {
        self.staged.clear();
        self.buffering = self.staged_bytes != 0;
        self.pending = Marks::default();
        self.dead.forget_before(self.file(from));
    }

    /// The search ended: what is pending is dead.
    pub(crate) fn commit(&mut self) {
        self.flush_staged();
        let pending = std::mem::take(&mut self.pending);
        // With nothing dead yet, `pending` becomes `dead` as it is: no
        // allocation, and no second buffer to charge.
        if self.dead.tables.is_empty() {
            self.dead = pending;
            self.peak = self.peak.max(self.dead.bytes + self.staged_bytes);
            return;
        }
        // What `pending` still holds: its queue's buffer until the end, and
        // each of its tables until that table is moved or dropped. The two
        // stores share one limit throughout.
        let mut held = pending.bytes;
        for (i, mut table) in pending.tables.into_iter().enumerate() {
            if table.is_empty() {
                continue;
            }
            let cost = table_bytes(&table);
            let at = (pending.first + i) * BLOCK;
            let room = self.limit.saturating_sub(self.dead.bytes + held);
            let Some(index) = self.dead.table(at, room) else {
                held -= cost;
                continue;
            };
            let Some(into) = self.dead.tables.get_mut(index) else {
                held -= cost;
                continue;
            };
            if into.is_empty() {
                // The whole table moves over, and its charge with it.
                held -= cost;
                self.dead.bytes += cost;
                std::mem::swap(into, &mut table);
                continue;
            }
            for (pc, bits) in table {
                if let Some(word) = into.get_mut(&pc) {
                    *word |= bits;
                } else if WORD_BYTES <= self.limit.saturating_sub(self.dead.bytes + held)
                    && into.try_reserve(1).is_ok()
                {
                    self.dead.bytes += WORD_BYTES;
                    into.insert(pc, bits);
                }
            }
            held -= cost;
        }
        self.peak = self.peak.max(self.dead.bytes + self.staged_bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_are_exact_and_charged() {
        let mut marks = Marks::default();
        marks.insert(3, 200, u64::MAX);
        marks.insert(3, 201, u64::MAX);
        marks.insert(4, 500, u64::MAX);
        assert!(marks.contains(3, 200) && marks.contains(3, 201) && marks.contains(4, 500));
        for (pc, at) in [(3, 202), (4, 200), (3, 136), (3, 264), (4, 100_000)] {
            assert!(!marks.contains(pc, at), "{pc} {at}");
        }
        // Blocks 3..=7: five positions in the queue, two tables of one word.
        assert_eq!(marks.bytes, 5 * SLOT_BYTES + 2 * (TABLE_BYTES + WORD_BYTES));
        marks.forget_before(256);
        assert!(!marks.contains(3, 200) && marks.contains(4, 500));
        // One block left the queue; the queue's buffer did not shrink.
        assert_eq!(marks.bytes, 5 * SLOT_BYTES + TABLE_BYTES + WORD_BYTES);
        marks.forget_before(10_000);
        assert_eq!((marks.bytes, marks.tables.capacity()), (0, 0));
    }

    /// The charge always covers the queue's real capacity and every table,
    /// whatever mixture of inserting and forgetting happens.
    #[test]
    fn the_charge_follows_the_real_capacity() {
        let exact = |m: &Marks| {
            SLOT_BYTES * m.tables.capacity() as u64 + m.tables.iter().map(table_bytes).sum::<u64>()
        };
        let mut memo = Memo::new(Rule::Sound, 200_000);
        let mut at = 0;
        let mut x = 7_u64;
        for round in 0..400 {
            memo.begin(at);
            for _ in 0..(x % 50) {
                x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                let p = at + (x >> 40) as usize % (if round % 7 == 0 { 40_000 } else { 200 });
                memo.visited((x % 9) as u32, p + 1, at);
                assert!(memo.dead.bytes + memo.pending.bytes <= memo.limit);
                assert_eq!(memo.pending.bytes, exact(&memo.pending));
            }
            memo.commit();
            assert!(memo.dead.bytes <= memo.limit, "{}", memo.dead.bytes);
            assert_eq!(memo.dead.bytes, exact(&memo.dead));
            at += (x >> 20) as usize % 300;
        }
    }

    #[test]
    fn a_mark_that_does_not_fit_is_left_out() {
        for room in [0, SLOT_BYTES, SLOT_BYTES + TABLE_BYTES + WORD_BYTES - 1] {
            let mut marks = Marks::default();
            marks.insert(1, 0, room);
            assert!(!marks.contains(1, 0), "{room}");
            assert!(marks.bytes <= room, "{room}");
        }
        let mut memo = Memo::new(Rule::Sound, SLOT_BYTES + TABLE_BYTES + WORD_BYTES);
        memo.begin(0);
        memo.visited(1, 5, 0);
        memo.visited(2, 6, 0);
        memo.commit();
        assert!(memo.is_dead(1, 5) && !memo.is_dead(2, 6));
        assert!(memo.peak() <= SLOT_BYTES + TABLE_BYTES + WORD_BYTES);
    }

    #[test]
    fn pending_marks_count_only_once_the_search_ends() {
        let mut memo = Memo::new(Rule::Sound, u64::MAX);
        memo.begin(0);
        memo.visited(7, 3, 3);
        memo.visited(7, 4, 3);
        assert!(!memo.is_dead(7, 4), "still pending");
        memo.extended();
        memo.visited(7, 9, 8);
        memo.commit();
        assert!(!memo.is_dead(7, 3), "at the end, not past it");
        assert!(!memo.is_dead(7, 4), "the match grew over it");
        assert!(memo.is_dead(7, 9));
        // A second search adds to the same block.
        memo.begin(4);
        memo.visited(8, 10, 5);
        memo.visited(7, 11, 5);
        memo.commit();
        assert!(memo.is_dead(7, 9) && memo.is_dead(8, 10) && memo.is_dead(7, 11));
    }

    #[test]
    fn short_provisional_runs_reuse_one_buffer_without_mark_tables() {
        let mut memo = Memo::new(Rule::Sound, 100_000);
        assert_eq!(memo.staged.capacity(), 0, "allocation is lazy");
        memo.visited(1, 1, 1);
        assert_eq!(memo.staged.capacity(), 0, "no pending state");
        for at in 1..1_000 {
            memo.visited(1, at, at - 1);
            memo.visited(2, at, at - 1);
            assert!(memo.pending.tables.is_empty());
            assert_eq!(memo.pending.bytes, 0);
            memo.extended();
            assert!(memo.staged.is_empty());
        }
        assert!(memo.staged.capacity() >= STAGED);
        assert_eq!(
            memo.staged_bytes,
            memo.staged.capacity() as u64 * size_of::<(u32, usize)>() as u64
        );
        assert_eq!(memo.peak(), memo.staged_bytes);
    }

    #[test]
    fn a_full_prefix_flushes_in_order_then_records_directly() {
        let mut memo = Memo::new(Rule::Sound, 100_000);
        for pc in 0..STAGED as u32 {
            memo.visited(pc, 1, 0);
        }
        assert_eq!(memo.staged.len(), STAGED);
        assert!(memo.pending.tables.is_empty());
        memo.visited(STAGED as u32, 1, 0);
        assert!(memo.staged.is_empty());
        assert!(!memo.buffering);
        memo.commit();
        for pc in 0..=STAGED as u32 {
            assert!(memo.is_dead(pc, 1));
        }
        memo.begin(0);
        assert!(memo.buffering);
    }

    #[test]
    fn deferred_and_direct_recorders_commit_the_same_states() {
        for rule in [
            Rule::Sound,
            Rule::IgnorePosition,
            Rule::OneEarly,
            Rule::AtTheEnd,
        ] {
            let mut buffered = Memo::with_staging(rule, 1_000_000, true);
            let mut direct = Memo::with_staging(rule, 1_000_000, false);
            let mut from = 0;
            for round in 0..100 {
                buffered.begin(from);
                direct.begin(from);
                for step in 0..40 {
                    if step == 8 || step == 24 {
                        buffered.extended();
                        direct.extended();
                    }
                    let at = from + 1 + step / 4;
                    let end = from
                        + if step < 8 {
                            0
                        } else if step < 24 {
                            2
                        } else {
                            5
                        };
                    let pc = ((step * 7 + round) % 23) as u32;
                    buffered.visited(pc, at, end);
                    direct.visited(pc, at, end);
                }
                buffered.commit();
                direct.commit();
                for at in from..from + 12 {
                    assert_eq!(buffered.may_prune_from(at), direct.may_prune_from(at));
                    for pc in 0..24 {
                        assert_eq!(
                            buffered.is_dead(pc, at),
                            direct.is_dead(pc, at),
                            "{rule:?}, {pc}, {at}"
                        );
                    }
                }
                from += round % 3;
            }
        }
    }

    #[test]
    fn retained_staging_capacity_shares_the_workspace_limit() {
        for budget in [
            0,
            1,
            MIN_MARK_BYTES - 1,
            MIN_MARK_BYTES,
            STAGED_BYTES + MIN_MARK_BYTES - 1,
            STAGED_BYTES + MIN_MARK_BYTES,
            STAGED_BYTES + MIN_MARK_BYTES + 512,
            4_000,
            20_000,
        ] {
            let mut memo = Memo::new(Rule::Sound, budget);
            for round in 0..20 {
                memo.begin(round);
                for pc in 0..40 {
                    memo.visited(pc, round + pc as usize / 4 + 1, round);
                    assert!(memo.staged.len() <= STAGED);
                    assert_eq!(memo.limit + memo.staged_bytes, budget);
                    assert!(memo.dead.bytes + memo.pending.bytes + memo.staged_bytes <= budget);
                    assert!(memo.peak() <= budget);
                }
                if round % 3 == 0 {
                    memo.extended();
                }
                memo.commit();
                assert!(memo.peak() <= budget);
            }
            if budget < STAGED_BYTES + MIN_MARK_BYTES {
                assert_eq!(
                    memo.staged.capacity(),
                    0,
                    "tight budgets use direct recording"
                );
            }
        }
    }
}
