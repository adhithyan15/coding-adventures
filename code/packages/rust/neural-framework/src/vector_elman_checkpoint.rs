//! Data-only vector Elman V1 checkpoints from the fixed tanh CPU profile.

use super::MAX_STEP;
use std::fmt;
use std::io::{self, Read};

const MAGIC: &[u8; 8] = b"NVELMVEC";
const VERSION: u8 = 1;
const HEADER_BYTES: usize = 24;
const MAX_SEQUENCE_LENGTH: u16 = 64;
const MAX_STATE_WIDTH: u16 = 16;

/// Byte limit for one complete vector Elman V1 record.
pub const MAX_RECORD_BYTES: usize = record_size(MAX_STATE_WIDTH as usize);

const fn record_size(width: usize) -> usize {
    HEADER_BYTES + 8 * width * (width + 2)
}

/// Closed errors for a vector Elman checkpoint. Reader text and input bytes
/// are excluded so a failed transfer does not expose the record contents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VectorElmanCheckpointError {
    /// The record is truncated, oversized, or contains trailing bytes.
    Length,
    /// The magic, wire version, or reserved bytes are invalid.
    Header,
    /// The sequence length or hidden width is outside the V1 bounds.
    Dimensions,
    /// The SGD cursor exceeds the portable safe-integer bound.
    Step,
    /// A model parameter is not finite.
    Parameters,
    /// A transfer failed or the reader supplied an impossible byte count.
    Read(io::ErrorKind),
}

impl fmt::Display for VectorElmanCheckpointError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(output, "vector Elman checkpoint {self:?}")
    }
}

impl std::error::Error for VectorElmanCheckpointError {}

/// Validated immutable parameters and SGD cursor for one fixed-shape encoder.
#[derive(Clone, Debug)]
pub struct VectorElmanCheckpoint {
    sequence_length: u16,
    width: u16,
    step: u64,
    // Store the validated numeric words in wire order. The immutable
    // accessors can borrow their ranges without another copy or reshaping.
    parameters: Vec<f64>,
}

impl VectorElmanCheckpoint {
    /// Number of recurrent steps in one input example.
    pub fn sequence_length(&self) -> usize {
        usize::from(self.sequence_length)
    }

    /// Number of coordinates in one hidden state.
    pub fn state_width(&self) -> usize {
        usize::from(self.width)
    }

    /// Committed SGD updates, usable as the caller's next-example cursor.
    pub fn step(&self) -> u64 {
        self.step
    }

    /// One input weight per state coordinate.
    pub fn input_weights(&self) -> &[f64] {
        &self.parameters[..self.state_width()]
    }

    /// Row-major recurrence weights, indexed by source then destination.
    pub fn recurrent_weights(&self) -> &[f64] {
        let width = self.state_width();
        &self.parameters[width..width + width * width]
    }

    /// One bias per state coordinate.
    pub fn biases(&self) -> &[f64] {
        &self.parameters[self.parameters.len() - self.state_width()..]
    }

    /// Decode exactly one complete, finite V1 record into owned storage.
    pub fn decode(bytes: &[u8]) -> Result<Self, VectorElmanCheckpointError> {
        use VectorElmanCheckpointError as Error;
        if !(HEADER_BYTES..=MAX_RECORD_BYTES).contains(&bytes.len()) {
            return Err(Error::Length);
        }
        let (header, payload) = bytes.split_at(HEADER_BYTES);
        if &header[..8] != MAGIC || header[8] != VERSION || header[9..12] != [0, 0, 0] {
            return Err(Error::Header);
        }
        let sequence_length = u16::from_le_bytes([header[12], header[13]]);
        let width = u16::from_le_bytes([header[14], header[15]]);
        if !(1..=MAX_SEQUENCE_LENGTH).contains(&sequence_length)
            || !(1..=MAX_STATE_WIDTH).contains(&width)
        {
            return Err(Error::Dimensions);
        }
        let step = u64::from_le_bytes(header[16..24].try_into().expect("fixed V1 header"));
        if step > MAX_STEP {
            return Err(Error::Step);
        }
        if bytes.len() != record_size(usize::from(width)) {
            return Err(Error::Length);
        }

        // Header and exact extent are established before allocating. Every
        // chunk here is one complete binary64 word in the admitted payload.
        let mut parameters = Vec::with_capacity(payload.len() / 8);
        for word in payload.chunks_exact(8) {
            let value = f64::from_le_bytes(word.try_into().expect("complete V1 word"));
            if !value.is_finite() {
                return Err(Error::Parameters);
            }
            parameters.push(value);
        }
        Ok(Self {
            sequence_length,
            width,
            step,
            parameters,
        })
    }

    /// Read at most 2,329 bytes, requiring EOF for a successful decode.
    /// On failure, reopen or rewind the owned source before retrying.
    pub fn read_from(
        reader: &mut (impl Read + ?Sized),
    ) -> Result<Self, VectorElmanCheckpointError> {
        let mut buffer = [0; MAX_RECORD_BYTES + 1];
        let mut used = 0;
        while used < buffer.len() {
            let available = &mut buffer[used..];
            let count = reader
                .read(available)
                .map_err(|error| VectorElmanCheckpointError::Read(error.kind()))?;
            if count > available.len() {
                return Err(VectorElmanCheckpointError::Read(io::ErrorKind::InvalidData));
            }
            if count == 0 {
                return Self::decode(&buffer[..used]);
            }
            used += count;
        }
        Err(VectorElmanCheckpointError::Length)
    }

    /// Serialize the validated snapshot into canonical little-endian V1 bytes.
    pub fn encode(&self) -> Vec<u8> {
        let mut data = Vec::with_capacity(record_size(self.state_width()));
        data.extend_from_slice(MAGIC);
        data.extend_from_slice(&[VERSION, 0, 0, 0]);
        data.extend_from_slice(&self.sequence_length.to_le_bytes());
        data.extend_from_slice(&self.width.to_le_bytes());
        data.extend_from_slice(&self.step.to_le_bytes());
        for word in &self.parameters {
            data.extend_from_slice(&word.to_le_bytes());
        }
        data
    }
}
