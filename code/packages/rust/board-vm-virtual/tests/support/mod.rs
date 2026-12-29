//! A host's end of the wire: real frames, COBS encoded, into the virtual
//! board and out again. It is also the drivers' [`BoardLink`], so the tests
//! run the drivers' own modules.

#![allow(dead_code)]

use board_vm_drivers::session::{BoardLink, LinkFailure, RunReply, RunStatus, Value};
use board_vm_drivers::{transaction::Bytes, RunMode};
use board_vm_host::HostSession;
use board_vm_protocol::{
    decode_error_payload, decode_frame, decode_run_report_header, decode_wire_frame,
    encode_wire_frame, MessageType, RunStatus as Wire, Value as WireValue,
    RUN_FLAG_KEEP_HANDLES_AFTER_RUN, RUN_FLAG_RESET_VM_BEFORE_RUN,
};
use board_vm_virtual::{Options, Profile, SharedClock, VirtualBoard};

pub const PROGRAM: u16 = 1;

/// A reply the board sent: its type and payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub kind: MessageType,
    pub payload: Vec<u8>,
}

pub struct Client {
    pub board: VirtualBoard,
    pub clock: SharedClock,
    host: HostSession,
    pub events: Vec<board_vm_virtual::Event>,
    timeout: u32,
}

pub fn client(profile: Profile) -> Client {
    client_with(profile, Options::default())
}

pub fn client_with(profile: Profile, options: Options) -> Client {
    let clock = SharedClock::default();
    Client {
        board: VirtualBoard::new(profile, clock.clone(), options),
        clock,
        host: HostSession::new(),
        events: Vec::new(),
        timeout: 1000,
    }
}

pub fn wire(raw: &[u8]) -> Vec<u8> {
    let mut out = vec![0; raw.len() * 2 + 8];
    let len = encode_wire_frame(raw, &mut out).unwrap();
    out.truncate(len);
    out
}

impl Client {
    /// Send one request and take the reply, if the board sent one.
    pub fn ask(
        &mut self,
        build: impl FnOnce(&mut HostSession, &mut [u8], &mut [u8]) -> usize,
    ) -> Option<Reply> {
        let (mut payload, mut frame) = ([0; 1024], [0; 1024]);
        let len = build(&mut self.host, &mut payload, &mut frame);
        let outcome = self.board.exchange(&wire(&frame[..len])).unwrap();
        self.events.extend(outcome.events);
        let bytes = outcome.reply;
        if bytes.is_empty() {
            return None;
        }
        let mut raw = [0; 1024];
        let len = decode_wire_frame(&bytes, &mut raw).unwrap();
        let frame = decode_frame(&raw[..len]).unwrap();
        Some(Reply {
            kind: frame.message_type,
            payload: frame.payload.to_vec(),
        })
    }

    pub fn hello(&mut self) -> Option<Reply> {
        self.ask(|h, p, f| h.hello_frame("test", 7, p, f).unwrap().len)
    }

    pub fn board_name(&mut self) -> String {
        let reply = self.hello().expect("a reply");
        let hello = board_vm_protocol::decode_hello_ack(&reply.payload).unwrap();
        hello.board_name.to_owned()
    }

    pub fn chunk(&mut self, offset: u32, bytes: &[u8]) -> Option<Reply> {
        self.ask(|h, p, f| {
            h.program_chunk_frame(PROGRAM, offset, bytes, p, f)
                .unwrap()
                .len
        })
    }

    pub fn run_with(&mut self, flags: u8, budget: u32) -> Option<Reply> {
        self.ask(|h, p, f| h.run_frame(PROGRAM, flags, budget, 0, p, f).unwrap().len)
    }

    pub fn reset(&mut self) -> Option<Reply> {
        self.ask(|h, _, f| h.reset_vm_frame(f).unwrap().len)
    }

    /// Upload and run in one go, keeping handles if asked. The status, the
    /// value and the board's error code, as far as each exists.
    pub fn play(&mut self, module: &[u8], keep: bool) -> Result<RunReply, LinkFailure> {
        self.upload(module)?;
        let mode = if keep {
            RunMode::Keep
        } else {
            RunMode::Release
        };
        self.run(10_000, mode)
    }
}

fn failure(reply: Option<Reply>, expected: MessageType) -> Result<Vec<u8>, LinkFailure> {
    let reply = reply.ok_or(LinkFailure::Transport)?;
    if reply.kind == MessageType::ERROR {
        let error = decode_error_payload(&reply.payload).unwrap();
        return Err(LinkFailure::Board {
            code: error.code,
            offset: Some(error.bytecode_offset),
        });
    }
    assert_eq!(reply.kind, expected);
    Ok(reply.payload)
}

impl BoardLink for Client {
    fn upload(&mut self, module: &[u8]) -> Result<(), LinkFailure> {
        let begin = self.ask(|h, p, f| h.program_begin_frame(PROGRAM, module, p, f).unwrap().len);
        failure(begin, MessageType::PROGRAM_BEGIN)?;
        failure(self.chunk(0, module), MessageType::PROGRAM_CHUNK)?;
        let end = self.ask(|h, p, f| h.program_end_frame(PROGRAM, p, f).unwrap().len);
        failure(end, MessageType::PROGRAM_END).map(drop)
    }

    fn run(&mut self, budget: u32, mode: RunMode) -> Result<RunReply, LinkFailure> {
        let keep = match mode {
            RunMode::Keep => RUN_FLAG_KEEP_HANDLES_AFTER_RUN,
            RunMode::Release => 0,
        };
        let reply = self.run_with(RUN_FLAG_RESET_VM_BEFORE_RUN | keep, budget);
        let payload = failure(reply, MessageType::RUN_REPORT)?;
        let (header, mut rest) = decode_run_report_header(&payload).unwrap();
        let value = match header.return_count {
            0 => Value::Unit,
            _ => match rest.read_value().unwrap() {
                WireValue::Unit => Value::Unit,
                WireValue::Bool(b) => Value::Bool(b),
                WireValue::U8(b) => Value::U8(b),
                WireValue::U16(v) => Value::U16(v),
                WireValue::Bytes(b) => Value::Bytes(Bytes::new(b).unwrap()),
                _ => Value::Other,
            },
        };
        let status = match header.status {
            Wire::Halted => RunStatus::Halted,
            Wire::Running => RunStatus::Running,
            Wire::Stopped => RunStatus::Stopped,
            Wire::BudgetExceeded => RunStatus::BudgetExceeded,
            Wire::Faulted => RunStatus::Faulted,
        };
        Ok(RunReply { status, value })
    }

    fn reset_vm(&mut self) -> Result<(), LinkFailure> {
        let reply = self.reset();
        failure(reply, MessageType::RESET_VM).map(drop)
    }

    fn timeout_ms(&self) -> u32 {
        self.timeout
    }

    fn set_timeout_ms(&mut self, ms: u32) -> Result<(), LinkFailure> {
        self.timeout = ms;
        Ok(())
    }
}
