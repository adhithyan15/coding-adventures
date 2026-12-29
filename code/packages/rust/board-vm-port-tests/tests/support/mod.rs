//! A serial cable and a board, both made of memory.
//!
//! The characterisation tests for issues #24181 (uploads) and #24182 (stopping
//! a running program) need each port's *real* device and stream endpoint, with
//! only the two ends faked: the bytes on the wire and the pins of the chip.
//!
//! ```text
//!   BoardVmClient          Pipes               DeviceStreamEndpoint + device
//!   -------------   rx (host -> board)   ----------------------------------
//!   request frame  ===COBS bytes========>  try_read_byte()   -> dispatch
//!   reply frame    <====COBS bytes=======  write_all()       <- response
//!                        tx                      |
//!                                                v
//!                                           FakeChip (counts pin writes)
//! ```
//!
//! Everything is single threaded, exactly like the firmware: while the board is
//! inside a request, nothing else can happen on it.

#![allow(dead_code)] // each test binary uses a different slice of this module

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::rc::Rc;
use std::time::{Duration, Instant};

use board_vm_client::{RawFrameTransport, TransportError};
use board_vm_device::DeviceByteStream;
use board_vm_protocol::{decode_wire_frame, encode_wire_frame};
use board_vm_runtime::{BoardHal, GpioMode, HalError, Level};
use board_vm_tcp_server::{ConnectionEvent, OwnedBoardVmTcpServer};
use board_vm_uno_r4_firmware::serial_usb_server::SerialUsbEndpoint;

/// Both directions of the cable, plus what the chip has been asked to do.
#[derive(Default)]
pub struct World {
    /// Host to board.
    pub rx: VecDeque<u8>,
    /// Board to host.
    pub tx: Vec<u8>,
    /// Bytes the board has taken off the wire.
    pub bytes_read: usize,
    pub pin_writes: u32,
    /// GPIO pins returned to the safe state.
    pub pin_releases: u32,
    /// `time.sleep_ms` calls, and the clock they advance.
    pub sleeps: u32,
    pub now_ms: u32,
    /// Make the sleep with this number fail, so that a test of an endless run
    /// can end it.
    pub fail_at_sleep: Option<u32>,
    /// Bytes to put on the wire when the program first sleeps, as a host
    /// pressing "stop" while the program is running would.
    pub send_on_first_sleep: Vec<u8>,
    /// `bytes_read` as seen by the most recent sleep.
    pub bytes_read_at_last_sleep: usize,
}

pub type Shared = Rc<RefCell<World>>;

/// The chip.  One type serves all three backend traits.
pub struct Chip(pub Shared);

/// `$extra` holds the methods only one of the backend traits requires.
macro_rules! backend {
    ($backend:path $(, $($extra:item)*)?) => {
        impl $backend for Chip {
            $($($extra)*)?
            /// The fake pins hold nothing, so releasing one always succeeds,
            /// driven or not (the trait's "harmless" rule).
            fn release_gpio(&mut self, _: u8) -> Result<(), HalError> {
                self.0.borrow_mut().pin_releases += 1;
                Ok(())
            }
            fn configure_gpio(&mut self, _: u8, _: GpioMode) -> Result<(), HalError> {
                Ok(())
            }
            fn write_gpio(&mut self, _: u8, _: Level) -> Result<(), HalError> {
                self.0.borrow_mut().pin_writes += 1;
                Ok(())
            }
            fn read_gpio(&mut self, _: u8) -> Result<Level, HalError> {
                Ok(Level::Low)
            }
            fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
                let mut world = self.0.borrow_mut();
                world.sleeps += 1;
                world.now_ms = world.now_ms.wrapping_add(duration_ms.into());
                let late = std::mem::take(&mut world.send_on_first_sleep);
                world.rx.extend(late);
                world.bytes_read_at_last_sleep = world.bytes_read;
                if world.fail_at_sleep == Some(world.sleeps) {
                    return Err(HalError::BoardFault);
                }
                Ok(())
            }
            fn now_ms(&self) -> u32 {
                self.0.borrow().now_ms
            }
        }
    };
}
// Braces, as below: the ESP32 slots are `Absent` too.
backend! {
    board_vm_esp32::Esp32Backend,
    type I2c = board_vm_esp32::Absent;
    type Adc = board_vm_esp32::Absent;
    type Pwm = board_vm_esp32::Absent;
}
backend!(board_vm_pico::PicoBackend);
// The chip offers no PWM, DAC, matrix or buses: every slot of the Uno R4
// backend is `Absent`, so the board refuses those calls and there is nothing
// to undrive. Braces, not parentheses: rustfmt would put commas between the
// items.
backend! {
    board_vm_uno_r4::UnoR4Backend,
    type LedMatrix = board_vm_uno_r4::Absent;
    type Pwm = board_vm_uno_r4::Absent;
    type Adc = board_vm_uno_r4::Absent;
    type Dac = board_vm_uno_r4::Absent;
    type I2c = board_vm_uno_r4::Absent;
    type Spi = board_vm_uno_r4::Absent;
    type Uart = board_vm_uno_r4::Absent;
    type Can = board_vm_uno_r4::Absent;
    type Rtc = board_vm_uno_r4::Absent;
    type Watchdog = board_vm_uno_r4::Absent;
    type Storage = board_vm_uno_r4::Absent;
    type Tcp = board_vm_uno_r4::Absent;
    type Udp = board_vm_uno_r4::Absent;
    type Wifi = board_vm_uno_r4::Absent;
    type Dns = board_vm_uno_r4::Absent;
    type Bootloader = board_vm_uno_r4::Absent;
}

/// The board's end of the cable.
pub struct Wire(pub Shared);

impl Wire {
    fn take(&mut self) -> Option<u8> {
        let mut world = self.0.borrow_mut();
        let byte = world.rx.pop_front();
        world.bytes_read += usize::from(byte.is_some());
        byte
    }
}

impl DeviceByteStream for Wire {
    type Error = ();
    fn read_byte(&mut self) -> Result<u8, ()> {
        self.take().ok_or(())
    }
    fn try_read_byte(&mut self) -> Result<Option<u8>, ()> {
        Ok(self.take())
    }
    fn write_all(&mut self, bytes: &[u8]) -> Result<(), ()> {
        self.0.borrow_mut().tx.extend_from_slice(bytes);
        Ok(())
    }
}

/// The same cable for the Uno R4's SerialUSB endpoint, which speaks CDC.
impl board_vm_usb_cdc::BlockingUsbCdc for Wire {
    type Error = ();
    fn read_byte(&mut self) -> Result<u8, ()> {
        self.take().ok_or(())
    }
    fn try_read_byte(&mut self) -> Result<Option<u8>, ()> {
        Ok(self.take())
    }
    fn write_packet(&mut self, bytes: &[u8]) -> Result<(), ()> {
        self.0.borrow_mut().tx.extend_from_slice(bytes);
        Ok(())
    }
}
pub type UsbEndpoint = SerialUsbEndpoint<Wire>;

/// The host's end: send one frame, let the firmware run `serve` once, and
/// decode whatever came back.  A board that writes nothing is what a real host
/// sees as a read timeout, reported here as `TransportError::Io`; why the
/// board stayed silent is kept in `device_error`.
pub struct Link<F> {
    pub world: Shared,
    pub serve: F,
    pub device_error: Rc<RefCell<Option<String>>>,
}

impl<F: FnMut() -> Result<(), String>> RawFrameTransport for Link<F> {
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        response_out: &mut [u8],
    ) -> Result<usize, TransportError> {
        self.send(request);
        if let Err(error) = (self.serve)() {
            *self.device_error.borrow_mut() = Some(error);
        }
        let reply = std::mem::take(&mut self.world.borrow_mut().tx);
        if reply.is_empty() {
            return Err(TransportError::Io);
        }
        decode_wire_frame(&reply, response_out).map_err(|_| TransportError::Io)
    }
}

impl<F> Link<F> {
    pub fn new(world: Shared, serve: F) -> Self {
        Self {
            world,
            serve,
            device_error: Rc::default(),
        }
    }

    pub fn send(&mut self, request: &[u8]) {
        let mut wire = vec![0; request.len() * 2 + 8];
        let len = encode_wire_frame(request, &mut wire).expect("encode");
        self.world.borrow_mut().rx.extend(&wire[..len]);
    }
}

/// A `TcpStream` client for the real TCP server, on one thread: write the
/// request, then turn the server's `poll` until a reply frame is complete.
/// The server itself is driven through `server`, so a test can also poll it
/// while the host is silent.
pub fn tcp_transport<H: BoardHal + 'static, F: FnMut() -> H + 'static>(
    server: OwnedBoardVmTcpServer<'static, H, F>,
    refusal: Rc<RefCell<Option<String>>>,
) -> TcpHost<H, F> {
    let socket = TcpStream::connect(server.local_addr().unwrap()).unwrap();
    socket.set_nonblocking(true).unwrap();
    TcpHost {
        server,
        socket,
        refusal,
    }
}

pub struct TcpHost<H: BoardHal, F: FnMut() -> H> {
    pub server: OwnedBoardVmTcpServer<'static, H, F>,
    socket: TcpStream,
    refusal: Rc<RefCell<Option<String>>>,
}

impl<H: BoardHal, F: FnMut() -> H> RawFrameTransport for TcpHost<H, F> {
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        out: &mut [u8],
    ) -> Result<usize, TransportError> {
        let mut wire = vec![0; request.len() * 2 + 8];
        let len = encode_wire_frame(request, &mut wire).unwrap();
        self.socket
            .write_all(&wire[..len])
            .map_err(|_| TransportError::Io)?;
        let mut reply = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            let polled = self.server.poll().expect("server poll");
            if let ConnectionEvent::AdmissionRefused { refusal, .. } = polled.connection {
                *self.refusal.borrow_mut() = Some(format!("{refusal:?}"));
                return Err(TransportError::Io);
            }
            let mut chunk = [0; 1024];
            match self.socket.read(&mut chunk) {
                Ok(n) => reply.extend_from_slice(&chunk[..n]),
                Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                Err(_) => return Err(TransportError::Io),
            }
            if reply.last() == Some(&0) {
                return decode_wire_frame(&reply, out).map_err(|_| TransportError::Io);
            }
        }
        Err(TransportError::Io)
    }
}
