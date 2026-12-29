//! # The operating system's serial ports and clock
//!
//! The only module that touches host services. `main` injects these into the
//! bench; tests inject `fake.rs` instead.

use std::io::{self, Read, Write};
use std::time::{Duration, Instant};

use crate::link::{ByteLink, Clock, LineSettings, SerialPorts};

pub struct SystemClock {
    origin: Instant,
}

impl SystemClock {
    pub fn new() -> Self {
        Self {
            origin: Instant::now(),
        }
    }
}

impl Clock for SystemClock {
    fn now(&self) -> Duration {
        self.origin.elapsed()
    }
    fn sleep(&self, duration: Duration) {
        std::thread::sleep(duration);
    }
}

pub struct OsPorts;

struct OsLink(Box<dyn serialport::SerialPort>);

impl ByteLink for OsLink {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        Write::write_all(&mut self.0, bytes)
    }
    fn write_some(&mut self, bytes: &[u8]) -> io::Result<usize> {
        Write::write(&mut self.0, bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        Write::flush(&mut self.0)
    }
}

impl SerialPorts for OsPorts {
    fn open(&self, path: &str, settings: LineSettings) -> io::Result<Box<dyn ByteLink>> {
        let mut port = serialport::new(path, settings.baud)
            .timeout(Duration::from_millis(50))
            .open()
            .map_err(io::Error::from)?;
        port.write_data_terminal_ready(settings.dtr)
            .map_err(io::Error::from)?;
        port.write_request_to_send(settings.rts)
            .map_err(io::Error::from)?;
        Ok(Box::new(OsLink(port)))
    }

    fn find_usb(&self, vid: u16, pid: u16) -> Option<String> {
        serialport::available_ports()
            .unwrap_or_default()
            .into_iter()
            .find(|port| {
                matches!(&port.port_type, serialport::SerialPortType::UsbPort(info)
                    if info.vid == vid && info.pid == pid)
                    && port.port_name.starts_with("/dev/cu.")
            })
            .map(|port| port.port_name)
    }
}
