//! Fail-or-delegate faults for the native GC adapter contract tests.
#![forbid(unsafe_code)]

use core::cell::Cell;
use core::num::NonZeroUsize;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SeamId {
    StackBounds,
    FrameDecode,
}

pub struct FailNth {
    seam: SeamId,
    remaining: Cell<usize>,
}

impl FailNth {
    pub fn new(seam: SeamId, nth: NonZeroUsize) -> Self {
        Self {
            seam,
            remaining: Cell::new(nth.get()),
        }
    }

    /// Deliver the fault once at the chosen seam. Every other call delegates.
    pub fn call<T, E>(
        &self,
        seam: SeamId,
        fault: E,
        delegate: impl FnOnce() -> Result<T, E>,
    ) -> Result<T, E> {
        if seam != self.seam {
            return delegate();
        }
        let remaining = self.remaining.get();
        self.remaining.set(remaining.saturating_sub(1));
        if remaining == 1 {
            Err(fault)
        } else {
            delegate()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_selected_call_at_the_selected_seam_fails() {
        let plan = FailNth::new(SeamId::FrameDecode, 2.try_into().unwrap());
        let call = |seam| plan.call(seam, "decode failed", || Ok("delegate"));
        assert_eq!(call(SeamId::FrameDecode), Ok("delegate"));
        assert_eq!(call(SeamId::StackBounds), Ok("delegate"));
        assert_eq!(call(SeamId::FrameDecode), Err("decode failed"));
        assert_eq!(call(SeamId::FrameDecode), Ok("delegate"));
    }
}
