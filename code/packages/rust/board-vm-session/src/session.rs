//! One session: requests in, exactly one response line per request out.

use std::io::{self, BufRead, Write};
use std::time::Instant;

use board_vm_client::{
    BoardVmClient, ClientError, HelloAckInfo, RawFrameTransport, RunReportInfo, RunValue,
};
use board_vm_protocol::{RunStatus, RUN_FLAG_RESET_VM_BEFORE_RUN};
use board_vm_serial::sync::HOST_NAME as DEFAULT_HOST_NAME;

use crate::line::{read_line, Line};
use crate::request::{parse, Request};
use crate::response::{percent_encode, push_fields, Failure};
use crate::transport::{Connector, EventSource, Events, Link};
use crate::{DEFAULT_HOST_NONCE, MAX_LINE_BYTES};

type Fields = Vec<(&'static str, String)>;

pub struct Session<T: RawFrameTransport + EventSource> {
    client: BoardVmClient<Link<T>, 512, 768, 768>,
    /// Microseconds on a clock that never goes back.
    clock: Clock,
}

/// A monotonic microsecond counter.
pub type Clock = Box<dyn FnMut() -> u64>;

/// The host's monotonic clock, counted from now.
fn since_now() -> Clock {
    let start = Instant::now();
    Box::new(move || u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX))
}

impl<T: RawFrameTransport + EventSource> Session<T> {
    pub fn new(connect: Connector<T>) -> Self {
        Self {
            client: BoardVmClient::new(Link::new(connect)),
            clock: since_now(),
        }
    }

    /// Replace the clock behind the `clock` request.
    pub fn with_clock(mut self, clock: Clock) -> Self {
        self.clock = clock;
        self
    }

    /// Connect, say HELLO, and return the start-up line. An `Err` holds the
    /// `err session` line.
    pub fn open(&mut self) -> Result<String, String> {
        let connection = self
            .client
            .transport_mut()
            .ensure_connected()
            .map_err(|message| Failure::new("session", "connect", message).render(&[]));
        let outcome = connection.and_then(|label| {
            let hello = self
                .hello()
                .map_err(|error| self.client_failure("session", error).render(&[]))?;
            let mut fields = vec![
                ("version", "1".to_owned()),
                (
                    "connection",
                    percent_encode(label.as_deref().unwrap_or("open")),
                ),
            ];
            fields.extend(hello_fields(&hello));
            Ok(ok_line("session", &fields))
        });
        // HELLO touches no pins; this only keeps the log from carrying over.
        let _ = self.client.transport_mut().take_events();
        outcome
    }

    /// Answer requests until end of input or `quit`.
    pub fn serve<R: BufRead, W: Write>(&mut self, input: &mut R, output: &mut W) -> io::Result<()> {
        loop {
            let (response, done) = match read_line(input, MAX_LINE_BYTES)? {
                Line::Eof => return Ok(()),
                Line::TooLong => (
                    Failure::new(
                        "request",
                        "line_too_long",
                        format!("the limit is {MAX_LINE_BYTES} bytes"),
                    )
                    .render(&[]),
                    false,
                ),
                Line::Text(line) => self.respond(&line),
            };
            writeln!(output, "{response}")?;
            output.flush()?;
            if done {
                return Ok(());
            }
        }
    }

    /// The one response line for one request line, and whether to stop.
    pub fn respond(&mut self, line: &[u8]) -> (String, bool) {
        let request = match parse(line) {
            Ok(request) => request,
            Err(failure) => return (failure.render(&[]), false),
        };
        let verb = request.verb();
        if request == Request::Quit {
            return (ok_line(verb, &[]), true);
        }
        // The clock is the host's: no board, no connection, no events.
        if request == Request::Clock {
            let now = (self.clock)().to_string();
            return (ok_line(verb, &[("monotonic_us", now)]), false);
        }
        let outcome = self.perform(request);
        // Events belong to this request whether or not it succeeded.
        let events = event_fields(self.client.transport_mut().take_events());
        let response = match outcome {
            Ok(mut fields) => {
                fields.extend(events);
                ok_line(verb, &fields)
            }
            Err(failure) => failure.render(&events),
        };
        (response, false)
    }

    fn hello(&mut self) -> Result<HelloAckInfo, ClientError> {
        self.client
            .hello_with_name(DEFAULT_HOST_NAME, DEFAULT_HOST_NONCE)
    }

    fn perform(&mut self, request: Request) -> Result<Fields, Failure> {
        let verb = request.verb();
        let reconnected = self
            .client
            .transport_mut()
            .ensure_connected()
            .map_err(|message| Failure::new(verb, "connect", message))?
            .is_some();
        // A new connection is proved in step before it carries real work.
        if reconnected && request != Request::Hello {
            self.hello()
                .map_err(|error| self.client_failure(verb, error))?;
        }
        self.exchange(request)
            .map_err(|error| self.client_failure(verb, error))
    }

    fn exchange(&mut self, request: Request) -> Result<Fields, ClientError> {
        Ok(match request {
            Request::Hello => {
                let hello = self.hello()?;
                let mut fields = hello_fields(&hello);
                fields.insert(2, ("protocol", hello.selected_version.to_string()));
                fields
            }
            Request::Caps => {
                let caps = self.client.query_caps()?;
                let capabilities: Vec<String> = caps
                    .capabilities
                    .iter()
                    .map(|c| format!("{}:{}:{}", c.id, c.version, percent_encode(&c.name)))
                    .collect();
                vec![
                    ("board", percent_encode(&caps.board_id)),
                    ("runtime", percent_encode(&caps.runtime_id)),
                    ("max_program_bytes", caps.max_program_bytes.to_string()),
                    ("max_stack", caps.max_stack_values.to_string()),
                    ("max_handles", caps.max_handles.to_string()),
                    ("store_program", caps.supports_store_program.to_string()),
                    ("capabilities", capabilities.join(",")),
                ]
            }
            Request::Upload { program_id, module } => {
                let upload = self.client.upload_program(program_id, &module)?;
                vec![
                    ("program_id", upload.program_id.to_string()),
                    ("bytes", upload.total_len.to_string()),
                    ("crc32", format!("{:08x}", upload.program_crc32)),
                ]
            }
            Request::Run {
                program_id,
                budget,
                foreground,
            } => run_fields(&if foreground {
                self.client
                    .run(program_id, RUN_FLAG_RESET_VM_BEFORE_RUN, budget, 0)?
            } else {
                self.client.run_background(program_id, budget)?
            }),
            Request::Stop => run_fields(&self.client.stop()?),
            Request::Ping => {
                self.client.ping()?;
                Vec::new()
            }
            Request::Reset => {
                self.client.reset_vm()?;
                Vec::new()
            }
            // Answered in `respond` without touching the board.
            Request::Quit | Request::Clock => Vec::new(),
        })
    }

    /// Name a client error and, when the stream may be out of step, drop the
    /// connection so the next request starts clean.
    fn client_failure(&mut self, verb: &'static str, error: ClientError) -> Failure {
        match error {
            ClientError::Board(board) => {
                let mut failure = Failure::new(verb, "board", board.message);
                failure.fields = vec![("code", board.code.to_string())];
                failure
            }
            // Raised while building the request, before anything was sent.
            ClientError::Host(error) => Failure::new(verb, "invalid_module", format!("{error:?}")),
            other => {
                let kind = match other {
                    ClientError::Transport(_) => "transport",
                    _ => "protocol",
                };
                self.client.transport_mut().drop_connection();
                Failure::new(verb, kind, format!("{other:?}"))
            }
        }
    }
}

fn ok_line(verb: &str, fields: &[(&'static str, String)]) -> String {
    let mut line = format!("ok {verb}");
    push_fields(&mut line, fields);
    line
}

fn hello_fields(hello: &HelloAckInfo) -> Fields {
    vec![
        ("board", percent_encode(&hello.board_name)),
        ("runtime", percent_encode(&hello.runtime_name)),
        ("max_frame_payload", hello.max_frame_payload.to_string()),
    ]
}

fn event_fields(events: Events) -> Fields {
    let mut fields = Vec::new();
    if !events.listed.is_empty() {
        fields.push(("events", events.listed.join(";")));
    }
    if events.dropped > 0 {
        fields.push(("events_dropped", events.dropped.to_string()));
    }
    fields
}

fn run_fields(run: &RunReportInfo) -> Fields {
    let status = match run.status {
        RunStatus::Halted => "halted",
        RunStatus::Running => "running",
        RunStatus::Stopped => "stopped",
        RunStatus::BudgetExceeded => "budget_exceeded",
        RunStatus::Faulted => "faulted",
    };
    let returns: Vec<String> = run.returns.iter().map(value_word).collect();
    vec![
        ("program_id", run.program_id.to_string()),
        ("status", status.to_owned()),
        ("instructions", run.instructions_executed.to_string()),
        ("elapsed_ms", run.elapsed_ms.to_string()),
        ("stack_depth", run.stack_depth.to_string()),
        ("open_handles", run.open_handles.to_string()),
        ("returns", returns.join(",")),
    ]
}

fn value_word(value: &RunValue) -> String {
    match value {
        RunValue::Unit => "unit".to_owned(),
        RunValue::Bool(v) => format!("bool:{v}"),
        RunValue::U8(v) => format!("u8:{v}"),
        RunValue::U16(v) => format!("u16:{v}"),
        RunValue::U32(v) => format!("u32:{v}"),
        RunValue::I16(v) => format!("i16:{v}"),
        RunValue::Handle(v) => format!("handle:{v}"),
        RunValue::Bytes(v) => {
            let hex: String = v.iter().map(|byte| format!("{byte:02x}")).collect();
            format!("bytes:{hex}")
        }
        RunValue::String(v) => format!("string:{}", percent_encode(v)),
    }
}

/// Run a session over any connector; tests pass faulty ones here.
pub fn start<T, R, W, E>(connect: Connector<T>, input: &mut R, output: &mut W, log: &mut E) -> u8
where
    T: RawFrameTransport + EventSource,
    R: BufRead,
    W: Write,
    E: Write,
{
    let mut session = Session::new(connect);
    let (banner, opened) = match session.open() {
        Ok(line) => (line, true),
        Err(line) => (line, false),
    };
    let result = writeln!(output, "{banner}")
        .and_then(|()| output.flush())
        .and_then(|()| {
            if opened {
                session.serve(input, output)
            } else {
                Ok(())
            }
        });
    match result {
        Ok(()) if opened => 0,
        Ok(()) => 1,
        Err(error) => {
            let _ = writeln!(log, "board-vm-session: {error}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::SimBoard;
    use board_vm_host::HostError;

    /// The loopback board returns no values and never faults, so the words for
    /// those are checked on reports built by hand.
    #[test]
    fn every_status_and_return_value_has_a_word() {
        let mut run = RunReportInfo {
            program_id: 3,
            status: RunStatus::Faulted,
            instructions_executed: 4,
            elapsed_ms: 5,
            stack_depth: 6,
            open_handles: 7,
            returns: vec![
                RunValue::Unit,
                RunValue::Bool(true),
                RunValue::U8(1),
                RunValue::U16(2),
                RunValue::U32(3),
                RunValue::I16(-4),
                RunValue::Handle(5),
                RunValue::Bytes(vec![0x0A, 0xFF]),
                RunValue::String("a b,c".to_owned()),
            ],
        };
        assert_eq!(
            ok_line("run", &run_fields(&run)),
            "ok run program_id=3 status=faulted instructions=4 elapsed_ms=5 stack_depth=6 \
             open_handles=7 returns=unit,bool:true,u8:1,u16:2,u32:3,i16:-4,handle:5,\
             bytes:0aff,string:a%20b%2Cc"
        );
        for (status, word) in [
            (RunStatus::Halted, "halted"),
            (RunStatus::Running, "running"),
            (RunStatus::Stopped, "stopped"),
            (RunStatus::BudgetExceeded, "budget_exceeded"),
        ] {
            run.status = status;
            assert_eq!(run_fields(&run)[1], ("status", word.to_owned()));
        }
    }

    #[test]
    fn a_request_that_cannot_be_built_does_not_cost_the_connection() {
        let mut session: Session<SimBoard> =
            Session::new(Box::new(|| Ok(("sim".to_owned(), SimBoard::default()))));
        session.open().unwrap();
        let error = ClientError::Host(HostError::ProgramTooLarge);
        let failure = session.client_failure("upload", error);
        assert_eq!(failure.kind, "invalid_module");
        assert_eq!(
            session.client.transport_mut().ensure_connected(),
            Ok(None),
            "still connected"
        );
        // `quit` never reaches the board.
        assert_eq!(session.exchange(Request::Quit).unwrap(), Vec::new());
        assert_eq!(session.exchange(Request::Clock).unwrap(), Vec::new());
    }
}
