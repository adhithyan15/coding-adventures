//! What a driver consumes: something that watches a job's bytes go by and says
//! yes or no. The rules live in each language crate; only the shape is here.

use crate::{Error, ErrorKind};

/// A rule's short name, such as `QL-V2`. `PARSE` is a byte-level failure.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RuleId(pub &'static str);

impl RuleId {
    pub const PARSE: RuleId = RuleId("PARSE");
}

/// Carries offsets and identifiers, never job bytes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ValidationError {
    pub at: u64,
    pub command_index: u32,
    pub rule: RuleId,
    pub cause: Option<ErrorKind>,
}

impl From<Error> for ValidationError {
    fn from(e: Error) -> Self {
        ValidationError {
            at: e.at,
            command_index: 0,
            rule: RuleId::PARSE,
            cause: Some(e.kind),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct JobSummary {
    pub pages: u32,
    pub raster_lines: u64,
    pub bytes: u64,
    /// Whether the job's media was compared with what is loaded.
    pub media_checked: bool,
}

/// Object safe. A validator that has failed stays failed until `reset`.
pub trait JobValidator {
    fn push(&mut self, bytes: &[u8]) -> Result<(), ValidationError>;
    fn finish(&mut self) -> Result<JobSummary, ValidationError>;
    fn reset(&mut self);
}
