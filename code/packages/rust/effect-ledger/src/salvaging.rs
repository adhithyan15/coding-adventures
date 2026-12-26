//! A test-only mutant. See [`crate::state::Switches::salvage`].

#![cfg(test)]

use record_log::{
    Entry, Geometry, Log, LogError, LogLimits, LogMedium, Position, RecordSource, Recovery,
};

/// The mutant of "damage is detected, never applied": keeps what can be kept of
/// a damaged log. Only a test switch reaches it.
pub(crate) struct Salvaging<M: LogMedium> {
    pub(crate) medium: M,
    pub(crate) limits: LogLimits,
}

impl<M: LogMedium> RecordSource for Salvaging<M> {
    type Error = M::Error;
    type Store = Log<M>;

    fn geometry(&self) -> Geometry {
        self.medium.geometry()
    }

    fn limits(&self) -> LogLimits {
        self.limits
    }

    fn replay(
        mut self,
        visit: &mut dyn FnMut(Position, Entry<'_>),
    ) -> core::result::Result<(Log<M>, Recovery), LogError<M::Error>> {
        match Log::open(&mut self.medium, self.limits, &mut |_, _| {}) {
            Ok(_) => Log::open(self.medium, self.limits, visit),
            Err(_) => Log::open_salvage(self.medium, self.limits, visit),
        }
    }
}
