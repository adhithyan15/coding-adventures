//! The port a radio stack drives. **Provisional.**
//!
//! RAD02 specifies `Ieee802154RadioPort` and names `Wifi80211Port`, but their
//! crates and types do not exist yet. This is the smallest pulled port the air
//! needs, shaped after RAD02 section 5: no callbacks, one frame outstanding,
//! exactly one `TxDone` for each accepted frame, a short buffer loses nothing
//! and overflow is counted. It will be replaced by adapters implementing the
//! real traits.

use crate::air::{Air, DeviceId};
use crate::{AirError, Channel};

/// What a radio has to tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RadioEvent {
    /// A frame of `len` bytes is in the buffer.
    Received {
        /// Its length.
        len: usize,
        /// Received level, hundredths of a dBm.
        rssi: i32,
        /// Whether the frame check sequence was good.
        fcs_ok: bool,
    },
    /// The frame has left the antenna. It says nothing about reception.
    TxDone {
        /// The number `transmit` gave.
        id: u64,
    },
    /// An alarm of this device's clock.
    Alarm {
        /// The deadline it was set for, in the device's microseconds.
        deadline_us: u64,
    },
    /// Frames were lost because the queue was full.
    Overflow {
        /// How many.
        dropped: u32,
    },
}

/// The provisional radio port.
pub trait FrameRadioPort {
    /// Tune, or switch off with `None`. Switching off loses what was queued.
    fn set_channel(&mut self, channel: Option<Channel>) -> Result<(), AirError>;
    /// Put a frame on the air now.
    fn transmit(&mut self, frame: &[u8]) -> Result<u64, AirError>;
    /// Whether the power on the channel is below the clear-channel threshold.
    fn channel_clear(&mut self) -> Result<bool, AirError>;
    /// This device's clock, in microseconds. It never goes back.
    fn now_us(&mut self) -> Result<u64, AirError>;
    /// Ask for an `Alarm` when the device clock reaches `deadline_us`.
    fn set_alarm(&mut self, deadline_us: u64) -> Result<(), AirError>;
    /// The oldest event, copying a received frame into `buf`.
    fn next_event(&mut self, buf: &mut [u8]) -> Result<Option<RadioEvent>, AirError>;
}

/// One device's port into an [`Air`].
pub struct Port<'a> {
    pub(crate) air: &'a mut Air,
    pub(crate) device: DeviceId,
}

impl FrameRadioPort for Port<'_> {
    fn set_channel(&mut self, channel: Option<Channel>) -> Result<(), AirError> {
        self.air.set_channel(self.device, channel)
    }

    fn transmit(&mut self, frame: &[u8]) -> Result<u64, AirError> {
        self.air.transmit(self.device, frame)
    }

    fn channel_clear(&mut self) -> Result<bool, AirError> {
        self.air.channel_clear(self.device)
    }

    fn now_us(&mut self) -> Result<u64, AirError> {
        self.air.local_us(self.device)
    }

    fn set_alarm(&mut self, deadline_us: u64) -> Result<(), AirError> {
        self.air.set_alarm(self.device, deadline_us)
    }

    fn next_event(&mut self, buf: &mut [u8]) -> Result<Option<RadioEvent>, AirError> {
        self.air.next_event(self.device, buf)
    }
}
