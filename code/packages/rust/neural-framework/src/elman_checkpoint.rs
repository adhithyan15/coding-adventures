//! Fixed-width checkpoint data for the scalar Elman cell.

use super::{Activation, MAX_STEP};
use std::fmt;
use std::io::{self, Read};

/// Exact serialized size of a version-one record.
pub const CHECKPOINT_BYTES: usize = 48;
const MAGIC: &[u8; 8] = b"NVELMAN\0";
const VERSION: u8 = 1;
const MAX_SEQUENCE_STEPS: u32 = 1024;

/// Validated when encoded or reconstructed from bytes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElmanCheckpoint {
    /// Fixed number of recurrent applications for each example.
    pub sequence_steps: u32,
    /// Committed caller updates, for selecting the next training step.
    pub updates: u64,
    /// Activation of the shared cell.
    pub activation: Activation,
    /// Multiplier of the current input.
    pub input_weight: f64,
    /// Multiplier of the previous state.
    pub recurrent_weight: f64,
    /// Shared bias added before activation.
    pub bias: f64,
}

/// Checkpoint errors that retain no input bytes or reader messages.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CheckpointError {
    /// The input is truncated or has trailing data.
    Length,
    /// The magic, version, activation tag or reserved bytes are invalid.
    Header,
    /// The sequence length is outside 1 through 1,024.
    SequenceLength,
    /// The committed update count exceeds the safe-integer bound.
    UpdateCount,
    /// A parameter is not finite.
    Parameters,
    /// The injected reader failed or reported an impossible byte count.
    Read(io::ErrorKind),
}

impl fmt::Display for CheckpointError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(output, "Elman checkpoint {self:?}")
    }
}

impl std::error::Error for CheckpointError {}

impl ElmanCheckpoint {
    fn validate(&self) -> Result<(), CheckpointError> {
        if !(1..=MAX_SEQUENCE_STEPS).contains(&self.sequence_steps) {
            return Err(CheckpointError::SequenceLength);
        }
        if self.updates > MAX_STEP {
            return Err(CheckpointError::UpdateCount);
        }
        if ![self.input_weight, self.recurrent_weight, self.bias]
            .into_iter()
            .all(f64::is_finite)
        {
            return Err(CheckpointError::Parameters);
        }
        Ok(())
    }

    /// Encode a finite record as canonical little-endian bytes.
    pub fn encode(&self) -> Result<[u8; CHECKPOINT_BYTES], CheckpointError> {
        self.validate()?;
        let mut bytes = [0; CHECKPOINT_BYTES];
        bytes[..8].copy_from_slice(MAGIC);
        bytes[8] = VERSION;
        bytes[9] = match self.activation {
            Activation::Linear => 0,
            Activation::Sigmoid => 1,
            Activation::Tanh => 2,
            Activation::Relu => 3,
        };
        bytes[12..16].copy_from_slice(&self.sequence_steps.to_le_bytes());
        bytes[16..24].copy_from_slice(&self.updates.to_le_bytes());
        bytes[24..32].copy_from_slice(&self.input_weight.to_le_bytes());
        bytes[32..40].copy_from_slice(&self.recurrent_weight.to_le_bytes());
        bytes[40..48].copy_from_slice(&self.bias.to_le_bytes());
        Ok(bytes)
    }

    /// Decode exactly one complete checkpoint.
    pub fn decode(bytes: &[u8]) -> Result<Self, CheckpointError> {
        let bytes: &[u8; CHECKPOINT_BYTES] =
            bytes.try_into().map_err(|_| CheckpointError::Length)?;
        if &bytes[..8] != MAGIC || bytes[8] != VERSION || bytes[10..12] != [0, 0] {
            return Err(CheckpointError::Header);
        }
        let activation = match bytes[9] {
            0 => Activation::Linear,
            1 => Activation::Sigmoid,
            2 => Activation::Tanh,
            3 => Activation::Relu,
            _ => return Err(CheckpointError::Header),
        };
        // Length was checked once; all field offsets are within the fixed record.
        let value = |offset: usize| f64::from_le_bytes(*bytes[offset..].first_chunk().unwrap());
        let record = Self {
            activation,
            sequence_steps: u32::from_le_bytes(bytes[12..16].try_into().unwrap()),
            updates: u64::from_le_bytes(bytes[16..24].try_into().unwrap()),
            input_weight: value(24),
            recurrent_weight: value(32),
            bias: value(40),
        };
        record.validate()?;
        Ok(record)
    }

    /// Read a complete record through a caller-supplied reader.
    ///
    /// A source error leaves any consumed bytes with the reader. Reopen or
    /// rewind the source to retry. A successful read verifies EOF.
    pub fn read_from(reader: &mut (impl Read + ?Sized)) -> Result<Self, CheckpointError> {
        let mut bytes = [0; CHECKPOINT_BYTES + 1];
        let mut used = 0;
        while used < bytes.len() {
            let available = &mut bytes[used..];
            let count = reader
                .read(available)
                .map_err(|error| CheckpointError::Read(error.kind()))?;
            if count > available.len() {
                return Err(CheckpointError::Read(io::ErrorKind::InvalidData));
            }
            if count == 0 {
                return Self::decode(&bytes[..used]);
            }
            used += count;
        }
        Err(CheckpointError::Length)
    }
}
