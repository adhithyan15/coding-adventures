//! The state of a job that has passed preflight.

use mono_clock::Ticks;
use printer_model::{DeviceJob, JobTag};

/// Where a running job is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Phase {
    /// Writing chunks.
    Sending,
    /// A page is out; waiting for the printer's report of it.
    Awaiting {
        page: u32,
        copy: u16,
        /// No page follows.
        last: bool,
        /// "Completed" has arrived.
        done: bool,
        deadline: Ticks,
        polls: u32,
        extensions: u8,
    },
}

pub(crate) struct Run<E, V> {
    /// The job preflight passed. No other is read from.
    pub tag: JobTag,
    pub encoder: E,
    /// The gate: every chunk passes it before it is written.
    pub validator: V,
    pub phase: Phase,
    /// The caller's limit, if any.
    pub caller_limit: Ticks,
    /// The end of the whole job: the caller's limit, and from the first byte
    /// also the configured one.
    pub limit: Ticks,
    /// Set just before the first write: the point of no return.
    pub effect_started: bool,
    pub bytes_accepted: u64,
    pub pages_completed: u32,
    /// Page ends written, and how many there will be.
    pub page_ends: u32,
    pub total_pages: u32,
    /// Whether the printer is expected to report completion.
    pub reported: bool,
}

impl<E, V> Run<E, V> {
    /// Whether `job` is the one preflight passed. Two jobs under one tag
    /// cannot be told apart.
    pub(crate) fn is_for(&self, job: &dyn DeviceJob) -> bool {
        *job.tag() == self.tag || flawed!(other_job_accepted)
    }

    /// The printer has reported every page complete.
    pub(crate) fn all_confirmed(&self) -> bool {
        self.reported && self.pages_completed == self.total_pages
    }
}
