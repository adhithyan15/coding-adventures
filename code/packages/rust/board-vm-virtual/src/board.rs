//! A whole virtual board: a port's device behind the firmware's endpoint.
//!
//! ## Bounding what one call can cost
//!
//! A host may sit on a scheduler that must not be held up, so one call is
//! bounded however the bytes were made:
//!
//! * a `RUN` asking for more than `max_budget` instructions is refused (it
//!   gets no reply and changes nothing);
//! * one [`VirtualBoard::exchange`] serves at most [`MAX_FRAMES_PER_CALL`]
//!   frames, and stops once the budgets it admitted reach `max_budget`;
//! * at most [`MAX_QUEUED_BYTES`] of input wait, and at most `max_events`
//!   events are kept.

use std::collections::VecDeque;
use std::sync::OnceLock;

use board_vm_device::{
    BackgroundRunError, BackgroundRunReport, BoardVmDevice, DeviceByteStream,
    DeviceRequestAdmission, DeviceStreamAdmissionError, DeviceStreamEndpoint, DeviceStreamPoll,
    BLINK_MVP_WITH_PWM_ADC_DAC_I2C_AND_LED_MATRIX_CAPABILITIES,
};
use board_vm_esp32::Esp32Board;
use board_vm_fake_peripherals::{AttachError, FaultPlan, Input, Level};
use board_vm_pico::PicoBoard;
use board_vm_protocol::{CapabilityDescriptor, Frame, RunRequest};
use board_vm_runtime::BoardHal;
use board_vm_uno_r4::{
    uno_r4_device_descriptor_for_capabilities, wifi_firmware, UnoR4Board, UNO_R4_WIFI,
};

use crate::backend::{Backend, Event};
use crate::{Bus, BusConfig, SharedClock};

/// The most frames one [`VirtualBoard::exchange`] serves.
pub const MAX_FRAMES_PER_CALL: usize = 32;
/// The most bytes that wait to be served.
pub const MAX_QUEUED_BYTES: usize = 1 << 20;
/// Ceiling on [`Options::max_budget`]: a hundred million instructions is a
/// fraction of a second; a `u32` of them holds a caller for minutes.
pub const MAX_BUDGET_CEILING: u32 = 100_000_000;
/// Ceiling on [`Options::max_events`].
pub const MAX_EVENTS_CEILING: usize = 1_000_000;

/// Which board to be.
///
/// `uno-r4-wifi` mirrors a firmware. `esp32`, `pico` and `pico-w` are
/// **unqualified** profiles: a HAL adapter over fakes, offering GPIO and time
/// only, and they may be kinder than a future port. Nothing run on them is
/// evidence about a board; conformance claims (I1, tutorials) rest on
/// `uno-r4-wifi`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    UnoR4Wifi,
    Esp32,
    Pico,
    PicoW,
}

impl Profile {
    /// Every profile, with the name a scenario gives it.
    pub const ALL: [(&'static str, Profile); 4] = [
        ("uno-r4-wifi", Profile::UnoR4Wifi),
        ("esp32", Profile::Esp32),
        ("pico", Profile::Pico),
        ("pico-w", Profile::PicoW),
    ];

    /// The host's target table id of the board this profile stands for.
    pub const fn board_id(self) -> &'static str {
        match self {
            Profile::UnoR4Wifi => "arduino-uno-r4-wifi",
            Profile::Esp32 => "esp32-devkit-v1",
            Profile::Pico => "raspberry-pi-pico",
            Profile::PicoW => "raspberry-pi-pico-w",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .find(|(known, _)| *known == name)
            .map(|&(_, profile)| profile)
    }
}

/// How to build a board. Out-of-range limits are clamped to their ceilings.
#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// The boot nonce `HELLO` reports. A real firmware's is a constant, so it
    /// is the same after a restart.
    pub nonce: u32,
    /// The most instructions one `RUN` or poll may ask for.
    pub max_budget: u32,
    pub max_events: usize,
    pub bus: BusConfig,
    /// Does the board's main loop advance a background run between requests?
    /// `false` for a board whose loop only answers frames, so that
    /// [`VirtualBoard::main_loop`] does nothing. This is the one switch.
    ///
    /// The default, `true`, is what each profile stands for:
    ///
    /// | Profile | Loop it stands for |
    /// | --- | --- |
    /// | `uno-r4-wifi` | the **SerialUSB server**, which runs one slice whenever no frame is waiting. It is the server whose capabilities the profile has (PWM, ADC, I²C); the Serial1 UART server has the LED backend only and never polls |
    /// | `esp32`, `pico`, `pico-w` | none: unqualified. Their firmware helpers serve a frame and do not poll yet (issue #24182) |
    ///
    /// The last row is a kindness no board gives today. BVM28 E6 gives
    /// `esp32` a real server, and the default then follows what it does.
    pub polls_between_frames: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            nonce: 0x5EED_0001,
            max_budget: 1_000_000,
            max_events: 100_000,
            bus: BusConfig::default(),
            polls_between_frames: true,
        }
    }
}

/// What one exchange produced.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// The bytes the board sent.
    pub reply: Vec<u8>,
    pub events: Vec<Event>,
    pub dropped_events: u64,
    /// The budgets of refused `RUN`s.
    pub refused: Vec<u32>,
    /// Frames that could not be read.
    pub stream_errors: u32,
    /// Bytes still waiting.
    pub pending: usize,
}

#[derive(Debug)]
pub struct PollOutcome {
    /// `None` with no background run.
    pub report: Result<Option<BackgroundRunReport>, BackgroundRunError>,
    pub events: Vec<Event>,
    pub dropped_events: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExchangeError {
    /// More than [`MAX_QUEUED_BYTES`] would be waiting. Nothing was taken.
    InputOverflow,
    /// A poll asked for more instructions than `max_budget`.
    BudgetTooLarge,
}

/// The link: the host's bytes wait in `input`, replies collect in `output`.
#[derive(Debug, Default)]
struct Link {
    input: VecDeque<u8>,
    output: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Empty;

impl DeviceByteStream for Link {
    type Error = Empty;

    fn read_byte(&mut self) -> Result<u8, Empty> {
        self.input.pop_front().ok_or(Empty)
    }

    fn try_read_byte(&mut self) -> Result<Option<u8>, Empty> {
        Ok(self.input.pop_front())
    }

    fn write_all(&mut self, bytes: &[u8]) -> Result<(), Empty> {
        self.output.extend_from_slice(bytes);
        Ok(())
    }
}

/// The buffers of the Uno R4 WiFi firmware's server, so that a change there
/// changes this board. The other ports have no server to mirror and get the
/// same.
type Endpoint = DeviceStreamEndpoint<
    Link,
    { wifi_firmware::SERVER_WIRE_BYTES },
    { wifi_firmware::SERVER_RAW_BYTES },
    { wifi_firmware::SERVER_PAYLOAD_BYTES },
>;

struct BudgetCap {
    max_budget: u32,
    admitted: u64,
}

impl DeviceRequestAdmission for BudgetCap {
    type Refusal = u32;

    fn admit_payload(&mut self, _frame: Frame<'_>) -> Result<(), u32> {
        Ok(())
    }

    fn admit_run(&mut self, _frame: Frame<'_>, run: RunRequest) -> Result<(), u32> {
        if run.instruction_budget > self.max_budget {
            return Err(run.instruction_budget);
        }
        self.admitted = self
            .admitted
            .saturating_add(u64::from(run.instruction_budget));
        Ok(())
    }
}

/// Turns of a board's main loop that pass while a request crosses a link.
///
/// A board goes on with a background program whenever no frame is waiting, so
/// between two requests it has moved. Everything that stands in for a link to
/// a virtual board runs this many slices before each request
/// ([`VirtualBoard::main_loop`]): the `sim://` link and the Elixir SDK's
/// `Transport.Fake`.
pub const SLICES_PER_EXCHANGE: u32 = 4;

/// The three device types behind one face: they differ in their HAL and in
/// the sizes compiled into them.
trait Served: Send {
    fn serve(
        &mut self,
        endpoint: &mut Endpoint,
        cap: &mut BudgetCap,
    ) -> Result<DeviceStreamPoll, DeviceStreamAdmissionError<Empty, u32>>;
    fn poll(&mut self, budget: u32) -> Result<Option<BackgroundRunReport>, BackgroundRunError>;
    fn backend(&mut self) -> &mut Backend;
    /// The program buffer compiled into this device, in bytes.
    fn max_program_bytes(&self) -> u32;
}

macro_rules! served {
    ($board:ident) => {
        impl<const P: usize, const S: usize, const H: usize> Served
            for BoardVmDevice<'static, $board<Backend>, P, S, H>
        where
            $board<Backend>: BoardHal + Send,
        {
            fn serve(
                &mut self,
                endpoint: &mut Endpoint,
                cap: &mut BudgetCap,
            ) -> Result<DeviceStreamPoll, DeviceStreamAdmissionError<Empty, u32>> {
                endpoint.serve_available_with_admission(self, cap)
            }

            fn poll(
                &mut self,
                budget: u32,
            ) -> Result<Option<BackgroundRunReport>, BackgroundRunError> {
                self.poll_background(budget)
            }

            fn backend(&mut self) -> &mut Backend {
                self.hal_mut().backend_mut()
            }

            fn max_program_bytes(&self) -> u32 {
                // A buffer is far below 4 GiB.
                u32::try_from(P).unwrap_or(u32::MAX)
            }
        }
    };
}

served!(UnoR4Board);
served!(Esp32Board);
served!(PicoBoard);

/// The Uno R4 WiFi's capability list, less what the virtual board has no fake
/// for.
fn uno_capabilities() -> &'static [CapabilityDescriptor<'static>] {
    static LIST: OnceLock<Vec<CapabilityDescriptor<'static>>> = OnceLock::new();
    LIST.get_or_init(|| {
        BLINK_MVP_WITH_PWM_ADC_DAC_I2C_AND_LED_MATRIX_CAPABILITIES
            .iter()
            .filter(|c| !c.name.starts_with("dac.") && !c.name.starts_with("led_matrix."))
            .copied()
            .collect()
    })
}

/// A profile's HAL adapter over a backend. This is the **one** place a
/// profile is turned into a port: the device is built from it, and so is the
/// board a scenario's reachability is asked of ([`crate::reach`]).
pub(crate) enum Port {
    UnoR4(UnoR4Board<Backend>),
    Esp32(Esp32Board<Backend>),
    Pico(PicoBoard<Backend>),
}

impl Profile {
    pub(crate) fn port(self, backend: Backend) -> Port {
        match self {
            Profile::UnoR4Wifi => Port::UnoR4(UnoR4Board::wifi(backend)),
            Profile::Esp32 => Port::Esp32(Esp32Board::devkit_v1(backend)),
            Profile::Pico => Port::Pico(PicoBoard::pico(backend)),
            Profile::PicoW => Port::Pico(PicoBoard::pico_w(backend)),
        }
    }
}

fn device(profile: Profile, backend: Backend, nonce: u32) -> Box<dyn Served> {
    match profile.port(backend) {
        Port::UnoR4(board) => {
            let capabilities = board.capabilities();
            let mut descriptor =
                uno_r4_device_descriptor_for_capabilities(&UNO_R4_WIFI, nonce, capabilities);
            descriptor.capabilities = uno_capabilities();
            let mut device: Box<board_vm_uno_r4::UnoR4Device<Backend>> =
                Box::new(BoardVmDevice::new(descriptor, board));
            device.set_board_nonce(nonce);
            device
        }
        Port::Esp32(board) => Box::new(board.into_device(nonce)),
        Port::Pico(board) => Box::new(board.into_device(nonce)),
    }
}

/// A virtual board. It is `Send`: put it behind a lock to share it between
/// threads of **one** client. It must not be served to several clients, since
/// raw authority rests on a `sim://` board having one (BVM04h section 11).
pub struct VirtualBoard {
    profile: Profile,
    /// Whether [`Self::main_loop`] does anything.
    advances_between_frames: bool,
    nonce: u32,
    /// `None` only while a restart is moving the hardware across.
    device: Option<Box<dyn Served>>,
    endpoint: Box<Endpoint>,
    cap: BudgetCap,
}

impl VirtualBoard {
    pub fn new(profile: Profile, clock: SharedClock, options: Options) -> Self {
        let max_events = options.max_events.min(MAX_EVENTS_CEILING);
        let backend = Backend::new(clock, options.bus, max_events);
        Self {
            profile,
            advances_between_frames: options.polls_between_frames,
            nonce: options.nonce,
            device: Some(device(profile, backend, options.nonce)),
            endpoint: Box::new(DeviceStreamEndpoint::new(Link::default())),
            cap: BudgetCap {
                max_budget: options.max_budget.min(MAX_BUDGET_CEILING),
                admitted: 0,
            },
        }
    }

    pub fn profile(&self) -> Profile {
        self.profile
    }

    /// The largest program the board's buffer holds. An upload is further
    /// limited by the frame size, which `HELLO_ACK` reports.
    pub fn max_program_bytes(&self) -> u32 {
        self.device.as_ref().expect("a device").max_program_bytes()
    }

    fn backend(&mut self) -> &mut Backend {
        self.device.as_mut().expect("a device").backend()
    }

    /// Make the next `count` closes of `pin` fail; see the scenario text.
    pub(crate) fn fail_releases(&mut self, pin: u16, count: u32) {
        self.backend().fail_releases(pin, count);
    }

    /// The hardware: attach parts, connect buttons, set faults, look at pins.
    pub fn bus(&mut self) -> &mut Bus {
        self.backend().bus()
    }

    /// Hold an input pin at a level.
    pub fn set_input(&mut self, pin: u16, high: bool) -> Result<(), AttachError> {
        let level = if high { Level::High } else { Level::Low };
        self.bus()
            .connect(pin, Input::Level(level), FaultPlan::new())
    }

    /// Stuck for good: nothing is answered until [`VirtualBoard::restart`].
    pub fn is_hung(&mut self) -> bool {
        self.backend().world.hung
    }

    /// Restart the board, as its reset button does: outputs released, program
    /// lost, clock from zero, any unread bytes gone. Parts stay powered, and
    /// a bus still stuck hangs it again when next used.
    pub fn restart(&mut self) {
        self.bus().reset_board();
        self.rebuild();
    }

    /// The bus has already released the pins; give the hardware to a fresh
    /// device and forget what was on the link.
    fn rebuild(&mut self) {
        let mut old = self.device.take().expect("a device");
        let backend = old.backend();
        // The new device takes the hardware; the old one keeps a stand-in
        // that is dropped with it.
        let stand_in = Backend::new(SharedClock::default(), BusConfig::default(), 0);
        let mut moved = std::mem::replace(backend, stand_in);
        moved.world.epoch = moved.world.bus.boots();
        moved.world.hung = false;
        moved.world.modes = [None; board_vm_fake_peripherals::PINS];
        self.device = Some(device(self.profile, moved, self.nonce));
        *self.endpoint = DeviceStreamEndpoint::new(Link::default());
    }

    /// Has the board restarted since its device was built?
    fn restarted(&mut self) -> bool {
        let world = &mut self.backend().world;
        world.bus.boots() != world.epoch
    }

    fn drain_events(&mut self) -> (Vec<Event>, u64) {
        let world = &mut self.backend().world;
        (
            std::mem::take(&mut world.events),
            std::mem::take(&mut world.dropped),
        )
    }

    /// Queue `bytes` and serve the complete frames now waiting. A hung board
    /// takes the bytes and says nothing.
    pub fn exchange(&mut self, bytes: &[u8]) -> Result<Outcome, ExchangeError> {
        // A scheduled reset may have come due while nothing was happening.
        if self.restarted() {
            self.rebuild();
        }
        let queued = self.endpoint.inner().input.len();
        if queued.saturating_add(bytes.len()) > MAX_QUEUED_BYTES {
            return Err(ExchangeError::InputOverflow);
        }
        self.endpoint
            .inner_mut()
            .input
            .extend(bytes.iter().copied());

        let mut outcome = Outcome::default();
        self.cap.admitted = 0;
        for _ in 0..MAX_FRAMES_PER_CALL {
            if self.is_hung() {
                self.endpoint.inner_mut().input.clear();
                break;
            }
            let sent = self.endpoint.inner().output.len();
            let served = self
                .device
                .as_mut()
                .expect("a device")
                .serve(&mut self.endpoint, &mut self.cap);
            // A board that hung or restarted while serving a request never
            // got to its reply.
            if self.is_hung() {
                self.endpoint.inner_mut().output.truncate(sent);
                continue;
            }
            if self.restarted() {
                self.endpoint.inner_mut().output.truncate(sent);
                outcome.reply = std::mem::take(&mut self.endpoint.inner_mut().output);
                self.rebuild();
                break;
            }
            match served {
                Ok(DeviceStreamPoll::Idle) => {
                    if self.endpoint.inner().input.is_empty() {
                        break;
                    }
                }
                Ok(DeviceStreamPoll::Served(_)) => {
                    if self.cap.admitted >= u64::from(self.cap.max_budget.max(1)) {
                        break;
                    }
                }
                Err(DeviceStreamAdmissionError::Refused(budget)) => outcome.refused.push(budget),
                Err(DeviceStreamAdmissionError::Stream(_)) => outcome.stream_errors += 1,
            }
        }
        outcome.reply.append(&mut self.endpoint.inner_mut().output);
        outcome.pending = self.endpoint.inner().input.len();
        (outcome.events, outcome.dropped_events) = self.drain_events();
        Ok(outcome)
    }

    /// Give a background run one slice, as the firmware's loop does between
    /// frames.
    pub fn poll(&mut self, budget: u32) -> Result<PollOutcome, ExchangeError> {
        if budget > self.cap.max_budget {
            return Err(ExchangeError::BudgetTooLarge);
        }
        if self.restarted() {
            self.rebuild();
        }
        let report = if self.is_hung() {
            Ok(None)
        } else {
            let report = self.device.as_mut().expect("a device").poll(budget);
            if self.restarted() {
                self.rebuild();
                Ok(None)
            } else if self.is_hung() {
                Ok(None)
            } else {
                report
            }
        };
        let (events, dropped_events) = self.drain_events();
        Ok(PollOutcome {
            report,
            events,
            dropped_events,
        })
    }

    /// Up to `turns` turns of the board's main loop with no frame waiting:
    /// one slice of a background run each. Returns what the program did, and
    /// how many events there was no room for. Nothing happens on a profile
    /// whose loop does not advance runs, and a turn does nothing when there
    /// is no run or the board is hung.
    pub fn main_loop(&mut self, turns: u32) -> (Vec<Event>, u64) {
        let (mut events, mut dropped) = (Vec::new(), 0_u64);
        if !self.advances_between_frames {
            return (events, dropped);
        }
        for _ in 0..turns {
            // A budget of one is one slice. It is refused only by a board
            // that admits no instructions at all.
            let Ok(poll) = self.poll(1) else {
                break;
            };
            events.extend(poll.events);
            dropped = dropped.saturating_add(poll.dropped_events);
        }
        (events, dropped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The list cannot be read over the wire (it does not fit the reply), so
    /// it is pinned here.
    /// A pin open before a restart is not open after it.
    #[test]
    fn a_restart_forgets_which_pins_were_open() {
        let mut board =
            VirtualBoard::new(Profile::Esp32, SharedClock::default(), Options::default());
        board.backend().world.modes[4] = Some(board_vm_runtime::GpioMode::Output);
        board.restart();
        assert!(board.backend().world.modes.iter().all(Option::is_none));
    }

    fn scripted(lines: &str) -> Result<VirtualBoard, crate::ScenarioError> {
        VirtualBoard::from_scenario(
            &format!("board esp32\n{lines}"),
            SharedClock::default(),
            Options::default(),
        )
    }

    #[test]
    fn release_fails_takes_a_count_or_forever() {
        for (keys, left) in [
            ("", 1),
            (" count=1", 1),
            (" count=3", 3),
            (" count=forever", u32::MAX),
        ] {
            let mut board = scripted(&format!("fault gpio 13 release_fails{keys}")).unwrap();
            assert_eq!(board.backend().world.release_failures[13], left, "{keys}");
        }
    }

    #[test]
    fn release_fails_refuses_what_would_do_nothing_or_is_unclear() {
        for lines in [
            "fault gpio 13 release_fails count=0",
            "fault gpio 13 release_fails count=4294967295",
            "fault gpio 13 release_fails count=",
            "fault gpio 13 release_fails times=2",
            "fault gpio 13 release_fails count=1 count=2",
            "fault gpio 13 release_fails\nfault gpio 13 release_fails",
        ] {
            assert!(scripted(lines).is_err(), "{lines}");
        }
    }

    /// The fault is the scenario's, not the running program's: a restart
    /// keeps it, and keeps what is left of its count.
    #[test]
    fn a_release_failure_survives_a_restart() {
        for keys in ["count=forever", "count=2"] {
            let mut board = scripted(&format!("fault gpio 13 release_fails {keys}")).unwrap();
            let before = board.backend().world.release_failures[13];
            board.restart();
            assert_eq!(board.backend().world.release_failures[13], before);
        }
    }

    #[test]
    fn the_uno_offers_only_what_is_faked() {
        let names: Vec<&str> = uno_capabilities().iter().map(|c| c.name).collect();
        for offered in ["gpio.open", "pwm.write", "adc.read", "i2c.transfer"] {
            assert!(names.contains(&offered), "{names:?}");
        }
        for absent in ["dac.", "spi.", "uart.", "led_matrix.", "store."] {
            assert!(!names.iter().any(|n| n.starts_with(absent)), "{names:?}");
        }
    }
}
