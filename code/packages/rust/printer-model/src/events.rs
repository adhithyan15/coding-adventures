//! The timed events a job owner publishes. This crate only names them: the
//! layer that owns a device stamps each [`DeviceSignal`](crate::DeviceSignal)
//! with the time and the device's key.

use mono_clock::Ticks;

use crate::{ConnectionKind, DeviceKind, FailureKind};

/// The longest [`DeviceKey`], in bytes.
pub const MAX_DEVICE_KEY: usize = 32;

/// Stable name of one device, used for queue lanes and events. 1 to 32 bytes,
/// assigned by the application. It may be derived from a serial number, so
/// `Debug` does not show it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DeviceKey {
    bytes: [u8; MAX_DEVICE_KEY],
    len: u8,
}

/// The key is empty or longer than [`MAX_DEVICE_KEY`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceKeyError;

impl DeviceKey {
    /// Checks and copies `key`.
    pub fn new(key: &[u8]) -> Result<DeviceKey, DeviceKeyError> {
        if key.is_empty() || key.len() > MAX_DEVICE_KEY {
            return Err(DeviceKeyError);
        }
        let mut bytes = [0; MAX_DEVICE_KEY];
        bytes[..key.len()].copy_from_slice(key);
        Ok(DeviceKey {
            bytes,
            len: key.len() as u8,
        })
    }

    /// The bytes. Think before logging them.
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..usize::from(self.len)]
    }
}

impl core::fmt::Debug for DeviceKey {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("<device>")
    }
}

/// The queue's number for one job.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct JobKey(pub u64);

/// Who or what said a job printed, or did not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfirmSource {
    /// The device's completion report.
    Device,
    /// A person looked.
    Person,
    /// The printed code was scanned.
    Scan,
    /// Another system.
    External,
    /// Nobody: the submitter opted in to assume it.
    Assumed,
}

/// What happened to a job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobKind {
    Queued,
    Held,
    Assigned,
    Started,
    PageDone(u32),
    Printed,
    Sent,
    AwaitingConfirmation,
    Confirmed(ConfirmSource),
    ConfirmedNotPrinted(ConfirmSource),
    Failed(FailureKind),
    InDoubt,
    Resolved,
    Cancelled,
}

/// One event, ready to publish.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)] // a status frame is inline on purpose
pub enum PrintEvent {
    /// A device came or went.
    Connection {
        device: DeviceKey,
        at: Ticks,
        kind: ConnectionKind,
    },
    /// A device's status changed.
    Device {
        device: DeviceKey,
        at: Ticks,
        kind: DeviceKind,
    },
    /// A job moved on.
    Job {
        job: JobKey,
        device: Option<DeviceKey>,
        at: Ticks,
        kind: JobKind,
    },
}
