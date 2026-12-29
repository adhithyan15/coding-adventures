//! A fake board and a tiny host for driving `BoardVmDevice` from outside.
//!
//! The "host" here is only the protocol crate: frames are built byte for byte
//! so that tests can damage them.  The board is [`FakeBoard`], a `BoardHal`
//! that counts effects and can be told to fail.

#![allow(dead_code)] // each test binary uses a different slice of this module

use std::collections::BTreeSet;

use board_vm_device::{BoardVmDevice, DeviceDescriptor};
use board_vm_ir::{encode_op, CapabilitySet, Op, MODULE_MAGIC, MODULE_VERSION};
use board_vm_protocol::*;
use board_vm_runtime::{BoardHal, GpioMode, HalError, Level};

pub const PROGRAM_BYTES: usize = 256;
pub type Device = BoardVmDevice<'static, FakeBoard, PROGRAM_BYTES, 16, 4>;
pub const PROGRAM_ID: u16 = 7;

#[derive(Default)]
pub struct FakeBoard {
    pub capabilities: Option<CapabilitySet>,
    /// Fail the Nth HAL call (counting every method together, from 1).
    pub fail_at: Option<(u32, HalError)>,
    pub calls: u32,
    /// Tokens (pin numbers) currently open.
    pub open: BTreeSet<u32>,
    /// Number of calls that changed or observed hardware.
    pub effects: u32,
    /// Number of programs persisted to nonvolatile memory.
    pub stored: u32,
    /// Every pin a successful `gpio_open` opened, in order: which program
    /// ran, when each program opens its own pin.
    pub opened: Vec<u16>,
    /// The bytes of every persisted program, in order.
    pub stored_modules: Vec<Vec<u8>>,
    /// How many times the fault-stop hook ran. It undrives every pin: they
    /// move from `open` to `stopped`.
    pub fault_stops: u32,
    /// Pins the fault-stop hook undrove whose handles the runtime still
    /// holds. Closing one succeeds (the release contract: releasing what is
    /// no longer driven is `Ok`); closing a pin in neither set is a bug.
    pub stopped: BTreeSet<u32>,
}

impl FakeBoard {
    fn enter(&mut self) -> Result<(), HalError> {
        self.calls += 1;
        match self.fail_at {
            Some((nth, error)) if nth == self.calls => Err(error),
            _ => {
                self.effects += 1;
                Ok(())
            }
        }
    }
}

impl BoardHal for FakeBoard {
    // BVM22 release operations. This fake drives no real pins, so there is
    // nothing to return to a safe state.
    const PIN_COUNT: u16 = 256;
    fn pwm_release(&mut self, _pin: u16) -> Result<(), HalError> {
        Ok(())
    }
    fn dac_release(&mut self, _pin: u16) -> Result<(), HalError> {
        Ok(())
    }
    fn led_matrix_release(&mut self) -> Result<(), HalError> {
        Ok(())
    }
    fn i2c_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }
    fn spi_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }
    fn uart_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }
    fn can_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }
    fn fault_stop(&mut self) -> bool {
        self.fault_stops += 1;
        self.stopped.append(&mut self.open);
        true
    }

    /// No buses: nothing for a bus to hold.
    fn bus_lines(&self, _kind: board_vm_runtime::BusKind, _bus: u16) -> board_vm_runtime::BusLines {
        board_vm_runtime::BusLines::NONE
    }

    fn capabilities(&self) -> CapabilitySet {
        self.capabilities.unwrap_or(CapabilitySet::blink_mvp())
    }
    fn gpio_open(&mut self, pin: u16, _mode: GpioMode) -> Result<u32, HalError> {
        self.enter()?;
        if !self.open.insert(pin.into()) {
            return Err(HalError::ResourceBusy);
        }
        self.stopped.remove(&pin.into());
        self.opened.push(pin);
        Ok(pin.into())
    }
    fn gpio_write(&mut self, token: u32, _level: Level) -> Result<(), HalError> {
        assert!(self.open.contains(&token), "write to a closed pin {token}");
        self.enter()
    }
    fn gpio_read(&mut self, token: u32) -> Result<Level, HalError> {
        assert!(self.open.contains(&token), "read of a closed pin {token}");
        self.enter().map(|()| Level::High)
    }
    fn gpio_close(&mut self, token: u32) -> Result<(), HalError> {
        assert!(
            self.open.contains(&token) || self.stopped.contains(&token),
            "double close of pin {token}"
        );
        self.enter()?;
        if !self.open.remove(&token) {
            self.stopped.remove(&token);
        }
        Ok(())
    }
    fn sleep_ms(&mut self, _duration_ms: u16) -> Result<(), HalError> {
        self.enter()
    }
    fn now_ms(&self) -> u32 {
        0
    }

    fn read_clock_ms(&self) -> Result<u32, HalError> {
        Ok(self.now_ms())
    }
    fn pwm_write(&mut self, _pin: u16, _duty: u16) -> Result<(), HalError> {
        self.enter()
    }
    fn store_program(
        &mut self,
        _program_id: u16,
        _slot: u8,
        _boot_policy: u8,
        module: &[u8],
    ) -> Result<(), HalError> {
        self.enter()?;
        self.stored += 1;
        self.stored_modules.push(module.to_vec());
        Ok(())
    }
}

pub fn device_with(board: FakeBoard) -> Device {
    BoardVmDevice::new(DeviceDescriptor::blink_mvp("fake-board", 0x1234), board)
}

pub fn device() -> Device {
    device_with(FakeBoard::default())
}

/// A raw (CRC-sealed, not yet COBS-encoded) request frame.
pub fn request(message_type: MessageType, request_id: u16, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![0; payload.len() + 32];
    let len = encode_frame(
        &Frame {
            flags: FLAG_RESPONSE_REQUIRED,
            message_type,
            request_id,
            payload,
        },
        &mut out,
    )
    .expect("encode request");
    out.truncate(len);
    out
}

/// Send one frame with generously sized buffers.  `Ok` holds the response's
/// message type and payload; every response the device emits must decode.
pub fn send(device: &mut Device, raw: &[u8]) -> Option<(MessageType, Vec<u8>)> {
    let mut payload = [0u8; 2048];
    let mut frame = [0u8; 2048];
    let len = device
        .handle_raw_frame(raw, &mut payload, &mut frame)
        .ok()?;
    let response = decode_frame(&frame[..len]).expect("device response must decode");
    assert_ne!(response.flags & FLAG_IS_RESPONSE, 0);
    Some((response.message_type, response.payload.to_vec()))
}

pub fn expect_type(device: &mut Device, raw: &[u8], want: MessageType, ctx: &str) -> Vec<u8> {
    let (got, payload) = send(device, raw).unwrap_or_else(|| panic!("{ctx}: no response"));
    let detail = decode_error_payload(&payload)
        .ok()
        .map(|e| (e.code, e.message.to_string()));
    assert_eq!(got, want, "{ctx}: error payload {detail:?}");
    payload
}

pub fn assemble(ops: &[Op]) -> Vec<u8> {
    let mut code = Vec::new();
    for &op in ops {
        let mut buffer = [0u8; 8];
        let len = encode_op(op, &mut buffer).expect("opcode fits");
        code.extend_from_slice(&buffer[..len]);
    }
    code
}

/// A module in the on-wire container.  Written by hand so that tests can also
/// produce containers a well-behaved host builder would refuse.
pub fn module(flags: u8, max_stack: u8, code: &[u8], pool: &[u8]) -> Vec<u8> {
    let uleb = |out: &mut Vec<u8>, value: usize| {
        let mut buffer = [0u8; 8];
        let mut encoder = Encoder::new(&mut buffer);
        encoder.write_uleb128(value as u32).unwrap();
        out.extend_from_slice(encoder.as_slice());
    };
    let mut out = MODULE_MAGIC.to_vec();
    out.extend([MODULE_VERSION, flags, max_stack, 0]);
    uleb(&mut out, code.len());
    out.extend_from_slice(code);
    uleb(&mut out, pool.len());
    out.extend_from_slice(pool);
    out
}

/// The CRC-32 (IEEE) the device checks at PROGRAM_END.
pub fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0u32, |mut crc, &byte| {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & 0u32.wrapping_sub(crc & 1));
        }
        crc
    })
}

pub fn hello_frame() -> Vec<u8> {
    let mut out = [0u8; 64];
    let len = encode_hello(
        &Hello {
            min_version: 1,
            max_version: 1,
            host_name: "test-host",
            host_nonce: 9,
        },
        &mut out,
    )
    .unwrap();
    request(MessageType::HELLO, 1, &out[..len])
}

pub fn begin_frame(total_len: u32, program_crc32: u32) -> Vec<u8> {
    let mut out = [0u8; 32];
    let len = encode_program_begin(
        &ProgramBegin {
            program_id: PROGRAM_ID,
            format: ProgramFormat::BvmModule,
            total_len,
            program_crc32,
        },
        &mut out,
    )
    .unwrap();
    request(MessageType::PROGRAM_BEGIN, 2, &out[..len])
}

pub fn chunk_frame(offset: u32, bytes: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; bytes.len() + 32];
    let len = encode_program_chunk(
        &ProgramChunk {
            program_id: PROGRAM_ID,
            offset,
            bytes,
        },
        &mut out,
    )
    .unwrap();
    request(MessageType::PROGRAM_CHUNK, 3, &out[..len])
}

pub fn end_frame() -> Vec<u8> {
    let mut out = [0u8; 8];
    let len = encode_program_end(
        &ProgramEnd {
            program_id: PROGRAM_ID,
        },
        &mut out,
    )
    .unwrap();
    request(MessageType::PROGRAM_END, 4, &out[..len])
}

pub fn run_frame(flags: u8, instruction_budget: u32) -> Vec<u8> {
    let mut out = [0u8; 32];
    let len = encode_run_request(
        &RunRequest {
            program_id: PROGRAM_ID,
            flags,
            instruction_budget,
            time_budget_ms: 0,
        },
        &mut out,
    )
    .unwrap();
    request(MessageType::RUN, 5, &out[..len])
}

pub fn store_frame() -> Vec<u8> {
    let mut out = [0u8; 16];
    let len = encode_store_program(
        &StoreProgram {
            program_id: PROGRAM_ID,
            slot: 0,
            boot_policy: 1,
        },
        &mut out,
    )
    .unwrap();
    request(MessageType::STORE_PROGRAM, 7, &out[..len])
}

pub fn stop_frame() -> Vec<u8> {
    request(MessageType::STOP, 6, &[])
}

/// The complete upload of one module.
pub fn upload_frames(program: &[u8]) -> Vec<Vec<u8>> {
    let mut frames = vec![begin_frame(program.len() as u32, crc32(program))];
    for (index, chunk) in program.chunks(16).enumerate() {
        frames.push(chunk_frame(index as u32 * 16, chunk));
    }
    frames.push(end_frame());
    frames
}

/// Upload a module that must be accepted.
pub fn upload(device: &mut Device, program: &[u8], ctx: &str) {
    for frame in upload_frames(program) {
        let want = decode_frame(&frame).unwrap().message_type;
        expect_type(device, &frame, want, ctx);
    }
    assert_eq!(device.loaded_program_id(), Some(PROGRAM_ID), "{ctx}");
}

/// Open pin 2, write it, sleep, close it.
pub fn blink_module() -> Vec<u8> {
    use board_vm_ir::{CAP_GPIO_CLOSE, CAP_GPIO_OPEN, CAP_GPIO_WRITE, CAP_TIME_SLEEP_MS};
    let code = assemble(&[
        Op::PushU16(2),
        Op::PushU8(1),
        Op::CallU16(CAP_GPIO_OPEN),
        Op::Dup,
        Op::PushTrue,
        Op::CallU16(CAP_GPIO_WRITE),
        Op::PushU16(5),
        Op::CallU16(CAP_TIME_SLEEP_MS),
        Op::CallU16(CAP_GPIO_CLOSE),
        Op::Halt,
    ]);
    module(0, 8, &code, &[])
}

/// Open pin 2, then loop for ever doing nothing. A run of this program can
/// only end by its budget, at the loop's backward jump, and it ends holding
/// the pin. (BVM03, "Instruction Budget": a budget stops a run at a taken
/// backward jump or when a waiting call returns, and this program makes no
/// waiting call.)
pub fn held_pin_module() -> Vec<u8> {
    use board_vm_ir::CAP_GPIO_OPEN;
    let code = assemble(&[
        Op::PushU16(2),
        Op::PushU8(1),
        Op::CallU16(CAP_GPIO_OPEN),
        Op::Nop,
        Op::JumpS8(-3),
    ]);
    module(0, 8, &code, &[])
}

/// The "is the endpoint still usable?" probe run after every attack: a fresh
/// HELLO, a fresh upload and a clean run that leaves nothing open.
pub fn assert_still_usable(device: &mut Device, ctx: &str) {
    device.hal_mut().fail_at = None;
    expect_type(device, &hello_frame(), MessageType::HELLO_ACK, ctx);
    // STOP first: it is what a reconnecting host sends.
    expect_type(device, &stop_frame(), MessageType::RUN_REPORT, ctx);
    assert!(device.hal().open.is_empty(), "{ctx}: handles survived STOP");
    upload(device, &blink_module(), ctx);
    let report = expect_type(device, &run_frame(1, 100), MessageType::RUN_REPORT, ctx);
    let (header, _) = decode_run_report_header(&report).unwrap();
    assert_eq!(header.status, RunStatus::Halted, "{ctx}");
    assert_eq!(header.open_handles, 0, "{ctx}");
    assert!(device.hal().open.is_empty(), "{ctx}");
}

/// Marsaglia's xorshift64, seeded so a failing case can be replayed.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound.max(1) as u64) as usize
    }
}
