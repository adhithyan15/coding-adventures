//! Serial-port transport for Board VM host clients.
//!
//! Ports opened with [`BoardSerialTransport::open`] honour their timeout even
//! when the board has stopped reading.
//!
//! An error from a send does **not** mean the request was not delivered. A
//! partial write leaves a truncated frame on the wire, and a timed-out flush
//! may leave a whole frame queued. Resynchronise (for a Board VM session,
//! `HELLO` with a fresh nonce) instead of retrying blindly.

use std::io::{Read, Write};
use std::time::Duration;

mod bounded;
pub mod console;
pub mod line;
pub mod sync;

use board_vm_client::{RawFrameTransport, TransportError};
use board_vm_stream::{StreamTransport, StreamTransportError};
pub use bounded::SerialWriteTimeout;
use serialport::SerialPortBuilder;
pub use serialport::{
    ClearBuffer, DataBits, FlowControl, Parity, SerialPort, SerialPortInfo, SerialPortType,
    StopBits, UsbPortInfo,
};

pub const DEFAULT_BAUD_RATE: u32 = 115_200;
pub const DEFAULT_TIMEOUT_MS: u64 = 1_000;
pub const ARDUINO_BOOTLOADER_TOUCH_BAUD_RATE: u32 = 1_200;
pub const ARDUINO_BOOTLOADER_TOUCH_TIMEOUT_MS: u64 = 250;
pub const ARDUINO_BOOTLOADER_TOUCH_DTR_HIGH_MS: u64 = 50;
pub const ARDUINO_BOOTLOADER_TOUCH_SETTLE_MS: u64 = 1_500;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SerialConfig {
    pub path: String,
    pub baud_rate: u32,
    pub timeout: Duration,
    pub data_bits: DataBits,
    pub flow_control: FlowControl,
    pub parity: Parity,
    pub stop_bits: StopBits,
    pub dtr_on_open: Option<bool>,
    pub clear_on_open: bool,
    pub settle_on_open: Duration,
}

impl SerialConfig {
    pub fn new(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            baud_rate: DEFAULT_BAUD_RATE,
            timeout: Duration::from_millis(DEFAULT_TIMEOUT_MS),
            data_bits: DataBits::Eight,
            flow_control: FlowControl::None,
            parity: Parity::None,
            stop_bits: StopBits::One,
            dtr_on_open: None,
            clear_on_open: false,
            settle_on_open: Duration::ZERO,
        }
    }

    pub fn baud_rate(mut self, baud_rate: u32) -> Self {
        self.baud_rate = baud_rate;
        self
    }

    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    pub fn data_bits(mut self, data_bits: DataBits) -> Self {
        self.data_bits = data_bits;
        self
    }

    pub fn flow_control(mut self, flow_control: FlowControl) -> Self {
        self.flow_control = flow_control;
        self
    }

    pub fn parity(mut self, parity: Parity) -> Self {
        self.parity = parity;
        self
    }

    pub fn stop_bits(mut self, stop_bits: StopBits) -> Self {
        self.stop_bits = stop_bits;
        self
    }

    pub fn dtr_on_open(mut self, dtr_on_open: bool) -> Self {
        self.dtr_on_open = Some(dtr_on_open);
        self
    }

    pub fn preserve_dtr_on_open(mut self) -> Self {
        self.dtr_on_open = None;
        self
    }

    pub fn clear_on_open(mut self, clear_on_open: bool) -> Self {
        self.clear_on_open = clear_on_open;
        self
    }

    pub fn settle_on_open(mut self, settle_on_open: Duration) -> Self {
        self.settle_on_open = settle_on_open;
        self
    }
}

#[derive(Debug)]
pub enum SerialTransportError {
    Open(serialport::Error),
    Configure(serialport::Error),
    Stream(StreamTransportError),
}

impl From<StreamTransportError> for SerialTransportError {
    fn from(value: StreamTransportError) -> Self {
        Self::Stream(value)
    }
}

pub struct BoardSerialTransport<S, const WIRE_BYTES: usize = 1024> {
    inner: StreamTransport<S, WIRE_BYTES>,
}

impl<S, const WIRE_BYTES: usize> BoardSerialTransport<S, WIRE_BYTES> {
    pub fn from_stream(stream: S) -> Self {
        Self {
            inner: StreamTransport::new(stream),
        }
    }

    pub fn into_inner(self) -> StreamTransport<S, WIRE_BYTES> {
        self.inner
    }

    pub fn stream_transport(&self) -> &StreamTransport<S, WIRE_BYTES> {
        &self.inner
    }

    pub fn stream_transport_mut(&mut self) -> &mut StreamTransport<S, WIRE_BYTES> {
        &mut self.inner
    }

    pub fn send_raw_frame(&mut self, raw_frame: &[u8]) -> Result<usize, SerialTransportError>
    where
        S: Write,
    {
        Ok(self.inner.send_raw_frame(raw_frame)?)
    }

    pub fn receive_raw_frame(&mut self, raw_out: &mut [u8]) -> Result<usize, SerialTransportError>
    where
        S: Read,
    {
        Ok(self.inner.receive_raw_frame(raw_out)?)
    }

    pub fn exchange_raw_frame_checked(
        &mut self,
        raw_request: &[u8],
        raw_response_out: &mut [u8],
    ) -> Result<usize, SerialTransportError>
    where
        S: Read + Write,
    {
        Ok(self
            .inner
            .exchange_raw_frame_checked(raw_request, raw_response_out)?)
    }
}

impl<const WIRE_BYTES: usize> BoardSerialTransport<Box<dyn SerialPort>, WIRE_BYTES> {
    pub fn open(config: &SerialConfig) -> Result<Self, SerialTransportError> {
        // Not `builder.open()`: that hands back a port whose writes can block
        // past the timeout. See `bounded` for the whole story.
        Self::open_with(config, bounded::open, std::thread::sleep)
    }

    /// [`Self::open`], with the two things it asks of the host passed in: the
    /// opening of the port and the settle pause.
    fn open_with(
        config: &SerialConfig,
        open_port: impl FnOnce(SerialPortBuilder, Duration) -> serialport::Result<Box<dyn SerialPort>>,
        pause: impl FnOnce(Duration),
    ) -> Result<Self, SerialTransportError> {
        let mut builder = serialport::new(&config.path, config.baud_rate)
            .timeout(config.timeout)
            .data_bits(config.data_bits)
            .flow_control(config.flow_control)
            .parity(config.parity)
            .stop_bits(config.stop_bits);

        if let Some(dtr_on_open) = config.dtr_on_open {
            builder = builder.dtr_on_open(dtr_on_open);
        }

        let port = open_port(builder, config.timeout).map_err(SerialTransportError::Open)?;
        if config.clear_on_open {
            port.clear(ClearBuffer::All)
                .map_err(SerialTransportError::Configure)?;
        }
        if !config.settle_on_open.is_zero() {
            pause(config.settle_on_open);
            if config.clear_on_open {
                port.clear(ClearBuffer::All)
                    .map_err(SerialTransportError::Configure)?;
            }
        }
        Ok(Self::from_stream(port))
    }
}

impl<S, const WIRE_BYTES: usize> RawFrameTransport for BoardSerialTransport<S, WIRE_BYTES>
where
    S: Read + Write,
{
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        response_out: &mut [u8],
    ) -> Result<usize, TransportError> {
        self.inner.exchange_raw_frame(request, response_out)
    }
}

pub fn available_ports() -> Result<Vec<SerialPortInfo>, serialport::Error> {
    serialport::available_ports()
}

pub fn touch_arduino_bootloader(path: &str) -> Result<(), serialport::Error> {
    touch_arduino_bootloader_with_timing(
        path,
        Duration::from_millis(ARDUINO_BOOTLOADER_TOUCH_TIMEOUT_MS),
        Duration::from_millis(ARDUINO_BOOTLOADER_TOUCH_SETTLE_MS),
    )
}

pub fn touch_arduino_bootloader_with_timing(
    path: &str,
    timeout: Duration,
    settle: Duration,
) -> Result<(), serialport::Error> {
    touch_with(
        serialport::new(path, ARDUINO_BOOTLOADER_TOUCH_BAUD_RATE)
            .timeout(timeout)
            .dtr_on_open(true),
        settle,
        |builder| builder.open(),
        std::thread::sleep,
    )
}

/// The bootloader touch: open at the reset speed with DTR high, hold, drop
/// DTR, close, then give the board time to come back as its bootloader. The
/// opening of the port and the pauses are passed in.
fn touch_with(
    builder: SerialPortBuilder,
    settle: Duration,
    open_port: impl FnOnce(SerialPortBuilder) -> serialport::Result<Box<dyn SerialPort>>,
    mut pause: impl FnMut(Duration),
) -> Result<(), serialport::Error> {
    let mut port = open_port(builder)?;
    port.write_data_terminal_ready(true)?;
    pause(Duration::from_millis(ARDUINO_BOOTLOADER_TOUCH_DTR_HIGH_MS));
    port.write_data_terminal_ready(false)?;
    drop(port);

    if !settle.is_zero() {
        pause(settle);
    }

    Ok(())
}

#[cfg(test)]
mod tests;
