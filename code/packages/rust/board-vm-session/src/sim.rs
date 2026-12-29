//! `sim://` for a host language that is loaded into this process.
//!
//! The line session reaches the virtual board through
//! [`crate::transport::SimBoard`]. The Python and Ruby extensions need the
//! same board behind a different door: their own SDK builds and reads the
//! frames, so what they need is "one wire frame in, one wire frame out".
//!
//! ```text
//!  SDK (Python, Ruby)          this module                   board
//!  wire frame  ------------->  COBS decode  --raw frame--->  SimLink
//!              <-------------  COBS encode  <--raw frame---  (BVM26 6)
//!  read_bme280 ------------->  board-vm-drivers  ----------> same SimLink
//! ```
//!
//! There is no second simulator: the board is `board-vm-cli`'s [`SimLink`],
//! the one `board-vm --endpoint sim://` uses.
//!
//! The endpoint is text and only text. It names a profile or *is* a scenario;
//! nothing here opens a file, a port or a socket, and its length is checked
//! before any of it is read.
//!
//! The sensor read runs the Rust driver over the same frames a real board
//! would receive (BVM26 1: drivers are written once). It is the narrowest
//! door that lets an SDK see a reading from the virtual board; the device
//! layer of each language (BVM26 9, P1a and R1) is not built yet.

use std::fmt;
use std::sync::{Mutex, PoisonError};

use board_vm_cli::{SimLink, SIM_ENDPOINT_SCHEME};
use board_vm_client::{BoardVmClient, ClientError, RawFrameTransport, RunValue, TransportError};
use board_vm_drivers::session::{LinkFailure, RunReply, RunStatus, Value};
use board_vm_drivers::transaction::Bytes;
use board_vm_drivers::{
    emit::UploadCap, Bme280, BoardLink, BoardProfile, Clock, DeviceError, ErrorKind, I2cRoute,
    Reading, ResourcePlan, RunMode, Sensor, Session,
};
use board_vm_ir::features::{Feature, FeatureSet};
use board_vm_protocol::{
    decode_wire_frame, encode_wire_frame, RunStatus as WireStatus, RUN_FLAG_KEEP_HANDLES_AFTER_RUN,
    RUN_FLAG_RESET_VM_BEFORE_RUN,
};
use board_vm_virtual::{Profile, MAX_SCENARIO_BYTES};

use crate::transport::{gather, EventSource, Events};

/// The longest endpoint accepted: the scheme and the largest scenario.
pub const MAX_ENDPOINT_BYTES: usize = SIM_ENDPOINT_SCHEME.len() + MAX_SCENARIO_BYTES;

/// The longest wire frame accepted or answered, as on the serial link.
const FRAME_BYTES: usize = 1024;

/// The program slot the driver's modules are uploaded to.
const DRIVER_PROGRAM: u16 = 1;

/// The nonce of the `HELLO` that asks the board for its frame size.
const HELLO_NONCE: u32 = 0x5EAD;

/// Run `work`, turning a panic into an error message.
///
/// An extension's entry point is called through a C ABI, where an unwinding
/// panic aborts the whole Python or Ruby process. The caller must then drop
/// the board: a panic may have left it half changed.
pub fn contain_panic<T>(work: impl FnOnce() -> T) -> Result<T, String> {
    // What `work` borrows is thrown away on failure, so no broken state is
    // observed afterwards.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
        .map_err(|_| "native_panic: the simulated board failed and was closed".to_owned())
}

/// What a board that is not there says.
const CLOSED: &str = "the simulated board is closed";

/// A session that several threads of a host language can hold.
///
/// One thread uses the board at a time. A call that panics takes the board
/// with it *before it lets the lock go*: it may have left the board half
/// changed, and a thread already waiting must find it closed, not broken.
///
/// ```text
///  thread A   lock ── work ── panic ── take the board ── unlock
///  thread B          waits ...................................... lock ── closed
/// ```
///
/// A poisoned lock (a panic that got past the net) reads as closed too. The
/// board is never recovered from one.
#[derive(Debug, Default)]
pub struct SharedSim(Mutex<Option<SimSession>>);

impl SharedSim {
    /// Hold `session`.
    pub fn new(session: SimSession) -> Self {
        Self(Mutex::new(Some(session)))
    }

    /// Replace whatever is held with the board `endpoint` names. A poisoned
    /// lock is cleared here and only here: the old board is thrown away first.
    pub fn open(&self, endpoint: &str) -> Result<(), String> {
        let mut slot = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        *slot = None;
        self.0.clear_poison();
        *slot = Some(contain_panic(|| SimSession::open(endpoint))??);
        Ok(())
    }

    /// Run `work` on the open board.
    pub fn with<T>(
        &self,
        work: impl FnOnce(&mut SimSession) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut slot = self.0.lock().map_err(|_| CLOSED.to_owned())?;
        let board = slot.as_mut().ok_or_else(|| CLOSED.to_owned())?;
        contain_panic(|| work(board)).unwrap_or_else(|panic| {
            *slot = None;
            Err(panic)
        })
    }

    pub fn is_open(&self) -> bool {
        self.0.lock().is_ok_and(|slot| slot.is_some())
    }

    /// Forget the board, waiting for a call in progress. Safe to call twice.
    pub fn close(&self) -> Result<(), String> {
        let mut slot = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        contain_panic(|| drop(slot.take()))
    }
}

/// One virtual board, for one SDK connection.
///
/// It is `Send` and holds no shared handle: an SDK that opens two has two
/// boards.
pub struct SimSession {
    link: SimLink,
    pending: Events,
}

impl fmt::Debug for SimSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SimSession")
            .field("label", &self.link.label())
            .finish_non_exhaustive()
    }
}

impl SimSession {
    /// The board `endpoint` names, or why it names none.
    pub fn open(endpoint: &str) -> Result<Self, String> {
        if endpoint.len() > MAX_ENDPOINT_BYTES {
            return Err(format!(
                "a sim:// endpoint is at most {MAX_ENDPOINT_BYTES} bytes"
            ));
        }
        if !endpoint.starts_with(SIM_ENDPOINT_SCHEME) {
            return Err("not a sim:// endpoint".to_owned());
        }
        Ok(Self {
            link: SimLink::open(endpoint)?,
            pending: Events::default(),
        })
    }

    /// What the connection is called: the profile and whether it can be taken
    /// as evidence about a board.
    pub fn label(&self) -> String {
        self.link.label()
    }

    /// The profile's name, as a scenario writes it.
    pub fn profile(&mut self) -> &'static str {
        let profile = self.link.board().profile();
        Profile::ALL
            .iter()
            .find(|(_, known)| *known == profile)
            .map_or("unknown", |(name, _)| name)
    }

    /// The host's target table id of the board this one stands for.
    pub fn board_id(&mut self) -> &'static str {
        self.link.board().profile().board_id()
    }

    /// Send one wire frame (COBS, with its delimiter) and return the wire
    /// frame that answers it. A board that does not answer is an error, as a
    /// timeout is on a cable.
    pub fn exchange(&mut self, wire: &[u8]) -> Result<Vec<u8>, String> {
        if wire.len() > FRAME_BYTES {
            return Err(format!("a frame is at most {FRAME_BYTES} bytes"));
        }
        let mut raw = [0_u8; FRAME_BYTES];
        let length = decode_wire_frame(wire, &mut raw).map_err(|_| "bad byte stuffing")?;
        let mut response = [0_u8; FRAME_BYTES];
        let length = self
            .exchange_raw_frame(&raw[..length], &mut response)
            .map_err(|_| "the simulated board did not answer")?;
        let mut out = vec![0_u8; length + length / 254 + 2];
        let written = encode_wire_frame(&response[..length], &mut out)
            .map_err(|_| "the response does not fit a frame")?;
        out.truncate(written);
        Ok(out)
    }

    /// Read a BME280 on `bus` at `address` with the Rust driver.
    ///
    /// Every call claims the part, reads its calibration and takes one forced
    /// measurement; nothing is kept between calls. The driver's modules start
    /// with a VM reset, so a background run ends here, as it would on a board.
    /// They are uploaded to program slot 1, replacing what was there.
    /// Provisional: the device layers (BVM26 9, P1a and R1) replace it.
    pub fn read_bme280(&mut self, bus: u8, address: u8) -> Result<Reading, DeviceError> {
        let routes = self.i2c_routes()?;
        let plan = ResourcePlan::new(
            BoardProfile {
                pins: &[],
                i2c: &routes,
                pwm_bits: 0,
                latch_before_direction: false,
                adc_reference_mv: None,
            },
            // Only what this read uses: the grant is for one I2C part.
            FeatureSet::EMPTY.with(Feature::I2c).with(Feature::Time),
        );
        // Both limits are the board's own: its program buffer, and the frame
        // size it reports in `HELLO_ACK`.
        let max_program_bytes = self.link.board().max_program_bytes();
        read_over(Borrowed(self), max_program_bytes, plan, bus, address)
    }

    /// The I2C buses of this board. Only the Uno R4 WiFi profile's adapter
    /// opens I2C today; its routes come from the board's own table.
    fn i2c_routes(&mut self) -> Result<Vec<I2cRoute>, DeviceError> {
        let none = || DeviceError::because(ErrorKind::UnsupportedBoard, "this board has no I2C");
        if self.link.board().profile() != Profile::UnoR4Wifi {
            return Err(none());
        }
        let board_id = self.link.board().profile().board_id();
        let target = board_vm_targets::find_target(board_id).ok_or_else(none)?;
        Ok(target
            .i2c_buses
            .iter()
            .map(|bus| I2cRoute {
                bus: bus.bus,
                sda: bus.sda_pin,
                scl: bus.scl_pin,
            })
            .collect())
    }
}

impl RawFrameTransport for SimSession {
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        response_out: &mut [u8],
    ) -> Result<usize, TransportError> {
        let (result, activity) = self.link.exchange(request, response_out);
        gather(&mut self.pending, activity);
        result
    }
}

impl EventSource for SimSession {
    fn take_events(&mut self) -> Events {
        std::mem::take(&mut self.pending)
    }
}

/// The read itself, over whatever carries the frames: ask the board its
/// frame size, then run the driver within it.
fn read_over(
    transport: impl RawFrameTransport,
    max_program_bytes: u32,
    plan: ResourcePlan,
    bus: u8,
    address: u8,
) -> Result<Reading, DeviceError> {
    let mut link = SimBoardLink {
        client: BoardVmClient::new(transport),
        timeout_ms: 1_000,
    };
    let hello = link
        .client
        .hello(HELLO_NONCE)
        .map_err(|_| DeviceError::new(ErrorKind::Link))?;
    let cap = UploadCap::from_board(max_program_bytes, hello.max_frame_payload);
    let mut session = Session::new(link, SimClock::default(), plan, cap);
    let grant = session.plan_mut().i2c_device(bus, address)?;
    let mut sensor = Sensor::new(Bme280::new(), grant);
    sensor.open(&mut session)?;
    let reading = sensor.read(&mut session);
    sensor.close();
    reading
}

/// The session, lent to a client for the length of one read, so that the
/// read's pin activity is collected with everything else.
struct Borrowed<'a>(&'a mut SimSession);

impl RawFrameTransport for Borrowed<'_> {
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        response_out: &mut [u8],
    ) -> Result<usize, TransportError> {
        self.0.exchange_raw_frame(request, response_out)
    }
}

/// The drivers' link, over the protocol client.
struct SimBoardLink<T> {
    client: BoardVmClient<T>,
    timeout_ms: u32,
}

fn failure(error: ClientError) -> LinkFailure {
    match error {
        ClientError::Board(board) => LinkFailure::Board {
            code: board.code,
            offset: Some(board.bytecode_offset),
        },
        _ => LinkFailure::Transport,
    }
}

impl<T: RawFrameTransport> BoardLink for SimBoardLink<T> {
    fn upload(&mut self, module: &[u8]) -> Result<(), LinkFailure> {
        self.client
            .upload_program(DRIVER_PROGRAM, module)
            .map(drop)
            .map_err(failure)
    }

    fn run(&mut self, budget: u32, mode: RunMode) -> Result<RunReply, LinkFailure> {
        let keep = match mode {
            RunMode::Keep => RUN_FLAG_KEEP_HANDLES_AFTER_RUN,
            RunMode::Release => 0,
        };
        let report = self
            .client
            .run(
                DRIVER_PROGRAM,
                RUN_FLAG_RESET_VM_BEFORE_RUN | keep,
                budget,
                0,
            )
            .map_err(failure)?;
        let value = match report.returns.first() {
            None | Some(RunValue::Unit) => Value::Unit,
            Some(RunValue::Bool(value)) => Value::Bool(*value),
            Some(RunValue::U8(value)) => Value::U8(*value),
            Some(RunValue::U16(value)) => Value::U16(*value),
            Some(RunValue::Bytes(bytes)) => Bytes::new(bytes).map_or(Value::Other, Value::Bytes),
            Some(_) => Value::Other,
        };
        let status = match report.status {
            WireStatus::Halted => RunStatus::Halted,
            WireStatus::Running => RunStatus::Running,
            WireStatus::Stopped => RunStatus::Stopped,
            WireStatus::BudgetExceeded => RunStatus::BudgetExceeded,
            WireStatus::Faulted => RunStatus::Faulted,
        };
        Ok(RunReply { status, value })
    }

    fn reset_vm(&mut self) -> Result<(), LinkFailure> {
        self.client.reset_vm().map_err(failure)
    }

    fn timeout_ms(&self) -> u32 {
        self.timeout_ms
    }

    fn set_timeout_ms(&mut self, ms: u32) -> Result<(), LinkFailure> {
        self.timeout_ms = ms;
        Ok(())
    }
}

/// The driver's clock. The board is simulated and keeps its own time, so
/// nothing is gained by waiting: sleeping only moves this counter.
#[derive(Default)]
struct SimClock {
    now_ms: i64,
}

impl Clock for SimClock {
    fn now_ms(&mut self) -> i64 {
        self.now_ms
    }

    fn sleep_ms(&mut self, ms: u32) {
        self.now_ms = self.now_ms.saturating_add(i64::from(ms));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use board_vm_drivers::emit::{pin_module, PinProgram};
    use board_vm_protocol::{
        decode_frame, decode_hello_ack, encode_frame, encode_hello_ack, Frame, MessageType,
    };

    /// The read's runs keep nothing (`Release`), and every run of this link
    /// starts from a reset VM. The second is what lets a kept output be
    /// opened again: without the reset flag the pin is still held and the
    /// run is refused.
    #[test]
    fn every_run_starts_from_a_reset_vm_and_keep_and_reset_work() {
        let mut board = SimSession::open("sim://uno-r4-wifi").unwrap();
        let max = board.link.board().max_program_bytes();
        let module = pin_module(
            PinProgram::GpioDrive(true),
            13,
            UploadCap::from_board(max, 256),
        )
        .unwrap()
        .bytes;
        let mut link = SimBoardLink {
            client: BoardVmClient::new(Borrowed(&mut board)),
            timeout_ms: 1,
        };
        link.upload(&module).unwrap();
        for _ in 0..2 {
            let reply = link.run(1_000, RunMode::Keep).unwrap();
            assert_eq!(reply.status, RunStatus::Halted);
        }
        link.reset_vm().unwrap();
        link.set_timeout_ms(7).unwrap();
        assert_eq!(link.timeout_ms(), 7);
        let mut clock = SimClock::default();
        clock.sleep_ms(5);
        assert_eq!(clock.now_ms(), 5);
    }

    fn shared() -> SharedSim {
        SharedSim::new(SimSession::open("sim://").unwrap())
    }

    fn profile(board: &SharedSim) -> Result<&'static str, String> {
        board.with(|session| Ok(session.profile()))
    }

    /// A second thread that asks while the first is about to panic never gets
    /// the board. Whether it is already waiting for the lock or arrives after,
    /// the answer is the same, so the test has no timing to get wrong.
    #[test]
    fn a_panic_closes_the_board_to_the_thread_waiting_for_it() {
        let board = shared();
        let (inside, entered) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            let first = scope.spawn(|| {
                board.with(|_| -> Result<(), String> {
                    inside.send(()).unwrap();
                    std::thread::sleep(std::time::Duration::from_millis(50));
                    panic!("boom")
                })
            });
            entered.recv().unwrap();
            let second = scope.spawn(|| profile(&board));
            assert!(first
                .join()
                .unwrap()
                .unwrap_err()
                .starts_with("native_panic"));
            assert_eq!(second.join().unwrap(), Err(CLOSED.to_owned()));
        });
        assert!(!board.is_open());
    }

    #[test]
    fn a_poisoned_or_closed_board_is_closed_until_opened_again() {
        assert_eq!(profile(&SharedSim::default()), Err(CLOSED.to_owned()));

        let board = shared();
        assert_eq!(profile(&board), Ok("esp32"));
        // A panic that is not caught inside `with`, while the lock is held.
        let poisoned = std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    let _held = board.0.lock().unwrap();
                    panic!("poison")
                })
                .join()
        });
        assert!(poisoned.is_err());
        assert_eq!(profile(&board), Err(CLOSED.to_owned()));
        assert!(!board.is_open());

        board.open("sim://pico").unwrap();
        assert_eq!(profile(&board), Ok("pico"));
        assert!(board.open("sim://nothing").is_err());
        assert_eq!(profile(&board), Err(CLOSED.to_owned()));
        board.close().unwrap();
        board.close().unwrap();
    }

    /// A board whose `HELLO_ACK` says its frames are `frame` bytes. Every
    /// profile today says 256, so a constant in the read would pass unseen.
    struct Framed<'a> {
        board: &'a mut SimSession,
        frame: u16,
    }

    impl RawFrameTransport for Framed<'_> {
        fn exchange_raw_frame(
            &mut self,
            request: &[u8],
            response_out: &mut [u8],
        ) -> Result<usize, TransportError> {
            let length = self.board.exchange_raw_frame(request, response_out)?;
            let answer = response_out[..length].to_vec();
            let answer = decode_frame(&answer).unwrap();
            if answer.message_type != MessageType::HELLO_ACK {
                return Ok(length);
            }
            let mut ack = decode_hello_ack(answer.payload).unwrap();
            ack.max_frame_payload = self.frame;
            let mut payload = [0; 256];
            let len = encode_hello_ack(&ack, &mut payload).unwrap();
            let patched = Frame {
                payload: &payload[..len],
                ..answer
            };
            Ok(encode_frame(&patched, response_out).unwrap())
        }
    }

    #[test]
    fn the_read_keeps_to_the_frame_size_the_board_reports() {
        let read = |frame| {
            let mut board = SimSession::open("sim://board uno-r4-wifi\ni2c 0 0x76 bme280").unwrap();
            let max = board.link.board().max_program_bytes();
            let routes = board.i2c_routes().unwrap();
            let plan = ResourcePlan::new(
                BoardProfile {
                    pins: &[],
                    i2c: &routes,
                    pwm_bits: 0,
                    latch_before_direction: false,
                    adc_reference_mv: None,
                },
                FeatureSet::EMPTY.with(Feature::I2c).with(Feature::Time),
            );
            let framed = Framed {
                board: &mut board,
                frame,
            };
            read_over(framed, max, plan, 0, 0x76).map(|reading| reading.channels().len())
        };
        assert_eq!(read(256), Ok(3));
        // No module of the driver's fits a 16-byte frame.
        let refused = read(16).unwrap_err();
        assert_eq!(refused.kind, ErrorKind::UnsupportedBoard, "{refused}");
        assert!(refused.to_string().contains("upload"), "{refused}");
    }

    #[test]
    fn a_panic_is_an_error_message() {
        assert_eq!(contain_panic(|| 1), Ok(1));
        let error = contain_panic(|| -> u8 { panic!("boom") }).unwrap_err();
        assert!(error.starts_with("native_panic"), "{error}");
    }
}
