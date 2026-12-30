//! Bound the work and resources held by one asynchronous recording.

const MAX_PASSES: usize = 64;
const MAX_RETIRED_BYTES: usize = 64 * 1024 * 1024;
const MAX_RETIRED_ALLOCATIONS: usize = 256;

pub(super) trait Batch {
    type Error;

    fn finish(self) -> Result<(), Self::Error>;
}

pub(super) struct Submissions<B> {
    current: Option<B>,
    passes: usize,
    retired_bytes: usize,
    retired_allocations: usize,
    completed: usize,
}

impl<B> Default for Submissions<B> {
    fn default() -> Self {
        Self {
            current: None,
            passes: 0,
            retired_bytes: 0,
            retired_allocations: 0,
            completed: 0,
        }
    }
}

impl<B: Batch> Submissions<B> {
    pub(super) fn encode(
        &mut self,
        begin: impl FnOnce() -> Result<B, B::Error>,
        record: impl FnOnce(&mut B) -> Result<(), B::Error>,
    ) -> Result<(), B::Error> {
        if self.passes == MAX_PASSES {
            self.finish()?;
        }
        let result = match self.current.as_mut() {
            Some(batch) => record(batch),
            None => record(self.current.insert(begin()?)),
        };
        if let Err(error) = result {
            *self = Self::default();
            return Err(error);
        }
        self.passes += 1;
        Ok(())
    }

    // A command buffer may still hold the removed physical allocation.
    // Counting every retired buffer bounds storage even when some were never bound.
    pub(super) fn retire(&mut self, bytes: usize) -> Result<(), B::Error> {
        if self.current.is_none() {
            return Ok(());
        }
        let retired = self.retired_bytes.saturating_add(bytes);
        if retired > MAX_RETIRED_BYTES || self.retired_allocations == MAX_RETIRED_ALLOCATIONS {
            self.finish()
        } else {
            self.retired_bytes = retired;
            self.retired_allocations += 1;
            Ok(())
        }
    }

    #[cfg(target_vendor = "apple")]
    pub(super) fn completed(&self) -> usize {
        self.completed
    }

    pub(super) fn finish(&mut self) -> Result<(), B::Error> {
        self.passes = 0;
        self.retired_bytes = 0;
        self.retired_allocations = 0;
        if let Some(batch) = self.current.take() {
            batch.finish()?;
            self.completed += 1;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
