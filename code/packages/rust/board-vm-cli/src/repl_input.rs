//! Where the REPL's lines come from.
//!
//! A shell usually just blocks until a line is typed. The simulated board has
//! no main loop of its own, so while the shell waits it has to be told that
//! time is passing: an input that can say [`ReplEvent::Idle`] does that. The
//! thread and the clock belong to the program (`main`); this module only
//! takes what they send.

use std::io::{self, BufRead};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

/// What waiting for input produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplEvent {
    Line(String),
    /// Nothing was typed for a while.
    Idle,
    End,
}

pub trait ReplInput {
    fn wait(&mut self) -> io::Result<ReplEvent>;
}

/// Any buffered reader: it blocks, and is never idle.
impl<R: BufRead> ReplInput for R {
    fn wait(&mut self) -> io::Result<ReplEvent> {
        let mut line = String::new();
        Ok(match self.read_line(&mut line)? {
            0 => ReplEvent::End,
            _ => ReplEvent::Line(line),
        })
    }
}

/// Lines sent from elsewhere, with [`ReplEvent::Idle`] every `tick` of quiet.
pub struct ChannelInput {
    lines: Receiver<io::Result<String>>,
    tick: Duration,
}

impl ChannelInput {
    pub fn new(lines: Receiver<io::Result<String>>, tick: Duration) -> Self {
        Self { lines, tick }
    }
}

impl ReplInput for ChannelInput {
    fn wait(&mut self) -> io::Result<ReplEvent> {
        match self.lines.recv_timeout(self.tick) {
            Ok(line) => line.map(ReplEvent::Line),
            Err(RecvTimeoutError::Timeout) => Ok(ReplEvent::Idle),
            Err(RecvTimeoutError::Disconnected) => Ok(ReplEvent::End),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::sync_channel;

    #[test]
    fn a_channel_gives_lines_quiet_errors_and_the_end() {
        let (send, lines) = sync_channel(2);
        let mut input = ChannelInput::new(lines, Duration::from_millis(1));
        assert_eq!(input.wait().unwrap(), ReplEvent::Idle);
        send.send(Ok("ping\n".to_owned())).unwrap();
        assert_eq!(input.wait().unwrap(), ReplEvent::Line("ping\n".to_owned()));
        send.send(Err(io::Error::other("gone"))).unwrap();
        assert!(input.wait().is_err());
        drop(send);
        assert_eq!(input.wait().unwrap(), ReplEvent::End);
    }

    #[test]
    fn a_reader_gives_lines_and_the_end() {
        let mut input = io::Cursor::new("ping\n");
        assert_eq!(input.wait().unwrap(), ReplEvent::Line("ping\n".to_owned()));
        assert_eq!(input.wait().unwrap(), ReplEvent::End);
    }
}
