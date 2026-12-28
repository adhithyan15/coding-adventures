//! Events: the name a component dispatches, and where it goes.
//!
//! The app core is not the kit's business. The kit is handed a
//! [`DispatchSink`] by whoever composes the app, and can do nothing with it but
//! hand it an event name and say who caused it. That is the whole of its
//! authority.

use std::fmt;

use crate::actor::Actor;

/// Longest event name, in bytes.
pub const EVENT_NAME_MAX_BYTES: usize = 64;

/// A semantic event, such as `onSave`: an ASCII letter followed by letters,
/// digits, `-`, `_` or `.`, at most [`EVENT_NAME_MAX_BYTES`] bytes.
///
/// The spelling rule is what lets the name be printed in records and logs
/// without escaping.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct EventName(String);

/// The string is not an event name. It is not echoed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventNameError;

impl fmt::Display for EventNameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not an event name")
    }
}

impl std::error::Error for EventNameError {}

impl EventName {
    /// Check and copy `text`. Nothing is copied unless it is accepted.
    pub fn new(text: &str) -> Result<EventName, EventNameError> {
        let mut bytes = text.bytes();
        let ok = text.len() <= EVENT_NAME_MAX_BYTES
            && bytes.next().is_some_and(|b| b.is_ascii_alphabetic())
            && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
        if ok {
            Ok(EventName(text.to_owned()))
        } else {
            Err(EventNameError)
        }
    }

    /// The name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The app core did not take the event. It carries no text, so a hostile core
/// cannot push words into a report through it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SinkRefused;

impl fmt::Display for SinkRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the dispatch sink refused the event")
    }
}

impl std::error::Error for SinkRefused {}

/// Where events go. Implemented by the host core, and by test fakes.
///
/// `A` is the stamp of the agent surface this application binds (see
/// [`Actor`]); [`NoAgent`](crate::NoAgent) when it binds none.
pub trait DispatchSink<A> {
    /// Take one event, caused by `actor`. A refusal is final: the caller does
    /// not retry, because it cannot know whether the event took effect.
    fn dispatch(&mut self, event: &EventName, actor: &Actor<A>) -> Result<(), SinkRefused>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_names_are_spelled_or_refused() {
        for good in ["a", "onSave", "on-save", "x.y_z9", &"a".repeat(64)] {
            assert_eq!(EventName::new(good).unwrap().as_str(), good);
        }
        for bad in ["", "9a", "-a", "a b", "a\n", "é", &"a".repeat(65)] {
            assert_eq!(EventName::new(bad), Err(EventNameError), "{bad:?}");
        }
    }

    #[test]
    fn errors_have_fixed_messages() {
        assert_eq!(EventNameError.to_string(), "not an event name");
        assert_eq!(
            SinkRefused.to_string(),
            "the dispatch sink refused the event"
        );
    }
}
