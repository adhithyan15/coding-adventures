//! The two fake I/O providers share a real ESP32 Board VM device. Each
//! connection owns its frame assembly, so a partial BLE write cannot consume
//! bytes from UART or from a newly opened BLE connection.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::rc::Rc;

use board_vm_bluetooth::{
    BleGattIo, BluetoothTransportError, BOARD_VM_BLE_NOTIFY_CHARACTERISTIC_UUID,
    BOARD_VM_BLE_WRITE_CHARACTERISTIC_UUID,
};
use board_vm_device::DeviceByteStream;
use board_vm_esp32::{Esp32Backend, Esp32Device};
use board_vm_esp32_firmware::{
    devkit_v1_server, esp32_endpoint, serve_esp32_available, Esp32ServerEndpoint,
    ESP32_DEFAULT_BOARD_NONCE,
};
use board_vm_runtime::{GpioMode, HalError, Level};

#[derive(Debug, Eq, PartialEq)]
pub enum Effect {
    Configure(u8, GpioMode),
    Write(u8, Level),
    Wait(u16),
    Release(u8),
}

#[derive(Default)]
pub struct VirtualGpio {
    pub effects: Vec<Effect>,
    elapsed: u32,
}

impl Esp32Backend for VirtualGpio {
    type I2c = board_vm_esp32::Absent;
    type Adc = board_vm_esp32::Absent;
    type Pwm = board_vm_esp32::Absent;

    fn configure_gpio(&mut self, pin: u8, mode: GpioMode) -> Result<(), HalError> {
        self.effects.push(Effect::Configure(pin, mode));
        Ok(())
    }

    fn write_gpio(&mut self, pin: u8, level: Level) -> Result<(), HalError> {
        self.effects.push(Effect::Write(pin, level));
        Ok(())
    }

    fn read_gpio(&mut self, _: u8) -> Result<Level, HalError> {
        Ok(Level::Low)
    }

    fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
        self.effects.push(Effect::Wait(duration_ms));
        self.elapsed = self.elapsed.wrapping_add(u32::from(duration_ms));
        Ok(())
    }

    fn now_ms(&self) -> u32 {
        self.elapsed
    }

    fn release_gpio(&mut self, pin: u8) -> Result<(), HalError> {
        self.effects.push(Effect::Release(pin));
        Ok(())
    }
}

pub type Board = Rc<RefCell<Esp32Device<VirtualGpio>>>;

pub fn fake_esp32() -> Board {
    Rc::new(RefCell::new(devkit_v1_server(
        VirtualGpio::default(),
        ESP32_DEFAULT_BOARD_NONCE,
    )))
}

#[derive(Default)]
struct Queues {
    inbound: VecDeque<u8>,
    outbound: VecDeque<u8>,
}

impl DeviceByteStream for Queues {
    type Error = io::Error;

    fn read_byte(&mut self) -> io::Result<u8> {
        self.try_read_byte()?
            .ok_or(io::ErrorKind::WouldBlock.into())
    }

    fn try_read_byte(&mut self) -> io::Result<Option<u8>> {
        Ok(self.inbound.pop_front())
    }

    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.outbound.extend(bytes);
        Ok(())
    }
}

pub struct Link {
    board: Board,
    endpoint: Esp32ServerEndpoint<Queues>,
    packet_bytes: usize,
    accepted_bytes: Option<usize>,
    pub drop_reply: bool,
    pub overreport_notification: bool,
}

impl Link {
    pub fn new(board: &Board, packet_bytes: usize) -> Self {
        assert!(packet_bytes > 0);
        Self {
            board: Rc::clone(board),
            endpoint: esp32_endpoint(Queues::default()),
            packet_bytes,
            accepted_bytes: None,
            drop_reply: false,
            overreport_notification: false,
        }
    }

    pub fn disconnect_after_bytes(&mut self, bytes: usize) {
        self.accepted_bytes = Some(bytes);
    }

    fn accept_chunk(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.accepted_bytes == Some(0) {
            return Err(io::ErrorKind::BrokenPipe.into());
        }

        let count = bytes
            .len()
            .min(self.packet_bytes)
            .min(self.accepted_bytes.unwrap_or(usize::MAX));
        if let Some(remaining) = &mut self.accepted_bytes {
            *remaining -= count;
        }
        self.endpoint.inner_mut().inbound.extend(&bytes[..count]);
        serve_esp32_available(&mut self.endpoint, &mut self.board.borrow_mut())
            .map_err(|_| io::ErrorKind::InvalidData)?;
        Ok(count)
    }

    fn drain_reply(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        let pending = &mut self.endpoint.inner_mut().outbound;
        if self.drop_reply {
            pending.clear();
            return Err(io::ErrorKind::TimedOut.into());
        }
        let count = pending.len().min(self.packet_bytes).min(out.len());
        for (slot, byte) in out[..count].iter_mut().zip(pending.drain(..count)) {
            *slot = byte;
        }
        Ok(count)
    }
}

impl Read for Link {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.drain_reply(out)
    }
}

impl Write for Link {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.accept_chunk(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl BleGattIo for Link {
    fn write_characteristic(
        &mut self,
        uuid: &str,
        bytes: &[u8],
    ) -> Result<(), BluetoothTransportError> {
        if uuid != BOARD_VM_BLE_WRITE_CHARACTERISTIC_UUID {
            return Err(BluetoothTransportError::Link);
        }
        self.write_all(bytes)
            .map_err(|_| BluetoothTransportError::Link)
    }

    fn read_notification(
        &mut self,
        uuid: &str,
        out: &mut [u8],
    ) -> Result<usize, BluetoothTransportError> {
        if uuid != BOARD_VM_BLE_NOTIFY_CHARACTERISTIC_UUID {
            return Err(BluetoothTransportError::Link);
        }
        if self.overreport_notification {
            return Ok(out.len() + 1);
        }
        self.drain_reply(out)
            .map_err(|_| BluetoothTransportError::Link)
    }
}
