//! Owned packed ingress bound to one selected Metal device.

use std::{ffi::c_void, fmt, slice};

use objc_bridge::{msg, msg_ptr, msg_usize, retain, Id};

use super::{
    AutoRelease, MetalBuffer, MetalCommandQueue, MetalComputePipeline, MetalDevice,
    SubmittedMetalCommand,
};
use crate::{MetalCommandError, MetalError};

#[repr(C)]
#[derive(Default)]
struct NativeStatus {
    callbacks: u32,
    matching_callback: u32,
    unmap_attempts: u32,
    released: u32,
    unmap_error: i32,
}

extern "C" {
    fn nv_owned_page_size() -> usize;
    fn nv_owned_page_create(bytes: usize) -> Id;
    fn nv_owned_page_contents(record: Id) -> *mut c_void;
    fn nv_owned_page_import(device: Id, record: Id) -> Id;
    fn nv_owned_page_cancel(record: Id);
    fn nv_owned_page_snapshot(record: Id, status: *mut NativeStatus);
}

/// Encoding of the packed little-endian words in one ingress page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackedWeightFormat {
    Fp16,
    Bf16,
}

#[derive(Debug)]
pub enum MetalPageError {
    LogicalExtent,
    PageBudget,
    SlotOccupied,
    GenerationExhausted,
    StaleGeneration,
    PageAllocation,
    ImportRefused,
    ImportUnsettled { generation: u64 },
    NativeAliasMismatch { generation: u64 },
    DestinationExtent,
    WrongDevice,
    DestinationAliasesInput,
    CommandState,
    ReleasePending,
    Metal(MetalError),
    Command(MetalCommandError),
}

impl fmt::Display for MetalPageError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "owned Metal page: {self:?}")
    }
}

impl std::error::Error for MetalPageError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetalPageRelease {
    Live,
    Pending,
    Released,
    CallbackMismatch,
    UnmapFailed(i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MetalPageSnapshot {
    pub generation: u64,
    pub logical_bytes: usize,
    pub page_bytes: usize,
    pub charged_bytes: usize,
    pub release: MetalPageRelease,
    pub callbacks: u32,
    pub unmap_attempts: u32,
}

/// Observation of the widening command belonging to one live generation.
pub enum MetalPagePoll {
    /// The observed native status did not establish a terminal outcome.
    Pending { native_status: u64 },
    /// Successful completion returns the original destination exactly once.
    Ready(MetalBuffer),
}

enum CommandUse {
    Fresh,
    Pending(PendingWiden),
    Succeeded,
    Failed,
}

struct PendingWiden {
    command: SubmittedMetalCommand,
    output: MetalBuffer,
    _queue: AutoRelease,
}

struct ImportedPage {
    buffer: Option<MetalBuffer>,
    record: AutoRelease,
    generation: u64,
    logical_bytes: usize,
    command: CommandUse,
}

impl ImportedPage {
    fn observe_widen(
        &mut self,
        observe: impl FnOnce(&SubmittedMetalCommand) -> u64,
    ) -> Result<MetalPagePoll, MetalPageError> {
        const ERROR: u64 = 5; // MTLCommandBufferStatusError
        let CommandUse::Pending(pending) = &self.command else {
            return Err(MetalPageError::CommandState);
        };
        // Inspect while the complete pending bundle still belongs to the slot.
        let status = observe(&pending.command);
        let settled = match status {
            SubmittedMetalCommand::COMPLETED => CommandUse::Succeeded,
            ERROR => CommandUse::Failed,
            native_status => return Ok(MetalPagePoll::Pending { native_status }),
        };
        let CommandUse::Pending(pending) = std::mem::replace(&mut self.command, settled) else {
            unreachable!("only a pending command can settle");
        };
        if status == ERROR {
            return Err(MetalPageError::Command(
                MetalCommandError::CompletionStatus(status),
            ));
        }
        Ok(MetalPagePoll::Ready(pending.output))
    }

    fn snapshot(&self, page_bytes: usize) -> MetalPageSnapshot {
        let mut status = NativeStatus::default();
        // The owned record has the exact matching C layout. The native
        // snapshot copies its state under the same lock as the deallocator.
        unsafe { nv_owned_page_snapshot(self.record.0, &mut status) };
        let release = if status.released != 0 {
            MetalPageRelease::Released
        } else if status.unmap_error != 0 {
            MetalPageRelease::UnmapFailed(status.unmap_error)
        } else if status.callbacks != 0 && status.matching_callback == 0 {
            MetalPageRelease::CallbackMismatch
        } else if self.buffer.is_some() {
            MetalPageRelease::Live
        } else {
            MetalPageRelease::Pending
        };
        MetalPageSnapshot {
            generation: self.generation,
            logical_bytes: self.logical_bytes,
            page_bytes,
            charged_bytes: if release == MetalPageRelease::Released {
                0
            } else {
                page_bytes
            },
            release,
            callbacks: status.callbacks,
            unmap_attempts: status.unmap_attempts,
        }
    }
}

/// One caller-budgeted page slot. Keep the owner until its receipt is settled.
/// Dropping the owner cannot unmap storage while Metal still owns its buffer.
pub struct MetalPageIngress<'device> {
    device: &'device MetalDevice,
    available_page_bytes: usize,
    latest_generation: u64,
    page: Option<ImportedPage>,
    fp16: Option<MetalComputePipeline>,
    bf16: Option<MetalComputePipeline>,
}

impl<'device> MetalPageIngress<'device> {
    pub fn new(device: &'device MetalDevice, available_page_bytes: usize) -> Self {
        Self {
            device,
            available_page_bytes,
            latest_generation: 0,
            page: None,
            fp16: None,
            bf16: None,
        }
    }

    pub fn page_bytes() -> usize {
        // The shim queries the runtime macOS page size.
        unsafe { nv_owned_page_size() }
    }

    /// Fill the logical prefix of a fresh page before making it GPU-visible.
    pub fn import(
        &mut self,
        logical_bytes: usize,
        fill: impl FnOnce(&mut [u8]),
    ) -> Result<u64, MetalPageError> {
        self.import_with(logical_bytes, fill, |device, record| unsafe {
            nv_owned_page_import(device, record)
        })
    }

    fn import_with(
        &mut self,
        logical_bytes: usize,
        fill: impl FnOnce(&mut [u8]),
        make_buffer: impl FnOnce(Id, Id) -> Id,
    ) -> Result<u64, MetalPageError> {
        let page_bytes = Self::page_bytes();
        if logical_bytes == 0 || !logical_bytes.is_multiple_of(2) || logical_bytes > page_bytes {
            return Err(MetalPageError::LogicalExtent);
        }
        if self.page.is_some() {
            return Err(MetalPageError::SlotOccupied);
        }
        if page_bytes > self.available_page_bytes {
            return Err(MetalPageError::PageBudget);
        }
        let generation = self
            .latest_generation
            .checked_add(1)
            .ok_or(MetalPageError::GenerationExhausted)?;
        let raw = unsafe { nv_owned_page_create(page_bytes) };
        if raw.is_null() {
            return Err(MetalPageError::PageAllocation);
        }
        let record = AutoRelease(raw);
        let address = unsafe { nv_owned_page_contents(record.0) };
        // The record owns a fresh anonymous page. No Metal object exists
        // yet, and the fill callback cannot retain this borrow.
        fill(unsafe { slice::from_raw_parts_mut(address.cast(), logical_bytes) });

        self.latest_generation = generation;
        let buffer = make_buffer(self.device.device, record.0);
        let mut page = ImportedPage {
            buffer: None,
            record,
            generation,
            logical_bytes,
            command: CommandUse::Fresh,
        };
        if buffer.is_null() {
            unsafe { nv_owned_page_cancel(page.record.0) };
            if page.snapshot(page_bytes).release == MetalPageRelease::Released {
                return Err(MetalPageError::ImportRefused);
            }
            self.page = Some(page);
            return Err(MetalPageError::ImportUnsettled { generation });
        }

        let imported = MetalBuffer {
            buffer,
            len: page_bytes,
        };
        let aliases = unsafe {
            msg_usize!(buffer, "length") == page_bytes && msg_ptr!(buffer, "contents") == address
        };
        if !aliases {
            // A native object exists even though it cannot be used as input.
            // Release the reference and keep its actual settlement readable.
            drop(imported);
            self.page = Some(page);
            return Err(MetalPageError::NativeAliasMismatch { generation });
        }
        page.buffer = Some(imported);
        self.page = Some(page);
        Ok(generation)
    }

    /// Widen in one checked Metal command. The destination must hold exactly
    /// the expanded logical prefix and belong to this device. Ownership
    /// transfers on entry. The same buffer is returned only on success.
    /// After an indeterminate command status, use `poll_widen` with the
    /// same generation to observe the existing submission.
    pub fn widen(
        &mut self,
        queue: &MetalCommandQueue,
        generation: u64,
        format: PackedWeightFormat,
        output: MetalBuffer,
    ) -> Result<MetalBuffer, MetalPageError> {
        self.widen_with(
            queue,
            generation,
            format,
            output,
            SubmittedMetalCommand::wait_status,
        )
    }

    fn widen_with(
        &mut self,
        queue: &MetalCommandQueue,
        generation: u64,
        format: PackedWeightFormat,
        output: MetalBuffer,
        observe: impl FnOnce(&SubmittedMetalCommand) -> u64,
    ) -> Result<MetalBuffer, MetalPageError> {
        let page = self
            .page
            .as_mut()
            .filter(|page| page.generation == generation)
            .ok_or(MetalPageError::StaleGeneration)?;
        let narrow = page.buffer.as_ref().ok_or(MetalPageError::CommandState)?;
        if !matches!(page.command, CommandUse::Fresh) {
            return Err(MetalPageError::CommandState);
        }
        let elements = page.logical_bytes / 2;
        if elements.checked_mul(4) != Some(output.len()) {
            return Err(MetalPageError::DestinationExtent);
        }
        let count = u32::try_from(elements).map_err(|_| MetalPageError::LogicalExtent)?;
        unsafe {
            if msg!(queue.queue, "device") != self.device.device
                || msg!(output.buffer, "device") != self.device.device
            {
                return Err(MetalPageError::WrongDevice);
            }
            if narrow.buffer == output.buffer
                || msg_ptr!(narrow.buffer, "contents") == msg_ptr!(output.buffer, "contents")
            {
                return Err(MetalPageError::DestinationAliasesInput);
            }
        }

        let (cached, entry) = match format {
            PackedWeightFormat::Fp16 => (&mut self.fp16, "widen_owned_fp16"),
            PackedWeightFormat::Bf16 => (&mut self.bf16, "widen_owned_bf16"),
        };
        if cached.is_none() {
            let library = self
                .device
                .compile(include_str!("owned_page.metal"))
                .map_err(MetalPageError::Metal)?;
            let function = library.function(entry).map_err(MetalPageError::Metal)?;
            *cached = Some(
                self.device
                    .pipeline(&function)
                    .map_err(MetalPageError::Metal)?,
            );
        }
        let pipeline = cached.as_ref().expect("owned page pipeline initialized");
        let mut commands = queue.begin_commands().map_err(MetalPageError::Command)?;
        commands
            .encode_compute(|encoder| {
                encoder.set_pipeline(pipeline);
                encoder.set_buffer(narrow, 0);
                encoder.set_buffer(&output, 1);
                encoder.set_bytes(&count.to_le_bytes(), 2);
                encoder.dispatch_threads_1d(count, pipeline.preferred_threads_1d());
            })
            .map_err(MetalPageError::Command)?;
        // The page may observe this command after the caller's queue
        // borrow ends. Keep a native reference along with the submission.
        let queue = AutoRelease(unsafe { retain(queue.queue) });
        let command = commands.submit().map_err(MetalPageError::Command)?;
        page.command = CommandUse::Pending(PendingWiden {
            command,
            output,
            _queue: queue,
        });
        match page.observe_widen(observe)? {
            MetalPagePoll::Ready(output) => Ok(output),
            MetalPagePoll::Pending { native_status } => Err(MetalPageError::Command(
                MetalCommandError::CompletionStatus(native_status),
            )),
        }
    }

    /// Observe the original submission without starting or waiting for work.
    /// Returns `CommandState` before submission or after terminal settlement.
    pub fn poll_widen(&mut self, generation: u64) -> Result<MetalPagePoll, MetalPageError> {
        self.poll_widen_with(generation, SubmittedMetalCommand::status)
    }

    fn poll_widen_with(
        &mut self,
        generation: u64,
        observe: impl FnOnce(&SubmittedMetalCommand) -> u64,
    ) -> Result<MetalPagePoll, MetalPageError> {
        self.page
            .as_mut()
            .filter(|page| page.generation == generation)
            .ok_or(MetalPageError::StaleGeneration)?
            .observe_widen(observe)
    }

    /// Release the application reference and return the current receipt.
    /// Subsequent calls inspect the same generation without another release.
    pub fn retire(&mut self, generation: u64) -> Result<MetalPageSnapshot, MetalPageError> {
        let page = self
            .page
            .as_mut()
            .filter(|page| page.generation == generation)
            .ok_or(MetalPageError::StaleGeneration)?;
        if matches!(page.command, CommandUse::Pending(_)) {
            return Err(MetalPageError::CommandState);
        }
        drop(page.buffer.take());
        Ok(page.snapshot(Self::page_bytes()))
    }

    pub fn snapshot(&self, generation: u64) -> Result<MetalPageSnapshot, MetalPageError> {
        let page = self
            .page
            .as_ref()
            .filter(|page| page.generation == generation)
            .ok_or(MetalPageError::StaleGeneration)?;
        Ok(page.snapshot(Self::page_bytes()))
    }

    /// Recycle the slot only after the matching native callback and unmap.
    pub fn acknowledge(&mut self, generation: u64) -> Result<(), MetalPageError> {
        if self.snapshot(generation)?.release != MetalPageRelease::Released {
            return Err(MetalPageError::ReleasePending);
        }
        self.page = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
