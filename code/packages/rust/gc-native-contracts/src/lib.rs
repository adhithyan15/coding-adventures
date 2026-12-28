//! Portable contracts for providers of stopped native stack information.
#![deny(unsafe_op_in_unsafe_fn)]

pub struct FrameLink {
    pub caller_fp: usize,
    pub return_pc: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FrameUnavailable;

/// Decode one frame in the stopped thread. Offsets are byte offsets from its
/// cursor. The reader refuses words outside the trusted stack bounds. The
/// adapter reports a failure when it cannot describe the caller.
pub trait FrameDecoder {
    fn decode(
        &self,
        read_word: &mut dyn FnMut(usize) -> Option<usize>,
    ) -> Result<FrameLink, FrameUnavailable>;
}

/// The supported adapters use a linked frame record. Each adapter declares
/// the offsets its trampoline and code generator agree on.
pub struct LinkedFrameDecoder {
    caller_fp_offset: usize,
    return_pc_offset: usize,
}

impl LinkedFrameDecoder {
    pub const fn new(caller_fp_offset: usize, return_pc_offset: usize) -> Self {
        Self {
            caller_fp_offset,
            return_pc_offset,
        }
    }
}

impl FrameDecoder for LinkedFrameDecoder {
    fn decode(
        &self,
        read_word: &mut dyn FnMut(usize) -> Option<usize>,
    ) -> Result<FrameLink, FrameUnavailable> {
        let caller_fp = read_word(self.caller_fp_offset).ok_or(FrameUnavailable)?;
        let return_pc = read_word(self.return_pc_offset).ok_or(FrameUnavailable)?;
        Ok(FrameLink {
            caller_fp,
            return_pc,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StackBoundsError {
    Unavailable,
    InvalidRange,
}

pub struct StackBounds {
    low: usize,
    high: usize,
}

impl StackBounds {
    pub fn new(low: usize, high: usize) -> Result<Self, StackBoundsError> {
        if low == 0 || low >= high {
            return Err(StackBoundsError::InvalidRange);
        }
        Ok(Self { low, high })
    }

    pub fn into_range(self) -> core::ops::Range<usize> {
        self.low..self.high
    }
}

/// Supplies the readable upper stack boundary for a captured SP.
///
/// # Safety
/// Bounds must refer to the current stopped thread. From a genuine live SP
/// within the reported bounds, every byte up to the high bound must be
/// readable for the duration of this synchronous collection.
pub unsafe trait StackBoundsSource {
    fn current_thread_stack(&self) -> Result<StackBounds, StackBoundsError>;
}
