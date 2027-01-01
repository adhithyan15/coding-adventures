//! A `SerialPort` that records what is asked of it and fails on request.

use std::io::{self, Read, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serialport::{ClearBuffer, DataBits, FlowControl, Parity, SerialPort, StopBits};

#[derive(Default)]
struct State {
    log: Vec<String>,
    /// Fail the n-th call (from 1) of this operation.
    fail: Option<(&'static str, usize)>,
    timeout: Duration,
}

/// Clones share one log, so it can be read after the port is gone.
#[derive(Clone, Default)]
pub(crate) struct FakeSerial(Arc<Mutex<State>>);

impl FakeSerial {
    pub(crate) fn failing(operation: &'static str, nth: usize) -> Self {
        let fake = Self::default();
        fake.0.lock().unwrap().fail = Some((operation, nth));
        fake
    }

    pub(crate) fn boxed(&self) -> Box<dyn SerialPort> {
        Box::new(Handle(self.clone()))
    }

    pub(crate) fn log(&self) -> Vec<String> {
        self.0.lock().unwrap().log.clone()
    }

    /// How often `operation` was asked for.
    pub(crate) fn calls(&self, operation: &str) -> usize {
        self.log()
            .iter()
            .filter(|entry| entry.split(' ').next() == Some(operation))
            .count()
    }

    pub(crate) fn driver_timeout(&self) -> Duration {
        self.0.lock().unwrap().timeout
    }

    fn call(&self, entry: String) -> serialport::Result<()> {
        let operation = entry.split(' ').next().unwrap_or_default().to_owned();
        self.0.lock().unwrap().log.push(entry);
        let nth = self.calls(&operation);
        match self.0.lock().unwrap().fail {
            Some((failing, when)) if failing == operation && when == nth => Err(
                serialport::Error::new(serialport::ErrorKind::Unknown, "injected"),
            ),
            _ => Ok(()),
        }
    }
}

struct Handle(FakeSerial);

impl Handle {
    fn get<T>(&self, operation: &str, value: T) -> serialport::Result<T> {
        self.0.call(operation.to_owned()).map(|()| value)
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = self.0.call("drop".to_owned());
    }
}

impl Read for Handle {
    fn read(&mut self, _out: &mut [u8]) -> io::Result<usize> {
        Ok(0)
    }
}

impl Write for Handle {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.call(format!("write {}", bytes.len()))?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl SerialPort for Handle {
    fn name(&self) -> Option<String> {
        Some("fake".to_owned())
    }

    fn baud_rate(&self) -> serialport::Result<u32> {
        self.get("baud_rate", 9_600)
    }

    fn data_bits(&self) -> serialport::Result<DataBits> {
        self.get("data_bits", DataBits::Seven)
    }

    fn flow_control(&self) -> serialport::Result<FlowControl> {
        self.get("flow_control", FlowControl::Hardware)
    }

    fn parity(&self) -> serialport::Result<Parity> {
        self.get("parity", Parity::Odd)
    }

    fn stop_bits(&self) -> serialport::Result<StopBits> {
        self.get("stop_bits", StopBits::Two)
    }

    fn timeout(&self) -> Duration {
        self.0.driver_timeout()
    }

    fn set_baud_rate(&mut self, baud_rate: u32) -> serialport::Result<()> {
        self.0.call(format!("set_baud_rate {baud_rate}"))
    }

    fn set_data_bits(&mut self, data_bits: DataBits) -> serialport::Result<()> {
        self.0.call(format!("set_data_bits {data_bits:?}"))
    }

    fn set_flow_control(&mut self, flow_control: FlowControl) -> serialport::Result<()> {
        self.0.call(format!("set_flow_control {flow_control:?}"))
    }

    fn set_parity(&mut self, parity: Parity) -> serialport::Result<()> {
        self.0.call(format!("set_parity {parity:?}"))
    }

    fn set_stop_bits(&mut self, stop_bits: StopBits) -> serialport::Result<()> {
        self.0.call(format!("set_stop_bits {stop_bits:?}"))
    }

    fn set_timeout(&mut self, timeout: Duration) -> serialport::Result<()> {
        self.0.call("set_timeout".to_owned())?;
        self.0 .0.lock().unwrap().timeout = timeout;
        Ok(())
    }

    fn write_request_to_send(&mut self, level: bool) -> serialport::Result<()> {
        self.0.call(format!("rts {level}"))
    }

    fn write_data_terminal_ready(&mut self, level: bool) -> serialport::Result<()> {
        self.0.call(format!("dtr {level}"))
    }

    fn read_clear_to_send(&mut self) -> serialport::Result<bool> {
        self.get("cts", true)
    }

    fn read_data_set_ready(&mut self) -> serialport::Result<bool> {
        self.get("dsr", false)
    }

    fn read_ring_indicator(&mut self) -> serialport::Result<bool> {
        self.get("ri", true)
    }

    fn read_carrier_detect(&mut self) -> serialport::Result<bool> {
        self.get("cd", false)
    }

    fn bytes_to_read(&self) -> serialport::Result<u32> {
        self.get("bytes_to_read", 5)
    }

    fn bytes_to_write(&self) -> serialport::Result<u32> {
        self.get("bytes_to_write", 0)
    }

    fn clear(&self, buffer: ClearBuffer) -> serialport::Result<()> {
        self.0.call(format!("clear {buffer:?}"))
    }

    fn try_clone(&self) -> serialport::Result<Box<dyn SerialPort>> {
        self.0.call("try_clone".to_owned())?;
        Ok(self.0.boxed())
    }

    fn set_break(&self) -> serialport::Result<()> {
        self.0.call("set_break".to_owned())
    }

    fn clear_break(&self) -> serialport::Result<()> {
        self.0.call("clear_break".to_owned())
    }
}
