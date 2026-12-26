//! A fault-injecting printer for [`StatusPort`].
//!
//! It answers each request from a script and records what it was asked to
//! write, so a test can inject a fault, see the answer handled, and see the
//! next probe recover.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use crate::{DrainLimit, Drained, QueryError, StatusBytes, StatusPort, StatusQuery};

/// What the next request does.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Answer {
    /// These bytes come back: a whole reply, a part of one, or junk.
    Reply(Vec<u8>),
    Fail(QueryError),
}

/// One request, as the port saw it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Asked {
    pub device: usize,
    pub written: Vec<u8>,
}

#[derive(Default, Debug)]
pub struct FakeStatusPort {
    /// Used from the front. With none left, a request times out.
    pub script: VecDeque<Answer>,
    pub asked: Vec<Asked>,
    /// Frames already waiting to be read, oldest first. A request made
    /// without draining them gets the oldest as its "answer".
    pub stale: VecDeque<Vec<u8>>,
    /// A frame the printer keeps sending: the input never goes quiet.
    pub chatter: Option<Vec<u8>>,
    /// The next drain fails with this.
    pub drain_error: Option<QueryError>,
}

impl FakeStatusPort {
    pub fn answering(answers: impl IntoIterator<Item = Answer>) -> Self {
        FakeStatusPort {
            script: answers.into_iter().collect(),
            ..FakeStatusPort::default()
        }
    }
}

impl StatusPort for FakeStatusPort {
    fn drain(&mut self, _at: usize, limit: DrainLimit) -> Result<Drained, QueryError> {
        if let Some(error) = self.drain_error.take() {
            return Err(error);
        }
        if self.chatter.is_some() {
            return Ok(Drained {
                bytes: limit.max_bytes,
                quiet: false,
            });
        }
        let mut bytes: usize = 0;
        while let Some(frame) = self.stale.front() {
            let next = bytes.saturating_add(frame.len());
            if next > limit.max_bytes {
                return Ok(Drained {
                    bytes,
                    quiet: false,
                });
            }
            bytes = next;
            self.stale.pop_front();
        }
        Ok(Drained { bytes, quiet: true })
    }

    fn ask(&mut self, at: usize, query: StatusQuery) -> Result<StatusBytes, QueryError> {
        self.asked.push(Asked {
            device: at,
            written: query.bytes().to_vec(),
        });
        if let Some(old) = self.stale.pop_front() {
            return Ok(StatusBytes::new(old));
        }
        if let Some(noise) = &self.chatter {
            return Ok(StatusBytes::new(noise.clone()));
        }
        match self.script.pop_front() {
            Some(Answer::Reply(bytes)) => Ok(StatusBytes::new(bytes)),
            Some(Answer::Fail(error)) => Err(error),
            None => Err(QueryError::Timeout),
        }
    }
}
