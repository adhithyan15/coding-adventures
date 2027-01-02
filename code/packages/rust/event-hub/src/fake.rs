//! A sequence source that misbehaves on demand.

use alloc::collections::VecDeque;

use crate::seq::SeqSource;

/// What a [`FaultySeqSource`] can propose instead of the next number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeqFault {
    /// The previous number again.
    Repeat,
    /// This many below the previous number.
    Backwards(u64),
    /// This many above the right one.
    Jump(u64),
    /// Zero, as after losing its memory.
    Zero,
    /// The largest number there is.
    Max,
}

/// Counts correctly except where its script says otherwise: one entry per
/// call, `None` for a good answer.
#[derive(Clone, Debug, Default)]
pub struct FaultySeqSource {
    script: VecDeque<Option<SeqFault>>,
}

impl FaultySeqSource {
    /// A source that follows `script` and then counts.
    pub fn new(script: impl IntoIterator<Item = Option<SeqFault>>) -> Self {
        FaultySeqSource {
            script: script.into_iter().collect(),
        }
    }
}

impl SeqSource for FaultySeqSource {
    fn next_seq(&mut self, last: u64) -> u64 {
        let right = last.saturating_add(1);
        match self.script.pop_front().flatten() {
            None => right,
            Some(SeqFault::Repeat) => last,
            Some(SeqFault::Backwards(n)) => last.saturating_sub(n),
            Some(SeqFault::Jump(n)) => right.saturating_add(n),
            Some(SeqFault::Zero) => 0,
            Some(SeqFault::Max) => u64::MAX,
        }
    }
}
