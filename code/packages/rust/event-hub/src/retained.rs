//! The latest state, stamped with the event it reflects.

/// The newest state a publisher has set and the sequence number it includes.
///
/// A newcomer reads it instead of replaying history. The stamp tells the
/// newcomer which of the events in its ring are already part of that state.
///
/// The hub and this value are separate on purpose: the publisher decides what
/// "state" is (a whole map, a status word) and when it is worth remembering.
#[derive(Clone, Debug)]
pub struct Retained<S: Clone> {
    latest: Option<(u64, S)>,
    #[cfg(test)]
    pub(crate) stamp_one_early: bool,
}

impl<S: Clone> Default for Retained<S> {
    fn default() -> Self {
        Self::new()
    }
}

impl<S: Clone> Retained<S> {
    /// Nothing has been set yet.
    pub fn new() -> Self {
        Retained {
            latest: None,
            #[cfg(test)]
            stamp_one_early: false,
        }
    }

    /// Remembers `state`, which includes every event up to `seq`. A state
    /// older than the one held is ignored, so updates arriving out of order
    /// cannot move it backwards.
    pub fn set(&mut self, seq: u64, state: S) {
        #[cfg(test)]
        let seq = seq.saturating_sub(u64::from(self.stamp_one_early));
        if self.latest.as_ref().is_none_or(|(held, _)| seq >= *held) {
            self.latest = Some((seq, state));
        }
    }

    /// The state and the sequence number it reflects.
    pub fn get(&self) -> Option<(u64, &S)> {
        self.latest.as_ref().map(|(seq, state)| (*seq, state))
    }

    /// Is the event numbered `seq` already part of the held state? A reader
    /// skips those.
    pub fn covers(&self, seq: u64) -> bool {
        self.latest.as_ref().is_some_and(|(held, _)| seq <= *held)
    }
}
