//! Common status, modelled on IPP `printer-state` and `printer-state-reasons`,
//! with the vendor's own bytes kept unchanged beside it.

use alloc::vec::Vec;

use print_media::Media;

/// The most reasons one status lists.
pub const MAX_REASONS: usize = 16;

/// What the device is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeviceState {
    /// Waiting for work.
    Idle,
    /// Working on something.
    Processing,
    /// Unable to go on without help.
    Stopped,
    /// It has not said.
    #[default]
    Unknown,
}

/// How bad a reason is. The order matters: the worst wins.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// For information.
    Report,
    /// Still works.
    Warning,
    /// Stops work.
    Error,
}

/// Why the device is as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ReasonKind {
    /// Nothing loaded.
    MediaEmpty,
    /// The roll or stock ran out.
    MediaEnd,
    /// Running low.
    MediaLow,
    /// Media cannot be fed.
    MediaJam,
    /// The wrong media.
    MediaMismatch,
    /// A cover is open.
    CoverOpen,
    /// The cutter failed or jammed.
    CutterFault,
    /// Ink or toner is gone.
    MarkerEmpty,
    /// Ink or toner is low.
    MarkerLow,
    /// The head is too hot.
    Overheated,
    /// Cooling down.
    Cooling,
    /// The input buffer overflowed.
    BufferFull,
    /// Off or asleep.
    PoweredOff,
    /// Paused by someone.
    Paused,
    /// The device or the link reports communication trouble.
    CommunicationError,
    /// System, fan, supply and the like.
    HardwareFault,
    /// Held by another user.
    Busy,
    /// Anything else. An unknown vendor error bit maps here as an `Error`, so
    /// that an unexpected condition still stops a job.
    Other,
}

impl ReasonKind {
    /// Every kind, in order.
    pub const ALL: [ReasonKind; 18] = [
        ReasonKind::MediaEmpty,
        ReasonKind::MediaEnd,
        ReasonKind::MediaLow,
        ReasonKind::MediaJam,
        ReasonKind::MediaMismatch,
        ReasonKind::CoverOpen,
        ReasonKind::CutterFault,
        ReasonKind::MarkerEmpty,
        ReasonKind::MarkerLow,
        ReasonKind::Overheated,
        ReasonKind::Cooling,
        ReasonKind::BufferFull,
        ReasonKind::PoweredOff,
        ReasonKind::Paused,
        ReasonKind::CommunicationError,
        ReasonKind::HardwareFault,
        ReasonKind::Busy,
        ReasonKind::Other,
    ];
}

/// One reason and how bad it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reason {
    /// What.
    pub kind: ReasonKind,
    /// How bad.
    pub severity: Severity,
}

/// At most [`MAX_REASONS`] reasons, one per kind, the highest severity winning.
///
/// Kept sorted by kind, so two lists with the same content are equal however
/// they were built. When there is no room the least severe entry gives way and
/// [`ReasonList::overflowed`] stays set: a list that lost something must never
/// look healthy.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReasonList {
    items: Vec<Reason>,
    overflowed: bool,
}

impl ReasonList {
    /// An empty list.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a reason, merging with an entry of the same kind.
    pub fn insert(&mut self, reason: Reason) {
        match self.items.binary_search_by_key(&reason.kind, |r| r.kind) {
            Ok(i) => {
                let held = &mut self.items[i].severity;
                *held = if flawed!(last_severity_wins) {
                    reason.severity
                } else {
                    (*held).max(reason.severity)
                };
            }
            Err(at) if self.items.len() < MAX_REASONS => self.items.insert(at, reason),
            Err(_) => {
                self.overflowed = true;
                let mildest = (0..self.items.len()).min_by_key(|&i| self.items[i].severity);
                if let Some(i) = mildest.filter(|&i| self.items[i].severity < reason.severity) {
                    self.items.remove(i);
                    let at = self.items.partition_point(|r| r.kind < reason.kind);
                    self.items.insert(at, reason);
                }
            }
        }
    }

    /// Removes a kind, if listed.
    pub fn remove(&mut self, kind: ReasonKind) {
        self.items.retain(|r| r.kind != kind);
    }

    /// The reasons, ordered by kind.
    pub fn as_slice(&self) -> &[Reason] {
        &self.items
    }

    /// The severity listed for `kind`.
    pub fn severity(&self, kind: ReasonKind) -> Option<Severity> {
        self.items
            .iter()
            .find(|r| r.kind == kind)
            .map(|r| r.severity)
    }

    /// Was a reason left out for lack of room?
    pub fn overflowed(&self) -> bool {
        self.overflowed
    }
}

/// Up to `N` bytes, stored inline.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct BoundedBytes<const N: usize> {
    bytes: [u8; N],
    len: usize,
}

impl<const N: usize> BoundedBytes<N> {
    /// Copies the first `N` bytes of `data`; the flag says whether any were cut.
    pub fn truncating(data: &[u8]) -> (Self, bool) {
        let len = data.len().min(N);
        let mut bytes = [0; N];
        bytes[..len].copy_from_slice(&data[..len]);
        (BoundedBytes { bytes, len }, data.len() > N)
    }

    /// The bytes held.
    pub fn as_slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl<const N: usize> Default for BoundedBytes<N> {
    fn default() -> Self {
        Self::truncating(&[]).0
    }
}

impl<const N: usize> core::fmt::Debug for BoundedBytes<N> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        self.as_slice().fmt(f)
    }
}

/// The dialect's own reply, undecoded, so that nothing is lost in translation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VendorStatus {
    /// Which dialect produced the bytes.
    pub dialect: &'static str,
    /// The frame or frames, unchanged.
    pub raw: BoundedBytes<256>,
    /// Some bytes did not fit.
    pub truncated: bool,
}

impl VendorStatus {
    /// Keeps the first 256 bytes of `frame`.
    pub fn new(dialect: &'static str, frame: &[u8]) -> Self {
        let (raw, truncated) = BoundedBytes::truncating(frame);
        VendorStatus {
            dialect,
            raw,
            truncated,
        }
    }
}

/// A device's full current status.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrinterStatus {
    /// What it is doing.
    pub state: DeviceState,
    /// Why.
    pub reasons: ReasonList,
    /// What is in it, if it says.
    pub loaded_media: Option<Media>,
    /// Its own words.
    pub vendor: VendorStatus,
}

impl PrinterStatus {
    /// Any `Error` reason, or a list that overflowed.
    pub fn has_error(&self) -> bool {
        self.reasons.overflowed()
            || self
                .reasons
                .as_slice()
                .iter()
                .any(|r| r.severity == Severity::Error)
    }

    /// Applies one change from [`diff_status`]. Applying all of them, in
    /// order, to the old status gives the new one.
    pub fn apply(&mut self, change: &DeviceKind) {
        match change {
            DeviceKind::StatusChanged { to, .. } => self.state = *to,
            DeviceKind::ReasonRaised(r) => {
                // Removed first, so that a severity can also go down.
                self.reasons.remove(r.kind);
                self.reasons.insert(*r);
            }
            DeviceKind::ReasonCleared(kind) => self.reasons.remove(*kind),
            DeviceKind::MediaChanged(media) => self.loaded_media = media.clone(),
            DeviceKind::VendorFrame(vendor) => self.vendor = *vendor,
            DeviceKind::ReasonsOverflowed(overflowed) => self.reasons.overflowed = *overflowed,
        }
    }

    /// Idle, with no error. `Unknown` is not ready.
    pub fn is_ready(&self) -> bool {
        self.state == DeviceState::Idle && !self.has_error()
    }
}

/// One change between two statuses.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)] // the frame is inline on purpose: no allocation per event
pub enum DeviceKind {
    /// The state changed.
    StatusChanged {
        /// Before.
        from: DeviceState,
        /// After.
        to: DeviceState,
    },
    /// A reason appeared or its severity changed.
    ReasonRaised(Reason),
    /// A reason went away.
    ReasonCleared(ReasonKind),
    /// The loaded media changed.
    MediaChanged(Option<Media>),
    /// The vendor's own bytes changed.
    VendorFrame(VendorStatus),
    /// The reason list started, or stopped, leaving reasons out.
    ReasonsOverflowed(bool),
}

/// The changes that turn `old` into `new`. Equal statuses give none.
pub fn diff_status(old: &PrinterStatus, new: &PrinterStatus) -> Vec<DeviceKind> {
    let mut out = Vec::new();
    if old.state != new.state {
        out.push(DeviceKind::StatusChanged {
            from: old.state,
            to: new.state,
        });
    }
    // Cleared first: with a full list, applying in order never overflows.
    for r in old.reasons.as_slice() {
        if new.reasons.severity(r.kind).is_none() && !flawed!(no_cleared) {
            out.push(DeviceKind::ReasonCleared(r.kind));
        }
    }
    for &r in new.reasons.as_slice() {
        if old.reasons.severity(r.kind) != Some(r.severity) {
            out.push(DeviceKind::ReasonRaised(r));
        }
    }
    // After the raises: it has the last word on the flag.
    if old.reasons.overflowed() != new.reasons.overflowed() && !flawed!(no_overflow_change) {
        out.push(DeviceKind::ReasonsOverflowed(new.reasons.overflowed()));
    }
    if old.loaded_media != new.loaded_media {
        out.push(DeviceKind::MediaChanged(new.loaded_media.clone()));
    }
    if old.vendor != new.vendor {
        out.push(DeviceKind::VendorFrame(new.vendor));
    }
    out
}
