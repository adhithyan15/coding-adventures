//! A fault-injecting printer for [`StatusPort`](crate::StatusPort).
//!
//! It answers each request from a script and records what it was asked to
//! write, so a test can inject a fault, see the answer handled, and see the
//! next probe recover.

use alloc::collections::VecDeque;
use alloc::vec::Vec;

use crate::{QueryError, StatusBytes, StatusPort, StatusQuery};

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
}

impl FakeStatusPort {
    pub fn answering(answers: impl IntoIterator<Item = Answer>) -> Self {
        FakeStatusPort {
            script: answers.into_iter().collect(),
            asked: Vec::new(),
        }
    }
}

impl StatusPort for FakeStatusPort {
    fn ask(&mut self, at: usize, query: StatusQuery) -> Result<StatusBytes, QueryError> {
        self.asked.push(Asked {
            device: at,
            written: query.bytes().to_vec(),
        });
        match self.script.pop_front() {
            Some(Answer::Reply(bytes)) => Ok(StatusBytes::new(bytes)),
            Some(Answer::Fail(error)) => Err(error),
            None => Err(QueryError::Timeout),
        }
    }
}
