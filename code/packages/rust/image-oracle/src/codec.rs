//! The codec being checked, seen through the narrowest possible window.

use std::panic::{catch_unwind, AssertUnwindSafe};

use gallery_corpus::Format;
use pixel_container::PixelContainer;

/// The longest refusal message kept, in bytes.
pub const MAX_REFUSAL_BYTES: usize = 120;

/// A successful decode.
#[derive(Clone, Debug, PartialEq)]
pub struct Decoded {
    /// The pixels.
    pub image: PixelContainer,
    /// Whether the decoder says it decoded around damage. A codec with no way
    /// to report damage always says `false`, and truncated files it accepts
    /// are then counted against it.
    pub damaged: bool,
}

/// A typed refusal, reduced to a short printable message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal(String);

impl Refusal {
    /// Keeps at most [`MAX_REFUSAL_BYTES`] printable ASCII characters, so a
    /// message that quotes file bytes cannot carry them into a report.
    pub fn new(message: &str) -> Self {
        Self(
            message
                .chars()
                .map(|c| {
                    if c == ' ' || c.is_ascii_graphic() {
                        c
                    } else {
                        '?'
                    }
                })
                .take(MAX_REFUSAL_BYTES)
                .collect(),
        )
    }

    /// The kept message.
    pub fn message(&self) -> &str {
        &self.0
    }
}

/// A decoder under test.
pub trait CodecUnderTest {
    /// The format it reads.
    fn format(&self) -> Format;

    /// Decodes `bytes`, or refuses them.
    fn decode(&self, bytes: &[u8]) -> Result<Decoded, Refusal>;
}

/// What happened when the codec ran.
#[derive(Clone, Debug, PartialEq)]
pub enum Attempt {
    /// It returned pixels.
    Ok(Decoded),
    /// It returned an error.
    Refused(Refusal),
    /// It panicked. The panic is contained here so that one bad case does not
    /// hide the others. (An abort cannot be contained in process.)
    Panicked,
}

/// Runs the codec with panics contained.
pub fn attempt(codec: &dyn CodecUnderTest, bytes: &[u8]) -> Attempt {
    match catch_unwind(AssertUnwindSafe(|| codec.decode(bytes))) {
        Ok(Ok(decoded)) => Attempt::Ok(decoded),
        Ok(Err(refusal)) => Attempt::Refused(refusal),
        Err(_) => Attempt::Panicked,
    }
}
