#![no_std]

use board_vm_ir::{
    decode_next,
    signature::{
        call_signature, dns_response_length_fits, gpio_mode_is_valid, pin_exists, read_length_fits,
    },
    validate, CapabilitySet, Module, Op, CAP_ADC_READ, CAP_CAN_OPEN, CAP_CAN_READ, CAP_CAN_WRITE,
    CAP_DAC_WRITE_U12, CAP_GPIO_CLOSE, CAP_GPIO_OPEN, CAP_GPIO_READ, CAP_GPIO_WRITE, CAP_I2C_OPEN,
    CAP_I2C_READ, CAP_I2C_READ_U8, CAP_I2C_TRANSFER, CAP_I2C_WRITE, CAP_I2C_WRITE_U8,
    CAP_LED_MATRIX_FRAME, CAP_NETWORK_DNS_EXCHANGE_UDP, CAP_NETWORK_DNS_EXCHANGE_UDP_FALLBACK,
    CAP_NETWORK_DNS_EXCHANGE_UDP_RETRY, CAP_NETWORK_DNS_QUERY, CAP_NETWORK_DNS_RESOLVE,
    CAP_NETWORK_DNS_RESPONSE_IPV4, CAP_NETWORK_DNS_SET_SERVER, CAP_NETWORK_TCP_AVAILABLE,
    CAP_NETWORK_TCP_CLOSE, CAP_NETWORK_TCP_CONNECTED, CAP_NETWORK_TCP_OPEN, CAP_NETWORK_TCP_READ,
    CAP_NETWORK_TCP_WRITE, CAP_NETWORK_UDP_AVAILABLE, CAP_NETWORK_UDP_CLOSE, CAP_NETWORK_UDP_OPEN,
    CAP_NETWORK_UDP_READ, CAP_NETWORK_UDP_READ_BYTES, CAP_NETWORK_UDP_WRITE,
    CAP_NETWORK_UDP_WRITE_BYTES, CAP_NETWORK_WIFI_ASSOCIATE, CAP_NETWORK_WIFI_DISCONNECT,
    CAP_NETWORK_WIFI_STATUS, CAP_PWM_WRITE, CAP_RTC_NOW, CAP_RTC_SET, CAP_SPI_OPEN,
    CAP_SPI_TRANSFER, CAP_STORAGE_READ, CAP_STORAGE_SIZE, CAP_STORAGE_WRITE, CAP_TIME_NOW_MS,
    CAP_TIME_SLEEP_MS, CAP_UART_OPEN, CAP_UART_READ, CAP_UART_WRITE, CAP_WATCHDOG_CONFIGURE,
    CAP_WATCHDOG_KICK, FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES, MAX_BYTE_BUFFER_LEN, MAX_LOCALS,
};

#[cfg(feature = "fast-form")]
pub mod fast;

mod timed;
pub use timed::{Dispatch, DispatchForm, SliceLimits, DISPATCH_FORM};

#[cfg(all(feature = "fast-test-hooks", target_os = "none"))]
compile_error!(
    "`fast-test-hooks` lets a test run words the image check never saw; it must not be in a board image"
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteBuffer {
    len: u8,
    bytes: [u8; MAX_BYTE_BUFFER_LEN],
}

impl ByteBuffer {
    pub const fn empty() -> Self {
        Self {
            len: 0,
            bytes: [0; MAX_BYTE_BUFFER_LEN],
        }
    }

    pub fn from_slice(value: &[u8]) -> Result<Self, ByteBufferError> {
        if value.len() > MAX_BYTE_BUFFER_LEN {
            return Err(ByteBufferError);
        }
        let mut bytes = [0; MAX_BYTE_BUFFER_LEN];
        bytes[..value.len()].copy_from_slice(value);
        Ok(Self {
            len: value.len() as u8,
            bytes,
        })
    }

    pub const fn len(&self) -> usize {
        self.len as usize
    }

    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn as_slice(&self) -> &[u8] {
        &self.bytes[..self.len()]
    }
}

impl Default for ByteBuffer {
    // Always inlined: the interpreter's pop path empties a side-table entry
    // with `mem::take`, which calls this. Left to the compiler at the
    // ESP32's size-optimised level, it was an out-of-line call that grew
    // the dispatch loop by 183 bytes and cost about 160 cycles per GPIO
    // write in the `toggle` workload (1,638 -> 1,794; see CHANGELOG.d).
    #[inline(always)]
    fn default() -> Self {
        Self::empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteBufferError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Value {
    #[default]
    Unit,
    Bool(bool),
    U8(u8),
    U16(u16),
    U32(u32),
    I16(i16),
    Handle(Handle),
    Bytes(ByteBuffer),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Handle {
    pub index: u8,
    pub generation: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpioMode {
    Input,
    Output,
    InputPullup,
    InputPulldown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Low,
    High,
}

/// The kinds of bus a program opens by number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BusKind {
    I2c,
    Spi,
    Uart,
    Can,
}

/// The pins a bus takes while it is open: its lines (SDA and SCL, COPI,
/// CIPO and SCK, TX and RX). The runtime refuses to let anything else take
/// one of them, and refuses a bus whose line something else holds (BVM22,
/// "One owner per pin"). At most [`BusLines::MAX`] lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BusLines {
    pins: [u16; BusLines::MAX],
    len: u8,
}

impl BusLines {
    /// The most lines a bus has here: SPI's three, with room for one more.
    pub const MAX: usize = 4;

    /// A bus with no lines a program could reach (or no such bus).
    pub const NONE: Self = Self {
        pins: [0; Self::MAX],
        len: 0,
    };

    /// The lines `pins`. More than [`Self::MAX`] is a port bug, refused at
    /// compile time where the call is `const` and by a panic otherwise:
    /// dropping a line would let another owner take it.
    pub const fn new(pins: &[u16]) -> Self {
        assert!(pins.len() <= Self::MAX, "a bus has at most four lines");
        let mut lines = Self::NONE;
        let mut index = 0;
        while index < pins.len() {
            lines.pins[index] = pins[index];
            index += 1;
        }
        lines.len = pins.len() as u8;
        lines
    }

    pub fn pins(&self) -> &[u16] {
        &self.pins[..usize::from(self.len)]
    }

    pub fn contains(&self, pin: u16) -> bool {
        self.pins().contains(&pin)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HalError {
    InvalidPin,
    UnsupportedMode,
    ResourceBusy,
    BoardFault,
}

/// What the runtime needs from a board.
///
/// ## Release (BVM22, "Run-time faults and release")
///
/// Everything a program can leave driving has a way back to the *safe
/// state*: undriven, high impedance, no pull, peripheral function detached.
/// [`Runtime::release_all`] calls these when a run ends without keep, on a
/// fault, on `STOP` and on `RESET_VM`:
///
/// | resource                  | how a program takes it   | how it is released   |
/// |---------------------------|--------------------------|----------------------|
/// | GPIO pin                  | `gpio_open` (a handle)   | `gpio_close`         |
/// | PWM output                | `pwm_write` (a pin)      | `pwm_release`        |
/// | DAC output                | `dac_write_u12` (a pin)  | `dac_release`        |
/// | LED matrix                | `led_matrix_frame`       | `led_matrix_release` |
/// | I2C, SPI, UART, CAN bus   | `*_open` (a handle)      | `*_close`            |
/// | TCP, UDP socket           | `network_*_open`         | `network_*_close`    |
///
/// The release operations, [`Self::PIN_COUNT`] and [`Self::fault_stop`]
/// have **no default**: every port must write them, and a port that does
/// not fails to compile. A default that returned `Ok(())` would let a port
/// claim to have released a pin it left driving. (BVM22's later
/// `features!` macro generates the release arms per feature; until it
/// exists, every port implements every release, and one whose feature it
/// lacks returns `Ok(())` because it never drove anything.)
///
/// An `*_open` that fails has handed the runtime no token, so the runtime
/// cannot undo it: such an open must leave every pin it touched in the safe
/// state and nothing claimed.
pub trait BoardHal {
    /// The board's pin-number span: its highest pin number plus one, from the
    /// descriptor crate's compile-time pin table. At most 256 (checked when a
    /// [`Runtime`] is built). `pwm_write` and `dac_write_u12` on a pin at or
    /// beyond it are refused with `InvalidPin` before the HAL is called.
    const PIN_COUNT: u16;

    fn capabilities(&self) -> CapabilitySet;

    fn gpio_open(&mut self, pin: u16, mode: GpioMode) -> Result<u32, HalError>;
    fn gpio_write(&mut self, token: u32, level: Level) -> Result<(), HalError>;
    fn gpio_read(&mut self, token: u32) -> Result<Level, HalError>;
    /// Close an owned GPIO resource and return its pin to the safe state.
    /// `Ok(())` releases the token; `Err(_)` leaves the resource owned and
    /// retryable by the caller. A no-op is not conforming.
    fn gpio_close(&mut self, token: u32) -> Result<(), HalError>;

    // ## The release contract (BVM22, "Run-time faults and release")
    //
    // Every release below, and `gpio_close`, answers `Ok(())` for something
    // this HAL never opened or drove: a pin never driven, a bus never
    // opened, a feature the board does not offer. The runtime records an output *before* the HAL
    // call that drives it, so it releases things whose open or write
    // failed, and the fault-stop hook releases everything it could have
    // driven. A release that fails is fail-closed: the runtime keeps the
    // resource recorded and refuses every run until a release succeeds. So
    // a release that answers an error for a thing that was never there
    // locks the board until a power cycle (or a `RESET_VM` that abandons
    // it). Only a pin or controller that may still be driven may fail.
    //
    // The socket closes differ on purpose. The runtime calls them only for
    // a socket whose open succeeded, never on speculation, and their
    // defaults refuse: a board that implements an open but forgets its
    // close then fails closed (the socket stays recorded and runs are
    // refused) instead of leaking a live socket behind an `Ok`.

    /// Stop driving `pin` as a PWM output and return it to the safe state.
    /// Called for every pin a program passed to `pwm_write`, including pins
    /// whose write failed, so releasing a pin that was never driven must
    /// succeed.
    fn pwm_release(&mut self, pin: u16) -> Result<(), HalError>;

    /// [`Self::pwm_release`] for a DAC output.
    fn dac_release(&mut self, pin: u16) -> Result<(), HalError>;

    /// Blank the LED matrix and undrive its pins.
    fn led_matrix_release(&mut self) -> Result<(), HalError>;

    /// Close a bus opened by `i2c_open`, returning its pins to the safe
    /// state. `Err(_)` leaves the handle owned and retryable.
    fn i2c_close(&mut self, token: u32) -> Result<(), HalError>;

    /// [`Self::i2c_close`] for SPI.
    fn spi_close(&mut self, token: u32) -> Result<(), HalError>;

    /// The pins bus `bus` of `kind` takes while open, from the port's
    /// descriptor; [`BusLines::NONE`] for a bus the port does not have. No
    /// default, like the releases: a port with buses that answered "none"
    /// would let a GPIO handle, a PWM output or a chip select take a line
    /// under an open bus (BVM22, "One owner per pin").
    fn bus_lines(&self, kind: BusKind, bus: u16) -> BusLines;

    /// [`Self::i2c_close`] for a UART.
    fn uart_close(&mut self, token: u32) -> Result<(), HalError>;

    /// [`Self::i2c_close`] for CAN.
    fn can_close(&mut self, token: u32) -> Result<(), HalError>;

    /// Put every pin this HAL can drive into the safe state, by whatever
    /// means remain. Called whenever a release fails: by a live device
    /// (`board-vm-device`), which then keeps refusing runs until `STOP` or
    /// `RESET_VM` completes the release; by an image with no host (an
    /// embedded image, a boot autorun), which then halts; and by
    /// [`Runtime::fault_stop_and_abandon`]. The board stops driving outputs
    /// rather than leave them in an unknown state. Pins the board's own
    /// transport uses are left alone (no program can open them).
    ///
    /// It attempts every release even after one fails, and returns whether
    /// every one succeeded: `false` means a pin may still be driven. A
    /// caller that answers the host (`RESET_VM`) reports that; the others
    /// are already failing and halt or refuse runs either way.
    fn fault_stop(&mut self) -> bool;

    fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError>;
    fn now_ms(&self) -> u32;

    fn pwm_write(&mut self, _pin: u16, _duty: u16) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn adc_read(&mut self, _pin: u16) -> Result<u16, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn dac_write_u12(&mut self, _pin: u16, _sample: u16) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn i2c_open(&mut self, _bus: u16) -> Result<u32, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn i2c_write_u8(&mut self, _token: u32, _address: u16, _byte: u8) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn i2c_write(&mut self, _token: u32, _address: u16, _bytes: &[u8]) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn i2c_read_u8(&mut self, _token: u32, _address: u16) -> Result<u8, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn i2c_read(&mut self, _token: u32, _address: u16, _len: u8) -> Result<ByteBuffer, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn i2c_transfer(
        &mut self,
        _token: u32,
        _address: u16,
        _write_bytes: &[u8],
        _read_len: u8,
    ) -> Result<ByteBuffer, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn spi_open(&mut self, _bus: u16) -> Result<u32, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn spi_transfer(
        &mut self,
        _token: u32,
        _cs_pin: u16,
        _write_bytes: &[u8],
        _read_len: u8,
    ) -> Result<ByteBuffer, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn uart_open(&mut self, _bus: u16) -> Result<u32, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn uart_write(&mut self, _token: u32, _byte: u8) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn uart_read(&mut self, _token: u32) -> Result<u8, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn can_open(&mut self, _bus: u16) -> Result<u32, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn can_write(&mut self, _token: u32, _byte: u8) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn can_read(&mut self, _token: u32) -> Result<u8, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn rtc_now(&mut self) -> Result<u32, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn rtc_set(&mut self, _epoch_seconds: u32) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn watchdog_configure(&mut self, _timeout_ms: u32) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn watchdog_kick(&mut self) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn storage_write(&mut self, _region: u16, _offset: u16, _bytes: &[u8]) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn storage_read(
        &mut self,
        _region: u16,
        _offset: u16,
        _len: u8,
    ) -> Result<ByteBuffer, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn storage_size(&mut self, _region: u16) -> Result<u32, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn network_tcp_open(
        &mut self,
        _interface: u16,
        _remote_ipv4: u32,
        _remote_port: u16,
    ) -> Result<u32, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn network_tcp_write(&mut self, _token: u32, _byte: u8) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn network_tcp_read(&mut self, _token: u32) -> Result<u8, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn network_tcp_connected(&mut self, _token: u32) -> Result<bool, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn network_tcp_available(&mut self, _token: u32) -> Result<bool, HalError> {
        Err(HalError::UnsupportedMode)
    }

    /// Close an owned TCP resource. `Ok(())` releases the token; `Err(_)`
    /// leaves the resource owned and retryable by the caller.
    fn network_tcp_close(&mut self, _token: u32) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn network_udp_open(
        &mut self,
        _interface: u16,
        _remote_ipv4: u32,
        _remote_port: u16,
    ) -> Result<u32, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn network_udp_write(&mut self, _token: u32, _byte: u8) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn network_udp_read(&mut self, _token: u32) -> Result<u8, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn network_udp_write_bytes(&mut self, _token: u32, _bytes: &[u8]) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn network_udp_read_bytes(&mut self, _token: u32, _len: u8) -> Result<ByteBuffer, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn network_udp_available(&mut self, _token: u32) -> Result<bool, HalError> {
        Err(HalError::UnsupportedMode)
    }

    /// Close an owned UDP resource. `Ok(())` releases the token; `Err(_)`
    /// leaves the resource owned and retryable by the caller.
    fn network_udp_close(&mut self, _token: u32) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn network_wifi_associate(
        &mut self,
        _interface: u16,
        _ssid: &[u8],
        _passphrase: &[u8],
    ) -> Result<u8, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn network_wifi_disconnect(&mut self, _interface: u16) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn network_wifi_status(&mut self, _interface: u16) -> Result<u8, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn network_dns_resolve(&mut self, _interface: u16, _hostname: &[u8]) -> Result<u32, HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn network_dns_set_server(
        &mut self,
        _interface: u16,
        _server_ipv4: u32,
    ) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn store_program(
        &mut self,
        _program_id: u16,
        _slot: u8,
        _boot_policy: u8,
        _module: &[u8],
    ) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn led_matrix_frame(&mut self, _frame: [u32; 3]) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }

    fn supports_bootloader_reboot(&self) -> bool {
        false
    }

    fn reboot_to_bootloader(&mut self) -> Result<(), HalError> {
        Err(HalError::UnsupportedMode)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunStatus {
    Halted,
    BudgetExceeded,
    Faulted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunReport {
    pub status: RunStatus,
    pub instructions_executed: u32,
    pub return_value: Value,
    pub stack_depth: u8,
    pub open_handles: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunCursor {
    pub ip: usize,
    pub instructions_executed: u32,
    pub return_value: Value,
    /// What a timed run remembers between slices (see [`SliceLimits`]).
    clock: timed::RunClock,
    /// For a paused run of the fast form, which pause it is; 0 otherwise.
    #[cfg(feature = "fast-form")]
    fast: u32,
}

impl RunCursor {
    pub const fn new() -> Self {
        Self {
            ip: 0,
            instructions_executed: 0,
            return_value: Value::Unit,
            clock: timed::RunClock::NEW,
            #[cfg(feature = "fast-form")]
            fast: 0,
        }
    }
}

impl Default for RunCursor {
    fn default() -> Self {
        Self::new()
    }
}

/// How the caller treats the end of a run, which decides what
/// [`Runtime::release_all`] does when the run stops (BVM22's release table):
///
/// | the run stops with            | released                                 |
/// |-------------------------------|------------------------------------------|
/// | a fault (`Err`)               | everything; the cursor is reset          |
/// | `BudgetExceeded`, foreground  | everything; the cursor is reset          |
/// | `BudgetExceeded`, background  | nothing: a pause, resumed by the caller  |
/// | `Halted`, without keep        | everything                               |
/// | `Halted`, with keep           | nothing; all of it stays recorded        |
///
/// `keep` is the host's `keep_handles_after_run`; a module flagged
/// `FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES` keeps as well, whatever this
/// says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunEnd {
    /// The caller will resume the cursor after a budget stop.
    pub background: bool,
    /// The host asked to keep handles, stack and outputs after a halt.
    pub keep: bool,
}

impl RunEnd {
    /// A foreground run that keeps nothing (unless its module asks to).
    pub const FOREGROUND: Self = Self {
        background: false,
        keep: false,
    };
    /// A background run that keeps nothing when it halts.
    pub const BACKGROUND: Self = Self {
        background: true,
        keep: false,
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeError {
    pub ip: usize,
    pub kind: RuntimeErrorKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeErrorKind {
    InvalidBytecode,
    ValidationFailed,
    StackOverflow,
    StackUnderflow,
    TypeMismatch,
    UnsupportedCapability,
    HandleNotFound,
    ResourceBusy,
    InvalidPin,
    UnsupportedMode,
    BoardFault,
    ByteBufferTooLarge,
    /// A new run was asked to start on an operand stack whose depth is not
    /// the one the validator assumed (see [`entry_depth`]). Nothing ran and
    /// nothing changed; `ip` is 0. The device answers `InvalidProgram`.
    EntryDepthMismatch,
    /// Releasing resources failed (BVM22, "Run-time faults and release").
    /// A run ended (fault, foreground budget, halt without keep) and
    /// [`Runtime::release_all`] could not release everything; `ip` is where
    /// the run stopped. What could not be released stays recorded, and every
    /// run is refused with [`RuntimeErrorKind::CleanupPending`] until a
    /// release succeeds.
    /// The device answers `BoardFault`, "resource cleanup failed", with
    /// the offset.
    CleanupFailed,
    /// A run was asked to start while a failed release is still owed. Nothing
    /// ran; `ip` is 0. `STOP` or `RESET_VM` retries the release. The device
    /// answers `BoardFault`, "resource cleanup failed", with no offset.
    CleanupPending,
    /// The board's clock did not move while a timed run slept, or executed,
    /// for longer than any working clock allows (BVM27 2.2). The device
    /// answers `BoardFault`, "board clock is not advancing".
    ClockStuck,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HandleKind {
    Empty,
    Gpio,
    I2c,
    Spi,
    Uart,
    Can,
    NetworkTcp,
    NetworkUdp,
}

/// The bus a handle kind opens, if it is a bus.
fn bus_kind(kind: HandleKind) -> Option<BusKind> {
    match kind {
        HandleKind::I2c => Some(BusKind::I2c),
        HandleKind::Spi => Some(BusKind::Spi),
        HandleKind::Uart => Some(BusKind::Uart),
        HandleKind::Can => Some(BusKind::Can),
        HandleKind::Empty | HandleKind::Gpio | HandleKind::NetworkTcp | HandleKind::NetworkUdp => {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct HandleSlot {
    generation: u8,
    kind: HandleKind,
    token: u32,
    /// The pin or bus number the program opened (0 for a socket). Two open
    /// handles of one kind never name the same one: see
    /// [`Runtime::free_slot_for`].
    resource: u16,
    open: bool,
}

impl HandleSlot {
    /// An unused slot. A `const` so `Runtime::new` can be one too.
    const EMPTY: Self = Self {
        generation: 0,
        kind: HandleKind::Empty,
        token: 0,
        resource: 0,
        open: false,
    };
}

impl Default for HandleSlot {
    fn default() -> Self {
        Self::EMPTY
    }
}

/// One operand-stack or local slot, as the interpreter stores it.
///
/// ## Why not store [`Value`] directly?
///
/// A [`Value`] can hold a [`ByteBuffer`], so every `Value` is as big as its
/// biggest variant: 36 bytes. Storing the stack as `[Value; N]` meant every
/// push, pop, `DUP` and `LOCAL_GET` moved 36 bytes, even for a `bool`, and on
/// the ESP32 some of those moves were calls to `memcpy`. Measured on an
/// ESP32 at 240 MHz (BVM21 profiling, 2026-12-28), with the bench's `toggle`
/// loop, CPU cycles from one GPIO write to the next:
///
/// | build                                         | cycles |
/// |-----------------------------------------------|--------|
/// | `[Value; N]`, size-optimised (as shipped)     | 5,654  |
/// | `[Value; N]`, speed-optimised                 | 3,639  |
/// | 8-byte values, speed-optimised                | 2,429  |
/// | slots + inlined decoder, size-optimised       | 1,729  |
/// | ...and `binary_u32` inlined                   | 1,638  |
///
/// (Speed-optimised builds of the slot version were slower, 2,150 to 3,292
/// cycles, and so was placing the loop in the ESP32's IRAM: 1,990.)
///
/// MicroPython's interpreter, which was 3.4 to 3.9 times faster on the same
/// loop, keeps every stack entry in one machine word. A `Slot` is the same
/// idea within Board VM's typed values: eight bytes, tag plus payload, and a
/// `ByteBuffer` lives in a side table at the same index.
///
/// ```text
///   index      0        1        2         3
///   stack    [U8 2]  [Bytes]  [Bool t]  [Handle 0/1]      8 bytes each
///   bytes    [ -- ]  [a1 b2]  [ -- ]    [ -- ]           only read for Bytes
/// ```
///
/// The side-table entry at a `Bytes` slot's index is that slot's buffer; at
/// any other index it is not part of the VM's state and is never read. The
/// stack operations keep the two tables in step (see `push`, `pop_slot`,
/// `copy_to_top`, `swap`), so programs observe exactly the old semantics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    Unit,
    Bool(bool),
    // `U8` and `U16` hold their value zero-extended to 32 bits, so every
    // integer slot keeps its payload at the same offset and width and reading
    // one as a `u32` is a single load whatever its width. The value is always
    // in range for the variant: only `split` and the PUSH instructions make
    // these slots, from a `u8` or `u16`.
    U8(u32),
    U16(u32),
    U32(u32),
    I16(i16),
    Handle(Handle),
    /// A byte buffer, whose bytes are in the side table at this slot's index.
    Bytes,
}

impl Slot {
    /// Split a [`Value`] into its slot and, for `Bytes`, its buffer.
    #[inline(always)]
    fn split(value: Value) -> (Slot, Option<ByteBuffer>) {
        match value {
            Value::Unit => (Slot::Unit, None),
            Value::Bool(v) => (Slot::Bool(v), None),
            Value::U8(v) => (Slot::U8(v as u32), None),
            Value::U16(v) => (Slot::U16(v as u32), None),
            Value::U32(v) => (Slot::U32(v), None),
            Value::I16(v) => (Slot::I16(v), None),
            Value::Handle(v) => (Slot::Handle(v), None),
            Value::Bytes(v) => (Slot::Bytes, Some(v)),
        }
    }

    /// Rebuild the [`Value`]; `bytes` is read only for a `Bytes` slot.
    #[inline(always)]
    fn join(self, bytes: &ByteBuffer) -> Value {
        match self {
            Slot::Unit => Value::Unit,
            Slot::Bool(v) => Value::Bool(v),
            Slot::U8(v) => Value::U8(v as u8),
            Slot::U16(v) => Value::U16(v as u16),
            Slot::U32(v) => Value::U32(v),
            Slot::I16(v) => Value::I16(v),
            Slot::Handle(v) => Value::Handle(v),
            Slot::Bytes => Value::Bytes(*bytes),
        }
    }
}

// Field order is part of the interpreter's speed, so it is fixed with
// `repr(C)`: the fields the dispatch loop touches on every instruction come
// first, the byte-buffer side tables (36 bytes a slot) last. Ordered freely,
// `stack_len` landed after the side tables, 1,512 bytes into the struct, past
// the reach of an Xtensa load's offset (1,020 bytes), and every push and pop
// first had to build its address.
#[repr(C)]
pub struct Runtime<H, const MAX_STACK: usize, const MAX_HANDLES: usize>
where
    H: BoardHal,
{
    stack_len: usize,
    /// The operand stack, eight bytes a slot (see [`Slot`]).
    stack: [Slot; MAX_STACK],
    /// The run's local slots (`LOCAL_GET`/`LOCAL_SET`). They live beside the
    /// stack, not in `RunCursor`, so a paused background run keeps them while
    /// the cursor stays a small copyable value.
    locals: [Slot; MAX_LOCALS],
    handles: [HandleSlot; MAX_HANDLES],
    cleanup_pending: bool,
    cleanup_generation_bumped: bool,
    pending_dns_udp: Option<u32>,
    hal: H,
    /// The buffers of the stack's `Bytes` slots, at the same indexes.
    stack_bytes: [ByteBuffer; MAX_STACK],
    /// The buffers of the locals' `Bytes` slots, at the same indexes.
    local_bytes: [ByteBuffer; MAX_LOCALS],
    // The release records below sit after everything the dispatch loop
    // touches, so adding them moved no hot field.
    /// One bit per pin passed to `pwm_write`, set *before* the HAL is
    /// called: an adapter may start driving and then fail, so success is
    /// the wrong moment to record. Bit `p` is byte `p / 8`, bit `p % 8`.
    pwm_driven: DrivenPins,
    /// The same record for `dac_write_u12`.
    dac_driven: DrivenPins,
    /// Set before the HAL is called for `led_matrix_frame`.
    matrix_driven: bool,
    /// Every pin passed to `spi.transfer` as a chip select, recorded before
    /// the HAL is called. The chip select has no handle; the bus's close
    /// undrives it, so it is held until no SPI bus is open.
    chip_selects: DrivenPins,
    /// Instructions executed by every run since boot. It wraps, and only
    /// differences of it are used (BVM27 2.2): the report's own count
    /// saturates, so it cannot serve.
    counter: u32,
    /// The timed slice running now, if any (see [`SliceLimits`]).
    active: Option<timed::ActiveSlice>,
    /// The paused run of the fast form, if any. Appended last: the dispatch
    /// loop's fields keep their offsets.
    #[cfg(feature = "fast-form")]
    fast_paused: Option<fast::run::Paused>,
    #[cfg(feature = "fast-form")]
    fast_serial: u32,
    /// Which loop the last run entry ran in (see `fast::RanIn`).
    #[cfg(feature = "fast-form")]
    ran_in: Option<fast::RanIn>,
}

/// What a pin is being taken for, or held by (BVM22, "One owner per pin").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PinUse {
    /// A GPIO handle on the pin.
    Gpio,
    /// A line of an open bus.
    BusLine,
    /// A PWM output, recorded until the release.
    Pwm,
    /// A DAC output, recorded until the release.
    Dac,
    /// A chip select, recorded until no SPI bus is open.
    ChipSelect,
    /// An ADC read. It holds nothing afterwards (the port releases the pin
    /// on every path), but it reconfigures the pin while it samples and
    /// releases it after, so it may not touch a pin another owner holds.
    Sample,
}

impl PinUse {
    /// Whether a pin already held for `held` may be taken again for `self`:
    /// only by the same output again (a second PWM duty, DAC sample or
    /// chip select on one pin is the same owner). Everything else is a
    /// second owner.
    fn shares_with(self, held: PinUse) -> bool {
        self == held && matches!(self, PinUse::Pwm | PinUse::Dac | PinUse::ChipSelect)
    }
}

/// What [`Runtime::fault_stop_and_abandon`] forgot without the HAL agreeing
/// it was closed: the resources a fault-stop cannot reach, and whether the
/// fault-stop hook itself failed to undrive a pin.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Abandoned {
    pub tcp_sockets: u8,
    pub udp_sockets: u8,
    pub dns_socket: bool,
    /// The fault-stop hook reported a release it could not make: a pin may
    /// still be driven, and the runtime no longer records it.
    pub pins_still_driven: bool,
}

impl Abandoned {
    /// Nothing was abandoned and the hook undrove every pin: the reset left
    /// the board in the safe state.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Which pin-driven output [`Runtime::record_driven`] records.
#[derive(Debug, Clone, Copy)]
enum Output {
    Pwm,
    Dac,
}

/// A set of pins, one bit each, for pins `0..256`. BVM22 sizes this by the
/// board's `PIN_COUNT`; a fixed 32 bytes is used because a generic runtime
/// cannot size an array by `H::PIN_COUNT` on stable Rust. `PIN_COUNT` still
/// bounds which bits can ever be set (see [`Runtime::record_driven`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DrivenPins([u8; 32]);

impl DrivenPins {
    const NONE: Self = Self([0; 32]);

    fn insert(&mut self, pin: u16) {
        self.0[usize::from(pin / 8)] |= 1 << (pin % 8);
    }

    fn remove(&mut self, pin: u16) {
        self.0[usize::from(pin / 8)] &= !(1 << (pin % 8));
    }

    /// A pin beyond the record (256 and up) is never in it.
    fn contains(&self, pin: u16) -> bool {
        self.0
            .get(usize::from(pin / 8))
            .is_some_and(|byte| byte & (1 << (pin % 8)) != 0)
    }

    fn is_empty(&self) -> bool {
        self.0.iter().all(|byte| *byte == 0)
    }
}

impl<H, const MAX_STACK: usize, const MAX_HANDLES: usize> Runtime<H, MAX_STACK, MAX_HANDLES>
where
    H: BoardHal,
{
    /// A `const fn`, so a firmware image can place the runtime in a `static`
    /// that the build lays out, instead of building it at boot on a stack
    /// that may be as small as 1 KB (the Uno R4 WiFi's main stack).
    /// Refused at compile time for a HAL whose `PIN_COUNT` exceeds what
    /// the driven-pin records hold.
    const PIN_COUNT_FITS: () = assert!(H::PIN_COUNT <= 256, "PIN_COUNT is at most 256");

    pub const fn new(hal: H) -> Self {
        // Forces the assertion above when this runtime type is built.
        #[allow(clippy::let_unit_value)]
        let () = Self::PIN_COUNT_FITS;
        Self {
            hal,
            stack: [Slot::Unit; MAX_STACK],
            stack_bytes: [ByteBuffer::empty(); MAX_STACK],
            stack_len: 0,
            locals: [Slot::Unit; MAX_LOCALS],
            local_bytes: [ByteBuffer::empty(); MAX_LOCALS],
            handles: [HandleSlot::EMPTY; MAX_HANDLES],
            cleanup_pending: false,
            cleanup_generation_bumped: false,
            pending_dns_udp: None,
            pwm_driven: DrivenPins::NONE,
            dac_driven: DrivenPins::NONE,
            matrix_driven: false,
            chip_selects: DrivenPins::NONE,
            counter: 0,
            active: None,
            #[cfg(feature = "fast-form")]
            fast_paused: None,
            #[cfg(feature = "fast-form")]
            fast_serial: 0,
            #[cfg(feature = "fast-form")]
            ran_in: None,
        }
    }

    /// Every public run entry starts here: one that refuses before running
    /// leaves no record of a loop.
    pub(crate) fn forget_ran_in(&mut self) {
        #[cfg(feature = "fast-form")]
        {
            self.ran_in = None;
        }
    }

    /// A release ends a paused fast run.
    fn forget_fast_run(&mut self) {
        #[cfg(feature = "fast-form")]
        {
            self.fast_paused = None;
        }
    }

    /// Every entry of the stack interpreter: it ends a paused fast run, and a
    /// cursor of the fast form cannot be run here.
    #[cfg(feature = "fast-form")]
    fn leave_fast(&mut self, code_len: usize, cursor: &mut RunCursor) -> Result<(), RuntimeError> {
        self.fast_paused = None;
        if cursor.fast == 0 {
            self.ran_in = Some(fast::RanIn::Stack(None));
            return Ok(());
        }
        *cursor = RunCursor::new();
        let kind = match self.release_all() {
            Ok(()) => RuntimeErrorKind::BoardFault,
            Err(_) => RuntimeErrorKind::CleanupFailed,
        };
        Err(RuntimeError { ip: code_len, kind })
    }

    pub fn hal(&self) -> &H {
        &self.hal
    }

    pub fn hal_mut(&mut self) -> &mut H {
        &mut self.hal
    }

    /// How many values are on the operand stack now. A new run starts only
    /// when this equals the module's entry depth (see [`Self::run_module`]).
    pub fn stack_depth(&self) -> usize {
        self.stack_len
    }

    /// Release everything the program holds, in one pass (BVM22, "One
    /// release function").
    ///
    /// Empties the operand stack and the locals, closes the pending DNS
    /// socket, closes every open handle through its kind's close, releases
    /// every pin in the PWM and DAC records, and releases the LED matrix if
    /// it was driven. Every resource is attempted even after one fails. A
    /// resource whose release failed stays recorded, the first error is
    /// returned, and every run is refused (`CleanupPending`) until a later
    /// `release_all` succeeds; everything else is cleared.
    ///
    /// Before closing, every open handle's generation is bumped once, so a
    /// copy of a handle that survives anywhere can never name the slot again.
    pub fn release_all(&mut self) -> Result<(), RuntimeError> {
        self.forget_fast_run();
        self.stack_len = 0;
        self.clear_locals();
        self.mark_cleanup_pending();
        let mut first_error = None;
        let mut note = |result: Result<(), HalError>| match result {
            Ok(()) => true,
            Err(error) => {
                first_error.get_or_insert(RuntimeError {
                    ip: 0,
                    kind: hal_error_kind(error),
                });
                false
            }
        };
        if let Some(token) = self.pending_dns_udp {
            if note(self.hal.network_udp_close(token)) {
                self.pending_dns_udp = None;
            }
        }
        for slot in self.handles.iter_mut().take(u8::MAX as usize) {
            if !slot.open {
                continue;
            }
            let closed = match slot.kind {
                HandleKind::Gpio => self.hal.gpio_close(slot.token),
                HandleKind::I2c => self.hal.i2c_close(slot.token),
                HandleKind::Spi => self.hal.spi_close(slot.token),
                HandleKind::Uart => self.hal.uart_close(slot.token),
                HandleKind::Can => self.hal.can_close(slot.token),
                HandleKind::NetworkTcp => self.hal.network_tcp_close(slot.token),
                HandleKind::NetworkUdp => self.hal.network_udp_close(slot.token),
                // An open slot always has a kind; nothing to close.
                HandleKind::Empty => Ok(()),
            };
            if note(closed) {
                *slot = HandleSlot {
                    generation: slot.generation,
                    ..HandleSlot::default()
                };
            }
        }
        for pin in 0..H::PIN_COUNT {
            if self.pwm_driven.contains(pin) && note(self.hal.pwm_release(pin)) {
                self.pwm_driven.remove(pin);
            }
            if self.dac_driven.contains(pin) && note(self.hal.dac_release(pin)) {
                self.dac_driven.remove(pin);
            }
        }
        if self.matrix_driven && note(self.hal.led_matrix_release()) {
            self.matrix_driven = false;
        }
        // A chip select is undriven by its bus's close: once no SPI bus is
        // open, none is held.
        if !self.holds_open(HandleKind::Spi) {
            self.chip_selects = DrivenPins::NONE;
        }
        if let Some(error) = first_error {
            self.cleanup_pending = true;
            Err(error)
        } else {
            self.cleanup_pending = false;
            self.cleanup_generation_bumped = false;
            Ok(())
        }
    }

    /// The last resort when [`Self::release_all`] keeps failing (BVM22,
    /// "When release fails"): call the HAL's fault-stop hook, then forget
    /// everything the program held, and say which resources were abandoned.
    ///
    /// | resource                      | after this                          |
    /// |-------------------------------|-------------------------------------|
    /// | GPIO and bus handles, the PWM and DAC records, the LED matrix | undriven by `fault_stop`, then forgotten |
    /// | TCP and UDP sockets, the pending DNS socket | abandoned: forgotten, and reported in [`Abandoned`] |
    ///
    /// The distinction is what can still act on the world. A pin-driving
    /// resource is safe once `fault_stop` has undriven its pins, whatever its
    /// own close said. A socket is not a pin: `fault_stop` cannot reach it,
    /// so it is reported, because the network peer may still see it open.
    ///
    /// If the hook itself reports a release it could not make, a pin may
    /// still be driven. The runtime forgets everything all the same (a board
    /// that kept refusing runs would be locked with the pin driven anyway,
    /// and only a reflash or power cycle could then reach it), and says so:
    /// [`Abandoned::pins_still_driven`].
    ///
    /// Afterwards nothing is recorded, the stack and locals are empty, every
    /// handle that was open is stale (its generation is bumped once), and
    /// runs are no longer refused with `CleanupPending`.
    pub fn fault_stop_and_abandon(&mut self) -> Abandoned {
        let stopped = self.hal.fault_stop();
        self.forget_fast_run();
        self.stack_len = 0;
        self.clear_locals();
        self.mark_cleanup_pending();
        let mut abandoned = Abandoned {
            dns_socket: self.pending_dns_udp.take().is_some(),
            pins_still_driven: !stopped,
            ..Abandoned::default()
        };
        for slot in self.handles.iter_mut().take(u8::MAX as usize) {
            if !slot.open {
                continue;
            }
            match slot.kind {
                HandleKind::NetworkTcp => {
                    abandoned.tcp_sockets = abandoned.tcp_sockets.saturating_add(1)
                }
                HandleKind::NetworkUdp => {
                    abandoned.udp_sockets = abandoned.udp_sockets.saturating_add(1)
                }
                _ => {}
            }
            *slot = HandleSlot {
                generation: slot.generation,
                ..HandleSlot::default()
            };
        }
        self.pwm_driven = DrivenPins::NONE;
        self.dac_driven = DrivenPins::NONE;
        self.matrix_driven = false;
        self.chip_selects = DrivenPins::NONE;
        self.cleanup_pending = false;
        self.cleanup_generation_bumped = false;
        abandoned
    }

    /// Whether an earlier release failed, so that every run is refused with
    /// `CleanupPending` until [`Self::release_all`] succeeds (BVM22, "When
    /// release fails").
    pub fn cleanup_pending(&self) -> bool {
        self.cleanup_pending
    }

    /// Whether a release is still owed: a handle is open, a pin or the
    /// matrix is recorded as driven, the DNS socket is pending, or an earlier
    /// release failed. (The stack is not counted: it holds no hardware.)
    pub fn holds_resources(&self) -> bool {
        self.cleanup_pending
            || self.pending_dns_udp.is_some()
            || self.open_handle_count() != 0
            || !self.pwm_driven.is_empty()
            || !self.dac_driven.is_empty()
            || self.matrix_driven
    }

    /// Run `module` from its first instruction, in the foreground: a fault,
    /// a budget stop or a halt releases everything, unless the module is
    /// flagged to keep its handles and it halted.
    pub fn run_module(
        &mut self,
        module: &Module<'_>,
        instruction_budget: u32,
    ) -> Result<RunReport, RuntimeError> {
        self.run_module_slice(
            module,
            &mut RunCursor::new(),
            instruction_budget,
            RunEnd::FOREGROUND,
        )
    }

    /// Run bare `code` (no module container, so no flags and no constant
    /// pool) from its first instruction, in the foreground. Its entry depth
    /// is 0 and it never keeps.
    pub fn run_code(
        &mut self,
        code: &[u8],
        instruction_budget: u32,
    ) -> Result<RunReport, RuntimeError> {
        self.run_code_slice(
            code,
            &mut RunCursor::new(),
            instruction_budget,
            RunEnd::FOREGROUND,
        )
    }

    /// Run or resume `module` for at most `instruction_budget` instructions.
    /// `end` says what the caller does with the run when it stops (see
    /// [`RunEnd`]).
    pub fn run_module_slice(
        &mut self,
        module: &Module<'_>,
        cursor: &mut RunCursor,
        instruction_budget: u32,
        end: RunEnd,
    ) -> Result<RunReport, RuntimeError> {
        self.forget_ran_in();
        self.ensure_cleanup_complete()?;
        if validate(module, self.hal.capabilities(), MAX_STACK as u8).is_err() {
            let refused = RuntimeError {
                ip: 0,
                kind: RuntimeErrorKind::ValidationFailed,
            };
            // A new run that fails validation never started: nothing to
            // release, and the refusal changes nothing. A *resumed* run that
            // fails it (the board's capabilities changed under a paused
            // background run) is over: it can never run on, so nothing owns
            // what it holds, and it is released like a fault.
            if is_fresh(cursor) {
                return Err(refused);
            }
            return self.finish(Err(refused), cursor, end);
        }
        self.start(
            module.code,
            module.const_pool,
            entry_depth(module),
            cursor,
            instruction_budget,
            module_end(module, end),
        )
    }

    /// [`run_module_slice`](Self::run_module_slice) for a module the caller
    /// has already validated, so that a long background run pays for
    /// validation once instead of once per slice.
    ///
    /// The caller vouches that `module` passed [`validate`] against
    /// `admitted_for` and this runtime's `MAX_STACK`, and that its bytes have
    /// not changed since. The runtime cannot check the bytes, but it can check
    /// the other input to validation: if the HAL's capabilities are no longer
    /// `admitted_for`, the module is validated again.
    ///
    /// | HAL capabilities now   | validation     |
    /// |------------------------|----------------|
    /// | equal `admitted_for`   | skipped        |
    /// | anything else          | runs again     |
    ///
    /// Skipping validation cannot make execution memory-unsafe: the
    /// interpreter checks every instruction, as it does for [`Self::run_code`].
    pub fn run_admitted_module_slice(
        &mut self,
        module: &Module<'_>,
        admitted_for: CapabilitySet,
        cursor: &mut RunCursor,
        instruction_budget: u32,
        end: RunEnd,
    ) -> Result<RunReport, RuntimeError> {
        self.forget_ran_in();
        if self.hal.capabilities() != admitted_for {
            return self.run_module_slice(module, cursor, instruction_budget, end);
        }
        self.ensure_cleanup_complete()?;
        self.start(
            module.code,
            module.const_pool,
            entry_depth(module),
            cursor,
            instruction_budget,
            module_end(module, end),
        )
    }

    /// Run or resume bare `code`; see [`Self::run_module_slice`].
    pub fn run_code_slice(
        &mut self,
        code: &[u8],
        cursor: &mut RunCursor,
        instruction_budget: u32,
        end: RunEnd,
    ) -> Result<RunReport, RuntimeError> {
        self.forget_ran_in();
        self.ensure_cleanup_complete()?;
        self.start(code, &[], 0, cursor, instruction_budget, end)
    }

    /// The common entry of every run: check where a new run starts, then hand
    /// over to the interpreter.
    ///
    /// ## The entry-depth rule (BVM22, "Run entry state")
    ///
    /// `validate` proves its stack bounds assuming the run begins with the
    /// operand stack at the module's *entry depth*: 0, or 1 for a module that
    /// requests persistent handles (it is written to receive one handle left
    /// by an earlier run). Nothing made that assumption true before this
    /// check. A fresh run cleared the locals but not the stack, so a run
    /// after one that left values began deeper than the validator assumed,
    /// and a flagged module on an empty stack began shallower:
    ///
    /// ```text
    ///   run 1: PUSH 1; PUSH 2; HALT          leaves depth 2
    ///   run 2: (validated from depth 0)      starts at depth 2: the
    ///                                        validator's bound is now false
    /// ```
    ///
    /// The interpreter's own push and pop checks still stopped any overflow
    /// or underflow, so this was never a memory-safety hole; but the
    /// validator's guarantee was false, and a run could fault after it had
    /// already driven pins.
    ///
    /// | cursor               | stack depth          | result                     |
    /// |----------------------|----------------------|----------------------------|
    /// | fresh (ip 0, 0 run)  | equals entry depth   | runs                       |
    /// | fresh                | anything else        | `EntryDepthMismatch`, ip 0 |
    /// | resumed (anything)   | not checked          | runs on from the cursor    |
    ///
    /// The refusal changes nothing: it comes before the interpreter, and the
    /// runtime does not clear the stack itself, because that would silently
    /// drop the handle a flagged module was written to receive. The host
    /// recovers with `RESET_VM` or the reset flag.
    ///
    /// A cursor that paused before executing anything (a budget of 0) is
    /// indistinguishable from a fresh one and is checked again. That is
    /// harmless: nothing has touched the stack since the first check passed.
    ///
    /// After the interpreter stops, [`Self::finish`] applies the release
    /// table. Both live here, outside the dispatch loop, so the loop itself
    /// is unchanged by either.
    fn start(
        &mut self,
        code: &[u8],
        const_pool: &[u8],
        entry_depth: usize,
        cursor: &mut RunCursor,
        instruction_budget: u32,
        end: RunEnd,
    ) -> Result<RunReport, RuntimeError> {
        #[cfg(feature = "fast-form")]
        self.leave_fast(code.len(), cursor)?;
        if is_fresh(cursor) && self.stack_len != entry_depth {
            return Err(RuntimeError {
                ip: 0,
                kind: RuntimeErrorKind::EntryDepthMismatch,
            });
        }
        let outcome = match self.leave_timing(cursor) {
            Ok(()) => {
                self.run_code_slice_with_const_pool(code, const_pool, cursor, instruction_budget)
            }
            Err(error) => Err(error),
        };
        self.finish(outcome, cursor, end)
    }

    /// Apply BVM22's release table to how a run stopped (see [`RunEnd`]).
    ///
    /// When the run is over and keeps nothing, everything is released and
    /// the report is rebuilt, so it describes what is left: no handles and
    /// an empty stack. If the release fails, the answer is `CleanupFailed`
    /// at the instruction where the run stopped, replacing a fault's own
    /// kind: the host must learn first that the board still holds
    /// something.
    fn finish(
        &mut self,
        outcome: Result<RunReport, RuntimeError>,
        cursor: &mut RunCursor,
        end: RunEnd,
    ) -> Result<RunReport, RuntimeError> {
        let report = match outcome {
            Ok(report) => report,
            Err(error) => {
                // A fault ends the run whatever `end` says; its cursor is
                // discarded, so it cannot be resumed past the fault.
                *cursor = RunCursor::new();
                return match self.release_all() {
                    Ok(()) => Err(error),
                    Err(_) => Err(RuntimeError {
                        ip: error.ip,
                        kind: RuntimeErrorKind::CleanupFailed,
                    }),
                };
            }
        };
        let over_and_released = match report.status {
            RunStatus::BudgetExceeded => !end.background,
            RunStatus::Halted => !end.keep,
            RunStatus::Faulted => true,
        };
        if !over_and_released {
            return Ok(report);
        }
        let stopped_at = cursor.ip;
        if report.status == RunStatus::BudgetExceeded {
            // A foreground budget stop is the end of the run: nothing can
            // resume it, so nothing owns what it left.
            *cursor = RunCursor::new();
        }
        match self.release_all() {
            Ok(()) => Ok(self.report(
                report.status,
                report.instructions_executed,
                report.return_value,
            )),
            Err(_) => Err(RuntimeError {
                ip: stopped_at,
                kind: RuntimeErrorKind::CleanupFailed,
            }),
        }
    }

    // dispatch-form: begin (hashed, see `DISPATCH_FORM`)
    // The loop keeps the instruction pointer and the budget meter in
    // locals and writes them back to the cursor once, when the slice ends
    // (budget, halt, return or error). Stored through `cursor` on every
    // instruction they cost a load and a store per bytecode. The executed
    // count is derived at the end: n saturating increments of a u32 equal one
    // saturating add of n. The budget is checked only where a program can go
    // backwards (see `BudgetMeter`). On every exit the cursor ends exactly as the
    // per-instruction version left it: a decode error before the ip moves, any
    // other error after it (a failed jump leaves the next ip).
    // With `hot-path-in-ram`, the dispatch loop (and `call`, below) run from
    // RAM on chips that fetch flash through a cache: the ESP32's IRAM, the
    // RP2040's SRAM. From cached flash the loop's speed depends on which other
    // code and data share its cache sets, which changes with anything else
    // linked into the image; from RAM it does not. A board crate turns the
    // feature on; the section names are those its linker script maps to RAM.
    // The function is then never inlined: a section belongs to a function, so
    // inlined into its caller the loop would run from wherever the caller is
    // (link-time optimisation did exactly that on the RP2040).
    #[cfg_attr(feature = "hot-path-in-ram", inline(never))]
    #[cfg_attr(
        all(feature = "hot-path-in-ram", target_arch = "xtensa"),
        link_section = ".iram1.board_vm_run"
    )]
    #[cfg_attr(
        all(feature = "hot-path-in-ram", target_arch = "arm"),
        link_section = ".data.board_vm_run"
    )]
    fn run_code_slice_with_const_pool(
        &mut self,
        code: &[u8],
        const_pool: &[u8],
        cursor: &mut RunCursor,
        instruction_budget: u32,
    ) -> Result<RunReport, RuntimeError> {
        // A cursor that has executed nothing is a fresh run: give it clean
        // locals so a value left by a previous program can never leak in.
        if is_fresh(cursor) {
            self.clear_locals();
        }
        let mut ip = cursor.ip;
        let mut meter = BudgetMeter::new(instruction_budget);
        let mut return_value = cursor.return_value;
        let outcome = self.run_loop(code, const_pool, &mut ip, &mut meter, &mut return_value);
        cursor.ip = ip;
        cursor.return_value = return_value;
        cursor.instructions_executed = meter.add_executed_to(cursor.instructions_executed);
        self.counter = self.counter.wrapping_add(meter.add_executed_to(0));
        let status = outcome?;
        Ok(self.report(status, cursor.instructions_executed, cursor.return_value))
    }

    #[inline(always)]
    fn run_loop(
        &mut self,
        code: &[u8],
        const_pool: &[u8],
        ip: &mut usize,
        meter: &mut BudgetMeter,
        return_value: &mut Value,
    ) -> Result<RunStatus, RuntimeError> {
        // Check point 1 of 3: slice entry. Nothing has run yet, so this stops
        // only a zero budget, which must execute nothing.
        if *ip < code.len() && meter.budget_is_spent() {
            return Ok(RunStatus::BudgetExceeded);
        }
        while *ip < code.len() {
            let instruction_ip = *ip;
            // The instruction is counted once, here or just below, depending
            // on `COUNT_BEFORE_DECODE`. An instruction that does not decode
            // is not counted either way.
            if COUNT_BEFORE_DECODE {
                meter.count_instruction();
            }
            let (op, next_ip) = match decode_next(code, *ip) {
                Ok(decoded) => decoded,
                Err(_) => {
                    if COUNT_BEFORE_DECODE {
                        meter.uncount_instruction();
                    }
                    return Err(RuntimeError {
                        ip: instruction_ip,
                        kind: RuntimeErrorKind::InvalidBytecode,
                    });
                }
            };
            *ip = next_ip;
            if !COUNT_BEFORE_DECODE {
                meter.count_instruction();
            }

            match op {
                Op::Halt => return Ok(RunStatus::Halted),
                Op::Nop => {}
                Op::PushFalse => self.push_slot(Slot::Bool(false), instruction_ip)?,
                Op::PushTrue => self.push_slot(Slot::Bool(true), instruction_ip)?,
                Op::PushU8(value) => self.push_slot(Slot::U8(value as u32), instruction_ip)?,
                Op::PushU16(value) => self.push_slot(Slot::U16(value as u32), instruction_ip)?,
                Op::PushU32(value) => self.push_slot(Slot::U32(value), instruction_ip)?,
                Op::PushI16(value) => self.push_slot(Slot::I16(value), instruction_ip)?,
                Op::PushBytes { offset, len } => {
                    let start = offset as usize;
                    let end = start.checked_add(len as usize).ok_or(RuntimeError {
                        ip: instruction_ip,
                        kind: RuntimeErrorKind::InvalidBytecode,
                    })?;
                    let Some(bytes) = const_pool.get(start..end) else {
                        return Err(RuntimeError {
                            ip: instruction_ip,
                            kind: RuntimeErrorKind::InvalidBytecode,
                        });
                    };
                    let buffer = ByteBuffer::from_slice(bytes).map_err(|_| RuntimeError {
                        ip: instruction_ip,
                        kind: RuntimeErrorKind::ByteBufferTooLarge,
                    })?;
                    self.push(Value::Bytes(buffer), instruction_ip)?;
                }
                Op::Dup => self.copy_to_top(1, instruction_ip)?,
                Op::Drop => {
                    // Not `pop`: that builds a whole `Value` only to drop it.
                    let slot = self.pop_slot(instruction_ip)?;
                    self.discard_popped(slot);
                }
                Op::Swap => self.swap(instruction_ip)?,
                Op::Over => self.copy_to_top(2, instruction_ip)?,
                // Check point 2 of 3: a jump that was taken and went
                // backwards. These three arms are the only places the loop
                // can move to a lower offset, so they are the only places a
                // program can repeat itself. `jump` reports whether the
                // budget is spent; the jump itself has already happened and
                // been counted, so a resumed run continues at its target.
                Op::JumpS8(offset) => {
                    if jump(ip, offset, code.len(), instruction_ip, meter)? {
                        return Ok(RunStatus::BudgetExceeded);
                    }
                }
                Op::JumpIfFalseS8(offset) => {
                    if !self.pop_bool(instruction_ip)?
                        && jump(ip, offset, code.len(), instruction_ip, meter)?
                    {
                        return Ok(RunStatus::BudgetExceeded);
                    }
                }
                Op::JumpIfTrueS8(offset) => {
                    if self.pop_bool(instruction_ip)?
                        && jump(ip, offset, code.len(), instruction_ip, meter)?
                    {
                        return Ok(RunStatus::BudgetExceeded);
                    }
                }
                // Check point 3 of 3: the return of a capability call that
                // may have waited. A backward jump bounds how often a
                // program can repeat itself; it does not bound how long a
                // straight line of calls can take. `PUSH 65535; DUP; CALL
                // time.sleep_ms; DUP; CALL time.sleep_ms; ...` never jumps
                // back and sleeps for 65 seconds every three bytes. So a
                // slice whose budget is spent also ends when such a call
                // returns, provided there is more of the program to run.
                Op::CallU8(capability_id) => {
                    self.call(capability_id as u16, instruction_ip)?;
                    if self.call_ends_slice(
                        capability_id as u16,
                        instruction_ip,
                        *ip,
                        code.len(),
                        meter,
                    )? {
                        return Ok(RunStatus::BudgetExceeded);
                    }
                }
                Op::CallU16(capability_id) => {
                    self.call(capability_id, instruction_ip)?;
                    if self.call_ends_slice(
                        capability_id,
                        instruction_ip,
                        *ip,
                        code.len(),
                        meter,
                    )? {
                        return Ok(RunStatus::BudgetExceeded);
                    }
                }
                Op::LocalGet(index) => self.local_get(index, instruction_ip)?,
                Op::LocalSet(index) => self.local_set(index, instruction_ip)?,
                Op::AddU32 => self.binary_u32(instruction_ip, u32::wrapping_add)?,
                Op::SubU32 => self.binary_u32(instruction_ip, u32::wrapping_sub)?,
                Op::MulU32 => self.binary_u32(instruction_ip, u32::wrapping_mul)?,
                Op::AndU32 => self.binary_u32(instruction_ip, |a, b| a & b)?,
                Op::OrU32 => self.binary_u32(instruction_ip, |a, b| a | b)?,
                Op::XorU32 => self.binary_u32(instruction_ip, |a, b| a ^ b)?,
                // Shift counts are taken modulo 32, matching the spec and the
                // C lowering (`a << (b & 31)`), so no shift is undefined.
                Op::ShlU32 => self.binary_u32(instruction_ip, |a, b| a << (b & 31))?,
                Op::ShrU32 => self.binary_u32(instruction_ip, |a, b| a >> (b & 31))?,
                Op::EqU32 => self.binary_to_slot(instruction_ip, |a, b| Slot::Bool(a == b))?,
                Op::LtU32 => self.binary_to_slot(instruction_ip, |a, b| Slot::Bool(a < b))?,
                // The unary operators rewrite the top slot where it is. When
                // the top is not the operand type (or there is none), the pop
                // below reports the error exactly as it always has.
                Op::NezU32 => {
                    if !self.rewrite_top(|slot| match slot {
                        Slot::U8(x) | Slot::U16(x) | Slot::U32(x) => Some(Slot::Bool(x != 0)),
                        _ => None,
                    }) {
                        let a = self.pop_u32(instruction_ip)?;
                        self.push_slot(Slot::Bool(a != 0), instruction_ip)?;
                    }
                }
                Op::BoolToU32 => {
                    if !self.rewrite_top(|slot| match slot {
                        Slot::Bool(b) => Some(Slot::U32(b as u32)),
                        _ => None,
                    }) {
                        let a = self.pop_bool(instruction_ip)?;
                        self.push_slot(Slot::U32(a as u32), instruction_ip)?;
                    }
                }
                Op::ReturnTop => {
                    *return_value = self.pop(instruction_ip)?;
                    return Ok(RunStatus::Halted);
                }
            }
        }

        Ok(RunStatus::Halted)
    }
    // dispatch-form: end

    fn report(
        &self,
        status: RunStatus,
        instructions_executed: u32,
        return_value: Value,
    ) -> RunReport {
        RunReport {
            status,
            instructions_executed,
            return_value,
            stack_depth: self.stack_len as u8,
            open_handles: self.open_handle_count(),
        }
    }

    /// Dispatch one capability call: GPIO and time here, the rest in
    /// [`Self::call_extended`].
    ///
    /// The split is for stack depth, not speed. A `match` gets one stack frame
    /// sized for its largest arm, and the I2C, SPI, storage and network arms
    /// hold byte buffers: when every capability lived in this one function its
    /// frame was 664 bytes on a Cortex-M4, so a GPIO write paid a TCP read's
    /// stack. That pushed the embedded VM 484 bytes and the live VM 812 bytes
    /// past the Uno R4 WiFi's 1 KB main stack (measured by stack painting).
    /// `call_extended` is never inlined, so its frame exists only while one of
    /// its capabilities runs.
    #[cfg_attr(
        all(feature = "hot-path-in-ram", target_arch = "xtensa"),
        link_section = ".iram1.board_vm_call"
    )]
    #[cfg_attr(
        all(feature = "hot-path-in-ram", target_arch = "arm"),
        link_section = ".data.board_vm_call"
    )]
    #[cfg_attr(feature = "hot-path-in-ram", inline(never))]
    fn call(&mut self, capability_id: u16, ip: usize) -> Result<(), RuntimeError> {
        match capability_id {
            CAP_GPIO_OPEN => {
                let mode = self.pop_gpio_mode(ip)?;
                let pin = self.pop_u16(ip)?;
                let slot = self.free_slot_for(HandleKind::Gpio, pin, ip)?;
                let token = self.hal.gpio_open(pin, mode).map_err(|err| RuntimeError {
                    ip,
                    kind: hal_error_kind(err),
                })?;
                let handle = self.alloc_handle(slot, HandleKind::Gpio, token, pin);
                self.push_slot(Slot::Handle(handle), ip)
            }
            CAP_GPIO_WRITE => {
                // The usual case, a handle under a bool, takes both operands
                // with one check; anything else pops them one at a time, so
                // its error and the stack it leaves are as before.
                let len = self.stack_len;
                let both = len
                    .checked_sub(2)
                    .and_then(|below| self.stack.get_mut(below..len))
                    .and_then(|pair| <&mut [Slot; 2]>::try_from(pair).ok())
                    .and_then(|[lower, top]| match (*lower, *top) {
                        (Slot::Handle(handle), Slot::Bool(high)) => {
                            *lower = Slot::Unit;
                            *top = Slot::Unit;
                            Some((handle, high))
                        }
                        _ => None,
                    });
                let (handle, high) = match both {
                    Some(operands) => {
                        self.stack_len = len - 2;
                        operands
                    }
                    None => {
                        let high = self.pop_bool(ip)?;
                        (self.pop_handle(ip)?, high)
                    }
                };
                let level = if high { Level::High } else { Level::Low };
                let token = self.handle_token(handle, HandleKind::Gpio, ip)?;
                self.hal
                    .gpio_write(token, level)
                    .map_err(|err| RuntimeError {
                        ip,
                        kind: hal_error_kind(err),
                    })
            }
            CAP_GPIO_READ => {
                let handle = self.pop_handle(ip)?;
                let token = self.handle_token(handle, HandleKind::Gpio, ip)?;
                let level = self.hal.gpio_read(token).map_err(|err| RuntimeError {
                    ip,
                    kind: hal_error_kind(err),
                })?;
                self.push_slot(Slot::Bool(level == Level::High), ip)
            }
            CAP_GPIO_CLOSE => {
                let handle = self.pop_handle(ip)?;
                let token = self.handle_token(handle, HandleKind::Gpio, ip)?;
                self.hal.gpio_close(token).map_err(|err| RuntimeError {
                    ip,
                    kind: hal_error_kind(err),
                })?;
                self.close_handle(handle, ip)
            }
            CAP_TIME_SLEEP_MS => {
                let duration_ms = self.pop_u16(ip)?;
                // A timed run sleeps after the call returns, where the
                // instruction count is known (`call_ends_slice`).
                if let Some(slice) = self.active.as_mut() {
                    slice.asked_sleep_ms = duration_ms;
                    return Ok(());
                }
                self.hal.sleep_ms(duration_ms).map_err(|err| RuntimeError {
                    ip,
                    kind: hal_error_kind(err),
                })
            }
            CAP_TIME_NOW_MS => {
                let now = self.hal.now_ms();
                self.push(Value::U32(now), ip)
            }
            _ => self.call_extended(capability_id, ip),
        }
    }

    /// Every capability other than GPIO and time. See [`Self::call`] for why
    /// this is a separate function that is never inlined.
    #[inline(never)]
    fn call_extended(&mut self, capability_id: u16, ip: usize) -> Result<(), RuntimeError> {
        match capability_id {
            CAP_PWM_WRITE => {
                let duty = self.pop_u16(ip)?;
                let pin = self.pop_u16(ip)?;
                self.record_driven(pin, Output::Pwm, ip)?;
                self.hal.pwm_write(pin, duty).map_err(|err| RuntimeError {
                    ip,
                    kind: hal_error_kind(err),
                })
            }
            CAP_ADC_READ => {
                let pin = self.pop_u16(ip)?;
                // The port analog-enables the pin and returns it to the safe
                // state afterwards: under another owner (A0 with the DAC,
                // A4/A5 with I2C) that release would undrive it.
                self.claim_pin(pin, PinUse::Sample, ip)?;
                let sample = self.hal.adc_read(pin).map_err(|err| RuntimeError {
                    ip,
                    kind: hal_error_kind(err),
                })?;
                self.push(Value::U16(sample), ip)
            }
            CAP_DAC_WRITE_U12 => {
                let sample = self.pop_u16(ip)?;
                let pin = self.pop_u16(ip)?;
                self.record_driven(pin, Output::Dac, ip)?;
                self.hal
                    .dac_write_u12(pin, sample)
                    .map_err(|err| RuntimeError {
                        ip,
                        kind: hal_error_kind(err),
                    })
            }
            CAP_I2C_OPEN => {
                let bus = self.pop_u16(ip)?;
                let slot = self.free_slot_for(HandleKind::I2c, bus, ip)?;
                let token = self.hal.i2c_open(bus).map_err(|err| RuntimeError {
                    ip,
                    kind: hal_error_kind(err),
                })?;
                let handle = self.alloc_handle(slot, HandleKind::I2c, token, bus);
                self.push(Value::Handle(handle), ip)
            }
            CAP_I2C_WRITE_U8 => {
                let byte = self.pop_u8(ip)?;
                let address = self.pop_u16(ip)?;
                let handle = self.pop_handle(ip)?;
                let token = self.handle_token(handle, HandleKind::I2c, ip)?;
                self.hal
                    .i2c_write_u8(token, address, byte)
                    .map_err(|err| RuntimeError {
                        ip,
                        kind: hal_error_kind(err),
                    })
            }
            CAP_I2C_WRITE => {
                let bytes = self.pop_bytes(ip)?;
                let address = self.pop_u16(ip)?;
                let handle = self.pop_handle(ip)?;
                let token = self.handle_token(handle, HandleKind::I2c, ip)?;
                self.hal
                    .i2c_write(token, address, bytes.as_slice())
                    .map_err(|err| RuntimeError {
                        ip,
                        kind: hal_error_kind(err),
                    })
            }
            CAP_I2C_READ_U8 => {
                let address = self.pop_u16(ip)?;
                let handle = self.pop_handle(ip)?;
                let token = self.handle_token(handle, HandleKind::I2c, ip)?;
                let byte = self
                    .hal
                    .i2c_read_u8(token, address)
                    .map_err(|err| RuntimeError {
                        ip,
                        kind: hal_error_kind(err),
                    })?;
                self.push(Value::U8(byte), ip)
            }
            CAP_I2C_READ => {
                let len = self.pop_u8(ip)?;
                if !read_length_fits(u32::from(len)) {
                    return Err(RuntimeError {
                        ip,
                        kind: RuntimeErrorKind::ByteBufferTooLarge,
                    });
                }
                let address = self.pop_u16(ip)?;
                let handle = self.pop_handle(ip)?;
                let token = self.handle_token(handle, HandleKind::I2c, ip)?;
                let bytes = self
                    .hal
                    .i2c_read(token, address, len)
                    .map_err(|err| RuntimeError {
                        ip,
                        kind: hal_error_kind(err),
                    })?;
                self.push(Value::Bytes(bytes), ip)
            }
            CAP_I2C_TRANSFER => {
                let read_len = self.pop_u8(ip)?;
                if !read_length_fits(u32::from(read_len)) {
                    return Err(RuntimeError {
                        ip,
                        kind: RuntimeErrorKind::ByteBufferTooLarge,
                    });
                }
                let write_bytes = self.pop_bytes(ip)?;
                let address = self.pop_u16(ip)?;
                let handle = self.pop_handle(ip)?;
                let token = self.handle_token(handle, HandleKind::I2c, ip)?;
                let bytes = self
                    .hal
                    .i2c_transfer(token, address, write_bytes.as_slice(), read_len)
                    .map_err(|err| RuntimeError {
                        ip,
                        kind: hal_error_kind(err),
                    })?;
                self.push(Value::Bytes(bytes), ip)
            }
            CAP_SPI_OPEN => {
                let bus = self.pop_u16(ip)?;
                let slot = self.free_slot_for(HandleKind::Spi, bus, ip)?;
                let token = self.hal.spi_open(bus).map_err(|err| RuntimeError {
                    ip,
                    kind: hal_error_kind(err),
                })?;
                let handle = self.alloc_handle(slot, HandleKind::Spi, token, bus);
                self.push(Value::Handle(handle), ip)
            }
            CAP_SPI_TRANSFER => {
                let read_len = self.pop_u8(ip)?;
                if !read_length_fits(u32::from(read_len)) {
                    return Err(RuntimeError {
                        ip,
                        kind: RuntimeErrorKind::ByteBufferTooLarge,
                    });
                }
                let write_bytes = self.pop_bytes(ip)?;
                let cs_pin = self.pop_u16(ip)?;
                let handle = self.pop_handle(ip)?;
                let token = self.handle_token(handle, HandleKind::Spi, ip)?;
                // The chip select has no handle; the bus's close undrives
                // it. A pin with another owner (a GPIO handle, a bus line,
                // PWM or DAC) would be undriven under it, so it is refused
                // (BVM22, "The SPI chip select"). It is recorded before the
                // HAL drives it, and held until no SPI bus is open.
                self.claim_pin(cs_pin, PinUse::ChipSelect, ip)?;
                if cs_pin < H::PIN_COUNT {
                    self.chip_selects.insert(cs_pin);
                }
                let bytes = self
                    .hal
                    .spi_transfer(token, cs_pin, write_bytes.as_slice(), read_len)
                    .map_err(|err| RuntimeError {
                        ip,
                        kind: hal_error_kind(err),
                    })?;
                self.push(Value::Bytes(bytes), ip)
            }
            CAP_UART_OPEN => {
                let bus = self.pop_u16(ip)?;
                let slot = self.free_slot_for(HandleKind::Uart, bus, ip)?;
                let token = self.hal.uart_open(bus).map_err(|err| RuntimeError {
                    ip,
                    kind: hal_error_kind(err),
                })?;
                let handle = self.alloc_handle(slot, HandleKind::Uart, token, bus);
                self.push(Value::Handle(handle), ip)
            }
            CAP_UART_WRITE => {
                let byte = self.pop_u8(ip)?;
                let handle = self.pop_handle(ip)?;
                let token = self.handle_token(handle, HandleKind::Uart, ip)?;
                self.hal
                    .uart_write(token, byte)
                    .map_err(|err| RuntimeError {
                        ip,
                        kind: hal_error_kind(err),
                    })
            }
            CAP_UART_READ => {
                let handle = self.pop_handle(ip)?;
                let token = self.handle_token(handle, HandleKind::Uart, ip)?;
                let byte = self.hal.uart_read(token).map_err(|err| RuntimeError {
                    ip,
                    kind: hal_error_kind(err),
                })?;
                self.push(Value::U8(byte), ip)
            }
            CAP_CAN_OPEN => {
                let bus = self.pop_u16(ip)?;
                let slot = self.free_slot_for(HandleKind::Can, bus, ip)?;
                let token = self.hal.can_open(bus).map_err(|err| RuntimeError {
                    ip,
                    kind: hal_error_kind(err),
                })?;
                let handle = self.alloc_handle(slot, HandleKind::Can, token, bus);
                self.push(Value::Handle(handle), ip)
            }
            CAP_CAN_WRITE => {
                let byte = self.pop_u8(ip)?;
                let handle = self.pop_handle(ip)?;
                let token = self.handle_token(handle, HandleKind::Can, ip)?;
                self.hal.can_write(token, byte).map_err(|err| RuntimeError {
                    ip,
                    kind: hal_error_kind(err),
                })
            }
            CAP_CAN_READ => {
                let handle = self.pop_handle(ip)?;
                let token = self.handle_token(handle, HandleKind::Can, ip)?;
                let byte = self.hal.can_read(token).map_err(|err| RuntimeError {
                    ip,
                    kind: hal_error_kind(err),
                })?;
                self.push(Value::U8(byte), ip)
            }
            CAP_RTC_NOW => {
                let epoch_seconds = self.hal.rtc_now().map_err(|err| RuntimeError {
                    ip,
                    kind: hal_error_kind(err),
                })?;
                self.push(Value::U32(epoch_seconds), ip)
            }
            CAP_RTC_SET => {
                let epoch_seconds = self.pop_u32(ip)?;
                self.hal.rtc_set(epoch_seconds).map_err(|err| RuntimeError {
                    ip,
                    kind: hal_error_kind(err),
                })
            }
            CAP_WATCHDOG_CONFIGURE => {
                let timeout_ms = self.pop_u32(ip)?;
                self.hal
                    .watchdog_configure(timeout_ms)
                    .map_err(|err| RuntimeError {
                        ip,
                        kind: hal_error_kind(err),
                    })
            }
            CAP_WATCHDOG_KICK => self.hal.watchdog_kick().map_err(|err| RuntimeError {
                ip,
                kind: hal_error_kind(err),
            }),
            CAP_STORAGE_WRITE => {
                let bytes = self.pop_bytes(ip)?;
                let offset = self.pop_u16(ip)?;
                let region = self.pop_u16(ip)?;
                self.hal
                    .storage_write(region, offset, bytes.as_slice())
                    .map_err(|err| RuntimeError {
                        ip,
                        kind: hal_error_kind(err),
                    })
            }
            CAP_STORAGE_READ => {
                let len = self.pop_u8(ip)?;
                if !read_length_fits(u32::from(len)) {
                    return Err(RuntimeError {
                        ip,
                        kind: RuntimeErrorKind::ByteBufferTooLarge,
                    });
                }
                let offset = self.pop_u16(ip)?;
                let region = self.pop_u16(ip)?;
                let bytes =
                    self.hal
                        .storage_read(region, offset, len)
                        .map_err(|err| RuntimeError {
                            ip,
                            kind: hal_error_kind(err),
                        })?;
                self.push(Value::Bytes(bytes), ip)
            }
            CAP_STORAGE_SIZE => {
                let region = self.pop_u16(ip)?;
                let bytes = self.hal.storage_size(region).map_err(|err| RuntimeError {
                    ip,
                    kind: hal_error_kind(err),
                })?;
                self.push(Value::U32(bytes), ip)
            }
            CAP_NETWORK_TCP_OPEN => {
                let remote_port = self.pop_u16(ip)?;
                let remote_ipv4 = self.pop_u32(ip)?;
                let interface = self.pop_u16(ip)?;
                let slot = self.free_handle_slot(ip)?;
                let token = self
                    .hal
                    .network_tcp_open(interface, remote_ipv4, remote_port)
                    .map_err(|err| RuntimeError {
                        ip,
                        kind: hal_error_kind(err),
                    })?;
                let handle = self.alloc_handle(slot, HandleKind::NetworkTcp, token, 0);
                self.push(Value::Handle(handle), ip)
            }
            CAP_NETWORK_TCP_WRITE => {
                let byte = self.pop_u8(ip)?;
                let handle = self.pop_handle(ip)?;
                let token = self.handle_token(handle, HandleKind::NetworkTcp, ip)?;
                self.hal
                    .network_tcp_write(token, byte)
                    .map_err(|err| RuntimeError {
                        ip,
                        kind: hal_error_kind(err),
                    })
            }
            CAP_NETWORK_TCP_READ => {
                let handle = self.pop_handle(ip)?;
                let token = self.handle_token(handle, HandleKind::NetworkTcp, ip)?;
                let byte = self
                    .hal
                    .network_tcp_read(token)
                    .map_err(|err| RuntimeError {
                        ip,
                        kind: hal_error_kind(err),
                    })?;
                self.push(Value::U8(byte), ip)
            }
            CAP_NETWORK_TCP_CONNECTED => {
                let handle = self.pop_handle(ip)?;
                let token = self.handle_token(handle, HandleKind::NetworkTcp, ip)?;
                let connected =
                    self.hal
                        .network_tcp_connected(token)
                        .map_err(|err| RuntimeError {
                            ip,
                            kind: hal_error_kind(err),
                        })?;
                self.push(Value::Bool(connected), ip)
            }
            CAP_NETWORK_TCP_AVAILABLE => {
                let handle = self.pop_handle(ip)?;
                let token = self.handle_token(handle, HandleKind::NetworkTcp, ip)?;
                let available =
                    self.hal
                        .network_tcp_available(token)
                        .map_err(|err| RuntimeError {
                            ip,
                            kind: hal_error_kind(err),
                        })?;
                self.push(Value::Bool(available), ip)
            }
            CAP_NETWORK_TCP_CLOSE => {
                let handle = self.pop_handle(ip)?;
                let token = self.handle_token(handle, HandleKind::NetworkTcp, ip)?;
                self.hal
                    .network_tcp_close(token)
                    .map_err(|err| RuntimeError {
                        ip,
                        kind: hal_error_kind(err),
                    })?;
                self.close_handle(handle, ip)
            }
            CAP_NETWORK_UDP_OPEN => {
                let remote_port = self.pop_u16(ip)?;
                let remote_ipv4 = self.pop_u32(ip)?;
                let interface = self.pop_u16(ip)?;
                let slot = self.free_handle_slot(ip)?;
                let token = self
                    .hal
                    .network_udp_open(interface, remote_ipv4, remote_port)
                    .map_err(|err| RuntimeError {
                        ip,
                        kind: hal_error_kind(err),
                    })?;
                let handle = self.alloc_handle(slot, HandleKind::NetworkUdp, token, 0);
                self.push(Value::Handle(handle), ip)
            }
            CAP_NETWORK_UDP_WRITE => {
                let byte = self.pop_u8(ip)?;
                let handle = self.pop_handle(ip)?;
                let token = self.handle_token(handle, HandleKind::NetworkUdp, ip)?;
                self.hal
                    .network_udp_write(token, byte)
                    .map_err(|err| RuntimeError {
                        ip,
                        kind: hal_error_kind(err),
                    })
            }
            CAP_NETWORK_UDP_READ => {
                let handle = self.pop_handle(ip)?;
                let token = self.handle_token(handle, HandleKind::NetworkUdp, ip)?;
                let byte = self
                    .hal
                    .network_udp_read(token)
                    .map_err(|err| RuntimeError {
                        ip,
                        kind: hal_error_kind(err),
                    })?;
                self.push(Value::U8(byte), ip)
            }
            CAP_NETWORK_UDP_WRITE_BYTES => {
                let bytes = self.pop_bytes(ip)?;
                let handle = self.pop_handle(ip)?;
                let token = self.handle_token(handle, HandleKind::NetworkUdp, ip)?;
                self.hal
                    .network_udp_write_bytes(token, bytes.as_slice())
                    .map_err(|err| RuntimeError {
                        ip,
                        kind: hal_error_kind(err),
                    })
            }
            CAP_NETWORK_UDP_READ_BYTES => {
                let len = self.pop_u8(ip)?;
                // As the I2C, SPI and storage reads: a length no buffer can
                // hold is refused before the board is asked for it.
                if !read_length_fits(u32::from(len)) {
                    return Err(RuntimeError {
                        ip,
                        kind: RuntimeErrorKind::ByteBufferTooLarge,
                    });
                }
                let handle = self.pop_handle(ip)?;
                let token = self.handle_token(handle, HandleKind::NetworkUdp, ip)?;
                let bytes =
                    self.hal
                        .network_udp_read_bytes(token, len)
                        .map_err(|err| RuntimeError {
                            ip,
                            kind: hal_error_kind(err),
                        })?;
                self.push(Value::Bytes(bytes), ip)
            }
            CAP_NETWORK_UDP_AVAILABLE => {
                let handle = self.pop_handle(ip)?;
                let token = self.handle_token(handle, HandleKind::NetworkUdp, ip)?;
                let available =
                    self.hal
                        .network_udp_available(token)
                        .map_err(|err| RuntimeError {
                            ip,
                            kind: hal_error_kind(err),
                        })?;
                self.push(Value::Bool(available), ip)
            }
            CAP_NETWORK_UDP_CLOSE => {
                let handle = self.pop_handle(ip)?;
                let token = self.handle_token(handle, HandleKind::NetworkUdp, ip)?;
                self.hal
                    .network_udp_close(token)
                    .map_err(|err| RuntimeError {
                        ip,
                        kind: hal_error_kind(err),
                    })?;
                self.close_handle(handle, ip)
            }
            CAP_NETWORK_WIFI_ASSOCIATE => {
                let passphrase = self.pop_bytes(ip)?;
                let ssid = self.pop_bytes(ip)?;
                let interface = self.pop_u16(ip)?;
                let status = self
                    .hal
                    .network_wifi_associate(interface, ssid.as_slice(), passphrase.as_slice())
                    .map_err(|err| RuntimeError {
                        ip,
                        kind: hal_error_kind(err),
                    })?;
                self.push(Value::U8(status), ip)
            }
            CAP_NETWORK_WIFI_DISCONNECT => {
                let interface = self.pop_u16(ip)?;
                self.hal
                    .network_wifi_disconnect(interface)
                    .map_err(|err| RuntimeError {
                        ip,
                        kind: hal_error_kind(err),
                    })
            }
            CAP_NETWORK_WIFI_STATUS => {
                let interface = self.pop_u16(ip)?;
                let status =
                    self.hal
                        .network_wifi_status(interface)
                        .map_err(|err| RuntimeError {
                            ip,
                            kind: hal_error_kind(err),
                        })?;
                self.push(Value::U8(status), ip)
            }
            CAP_NETWORK_DNS_RESOLVE => {
                let hostname = self.pop_bytes(ip)?;
                let interface = self.pop_u16(ip)?;
                let ipv4 = self
                    .hal
                    .network_dns_resolve(interface, hostname.as_slice())
                    .map_err(|err| RuntimeError {
                        ip,
                        kind: hal_error_kind(err),
                    })?;
                self.push(Value::U32(ipv4), ip)
            }
            CAP_NETWORK_DNS_SET_SERVER => {
                let server_ipv4 = self.pop_u32(ip)?;
                let interface = self.pop_u16(ip)?;
                self.hal
                    .network_dns_set_server(interface, server_ipv4)
                    .map_err(|err| RuntimeError {
                        ip,
                        kind: hal_error_kind(err),
                    })
            }
            CAP_NETWORK_DNS_QUERY => {
                let hostname = self.pop_bytes(ip)?;
                let transaction_id = self.pop_u16(ip)?;
                let query = encode_dns_a_query(transaction_id, hostname.as_slice())
                    .map_err(|kind| RuntimeError { ip, kind })?;
                self.push(Value::Bytes(query), ip)
            }
            CAP_NETWORK_DNS_EXCHANGE_UDP => {
                let response_len = self.pop_u8(ip)?;
                let hostname = self.pop_bytes(ip)?;
                let transaction_id = self.pop_u16(ip)?;
                let resolver_ipv4 = self.pop_u32(ip)?;
                let interface = self.pop_u16(ip)?;
                let response = self.network_dns_exchange_udp(
                    interface,
                    resolver_ipv4,
                    transaction_id,
                    hostname.as_slice(),
                    response_len,
                    ip,
                )?;
                self.push(Value::Bytes(response), ip)
            }
            CAP_NETWORK_DNS_EXCHANGE_UDP_RETRY => {
                let backoff_ms = self.pop_u16(ip)?;
                let attempts = self.pop_u8(ip)?;
                let response_len = self.pop_u8(ip)?;
                let hostname = self.pop_bytes(ip)?;
                let transaction_id = self.pop_u16(ip)?;
                let resolver_ipv4 = self.pop_u32(ip)?;
                let interface = self.pop_u16(ip)?;
                let response = self.network_dns_exchange_udp_retry(
                    interface,
                    resolver_ipv4,
                    transaction_id,
                    hostname.as_slice(),
                    response_len,
                    attempts,
                    backoff_ms,
                    ip,
                )?;
                self.push(Value::Bytes(response), ip)
            }
            CAP_NETWORK_DNS_EXCHANGE_UDP_FALLBACK => {
                let backoff_ms = self.pop_u16(ip)?;
                let attempts_per_resolver = self.pop_u8(ip)?;
                let response_len = self.pop_u8(ip)?;
                let hostname = self.pop_bytes(ip)?;
                let transaction_id = self.pop_u16(ip)?;
                let fallback_resolver_ipv4 = self.pop_u32(ip)?;
                let primary_resolver_ipv4 = self.pop_u32(ip)?;
                let interface = self.pop_u16(ip)?;
                let response = self.network_dns_exchange_udp_fallback(
                    interface,
                    primary_resolver_ipv4,
                    fallback_resolver_ipv4,
                    transaction_id,
                    hostname.as_slice(),
                    response_len,
                    attempts_per_resolver,
                    backoff_ms,
                    ip,
                )?;
                self.push(Value::Bytes(response), ip)
            }
            CAP_NETWORK_DNS_RESPONSE_IPV4 => {
                let response = self.pop_bytes(ip)?;
                let transaction_id = self.pop_u16(ip)?;
                let ipv4 = parse_dns_response_ipv4(transaction_id, response.as_slice())
                    .map_err(|kind| RuntimeError { ip, kind })?;
                self.push(Value::U32(ipv4), ip)
            }
            CAP_LED_MATRIX_FRAME => {
                let word2 = self.pop_u32(ip)?;
                let word1 = self.pop_u32(ip)?;
                let word0 = self.pop_u32(ip)?;
                self.matrix_driven = true;
                self.hal
                    .led_matrix_frame([word0, word1, word2])
                    .map_err(|err| RuntimeError {
                        ip,
                        kind: hal_error_kind(err),
                    })
            }
            _ => Err(RuntimeError {
                ip,
                kind: RuntimeErrorKind::UnsupportedCapability,
            }),
        }
    }

    /// Pop `b`, then `a`, and push `op(a, b)` as a `u32`. Operands are
    /// zero-extended `u8`/`u16`/`u32`; anything else is a `TypeMismatch`.
    #[inline(always)]
    fn binary_u32(&mut self, ip: usize, op: impl Fn(u32, u32) -> u32) -> Result<(), RuntimeError> {
        self.binary_to_slot(ip, |a, b| Slot::U32(op(a, b)))
    }

    /// Replace the top two integer slots with `result(a, b)`, where `b` was
    /// on top. When both are integers this works in place: the result
    /// overwrites `a`, `b`'s slot is wiped, and the stack shrinks by one,
    /// which is exactly the state pop, pop, push leaves. Anything else (too
    /// few slots, a non-integer) takes [`Self::binary_slow`], the pop, pop,
    /// push sequence itself, so every error, its kind, its ip and the stack
    /// it leaves are unchanged.
    #[inline(always)]
    fn binary_to_slot(
        &mut self,
        ip: usize,
        result: impl Fn(u32, u32) -> Slot,
    ) -> Result<(), RuntimeError> {
        let len = self.stack_len;
        if let Some([a, b]) = len
            .checked_sub(2)
            .and_then(|below| self.stack.get_mut(below..len))
            .and_then(|pair| <&mut [Slot; 2]>::try_from(pair).ok())
        {
            if let (
                Slot::U8(x) | Slot::U16(x) | Slot::U32(x),
                Slot::U8(y) | Slot::U16(y) | Slot::U32(y),
            ) = (*a, *b)
            {
                *a = result(x, y);
                *b = Slot::Unit;
                self.stack_len = len - 1;
                return Ok(());
            }
        }
        self.binary_slow(ip, result)
    }

    /// Replace the top slot with `update(top)` when that is `Some`, and say
    /// whether it did. Used by unary operators: the slot is rewritten where
    /// it is instead of popped and pushed. `None` (wrong type) and an empty
    /// stack leave everything untouched for the caller's checked path.
    #[inline(always)]
    fn rewrite_top(&mut self, update: impl Fn(Slot) -> Option<Slot>) -> bool {
        let Some(top) = self
            .stack_len
            .checked_sub(1)
            .and_then(|index| self.stack.get_mut(index))
        else {
            return false;
        };
        match update(*top) {
            Some(slot) => {
                *top = slot;
                true
            }
            None => false,
        }
    }

    #[cold]
    #[inline(never)]
    fn binary_slow(
        &mut self,
        ip: usize,
        result: impl Fn(u32, u32) -> Slot,
    ) -> Result<(), RuntimeError> {
        let b = self.pop_u32(ip)?;
        let a = self.pop_u32(ip)?;
        self.push_slot(result(a, b), ip)
    }

    /// Forget every local, and wipe any bytes they held. A fresh run starts
    /// here, so a value left by a previous program can never leak in.
    fn clear_locals(&mut self) {
        self.locals = [Slot::Unit; MAX_LOCALS];
        self.local_bytes = [ByteBuffer::empty(); MAX_LOCALS];
    }

    /// `LOCAL_GET`: push a copy of local `index`. Validation already rejects
    /// out-of-range indexes; the check keeps `run_code`, which executes
    /// unvalidated code, memory safe.
    #[inline(always)]
    fn local_get(&mut self, index: u8, ip: usize) -> Result<(), RuntimeError> {
        let index = index as usize;
        let Some(&slot) = self.locals.get(index) else {
            return Err(RuntimeError {
                ip,
                kind: RuntimeErrorKind::InvalidBytecode,
            });
        };
        if slot == Slot::Bytes {
            let bytes = self.local_bytes[index];
            return self.push(Value::Bytes(bytes), ip);
        }
        self.push_slot(slot, ip)
    }

    /// `LOCAL_SET`: pop into local `index`. The pop comes first, so an empty
    /// stack reports `StackUnderflow` before a bad index, as it always has.
    #[inline(always)]
    fn local_set(&mut self, index: u8, ip: usize) -> Result<(), RuntimeError> {
        let slot = self.pop_slot(ip)?;
        let index = index as usize;
        if index >= MAX_LOCALS {
            self.discard_popped(slot);
            return Err(RuntimeError {
                ip,
                kind: RuntimeErrorKind::InvalidBytecode,
            });
        }
        if slot == Slot::Bytes {
            self.local_bytes[index] = self.take_popped_bytes();
        } else if self.locals[index] == Slot::Bytes {
            // The local's old buffer is no longer part of the VM's state.
            self.local_bytes[index] = ByteBuffer::empty();
        }
        self.locals[index] = slot;
        Ok(())
    }

    /// Push a value. `Bytes` goes to the side table; everything else is one
    /// eight-byte slot (see [`Slot`]).
    fn push(&mut self, value: Value, ip: usize) -> Result<(), RuntimeError> {
        match Slot::split(value) {
            (slot, None) => self.push_slot(slot, ip),
            (slot, Some(bytes)) => {
                if self.stack_len >= MAX_STACK {
                    return Err(RuntimeError {
                        ip,
                        kind: RuntimeErrorKind::StackOverflow,
                    });
                }
                self.stack_bytes[self.stack_len] = bytes;
                self.stack[self.stack_len] = slot;
                self.stack_len += 1;
                Ok(())
            }
        }
    }

    /// Push a slot that is not `Bytes`: the interpreter's hot path, which
    /// moves eight bytes and never touches the side table.
    #[inline(always)]
    fn push_slot(&mut self, slot: Slot, ip: usize) -> Result<(), RuntimeError> {
        debug_assert!(slot != Slot::Bytes, "bytes go through push");
        if self.stack_len >= MAX_STACK {
            return Err(RuntimeError {
                ip,
                kind: RuntimeErrorKind::StackOverflow,
            });
        }
        self.stack[self.stack_len] = slot;
        self.stack_len += 1;
        Ok(())
    }

    /// Pop the top slot. For a `Bytes` slot the buffer is still in the side
    /// table at the new `stack_len`: the caller takes it with
    /// [`Self::take_popped_bytes`] or wipes it with [`Self::discard_popped`].
    #[inline(always)]
    fn pop_slot(&mut self, ip: usize) -> Result<Slot, RuntimeError> {
        if self.stack_len == 0 {
            return Err(RuntimeError {
                ip,
                kind: RuntimeErrorKind::StackUnderflow,
            });
        }
        self.stack_len -= 1;
        let slot = self.stack[self.stack_len];
        self.stack[self.stack_len] = Slot::Unit;
        Ok(slot)
    }

    /// The buffer of the `Bytes` slot just popped, wiping its side-table
    /// entry so popped bytes do not linger in the VM's memory.
    fn take_popped_bytes(&mut self) -> ByteBuffer {
        core::mem::take(&mut self.stack_bytes[self.stack_len])
    }

    /// Drop a just-popped slot; a `Bytes` slot's buffer is wiped.
    #[inline(always)]
    fn discard_popped(&mut self, slot: Slot) {
        if slot == Slot::Bytes {
            self.take_popped_bytes();
        }
    }

    /// A popped slot of the wrong type: wipe it, report `TypeMismatch`.
    #[cold]
    fn mismatch(&mut self, slot: Slot, ip: usize) -> RuntimeError {
        self.discard_popped(slot);
        RuntimeError {
            ip,
            kind: RuntimeErrorKind::TypeMismatch,
        }
    }

    fn pop(&mut self, ip: usize) -> Result<Value, RuntimeError> {
        let slot = self.pop_slot(ip)?;
        if slot == Slot::Bytes {
            return Ok(Value::Bytes(self.take_popped_bytes()));
        }
        Ok(slot.join(&ByteBuffer::empty()))
    }

    /// `DUP` (`depth` 1) and `OVER` (`depth` 2): push a copy of the slot
    /// `depth` places from the top, and of its bytes if it has any.
    #[inline(always)]
    fn copy_to_top(&mut self, depth: usize, ip: usize) -> Result<(), RuntimeError> {
        if self.stack_len < depth {
            return Err(RuntimeError {
                ip,
                kind: RuntimeErrorKind::StackUnderflow,
            });
        }
        if self.stack_len >= MAX_STACK {
            return Err(RuntimeError {
                ip,
                kind: RuntimeErrorKind::StackOverflow,
            });
        }
        let from = self.stack_len - depth;
        let slot = self.stack[from];
        if slot == Slot::Bytes {
            self.stack_bytes[self.stack_len] = self.stack_bytes[from];
        }
        self.stack[self.stack_len] = slot;
        self.stack_len += 1;
        Ok(())
    }

    fn swap(&mut self, ip: usize) -> Result<(), RuntimeError> {
        if self.stack_len < 2 {
            return Err(RuntimeError {
                ip,
                kind: RuntimeErrorKind::StackUnderflow,
            });
        }
        let (a, b) = (self.stack_len - 1, self.stack_len - 2);
        if self.stack[a] == Slot::Bytes || self.stack[b] == Slot::Bytes {
            self.stack_bytes.swap(a, b);
        }
        self.stack.swap(a, b);
        Ok(())
    }

    #[inline(always)]
    fn pop_bool(&mut self, ip: usize) -> Result<bool, RuntimeError> {
        match self.pop_slot(ip)? {
            Slot::Bool(value) => Ok(value),
            other => Err(self.mismatch(other, ip)),
        }
    }

    #[inline(always)]
    fn pop_u16(&mut self, ip: usize) -> Result<u16, RuntimeError> {
        match self.pop_slot(ip)? {
            Slot::U8(value) | Slot::U16(value) => Ok(value as u16),
            other => Err(self.mismatch(other, ip)),
        }
    }

    fn pop_u8(&mut self, ip: usize) -> Result<u8, RuntimeError> {
        match self.pop_slot(ip)? {
            Slot::U8(value) => Ok(value as u8),
            other => Err(self.mismatch(other, ip)),
        }
    }

    #[inline(always)]
    fn pop_u32(&mut self, ip: usize) -> Result<u32, RuntimeError> {
        match self.pop_slot(ip)? {
            Slot::U8(value) | Slot::U16(value) | Slot::U32(value) => Ok(value),
            other => Err(self.mismatch(other, ip)),
        }
    }

    fn pop_bytes(&mut self, ip: usize) -> Result<ByteBuffer, RuntimeError> {
        match self.pop_slot(ip)? {
            Slot::Bytes => Ok(self.take_popped_bytes()),
            other => Err(self.mismatch(other, ip)),
        }
    }

    // The fast form's bridge calls this too. With a second caller the
    // compiler moves it out of line, into flash, and the stack interpreter's
    // `call`, which runs from RAM, would jump there in a fast build but not in
    // a stack build. Inlined in both, the fallback is the code it always was.
    #[cfg_attr(
        all(feature = "fast-form", feature = "hot-path-in-ram"),
        inline(always)
    )]
    fn pop_gpio_mode(&mut self, ip: usize) -> Result<GpioMode, RuntimeError> {
        match self.pop_slot(ip)? {
            // The range is the signature table's predicate; the numbering is
            // BVM02's. A mode the predicate admitted and this match did not
            // name would still be refused.
            slot @ Slot::U8(mode) if gpio_mode_is_valid(mode) => match mode {
                0 => Ok(GpioMode::Input),
                1 => Ok(GpioMode::Output),
                2 => Ok(GpioMode::InputPullup),
                3 => Ok(GpioMode::InputPulldown),
                _ => Err(self.mismatch(slot, ip)),
            },
            other => Err(self.mismatch(other, ip)),
        }
    }

    #[inline(always)]
    fn pop_handle(&mut self, ip: usize) -> Result<Handle, RuntimeError> {
        match self.pop_slot(ip)? {
            Slot::Handle(handle) => Ok(handle),
            other => Err(self.mismatch(other, ip)),
        }
    }

    /// Record `pin` as driven by `output` *before* the HAL is called, or
    /// refuse, with no HAL call, a pin at or beyond the board's `PIN_COUNT`
    /// (`InvalidPin`) or a pin another owner holds (`ResourceBusy`: a GPIO
    /// handle, a bus line, a chip select, or the other output). Recording
    /// first matters: an adapter may attach the pin and then fail, and
    /// releasing a pin never driven is harmless.
    fn record_driven(&mut self, pin: u16, output: Output, ip: usize) -> Result<(), RuntimeError> {
        if !pin_exists(u32::from(pin), H::PIN_COUNT) {
            return Err(RuntimeError {
                ip,
                kind: RuntimeErrorKind::InvalidPin,
            });
        }
        let taker = match output {
            Output::Pwm => PinUse::Pwm,
            Output::Dac => PinUse::Dac,
        };
        self.claim_pin(pin, taker, ip)?;
        match output {
            Output::Pwm => self.pwm_driven.insert(pin),
            Output::Dac => self.dac_driven.insert(pin),
        }
        Ok(())
    }

    fn ensure_cleanup_complete(&self) -> Result<(), RuntimeError> {
        if self.cleanup_pending {
            Err(RuntimeError {
                ip: 0,
                kind: RuntimeErrorKind::CleanupPending,
            })
        } else {
            Ok(())
        }
    }

    fn free_handle_slot(&self, ip: usize) -> Result<u8, RuntimeError> {
        self.handles
            .iter()
            .take(u8::MAX as usize)
            .position(|slot| !slot.open)
            .map(|index| index as u8)
            .ok_or(RuntimeError {
                ip,
                kind: RuntimeErrorKind::ResourceBusy,
            })
    }

    /// A free slot for a handle of `kind` on pin or bus `resource`, or
    /// `ResourceBusy`, decided before the HAL is asked:
    ///
    /// | refused when                                      | BVM22 section |
    /// |---------------------------------------------------|---------------|
    /// | a handle of that kind on that resource is open    | "A second open of a live pin or bus" |
    /// | a GPIO open's pin has another owner               | "One owner per pin" |
    /// | a bus open's line (from `bus_lines`) has another owner | "One owner per pin" |
    /// | no slot is free                                   | |
    ///
    /// On the ports a token is the pin or bus number, so a second open that
    /// failed would release the first owner's pin as it cleaned up after
    /// itself, and a second that succeeded would alias the first (closing
    /// either undrives both). The same holds across kinds: a bus opened over
    /// a GPIO handle's pin, or a GPIO handle on a bus line, would each be
    /// undriven by the other's close.
    fn free_slot_for(
        &self,
        kind: HandleKind,
        resource: u16,
        ip: usize,
    ) -> Result<u8, RuntimeError> {
        let busy = RuntimeError {
            ip,
            kind: RuntimeErrorKind::ResourceBusy,
        };
        let mut free = None;
        for (index, slot) in self.handles.iter().take(u8::MAX as usize).enumerate() {
            if !slot.open {
                free = free.or(Some(index as u8));
            } else if slot.kind == kind && slot.resource == resource {
                return Err(busy);
            }
        }
        let taken = match kind {
            HandleKind::Gpio => self.pin_busy(resource, PinUse::Gpio),
            _ => match bus_kind(kind) {
                Some(bus) => self
                    .hal
                    .bus_lines(bus, resource)
                    .pins()
                    .iter()
                    .any(|&line| self.pin_busy(line, PinUse::BusLine)),
                // Sockets take no pin.
                None => false,
            },
        };
        if taken {
            return Err(busy);
        }
        free.ok_or(busy)
    }

    /// Whether taking `pin` for `taker` would give it a second owner
    /// (BVM22, "One owner per pin"). The owners, all recorded by the
    /// runtime, so the check needs no HAL call beyond `bus_lines`:
    ///
    /// | owner          | holds `pin` when                             |
    /// |----------------|----------------------------------------------|
    /// | a GPIO handle  | it is open on `pin`                          |
    /// | a bus handle   | it is open and `pin` is one of its lines     |
    /// | PWM, DAC       | `pin` is in the record (until the release)   |
    /// | a chip select  | `pin` is in the record (until no SPI bus is open) |
    ///
    /// Only the same output may take a pin again ([`PinUse::shares_with`]).
    /// This scans the handle table, on the capability call paths that take
    /// a pin (the opens, `pwm.write`, `dac.write_u12`, `adc.read`,
    /// `spi.transfer`), never in the dispatch loop. An ADC read
    /// ([`PinUse::Sample`]) is refused on any held pin and holds nothing.
    #[inline(never)]
    fn pin_busy(&self, pin: u16, taker: PinUse) -> bool {
        let held_by = |held: PinUse| !taker.shares_with(held);
        if self.pwm_driven.contains(pin) && held_by(PinUse::Pwm) {
            return true;
        }
        if self.dac_driven.contains(pin) && held_by(PinUse::Dac) {
            return true;
        }
        if self.chip_selects.contains(pin) && held_by(PinUse::ChipSelect) {
            return true;
        }
        self.handles
            .iter()
            .take(u8::MAX as usize)
            .filter(|slot| slot.open)
            .any(|slot| match slot.kind {
                HandleKind::Gpio => slot.resource == pin,
                kind => bus_kind(kind)
                    .is_some_and(|bus| self.hal.bus_lines(bus, slot.resource).contains(pin)),
            })
    }

    /// `ResourceBusy` at `ip` if [`Self::pin_busy`].
    fn claim_pin(&self, pin: u16, taker: PinUse, ip: usize) -> Result<(), RuntimeError> {
        if self.pin_busy(pin, taker) {
            Err(RuntimeError {
                ip,
                kind: RuntimeErrorKind::ResourceBusy,
            })
        } else {
            Ok(())
        }
    }

    /// Whether any handle of `kind` is open.
    fn holds_open(&self, kind: HandleKind) -> bool {
        self.handles
            .iter()
            .any(|slot| slot.open && slot.kind == kind)
    }

    fn alloc_handle(&mut self, index: u8, kind: HandleKind, token: u32, resource: u16) -> Handle {
        // `free_handle_slot` returns only an in-range, currently vacant index.
        // The VM holds `&mut self` throughout the HAL open and this insertion,
        // so no second allocation can consume the selected slot.
        let slot = &mut self.handles[index as usize];
        slot.generation = slot.generation.wrapping_add(1).max(1);
        slot.kind = kind;
        slot.token = token;
        slot.resource = resource;
        slot.open = true;
        Handle {
            index,
            generation: slot.generation,
        }
    }

    fn handle_token(
        &self,
        handle: Handle,
        kind: HandleKind,
        ip: usize,
    ) -> Result<u32, RuntimeError> {
        let slot = self
            .handles
            .get(handle.index as usize)
            .ok_or(RuntimeError {
                ip,
                kind: RuntimeErrorKind::HandleNotFound,
            })?;
        if !slot.open || slot.generation != handle.generation || slot.kind != kind {
            return Err(RuntimeError {
                ip,
                kind: RuntimeErrorKind::HandleNotFound,
            });
        }
        Ok(slot.token)
    }

    fn close_handle(&mut self, handle: Handle, ip: usize) -> Result<(), RuntimeError> {
        let slot = self
            .handles
            .get_mut(handle.index as usize)
            .ok_or(RuntimeError {
                ip,
                kind: RuntimeErrorKind::HandleNotFound,
            })?;
        if !slot.open || slot.generation != handle.generation {
            return Err(RuntimeError {
                ip,
                kind: RuntimeErrorKind::HandleNotFound,
            });
        }
        slot.open = false;
        slot.kind = HandleKind::Empty;
        slot.token = 0;
        slot.resource = 0;
        // `Handle` is `Copy`, so Dup/Over may leave aliases on the active
        // stack. Tombstone the exact generation before this slot can be reused.
        // Locals hold copies too (`LOCAL_SET`), so they are tombstoned as
        // well: an 8-bit generation can wrap after 255 reopens of one slot,
        // and a stale copy kept in a local must not then match the new
        // handle.
        let tombstone = Slot::Handle(Handle {
            index: handle.index,
            generation: 0,
        });
        for slot in self.stack[..self.stack_len]
            .iter_mut()
            .chain(self.locals.iter_mut())
        {
            if *slot == Slot::Handle(handle) {
                *slot = tombstone;
            }
        }
        Ok(())
    }

    fn open_handle_count(&self) -> u8 {
        self.handles
            .iter()
            .take(u8::MAX as usize)
            .filter(|slot| slot.open)
            .count() as u8
    }

    fn mark_cleanup_pending(&mut self) {
        if !self.cleanup_generation_bumped {
            for slot in self.handles.iter_mut().take(u8::MAX as usize) {
                if slot.open {
                    slot.generation = slot.generation.wrapping_add(1).max(1);
                }
            }
            self.cleanup_generation_bumped = true;
        }
        self.cleanup_pending = true;
    }

    fn network_dns_exchange_udp(
        &mut self,
        interface: u16,
        resolver_ipv4: u32,
        transaction_id: u16,
        hostname: &[u8],
        response_len: u8,
        ip: usize,
    ) -> Result<ByteBuffer, RuntimeError> {
        if !dns_response_length_fits(u32::from(response_len)) {
            return Err(RuntimeError {
                ip,
                kind: RuntimeErrorKind::ByteBufferTooLarge,
            });
        }

        let query = encode_dns_a_query(transaction_id, hostname)
            .map_err(|kind| RuntimeError { ip, kind })?;
        self.ensure_cleanup_complete()?;
        if self.pending_dns_udp.is_some() {
            self.mark_cleanup_pending();
            return Err(RuntimeError {
                ip,
                kind: RuntimeErrorKind::BoardFault,
            });
        }
        let token = self
            .hal
            .network_udp_open(interface, resolver_ipv4, 53)
            .map_err(|err| RuntimeError {
                ip,
                kind: hal_error_kind(err),
            })?;
        self.pending_dns_udp = Some(token);

        let operation_result = match self.hal.network_udp_write_bytes(token, query.as_slice()) {
            Ok(()) => self
                .hal
                .network_udp_read_bytes(token, response_len)
                .map_err(|err| RuntimeError {
                    ip,
                    kind: hal_error_kind(err),
                }),
            Err(err) => Err(RuntimeError {
                ip,
                kind: hal_error_kind(err),
            }),
        };
        match self.hal.network_udp_close(token) {
            Ok(()) => self.pending_dns_udp = None,
            Err(close_error) => {
                self.mark_cleanup_pending();
                let close_error = RuntimeError {
                    ip,
                    kind: hal_error_kind(close_error),
                };
                // Preserve the earlier operation fault when both the network
                // operation and close fail; the token remains in custody and
                // quarantine prevents any retry until reset closes it.
                return Err(operation_result.err().unwrap_or(close_error));
            }
        }
        operation_result
    }

    // DNS-over-UDP exchange parameters (interface, resolver address, transaction
    // id, query/response buffers, retry budget); the argument set is dictated by
    // the protocol exchange, not incidental sprawl.
    #[allow(clippy::too_many_arguments)]
    fn network_dns_exchange_udp_retry(
        &mut self,
        interface: u16,
        resolver_ipv4: u32,
        transaction_id: u16,
        hostname: &[u8],
        response_len: u8,
        attempts: u8,
        backoff_ms: u16,
        ip: usize,
    ) -> Result<ByteBuffer, RuntimeError> {
        // Refused before any socket is opened or any sleep is made.
        dns_call_wait_is_bounded(attempts, 1, backoff_ms)
            .map_err(|kind| RuntimeError { ip, kind })?;

        let mut attempt = 0;
        loop {
            match self.network_dns_exchange_udp(
                interface,
                resolver_ipv4,
                transaction_id,
                hostname,
                response_len,
                ip,
            ) {
                Ok(response) => return Ok(response),
                Err(err) => {
                    if self.cleanup_pending {
                        return Err(err);
                    }
                    attempt += 1;
                    if attempt >= attempts || !is_retryable_dns_udp_exchange_error(err.kind) {
                        return Err(err);
                    }
                    if backoff_ms != 0 {
                        self.hal
                            .sleep_ms(backoff_ms)
                            .map_err(|sleep_err| RuntimeError {
                                ip,
                                kind: hal_error_kind(sleep_err),
                            })?;
                    }
                }
            }
        }
    }

    // Primary+fallback DNS-over-UDP exchange; parameter set is fixed by the
    // protocol (see network_dns_exchange_udp_retry).
    #[allow(clippy::too_many_arguments)]
    fn network_dns_exchange_udp_fallback(
        &mut self,
        interface: u16,
        primary_resolver_ipv4: u32,
        fallback_resolver_ipv4: u32,
        transaction_id: u16,
        hostname: &[u8],
        response_len: u8,
        attempts_per_resolver: u8,
        backoff_ms: u16,
        ip: usize,
    ) -> Result<ByteBuffer, RuntimeError> {
        // The whole call is bounded, not each resolver's share of it: both
        // resolvers' attempts and the sleep between them are counted
        // together, before any socket is opened or any sleep is made.
        dns_call_wait_is_bounded(attempts_per_resolver, 2, backoff_ms)
            .map_err(|kind| RuntimeError { ip, kind })?;

        match self.network_dns_exchange_udp_retry(
            interface,
            primary_resolver_ipv4,
            transaction_id,
            hostname,
            response_len,
            attempts_per_resolver,
            backoff_ms,
            ip,
        ) {
            Ok(response) => Ok(response),
            Err(err) => {
                if self.cleanup_pending {
                    return Err(err);
                }
                if !is_retryable_dns_udp_exchange_error(err.kind) {
                    return Err(err);
                }
                if backoff_ms != 0 {
                    self.hal
                        .sleep_ms(backoff_ms)
                        .map_err(|sleep_err| RuntimeError {
                            ip,
                            kind: hal_error_kind(sleep_err),
                        })?;
                }
                self.network_dns_exchange_udp_retry(
                    interface,
                    fallback_resolver_ipv4,
                    transaction_id,
                    hostname,
                    response_len,
                    attempts_per_resolver,
                    backoff_ms,
                    ip,
                )
            }
        }
    }
}

pub use board_vm_ir::{MAX_CALL_SLEEP_MS, MAX_DNS_EXCHANGES_PER_CALL};

/// The runtime's use of [`board_vm_ir::dns_call_wait_is_bounded`], the one
/// definition of which retrying DNS calls may be made: a call the rule
/// refuses is `InvalidBytecode`, raised before any socket is opened or any
/// sleep is made. The host's program writers apply the same function.
fn dns_call_wait_is_bounded(
    attempts: u8,
    resolvers: u8,
    backoff_ms: u16,
) -> Result<(), RuntimeErrorKind> {
    if board_vm_ir::dns_call_wait_is_bounded(attempts, resolvers, backoff_ms) {
        Ok(())
    } else {
        Err(RuntimeErrorKind::InvalidBytecode)
    }
}

fn encode_dns_a_query(
    transaction_id: u16,
    hostname: &[u8],
) -> Result<ByteBuffer, RuntimeErrorKind> {
    if hostname.is_empty() {
        return Err(RuntimeErrorKind::InvalidBytecode);
    }

    let mut out = [0u8; MAX_BYTE_BUFFER_LEN];
    let mut offset = 0;

    push_dns_query_byte(&mut out, &mut offset, (transaction_id >> 8) as u8)?;
    push_dns_query_byte(&mut out, &mut offset, transaction_id as u8)?;
    push_dns_query_bytes(&mut out, &mut offset, &[0x01, 0x00])?;
    push_dns_query_bytes(&mut out, &mut offset, &[0x00, 0x01])?;
    push_dns_query_bytes(&mut out, &mut offset, &[0x00, 0x00])?;
    push_dns_query_bytes(&mut out, &mut offset, &[0x00, 0x00])?;
    push_dns_query_bytes(&mut out, &mut offset, &[0x00, 0x00])?;

    for label in hostname.split(|byte| *byte == b'.') {
        if label.is_empty() || label.len() > 63 {
            return Err(RuntimeErrorKind::InvalidBytecode);
        }
        push_dns_query_byte(&mut out, &mut offset, label.len() as u8)?;
        push_dns_query_bytes(&mut out, &mut offset, label)?;
    }

    push_dns_query_byte(&mut out, &mut offset, 0)?;
    push_dns_query_bytes(&mut out, &mut offset, &[0x00, 0x01])?;
    push_dns_query_bytes(&mut out, &mut offset, &[0x00, 0x01])?;

    ByteBuffer::from_slice(&out[..offset]).map_err(|_| RuntimeErrorKind::ByteBufferTooLarge)
}

fn push_dns_query_byte(
    out: &mut [u8; MAX_BYTE_BUFFER_LEN],
    offset: &mut usize,
    byte: u8,
) -> Result<(), RuntimeErrorKind> {
    if *offset >= MAX_BYTE_BUFFER_LEN {
        return Err(RuntimeErrorKind::ByteBufferTooLarge);
    }
    out[*offset] = byte;
    *offset += 1;
    Ok(())
}

fn push_dns_query_bytes(
    out: &mut [u8; MAX_BYTE_BUFFER_LEN],
    offset: &mut usize,
    bytes: &[u8],
) -> Result<(), RuntimeErrorKind> {
    let end = (*offset)
        .checked_add(bytes.len())
        .ok_or(RuntimeErrorKind::ByteBufferTooLarge)?;
    if end > MAX_BYTE_BUFFER_LEN {
        return Err(RuntimeErrorKind::ByteBufferTooLarge);
    }
    out[*offset..end].copy_from_slice(bytes);
    *offset = end;
    Ok(())
}

fn parse_dns_response_ipv4(transaction_id: u16, response: &[u8]) -> Result<u32, RuntimeErrorKind> {
    if response.len() < 12 {
        return Err(RuntimeErrorKind::InvalidBytecode);
    }
    if read_dns_u16(response, 0)? != transaction_id {
        return Err(RuntimeErrorKind::InvalidBytecode);
    }

    let flags = read_dns_u16(response, 2)?;
    if flags & 0x8000 == 0 || flags & 0x000F != 0 {
        return Err(RuntimeErrorKind::InvalidBytecode);
    }

    let question_count = read_dns_u16(response, 4)?;
    let answer_count = read_dns_u16(response, 6)?;
    let mut offset = 12;

    for _ in 0..question_count {
        offset = skip_dns_name(response, offset)?;
        offset = require_dns_range(response, offset, 4)?;
    }

    for _ in 0..answer_count {
        offset = skip_dns_name(response, offset)?;
        let record_end = require_dns_range(response, offset, 10)?;
        let record_type = read_dns_u16(response, offset)?;
        let record_class = read_dns_u16(response, offset + 2)?;
        let data_len = read_dns_u16(response, offset + 8)? as usize;
        let data_offset = record_end;
        let data_end = require_dns_range(response, data_offset, data_len)?;

        if record_type == 1 && record_class == 1 && data_len == 4 {
            return Ok(u32::from_be_bytes([
                response[data_offset],
                response[data_offset + 1],
                response[data_offset + 2],
                response[data_offset + 3],
            ]));
        }

        offset = data_end;
    }

    Err(RuntimeErrorKind::InvalidBytecode)
}

fn skip_dns_name(response: &[u8], mut offset: usize) -> Result<usize, RuntimeErrorKind> {
    loop {
        let label_len = *response
            .get(offset)
            .ok_or(RuntimeErrorKind::InvalidBytecode)?;

        if label_len & 0xC0 == 0xC0 {
            let pointer_low = *response
                .get(offset + 1)
                .ok_or(RuntimeErrorKind::InvalidBytecode)?;
            let pointer = (((label_len & 0x3F) as usize) << 8) | pointer_low as usize;
            if pointer >= response.len() {
                return Err(RuntimeErrorKind::InvalidBytecode);
            }
            return require_dns_range(response, offset, 2);
        }
        if label_len & 0xC0 != 0 || label_len > 63 {
            return Err(RuntimeErrorKind::InvalidBytecode);
        }

        offset = require_dns_range(response, offset, 1)?;
        if label_len == 0 {
            return Ok(offset);
        }
        offset = require_dns_range(response, offset, label_len as usize)?;
    }
}

fn read_dns_u16(response: &[u8], offset: usize) -> Result<u16, RuntimeErrorKind> {
    require_dns_range(response, offset, 2)?;
    Ok(u16::from_be_bytes([response[offset], response[offset + 1]]))
}

fn require_dns_range(
    response: &[u8],
    offset: usize,
    len: usize,
) -> Result<usize, RuntimeErrorKind> {
    let end = offset
        .checked_add(len)
        .ok_or(RuntimeErrorKind::InvalidBytecode)?;
    if end > response.len() {
        return Err(RuntimeErrorKind::InvalidBytecode);
    }
    Ok(end)
}

// dispatch-form: begin (hashed, see `DISPATCH_FORM`)
/// The instruction budget of one slice, charged a block at a time
/// (BVM03, "Instruction Budget").
///
/// The obvious meter compares and decrements a counter before every
/// instruction. On the ESP32 that cost about 46 of 1,380 CPU cycles per lap
/// of a pin-toggling loop. This meter does less per instruction and the same
/// job:
///
/// * per instruction, one add: `block` counts the instructions executed since
///   the last check point;
/// * at a check point (slice entry, after every taken backward jump, and
///   when a capability call that may have waited returns), the block is
///   charged against `remaining`. If it does not fit, the budget is spent
///   and the slice stops.
///
/// ```text
///   check          check                    check
///     |  i  i  i  i  |  i  i  i  i  i  i  i   |   ...
///     '--- block ----'-------- block ---------'
///              charged here            charged here
/// ```
///
/// Why this still bounds every run: between two check points control only
/// moves to higher offsets, because an instruction that is not a taken
/// backward jump continues at a higher offset than its own. Instructions at
/// strictly increasing offsets inside `code` number at most `code.len()`. So
/// a block never holds more than `code.len()` instructions, a slice with
/// budget `b >= 1` executes at most `b - 1 + code.len()`, and a program that
/// loops for ever passes a check point on every lap and is always stopped.
/// The check point after a waiting call only ever ends a block sooner; it is
/// there to bound time, not instructions (see [`call_is_check_point`]).
///
/// The count stays exact: nothing is estimated. Every decoded instruction is
/// added once, and the total is the charged blocks plus the block in
/// progress.
struct BudgetMeter {
    /// The slice's budget, kept to derive what has been charged.
    budget: u32,
    /// Budget not yet charged. Only ever lowered by a block that fits.
    remaining: u32,
    /// Instructions executed since the last check point. At most
    /// `code.len()` (see above), so a `usize` cannot overflow: the wrapping
    /// add below never wraps, it only keeps the hot path free of an overflow
    /// branch in builds that check arithmetic.
    block: usize,
}

/// One of the two things the `meter-in-memory` feature changes: whether an
/// instruction is counted before it is decoded (and uncounted if it turns out
/// not to decode) or after. Both count exactly the instructions that decode.
///
/// | feature `meter-in-memory` | counted         | end-of-slice accounting |
/// |---------------------------|-----------------|-------------------------|
/// | off (default)             | after decoding  | inlined                 |
/// | on                        | before decoding | out of line             |
///
/// Neither choice is visible to a program or a caller. They exist because the
/// code generator decides what this loop costs, and it decided differently
/// per CPU: the default measured faster on the Cortex-M0+ and Cortex-M4, the
/// other on the Xtensa LX6, where the default was slower than the
/// per-instruction check it replaces (BVM03, "Two compilations of one
/// meter"). A board crate picks; the tests run under both.
const COUNT_BEFORE_DECODE: bool = cfg!(feature = "meter-in-memory");

impl BudgetMeter {
    const fn new(budget: u32) -> Self {
        Self {
            budget,
            remaining: budget,
            block: 0,
        }
    }

    /// Called once per instruction: the whole per-instruction cost.
    #[inline(always)]
    fn count_instruction(&mut self) {
        self.block = self.block.wrapping_add(1);
    }

    /// Take back the count of an instruction that did not decode. Only used
    /// when instructions are counted before decoding, so `block` is at least
    /// one here and this never wraps.
    #[inline(always)]
    fn uncount_instruction(&mut self) {
        self.block = self.block.wrapping_sub(1);
    }

    /// A check point. `true` means the instructions executed in this slice
    /// have reached the budget and the slice must stop.
    ///
    /// | block vs remaining | result | effect                          |
    /// |--------------------|--------|---------------------------------|
    /// | block < remaining  | false  | block charged, new block starts |
    /// | block >= remaining | true   | nothing changes; slice stops    |
    ///
    /// At slice entry the block is empty, so only a zero budget stops there.
    #[inline(always)]
    fn budget_is_spent(&mut self) -> bool {
        let block = self.block_as_u32();
        if block >= self.remaining {
            return true;
        }
        self.remaining -= block;
        self.block = 0;
        false
    }

    /// The block count as a `u32`. On a 32-bit board this is the identity. On
    /// a 64-bit host a block could in principle exceed `u32::MAX` (a code
    /// slice over 4 GiB); such a block exceeds any budget and saturates any
    /// count, which `u32::MAX` does too.
    #[inline(always)]
    fn block_as_u32(&self) -> u32 {
        u32::try_from(self.block).unwrap_or(u32::MAX)
    }

    /// The cumulative count after this slice: `total` plus every instruction
    /// the slice executed, saturating at `u32::MAX` like the per-instruction
    /// increments it stands for.
    ///
    /// The second thing `meter-in-memory` changes. Called out of line, this
    /// takes the meter's address, and a value whose address is taken lives in
    /// memory for the whole loop instead of in a register. See
    /// [`COUNT_BEFORE_DECODE`] for why that is sometimes the faster loop.
    ///
    /// With `hot-path-in-ram` the dispatch loop and `call` are placed in RAM
    /// and this function is not, so on such a build it runs from flash. That
    /// is deliberate: it runs once per slice, when the loop has already been
    /// left, never per instruction, so where it lives cannot be measured in
    /// a lap; and RAM placed code is paid for in a board's scarcest memory.
    #[cfg_attr(feature = "meter-in-memory", inline(never))]
    #[cfg_attr(not(feature = "meter-in-memory"), inline(always))]
    fn add_executed_to(&self, total: u32) -> u32 {
        total
            .saturating_add(self.budget - self.remaining)
            .saturating_add(self.block_as_u32())
    }
}

/// Take a jump, and say whether the slice must now stop for its budget.
///
/// A jump with a negative offset is a check point; any other jump moves
/// forward (or nowhere) and cannot repeat code. The sign of the offset is the
/// test, not the target: offset `-1` lands inside the jump's own two bytes,
/// which is forward of where the jump began, but treating every negative
/// offset alike costs one comparison against a constant and errs on the side
/// of checking.
///
/// | offset | target        | check point |
/// |--------|---------------|-------------|
/// | >= 0   | >= next_ip    | no          |
/// | < 0    | < next_ip     | yes         |
///
/// A jump whose target is out of range is an error, as before, and leaves
/// `ip` after the jump.
/// Does a capability return at once, without waiting for anything?
///
/// These five do: the pin operations read or write a register, and
/// `time.now_ms` reads a counter. They are what a tight loop is made of, and
/// a loop is already bounded by its backward jump.
///
/// Every other capability is treated as one that may wait: a sleep, a bus
/// transfer, a socket, a flash write, a conversion. The list is the short
/// one on purpose. A capability added later is a check point until someone
/// shows that it never waits, so forgetting to classify one costs a little
/// time and never a bound.
#[inline(always)]
const fn returns_at_once(capability_id: u16) -> bool {
    matches!(
        capability_id,
        CAP_GPIO_OPEN | CAP_GPIO_WRITE | CAP_GPIO_READ | CAP_GPIO_CLOSE | CAP_TIME_NOW_MS
    )
}

/// [`returns_at_once`] is a `matches!` rather than a read of the signature
/// table because it sits in the dispatch loop. This checks the two agree for
/// every id there is, at compile time, at no cost to the run.
const _: () = {
    let mut id = 0u32;
    while id <= u16::MAX as u32 {
        let listed = match call_signature(id as u16) {
            Some(row) => row.returns_at_once,
            None => false,
        };
        assert!(returns_at_once(id as u16) == listed);
        id += 1;
    }
};

/// The check point after a capability call (see the `CALL` arms of the
/// dispatch loop). The slice ends here when all three hold:
///
/// | Condition | Why |
/// |-----------|-----|
/// | the capability may have waited | pin loops keep their one check per lap |
/// | the budget is spent | a slice with budget left runs on |
/// | the program has not ended | a run that has finished reports `Halted`, not a pause before nothing |
///
/// The capability is tested first: for the five that return at once this
/// function costs one comparison and never touches the meter.
#[inline(always)]
fn call_is_check_point(
    capability_id: u16,
    next_ip: usize,
    code_len: usize,
    meter: &mut BudgetMeter,
) -> bool {
    !returns_at_once(capability_id) && next_ip < code_len && meter.budget_is_spent()
}

#[inline(always)]
fn jump(
    ip: &mut usize,
    offset: i8,
    code_len: usize,
    instruction_ip: usize,
    meter: &mut BudgetMeter,
) -> Result<bool, RuntimeError> {
    *ip = jump_target(*ip, offset, code_len, instruction_ip)?;
    Ok(offset < 0 && meter.budget_is_spent())
}

#[inline(always)]
fn jump_target(
    next_ip: usize,
    offset: i8,
    code_len: usize,
    instruction_ip: usize,
) -> Result<usize, RuntimeError> {
    let target = checked_branch_target(next_ip, offset).ok_or(RuntimeError {
        ip: instruction_ip,
        kind: RuntimeErrorKind::InvalidBytecode,
    })?;
    if target > code_len {
        return Err(RuntimeError {
            ip: instruction_ip,
            kind: RuntimeErrorKind::InvalidBytecode,
        });
    }
    Ok(target)
}

#[inline(always)]
fn checked_branch_target(next_ip: usize, offset: i8) -> Option<usize> {
    next_ip.checked_add_signed(offset as isize)
}

// dispatch-form: end

/// The operand-stack depth a new run of `module` starts at, as `validate`
/// assumes it: 1 for a module that requests persistent handles (it receives
/// one handle left by an earlier run), 0 for every other module.
/// `end`, with `keep` set if the module asks to keep its handles.
fn module_end(module: &Module<'_>, end: RunEnd) -> RunEnd {
    RunEnd {
        background: end.background,
        keep: end.keep || entry_depth(module) == 1,
    }
}

fn entry_depth(module: &Module<'_>) -> usize {
    usize::from(module.flags & FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES != 0)
}

/// A cursor that has executed nothing: the start of a new run, not a resume.
#[inline(always)]
fn is_fresh(cursor: &RunCursor) -> bool {
    #[cfg(feature = "fast-form")]
    if cursor.fast != 0 {
        return false;
    }
    cursor.ip == 0 && cursor.instructions_executed == 0
}

fn hal_error_kind(error: HalError) -> RuntimeErrorKind {
    match error {
        HalError::InvalidPin => RuntimeErrorKind::InvalidPin,
        HalError::UnsupportedMode => RuntimeErrorKind::UnsupportedMode,
        HalError::ResourceBusy => RuntimeErrorKind::ResourceBusy,
        HalError::BoardFault => RuntimeErrorKind::BoardFault,
    }
}

fn is_retryable_dns_udp_exchange_error(kind: RuntimeErrorKind) -> bool {
    matches!(
        kind,
        RuntimeErrorKind::ResourceBusy | RuntimeErrorKind::BoardFault
    )
}

#[cfg(test)]
extern crate std;

/// Every row of the signature table, driven through this interpreter.
#[cfg(test)]
mod signature_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec;
    use std::vec::Vec;

    const BLINK_CODE: &[u8] = &[
        0x12, 0x0d, 0x12, 0x01, 0x40, 0x01, 0x20, 0x11, 0x40, 0x02, 0x13, 0xfa, 0x00, 0x40, 0x10,
        0x20, 0x10, 0x40, 0x02, 0x13, 0xfa, 0x00, 0x40, 0x10, 0x30, 0xec,
    ];

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Event {
        Open(u16, GpioMode),
        Write(u32, Level),
        GpioClose(u32),
        // The BVM22 releases, recorded like every other call.
        FaultStop,
        PwmRelease(u16),
        DacRelease(u16),
        LedMatrixRelease,
        I2cClose(u32),
        SpiClose(u32),
        UartClose(u32),
        CanClose(u32),
        Sleep(u16),
        PwmWrite(u16, u16),
        AdcRead(u16),
        DacWriteU12(u16, u16),
        I2cOpen(u16),
        I2cWriteU8(u32, u16, u8),
        I2cWrite(u32, u16, ByteBuffer),
        I2cReadU8(u32, u16),
        I2cRead(u32, u16, u8),
        I2cTransfer(u32, u16, ByteBuffer, u8),
        SpiOpen(u16),
        SpiTransfer(u32, u16, ByteBuffer, u8),
        UartOpen(u16),
        UartWrite(u32, u8),
        UartRead(u32),
        CanOpen(u16),
        CanWrite(u32, u8),
        CanRead(u32),
        RtcNow,
        RtcSet(u32),
        WatchdogConfigure(u32),
        WatchdogKick,
        StorageWrite(u16, u16, ByteBuffer),
        StorageRead(u16, u16, u8),
        StorageSize(u16),
        NetworkTcpOpen(u16, u32, u16),
        NetworkTcpWrite(u32, u8),
        NetworkTcpRead(u32),
        NetworkTcpConnected(u32),
        NetworkTcpAvailable(u32),
        NetworkTcpClose(u32),
        NetworkUdpOpen(u16, u32, u16),
        NetworkUdpWrite(u32, u8),
        NetworkUdpRead(u32),
        NetworkUdpWriteBytes(u32, ByteBuffer),
        NetworkUdpReadBytes(u32, u8),
        NetworkUdpAvailable(u32),
        NetworkUdpClose(u32),
        NetworkWifiAssociate(u16, ByteBuffer, ByteBuffer),
        NetworkWifiDisconnect(u16),
        NetworkWifiStatus(u16),
        NetworkDnsResolve(u16, ByteBuffer),
        NetworkDnsSetServer(u16, u32),
        LedMatrixFrame([u32; 3]),
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum CloseKind {
        Gpio,
        Tcp,
        Udp,
        Pwm,
        Dac,
        /// The LED matrix (its token is 0).
        Matrix,
    }

    struct FakeHal {
        events: Vec<Event>,
        now_ms: u32,
        rtc_epoch_seconds: u32,
        last_udp_transaction_id: u16,
        udp_write_failures_remaining: u8,
        udp_read_failures_remaining: u8,
        /// The next this-many sleeps fail with `BoardFault`.
        sleep_failures_remaining: u8,
        close_failures: Vec<(CloseKind, u32, HalError)>,
        /// The fault-stop hook reports a release it could not make.
        fault_stop_fails: bool,
    }

    impl FakeHal {
        fn new() -> Self {
            Self {
                fault_stop_fails: false,
                events: Vec::new(),
                now_ms: 0,
                rtc_epoch_seconds: 1_700_000_000,
                last_udp_transaction_id: 0x1234,
                udp_write_failures_remaining: 0,
                udp_read_failures_remaining: 0,
                sleep_failures_remaining: 0,
                close_failures: Vec::new(),
            }
        }

        fn close_result(&mut self, kind: CloseKind, token: u32) -> Result<(), HalError> {
            if let Some(index) =
                self.close_failures
                    .iter()
                    .position(|(failed_kind, failed_token, _)| {
                        *failed_kind == kind && *failed_token == token
                    })
            {
                let (_, _, error) = self.close_failures.remove(index);
                Err(error)
            } else {
                Ok(())
            }
        }
    }

    impl BoardHal for FakeHal {
        // BVM22 release operations: recorded, and they succeed unless
        // `close_failures` names them (the release-failure paths are tested
        // fully in `tests/release_p10.rs`).
        const PIN_COUNT: u16 = 256;
        fn pwm_release(&mut self, pin: u16) -> Result<(), HalError> {
            self.events.push(Event::PwmRelease(pin));
            self.close_result(CloseKind::Pwm, pin.into())
        }
        fn dac_release(&mut self, pin: u16) -> Result<(), HalError> {
            self.events.push(Event::DacRelease(pin));
            self.close_result(CloseKind::Dac, pin.into())
        }
        fn led_matrix_release(&mut self) -> Result<(), HalError> {
            self.events.push(Event::LedMatrixRelease);
            self.close_result(CloseKind::Matrix, 0)
        }
        fn i2c_close(&mut self, token: u32) -> Result<(), HalError> {
            self.events.push(Event::I2cClose(token));
            Ok(())
        }
        fn spi_close(&mut self, token: u32) -> Result<(), HalError> {
            self.events.push(Event::SpiClose(token));
            Ok(())
        }
        fn uart_close(&mut self, token: u32) -> Result<(), HalError> {
            self.events.push(Event::UartClose(token));
            Ok(())
        }
        fn can_close(&mut self, token: u32) -> Result<(), HalError> {
            self.events.push(Event::CanClose(token));
            Ok(())
        }
        /// Recorded: only `fault_stop_and_abandon` may call it.
        fn fault_stop(&mut self) -> bool {
            self.events.push(Event::FaultStop);
            !self.fault_stop_fails
        }

        /// No buses: nothing for a bus to hold.
        fn bus_lines(&self, _kind: crate::BusKind, _bus: u16) -> crate::BusLines {
            crate::BusLines::NONE
        }

        fn capabilities(&self) -> CapabilitySet {
            CapabilitySet::blink_mvp()
                .with_pwm()
                .with_adc()
                .with_dac()
                .with_i2c()
                .with_spi()
                .with_uart()
                .with_can()
                .with_rtc()
                .with_watchdog()
                .with_storage()
                .with_network_tcp()
                .with_network_udp()
                .with_network_wifi()
                .with_network_dns()
                .with_led_matrix()
        }

        fn gpio_open(&mut self, pin: u16, mode: GpioMode) -> Result<u32, HalError> {
            self.events.push(Event::Open(pin, mode));
            Ok(pin as u32)
        }

        fn gpio_write(&mut self, token: u32, level: Level) -> Result<(), HalError> {
            self.events.push(Event::Write(token, level));
            Ok(())
        }

        fn gpio_read(&mut self, _token: u32) -> Result<Level, HalError> {
            Ok(Level::Low)
        }

        fn gpio_close(&mut self, token: u32) -> Result<(), HalError> {
            self.events.push(Event::GpioClose(token));
            self.close_result(CloseKind::Gpio, token)
        }

        fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
            self.events.push(Event::Sleep(duration_ms));
            if self.sleep_failures_remaining != 0 {
                self.sleep_failures_remaining -= 1;
                return Err(HalError::BoardFault);
            }
            self.now_ms += duration_ms as u32;
            Ok(())
        }

        fn now_ms(&self) -> u32 {
            self.now_ms
        }

        fn pwm_write(&mut self, pin: u16, duty: u16) -> Result<(), HalError> {
            self.events.push(Event::PwmWrite(pin, duty));
            Ok(())
        }

        fn adc_read(&mut self, pin: u16) -> Result<u16, HalError> {
            self.events.push(Event::AdcRead(pin));
            Ok(0x03ff)
        }

        fn dac_write_u12(&mut self, pin: u16, sample: u16) -> Result<(), HalError> {
            self.events.push(Event::DacWriteU12(pin, sample));
            Ok(())
        }

        fn i2c_open(&mut self, bus: u16) -> Result<u32, HalError> {
            self.events.push(Event::I2cOpen(bus));
            Ok(0x1_2000 | bus as u32)
        }

        fn i2c_write_u8(&mut self, token: u32, address: u16, byte: u8) -> Result<(), HalError> {
            self.events.push(Event::I2cWriteU8(token, address, byte));
            Ok(())
        }

        fn i2c_write(&mut self, token: u32, address: u16, bytes: &[u8]) -> Result<(), HalError> {
            self.events.push(Event::I2cWrite(
                token,
                address,
                ByteBuffer::from_slice(bytes).unwrap(),
            ));
            Ok(())
        }

        fn i2c_read_u8(&mut self, token: u32, address: u16) -> Result<u8, HalError> {
            self.events.push(Event::I2cReadU8(token, address));
            Ok(0x5a)
        }

        fn i2c_read(&mut self, token: u32, address: u16, len: u8) -> Result<ByteBuffer, HalError> {
            self.events.push(Event::I2cRead(token, address, len));
            ByteBuffer::from_slice(&[0xca, 0xfe, 0x42][..len as usize])
                .map_err(|_| HalError::UnsupportedMode)
        }

        fn i2c_transfer(
            &mut self,
            token: u32,
            address: u16,
            write_bytes: &[u8],
            read_len: u8,
        ) -> Result<ByteBuffer, HalError> {
            self.events.push(Event::I2cTransfer(
                token,
                address,
                ByteBuffer::from_slice(write_bytes).unwrap(),
                read_len,
            ));
            ByteBuffer::from_slice(&[0x11, 0x22, 0x33][..read_len as usize])
                .map_err(|_| HalError::UnsupportedMode)
        }

        fn spi_open(&mut self, bus: u16) -> Result<u32, HalError> {
            self.events.push(Event::SpiOpen(bus));
            Ok(0x2_2000 | bus as u32)
        }

        fn spi_transfer(
            &mut self,
            token: u32,
            cs_pin: u16,
            write_bytes: &[u8],
            read_len: u8,
        ) -> Result<ByteBuffer, HalError> {
            self.events.push(Event::SpiTransfer(
                token,
                cs_pin,
                ByteBuffer::from_slice(write_bytes).unwrap(),
                read_len,
            ));
            let mut response = [0u8; MAX_BYTE_BUFFER_LEN];
            response[0] = 0x9f;
            response[1] = 0x01;
            response[2] = 0x02;
            ByteBuffer::from_slice(&response[..read_len as usize])
                .map_err(|_| HalError::UnsupportedMode)
        }

        fn uart_open(&mut self, bus: u16) -> Result<u32, HalError> {
            self.events.push(Event::UartOpen(bus));
            Ok(0x3_2000 | bus as u32)
        }

        fn uart_write(&mut self, token: u32, byte: u8) -> Result<(), HalError> {
            self.events.push(Event::UartWrite(token, byte));
            Ok(())
        }

        fn uart_read(&mut self, token: u32) -> Result<u8, HalError> {
            self.events.push(Event::UartRead(token));
            Ok(0x5a)
        }

        fn can_open(&mut self, bus: u16) -> Result<u32, HalError> {
            self.events.push(Event::CanOpen(bus));
            Ok(0x4_2000 | bus as u32)
        }

        fn can_write(&mut self, token: u32, byte: u8) -> Result<(), HalError> {
            self.events.push(Event::CanWrite(token, byte));
            Ok(())
        }

        fn can_read(&mut self, token: u32) -> Result<u8, HalError> {
            self.events.push(Event::CanRead(token));
            Ok(0x5a)
        }

        fn rtc_now(&mut self) -> Result<u32, HalError> {
            self.events.push(Event::RtcNow);
            Ok(self.rtc_epoch_seconds)
        }

        fn rtc_set(&mut self, epoch_seconds: u32) -> Result<(), HalError> {
            self.rtc_epoch_seconds = epoch_seconds;
            self.events.push(Event::RtcSet(epoch_seconds));
            Ok(())
        }

        fn watchdog_configure(&mut self, timeout_ms: u32) -> Result<(), HalError> {
            self.events.push(Event::WatchdogConfigure(timeout_ms));
            Ok(())
        }

        fn watchdog_kick(&mut self) -> Result<(), HalError> {
            self.events.push(Event::WatchdogKick);
            Ok(())
        }

        fn storage_write(
            &mut self,
            region: u16,
            offset: u16,
            bytes: &[u8],
        ) -> Result<(), HalError> {
            self.events.push(Event::StorageWrite(
                region,
                offset,
                ByteBuffer::from_slice(bytes).unwrap(),
            ));
            Ok(())
        }

        fn storage_read(
            &mut self,
            region: u16,
            offset: u16,
            len: u8,
        ) -> Result<ByteBuffer, HalError> {
            self.events.push(Event::StorageRead(region, offset, len));
            let pattern = [0xde, 0xad, 0xbe, 0xef];
            let mut bytes = vec![0u8; len as usize];
            for (index, byte) in bytes.iter_mut().enumerate() {
                *byte = pattern[index % pattern.len()];
            }
            ByteBuffer::from_slice(&bytes).map_err(|_| HalError::UnsupportedMode)
        }

        fn storage_size(&mut self, region: u16) -> Result<u32, HalError> {
            self.events.push(Event::StorageSize(region));
            Ok(8192)
        }

        fn network_tcp_open(
            &mut self,
            interface: u16,
            remote_ipv4: u32,
            remote_port: u16,
        ) -> Result<u32, HalError> {
            self.events
                .push(Event::NetworkTcpOpen(interface, remote_ipv4, remote_port));
            Ok(0x5_2002)
        }

        fn network_tcp_write(&mut self, token: u32, byte: u8) -> Result<(), HalError> {
            self.events.push(Event::NetworkTcpWrite(token, byte));
            Ok(())
        }

        fn network_tcp_read(&mut self, token: u32) -> Result<u8, HalError> {
            self.events.push(Event::NetworkTcpRead(token));
            Ok(0x42)
        }

        fn network_tcp_connected(&mut self, token: u32) -> Result<bool, HalError> {
            self.events.push(Event::NetworkTcpConnected(token));
            Ok(true)
        }

        fn network_tcp_available(&mut self, token: u32) -> Result<bool, HalError> {
            self.events.push(Event::NetworkTcpAvailable(token));
            Ok(true)
        }

        fn network_tcp_close(&mut self, token: u32) -> Result<(), HalError> {
            self.events.push(Event::NetworkTcpClose(token));
            self.close_result(CloseKind::Tcp, token)
        }

        fn network_udp_open(
            &mut self,
            interface: u16,
            remote_ipv4: u32,
            remote_port: u16,
        ) -> Result<u32, HalError> {
            self.events
                .push(Event::NetworkUdpOpen(interface, remote_ipv4, remote_port));
            Ok(0x6_2003)
        }

        fn network_udp_write(&mut self, token: u32, byte: u8) -> Result<(), HalError> {
            self.events.push(Event::NetworkUdpWrite(token, byte));
            Ok(())
        }

        fn network_udp_read(&mut self, token: u32) -> Result<u8, HalError> {
            self.events.push(Event::NetworkUdpRead(token));
            Ok(0x43)
        }

        fn network_udp_write_bytes(&mut self, token: u32, bytes: &[u8]) -> Result<(), HalError> {
            self.events.push(Event::NetworkUdpWriteBytes(
                token,
                ByteBuffer::from_slice(bytes).map_err(|_| HalError::UnsupportedMode)?,
            ));
            if self.udp_write_failures_remaining > 0 {
                self.udp_write_failures_remaining -= 1;
                return Err(HalError::ResourceBusy);
            }
            if bytes.len() >= 2 {
                self.last_udp_transaction_id = u16::from_be_bytes([bytes[0], bytes[1]]);
            }
            Ok(())
        }

        fn network_udp_read_bytes(&mut self, token: u32, len: u8) -> Result<ByteBuffer, HalError> {
            if len as usize > MAX_BYTE_BUFFER_LEN {
                return Err(HalError::UnsupportedMode);
            }
            self.events.push(Event::NetworkUdpReadBytes(token, len));
            if self.udp_read_failures_remaining > 0 {
                self.udp_read_failures_remaining -= 1;
                return Err(HalError::ResourceBusy);
            }
            if len as usize == MAX_BYTE_BUFFER_LEN {
                let response = dns_response_ipv4(self.last_udp_transaction_id, 0xC0A8_012A);
                return ByteBuffer::from_slice(&response).map_err(|_| HalError::UnsupportedMode);
            }
            let pattern = [0x44, 0x45, 0x46];
            let mut bytes = [0u8; MAX_BYTE_BUFFER_LEN];
            for (index, byte) in bytes[..len as usize].iter_mut().enumerate() {
                *byte = pattern[index % pattern.len()];
            }
            ByteBuffer::from_slice(&bytes[..len as usize]).map_err(|_| HalError::UnsupportedMode)
        }

        fn network_udp_available(&mut self, token: u32) -> Result<bool, HalError> {
            self.events.push(Event::NetworkUdpAvailable(token));
            Ok(true)
        }

        fn network_udp_close(&mut self, token: u32) -> Result<(), HalError> {
            self.events.push(Event::NetworkUdpClose(token));
            self.close_result(CloseKind::Udp, token)
        }

        fn network_wifi_associate(
            &mut self,
            interface: u16,
            ssid: &[u8],
            passphrase: &[u8],
        ) -> Result<u8, HalError> {
            self.events.push(Event::NetworkWifiAssociate(
                interface,
                ByteBuffer::from_slice(ssid).unwrap(),
                ByteBuffer::from_slice(passphrase).unwrap(),
            ));
            Ok(3)
        }

        fn network_wifi_disconnect(&mut self, interface: u16) -> Result<(), HalError> {
            self.events.push(Event::NetworkWifiDisconnect(interface));
            Ok(())
        }

        fn network_wifi_status(&mut self, interface: u16) -> Result<u8, HalError> {
            self.events.push(Event::NetworkWifiStatus(interface));
            Ok(6)
        }

        fn network_dns_resolve(
            &mut self,
            interface: u16,
            hostname: &[u8],
        ) -> Result<u32, HalError> {
            self.events.push(Event::NetworkDnsResolve(
                interface,
                ByteBuffer::from_slice(hostname).unwrap(),
            ));
            Ok(0xc0a8_012a)
        }

        fn network_dns_set_server(
            &mut self,
            interface: u16,
            server_ipv4: u32,
        ) -> Result<(), HalError> {
            self.events
                .push(Event::NetworkDnsSetServer(interface, server_ipv4));
            Ok(())
        }

        fn led_matrix_frame(&mut self, frame: [u32; 3]) -> Result<(), HalError> {
            self.events.push(Event::LedMatrixFrame(frame));
            Ok(())
        }
    }

    fn dns_response_ipv4(transaction_id: u16, ipv4: u32) -> [u8; MAX_BYTE_BUFFER_LEN] {
        let [id_hi, id_lo] = transaction_id.to_be_bytes();
        let [ip0, ip1, ip2, ip3] = ipv4.to_be_bytes();
        [
            id_hi, id_lo, 0x81, 0x80, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x01, 0x00, 0x01, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x3C, 0x00, 0x04,
            ip0, ip1, ip2, ip3,
        ]
    }

    // --- Locals and u32 operations -------------------------------------
    // Expected values come from Rust's own wrapping arithmetic on literals,
    // independent of the interpreter's dispatch.

    /// Popped, overwritten and mistyped byte buffers are wiped from the side
    /// tables, so a program's bytes do not linger in the VM's memory after
    /// the VM is done with them (see [`Slot`]). Programs cannot read a stale
    /// side-table entry either way; this checks the memory itself.
    #[test]
    fn byte_buffers_leave_no_residue_in_the_side_tables() {
        let pool = *b"KEY!";
        let mut code = vec![];
        for op in [
            Op::PushBytes { offset: 0, len: 4 }, // popped by DROP
            Op::Drop,
            Op::PushBytes { offset: 0, len: 4 }, // local 2 holds bytes...
            Op::LocalSet(2),
            Op::PushU8(1), // ...then a u8 replaces them
            Op::LocalSet(2),
            Op::PushBytes { offset: 0, len: 4 }, // popped as the wrong type
            Op::CallU16(CAP_TIME_SLEEP_MS),
        ] {
            let mut buffer = [0u8; 8];
            let len = board_vm_ir::encode_op(op, &mut buffer).unwrap();
            code.extend_from_slice(&buffer[..len]);
        }
        let module = Module {
            flags: 0,
            max_stack: 8,
            code: &code,
            const_pool: &pool,
        };
        let mut runtime: Runtime<FakeHal, 8, 4> = Runtime::new(FakeHal::new());
        let admitted = runtime.hal().capabilities();
        let error = runtime
            .run_admitted_module_slice(
                &module,
                admitted,
                &mut RunCursor::new(),
                100,
                RunEnd::BACKGROUND,
            )
            .unwrap_err();
        assert_eq!(error.kind, RuntimeErrorKind::TypeMismatch);
        // The fault released everything, locals included.
        assert_eq!(runtime.locals[2], Slot::Unit);
        for (index, bytes) in runtime.stack_bytes.iter().enumerate() {
            assert_eq!(*bytes, ByteBuffer::empty(), "stack side table {index}");
        }
        for (index, bytes) in runtime.local_bytes.iter().enumerate() {
            assert_eq!(*bytes, ByteBuffer::empty(), "local side table {index}");
        }
    }

    /// Run `code` as the second half of a two-run program: a module flagged
    /// `FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES`, whose entry depth is 1, so
    /// it starts on the handle an earlier run left on the stack. A bare
    /// `run_code` would be refused: its entry depth is 0 (BVM22, "Run entry
    /// state").
    fn run_receiving<const S: usize, const H: usize>(
        runtime: &mut Runtime<FakeHal, S, H>,
        code: &[u8],
        budget: u32,
    ) -> Result<RunReport, RuntimeError> {
        runtime.run_module(
            &Module {
                flags: board_vm_ir::FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES,
                max_stack: S as u8,
                code,
                const_pool: &[],
            },
            budget,
        )
    }

    /// Run bare `code` in the foreground with the host's keep flag set, so
    /// that what it opens and leaves on the stack stays for the next run.
    fn run_keeping<const S: usize, const H: usize>(
        runtime: &mut Runtime<FakeHal, S, H>,
        code: &[u8],
        budget: u32,
    ) -> Result<RunReport, RuntimeError> {
        runtime.run_code_slice(
            code,
            &mut RunCursor::new(),
            budget,
            RunEnd {
                background: false,
                keep: true,
            },
        )
    }

    fn run_u32(code: &[u8]) -> Result<RunReport, RuntimeError> {
        let mut runtime: Runtime<FakeHal, 8, 4> = Runtime::new(FakeHal::new());
        runtime.run_code(code, 100)
    }

    fn push_u32(value: u32) -> [u8; 5] {
        let b = value.to_le_bytes();
        [0x14, b[0], b[1], b[2], b[3]]
    }

    #[test]
    fn u32_binary_operations_wrap_and_zero_extend() {
        let cases: [(u8, u32, u32, u32); 8] = [
            (0x60, u32::MAX, 2, 1),                        // ADD wraps
            (0x61, 1, 2, u32::MAX),                        // SUB wraps
            (0x62, 0x1000_0001, 0x10, 0x0000_0010),        // MUL wraps
            (0x63, 0xF0F0_F0F0, 0xFF00_FF00, 0xF000_F000), // AND
            (0x64, 0xF000_0000, 0x0000_000F, 0xF000_000F), // OR
            (0x65, 0xFFFF_0000, 0x0F0F_0F0F, 0xF0F0_0F0F), // XOR
            (0x66, 1, 33, 2),                              // SHL counts mod 32
            (0x67, 0x8000_0000, 63, 1),                    // SHR counts mod 32
        ];
        for (opcode, a, b, expected) in cases {
            let mut code = std::vec::Vec::new();
            code.extend_from_slice(&push_u32(a));
            code.extend_from_slice(&push_u32(b));
            code.extend_from_slice(&[opcode, 0x50]);
            let report = run_u32(&code).unwrap();
            assert_eq!(
                report.return_value,
                Value::U32(expected),
                "opcode {opcode:#04x}"
            );
        }
        // u8 and u16 operands are zero-extended, and the result is a u32.
        let report = run_u32(&[0x12, 0xFF, 0x13, 0x01, 0x01, 0x60, 0x50]).unwrap();
        assert_eq!(report.return_value, Value::U32(0xFF + 0x0101));
    }

    #[test]
    fn u32_comparisons_and_conversions_produce_bools_and_ints() {
        let report = run_u32(&[0x12, 3, 0x12, 3, 0x68, 0x50]).unwrap();
        assert_eq!(report.return_value, Value::Bool(true));
        let report = run_u32(&[0x12, 2, 0x12, 3, 0x69, 0x50]).unwrap();
        assert_eq!(report.return_value, Value::Bool(true));
        let report = run_u32(&[0x12, 3, 0x12, 2, 0x69, 0x50]).unwrap();
        assert_eq!(report.return_value, Value::Bool(false));
        let report = run_u32(&[0x12, 0, 0x6A, 0x50]).unwrap();
        assert_eq!(report.return_value, Value::Bool(false));
        let report = run_u32(&[0x11, 0x6B, 0x50]).unwrap();
        assert_eq!(report.return_value, Value::U32(1));
        let report = run_u32(&[0x10, 0x6B, 0x50]).unwrap();
        assert_eq!(report.return_value, Value::U32(0));
    }

    #[test]
    fn u32_operations_reject_non_integer_operands() {
        for code in [
            &[0x11, 0x12, 1, 0x60, 0x50][..],   // bool + u8
            &[0x12, 1, 0x15, 1, 0, 0x60, 0x50], // u8 + i16
            &[0x11, 0x6A, 0x50],                // NEZ of bool
            &[0x12, 1, 0x6B, 0x50],             // BOOL_TO_U32 of u8
        ] {
            let error = run_u32(code).unwrap_err();
            assert_eq!(error.kind, RuntimeErrorKind::TypeMismatch, "{code:?}");
        }
    }

    #[test]
    fn locals_round_trip_and_start_each_run_as_unit() {
        let mut runtime: Runtime<FakeHal, 8, 4> = Runtime::new(FakeHal::new());
        // LOCAL_SET 7 <- 42; LOCAL_GET 7; RETURN_TOP
        let report = runtime
            .run_code(&[0x12, 42, 0x25, 7, 0x24, 7, 0x50], 10)
            .unwrap();
        assert_eq!(report.return_value, Value::U8(42));
        // A new run must not see the previous run's local.
        let report = runtime.run_code(&[0x24, 7, 0x50], 10).unwrap();
        assert_eq!(report.return_value, Value::Unit);
        // Unvalidated code naming a slot past MAX_LOCALS faults, not panics.
        let error = runtime
            .run_code(&[0x24, MAX_LOCALS as u8, 0x50], 10)
            .unwrap_err();
        assert_eq!(error.kind, RuntimeErrorKind::InvalidBytecode);
    }

    #[test]
    fn background_slices_keep_locals_between_slices() {
        let mut runtime: Runtime<FakeHal, 8, 4> = Runtime::new(FakeHal::new());
        // l0 = 5; then (in a later slice) return l0 + 1. A slice only pauses
        // after a backward jump, so the program takes one between the two
        // halves:
        //
        //    0: PUSH_U8 5     2: LOCAL_SET 0     4: JUMP +6 (to 12)
        //    6: LOCAL_GET 0   8: PUSH_U8 1      10: ADD_U32   11: RETURN_TOP
        //   12: JUMP -8 (to 6)
        let code = [
            0x12, 5, 0x25, 0, 0x30, 6, 0x24, 0, 0x12, 1, 0x60, 0x50, 0x30, 0xF8,
        ];
        let mut cursor = RunCursor::new();
        let first = runtime
            .run_code_slice(&code, &mut cursor, 2, RunEnd::BACKGROUND)
            .unwrap();
        assert_eq!(first.status, RunStatus::BudgetExceeded);
        assert_eq!((cursor.ip, first.instructions_executed), (6, 4));
        let second = runtime
            .run_code_slice(&code, &mut cursor, 10, RunEnd::BACKGROUND)
            .unwrap();
        assert_eq!(second.return_value, Value::U32(6));
    }

    #[test]
    fn reset_vm_clears_locals() {
        let mut runtime: Runtime<FakeHal, 8, 4> = Runtime::new(FakeHal::new());
        // The first slice stores 9 in local 1 and pauses after the backward
        // jump; the second reads the local back.
        //
        //   0: PUSH_U8 9   2: LOCAL_SET 1   4: JUMP +3 (to 9)
        //   6: LOCAL_GET 1 8: RETURN_TOP    9: JUMP -5 (to 6)
        let code = [0x12, 9, 0x25, 1, 0x30, 3, 0x24, 1, 0x50, 0x30, 0xFB];
        let mut cursor = RunCursor::new();
        let first = runtime
            .run_code_slice(&code, &mut cursor, 2, RunEnd::BACKGROUND)
            .unwrap();
        assert_eq!(first.status, RunStatus::BudgetExceeded);
        assert_eq!(cursor.ip, 6);
        runtime.release_all().unwrap();
        // Resuming the same cursor after a reset sees a cleared slot.
        let report = runtime
            .run_code_slice(&code, &mut cursor, 10, RunEnd::BACKGROUND)
            .unwrap();
        assert_eq!(report.return_value, Value::Unit);
    }

    #[test]
    fn counted_loop_of_gpio_writes_follows_the_counter() {
        // open(2, output) -> l1; l0 = 3
        // loop: write(l1, l0 & 1 != 0); l0 -= 1; if l0 != 0 goto loop
        // close(l1); return l0
        let code = [
            0x12, 2, 0x12, 1, 0x40, 0x01, 0x25, 1, // 0..8
            0x12, 3, 0x25, 0, // 8..12
            0x24, 1, 0x24, 0, 0x12, 1, 0x63, 0x6A, 0x40, 0x02, // 12..22 write
            0x24, 0, 0x12, 1, 0x61, 0x25, 0, // 22..29 l0 -= 1
            0x24, 0, 0x6A, 0x32, 0xEA, // 29..34 back to 12 (34 - 22)
            0x24, 1, 0x40, 0x04, 0x24, 0, 0x50,
        ];
        let mut runtime: Runtime<FakeHal, 8, 4> = Runtime::new(FakeHal::new());
        let report = runtime.run_code(&code, 200).unwrap();
        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.open_handles, 0);
        assert_eq!(report.return_value, Value::U32(0));
        assert_eq!(
            runtime.hal().events,
            vec![
                Event::Open(2, GpioMode::Output),
                Event::Write(2, Level::High),
                Event::Write(2, Level::Low),
                Event::Write(2, Level::High),
                Event::GpioClose(2),
            ]
        );
    }

    #[test]
    fn blink_runs_until_budget_and_records_events() {
        let mut runtime: Runtime<FakeHal, 8, 4> = Runtime::new(FakeHal::new());
        let report = runtime.run_code(BLINK_CODE, 13).unwrap();

        // A foreground budget stop ends the run, so its pin is released
        // (BVM22): the report shows nothing left open.
        assert_eq!(report.status, RunStatus::BudgetExceeded);
        assert_eq!(report.open_handles, 0);
        assert_eq!(
            runtime.hal().events,
            vec![
                Event::Open(13, GpioMode::Output),
                Event::Write(13, Level::High),
                Event::Sleep(250),
                Event::Write(13, Level::Low),
                Event::Sleep(250),
                Event::GpioClose(13),
            ]
        );
    }

    #[test]
    fn reset_cleanup_matches_bounded_mixed_slot_oracle_and_retries_only_failures() {
        // Each of three slots takes one of five states. For every mixed table,
        // enumerate every close-failure subset and compare the observed close
        // trace, retained ownership, first error, quarantine, and retry trace.
        for encoded_kinds in 0..125usize {
            let mut kinds = [HandleKind::Empty; 3];
            let mut value = encoded_kinds;
            for kind in &mut kinds {
                *kind = match value % 5 {
                    0 => HandleKind::Empty,
                    1 => HandleKind::Gpio,
                    2 => HandleKind::NetworkTcp,
                    3 => HandleKind::NetworkUdp,
                    _ => HandleKind::I2c,
                };
                value /= 5;
            }

            for fail_mask in 0..8usize {
                let mut runtime: Runtime<FakeHal, 4, 3> = Runtime::new(FakeHal::new());
                let mut handles = [None; 3];
                let mut expected_first_closes = Vec::new();
                let mut expected_retries = Vec::new();
                let mut failed_count = 0u8;
                let mut first_error_kind = None;

                for (index, kind) in kinds.iter().copied().enumerate() {
                    if kind == HandleKind::Empty {
                        continue;
                    }
                    let token = 100 + index as u32;
                    let handle = runtime.alloc_handle(index as u8, kind, token, 0);
                    handles[index] = Some(handle);
                    let close_kind = match kind {
                        HandleKind::Gpio => Some(CloseKind::Gpio),
                        HandleKind::NetworkTcp => Some(CloseKind::Tcp),
                        HandleKind::NetworkUdp => Some(CloseKind::Udp),
                        HandleKind::I2c => {
                            // Recorded, never failed by this oracle.
                            expected_first_closes.push(Event::I2cClose(token));
                            None
                        }
                        HandleKind::Empty
                        | HandleKind::Spi
                        | HandleKind::Uart
                        | HandleKind::Can => unreachable!(),
                    };
                    if let Some(close_kind) = close_kind {
                        expected_first_closes.push(close_event(close_kind, token));
                        if fail_mask & (1 << index) != 0 {
                            let error = match index {
                                0 => HalError::InvalidPin,
                                1 => HalError::ResourceBusy,
                                _ => HalError::BoardFault,
                            };
                            runtime
                                .hal_mut()
                                .close_failures
                                .push((close_kind, token, error));
                            first_error_kind.get_or_insert(hal_error_kind(error));
                            expected_retries.push(close_event(close_kind, token));
                            failed_count += 1;
                        }
                    }
                }

                let first_result = runtime.release_all();
                assert_eq!(
                    first_result,
                    if failed_count == 0 {
                        Ok(())
                    } else {
                        Err(RuntimeError {
                            ip: 0,
                            kind: first_error_kind.unwrap(),
                        })
                    },
                    "kinds={kinds:?}, fail_mask={fail_mask}"
                );
                assert_eq!(runtime.hal().events, expected_first_closes);
                assert_eq!(runtime.open_handle_count(), failed_count);

                for (index, handle) in handles.into_iter().enumerate() {
                    if let Some(handle) = handle {
                        assert_eq!(
                            runtime.handle_token(handle, kinds[index], 0),
                            Err(RuntimeError {
                                ip: 0,
                                kind: RuntimeErrorKind::HandleNotFound,
                            }),
                            "stale handle remained usable: kinds={kinds:?}, fail_mask={fail_mask}, index={index}"
                        );
                    }
                }

                if failed_count > 0 {
                    assert_eq!(
                        runtime.run_code(&[0x00], 1),
                        Err(RuntimeError {
                            ip: 0,
                            kind: RuntimeErrorKind::CleanupPending,
                        })
                    );
                    assert_eq!(runtime.release_all(), Ok(()));
                    assert_eq!(
                        &runtime.hal().events[expected_first_closes.len()..],
                        &expected_retries
                    );
                    assert_eq!(runtime.open_handle_count(), 0);
                }

                let before_empty_reset = runtime.hal().events.len();
                assert_eq!(runtime.release_all(), Ok(()));
                assert_eq!(runtime.hal().events.len(), before_empty_reset);
                assert_eq!(runtime.run_code(&[0x00], 1).unwrap().open_handles, 0);
            }
        }
    }

    #[test]
    fn reset_generation_advances_once_across_persistent_close_failures() {
        let mut runtime: Runtime<FakeHal, 2, 1> = Runtime::new(FakeHal::new());
        let handle = runtime.alloc_handle(0, HandleKind::Gpio, 13, 0);
        let mut quarantined_generation = None;
        for _ in 0..300 {
            runtime
                .hal_mut()
                .close_failures
                .push((CloseKind::Gpio, 13, HalError::BoardFault));
            assert_eq!(
                runtime.release_all(),
                Err(RuntimeError {
                    ip: 0,
                    kind: RuntimeErrorKind::BoardFault,
                })
            );
            let generation = runtime.handles[0].generation;
            if let Some(expected) = quarantined_generation {
                assert_eq!(generation, expected);
            } else {
                quarantined_generation = Some(generation);
                assert_ne!(generation, handle.generation);
            }
            assert_eq!(
                runtime.handle_token(handle, HandleKind::Gpio, 0),
                Err(RuntimeError {
                    ip: 0,
                    kind: RuntimeErrorKind::HandleNotFound,
                })
            );
        }

        assert_eq!(runtime.release_all(), Ok(()));
        assert_eq!(runtime.open_handle_count(), 0);
    }

    #[test]
    fn dns_transient_close_failure_stops_retries_and_reset_releases_custody() {
        let mut runtime: Runtime<FakeHal, 4, 1> = Runtime::new(FakeHal::new());
        runtime
            .hal_mut()
            .close_failures
            .push((CloseKind::Udp, 0x6_2003, HalError::BoardFault));

        assert_eq!(
            runtime.network_dns_exchange_udp_retry(
                0,
                0x0808_0808,
                0x1234,
                b"example.com",
                32,
                3,
                5,
                7
            ),
            Err(RuntimeError {
                ip: 7,
                kind: RuntimeErrorKind::BoardFault,
            })
        );
        assert_eq!(runtime.pending_dns_udp, Some(0x6_2003));
        assert!(runtime.cleanup_pending);
        assert_eq!(
            runtime
                .hal()
                .events
                .iter()
                .filter(|event| matches!(event, Event::NetworkUdpOpen(..)))
                .count(),
            1,
            "a close failure must stop retry before opening another transient socket"
        );
        assert_eq!(
            runtime
                .hal()
                .events
                .iter()
                .filter(|event| matches!(event, Event::NetworkUdpClose(0x6_2003)))
                .count(),
            1
        );
        assert_eq!(runtime.release_all(), Ok(()));
        assert_eq!(runtime.pending_dns_udp, None);
        assert!(!runtime.cleanup_pending);
        assert_eq!(
            runtime
                .hal()
                .events
                .iter()
                .filter(|event| matches!(event, Event::NetworkUdpClose(0x6_2003)))
                .count(),
            2,
            "reset retries the retained DNS socket exactly once"
        );

        assert!(runtime
            .network_dns_exchange_udp(0, 0x0808_0808, 0x1234, b"example.com", 32, 7)
            .is_ok());
    }

    #[test]
    fn dns_operation_error_wins_over_simultaneous_close_error_without_losing_token() {
        for fail_write in [true, false] {
            let mut runtime: Runtime<FakeHal, 4, 1> = Runtime::new(FakeHal::new());
            let handle = runtime.alloc_handle(0, HandleKind::Gpio, 13, 0);
            if fail_write {
                runtime.hal_mut().udp_write_failures_remaining = 1;
            } else {
                runtime.hal_mut().udp_read_failures_remaining = 1;
            }
            runtime
                .hal_mut()
                .close_failures
                .push((CloseKind::Udp, 0x6_2003, HalError::BoardFault));

            assert_eq!(
                runtime.network_dns_exchange_udp_retry(
                    0,
                    0x0808_0808,
                    0x1234,
                    b"example.com",
                    32,
                    3,
                    5,
                    9,
                ),
                Err(RuntimeError {
                    ip: 9,
                    kind: RuntimeErrorKind::ResourceBusy,
                })
            );
            assert_eq!(runtime.pending_dns_udp, Some(0x6_2003));
            assert!(runtime.cleanup_pending);
            assert_eq!(
                runtime.handle_token(handle, HandleKind::Gpio, 0),
                Err(RuntimeError {
                    ip: 0,
                    kind: RuntimeErrorKind::HandleNotFound,
                })
            );
            assert_eq!(
                runtime
                    .hal()
                    .events
                    .iter()
                    .filter(|event| matches!(event, Event::NetworkUdpOpen(..)))
                    .count(),
                1,
                "operation and close faults must not trigger a retry"
            );
            assert_eq!(runtime.release_all(), Ok(()));
            assert_eq!(runtime.pending_dns_udp, None);
            assert_eq!(runtime.open_handle_count(), 0);
        }
    }

    fn close_event(kind: CloseKind, token: u32) -> Event {
        match kind {
            CloseKind::Gpio => Event::GpioClose(token),
            CloseKind::Tcp => Event::NetworkTcpClose(token),
            CloseKind::Udp => Event::NetworkUdpClose(token),
            CloseKind::Pwm => Event::PwmRelease(token as u16),
            CloseKind::Dac => Event::DacRelease(token as u16),
            CloseKind::Matrix => Event::LedMatrixRelease,
        }
    }

    #[test]
    fn handle_capacity_is_limited_to_representable_count_and_indices() {
        fn assert_capacity<const MAX_HANDLES: usize>(expected: usize) {
            let mut runtime: Runtime<FakeHal, 1, MAX_HANDLES> = Runtime::new(FakeHal::new());
            for index in 0..expected {
                let slot = runtime.free_handle_slot(0).unwrap();
                assert_eq!(slot as usize, index);
                runtime.alloc_handle(slot, HandleKind::I2c, index as u32, 0);
            }
            assert_eq!(runtime.open_handle_count() as usize, expected);
            assert_eq!(
                runtime.free_handle_slot(0),
                Err(RuntimeError {
                    ip: 0,
                    kind: RuntimeErrorKind::ResourceBusy,
                })
            );
        }

        assert_capacity::<0>(0);
        assert_capacity::<1>(1);
        assert_capacity::<255>(255);
        assert_capacity::<256>(255);
        assert_capacity::<257>(255);
    }

    #[test]
    fn full_handle_table_rejects_open_before_acquiring_another_hal_token() {
        let code = [
            0x12,
            0x0d,
            0x12,
            0x01,
            0x40,
            CAP_GPIO_OPEN as u8,
            0x12,
            0x0e,
            0x12,
            0x01,
            0x40,
            CAP_GPIO_OPEN as u8,
        ];
        let mut runtime: Runtime<FakeHal, 4, 1> = Runtime::new(FakeHal::new());
        assert_eq!(
            runtime.run_code(&code, 8),
            Err(RuntimeError {
                ip: 10,
                kind: RuntimeErrorKind::ResourceBusy,
            })
        );
        // The fault releases the first pin (BVM22).
        assert_eq!(
            runtime.hal().events,
            vec![Event::Open(13, GpioMode::Output), Event::GpioClose(13)]
        );
        assert_eq!(runtime.open_handle_count(), 0);
    }

    #[test]
    fn run_code_slice_resumes_from_cursor() {
        let mut runtime: Runtime<FakeHal, 8, 4> = Runtime::new(FakeHal::new());
        let mut cursor = RunCursor::new();

        // BLINK_CODE is 3 instructions of setup and an 11-instruction lap:
        //
        //   offset  0  PUSH 13; PUSH 1; CALL gpio.open        (3)
        //   offset  6  DUP; TRUE;  CALL gpio.write
        //          10  PUSH 250; CALL time.sleep_ms           <- returns at 15
        //          15  DUP; FALSE; CALL gpio.write
        //          19  PUSH 250; CALL time.sleep_ms           <- returns at 24
        //          24  JUMP to 6                              <- lap end
        //
        // A slice stops at the first check point at which it has executed
        // at least its budget: a sleep's return or the lap's end. Counted
        // from the start of the run the check points are at 8, 13, 14, then
        // 19, 24, 25, then 30, 35, 36, and so on.
        let high = [Event::Write(13, Level::High), Event::Sleep(250)];
        let low = [Event::Write(13, Level::Low), Event::Sleep(250)];

        // Budget 3 is spent by the setup; the slice runs on to the first
        // sleep and stops when it returns.
        let first = runtime
            .run_code_slice(BLINK_CODE, &mut cursor, 3, RunEnd::BACKGROUND)
            .unwrap();
        assert_eq!(first.status, RunStatus::BudgetExceeded);
        assert_eq!(first.instructions_executed, 8);
        assert_eq!(cursor.ip, 15);
        assert_eq!(runtime.hal().events[0], Event::Open(13, GpioMode::Output));
        assert_eq!(&runtime.hal().events[1..], &high);

        // Budget 10 from 8: 13 and 14 fall short, 19 (11 more) reaches it.
        let second = runtime
            .run_code_slice(BLINK_CODE, &mut cursor, 10, RunEnd::BACKGROUND)
            .unwrap();
        assert_eq!(second.status, RunStatus::BudgetExceeded);
        assert_eq!(second.instructions_executed, 19);
        assert_eq!(cursor.ip, 15);
        assert_eq!(&runtime.hal().events[3..5], &low);
        assert_eq!(&runtime.hal().events[5..], &high);

        // Budget 12 from 19: 24, 25 and 30 fall short, 35 (16 more)
        // reaches it, at the return of the third lap's second sleep.
        let third = runtime
            .run_code_slice(BLINK_CODE, &mut cursor, 12, RunEnd::BACKGROUND)
            .unwrap();
        assert_eq!(third.status, RunStatus::BudgetExceeded);
        assert_eq!(third.instructions_executed, 35);
        assert_eq!(cursor.ip, 24);
        assert_eq!(&runtime.hal().events[7..9], &low);
        assert_eq!(&runtime.hal().events[9..11], &high);
        assert_eq!(&runtime.hal().events[11..], &low);

        // Budget 1 from there is the jump alone: the lap's end.
        let fourth = runtime
            .run_code_slice(BLINK_CODE, &mut cursor, 1, RunEnd::BACKGROUND)
            .unwrap();
        assert_eq!(fourth.status, RunStatus::BudgetExceeded);
        assert_eq!(fourth.instructions_executed, 36);
        assert_eq!(cursor.ip, 6);
        assert_eq!(runtime.hal().events.len(), 13);
    }

    /// The reason a waiting call is a check point. A program with no
    /// backward jump is one block of pure dispatch as far as the jump check
    /// can tell, but its sleeps are wall time: without this check point a
    /// background slice of it is the whole program, and the device that
    /// polls it answers nothing until the last sleep returns.
    #[test]
    fn a_straight_line_of_sleeps_yields_after_each_sleep_once_the_budget_is_reached() {
        // PUSH_U16 65535, then DUP; CALL time.sleep_ms forty times, then
        // DROP: 65.5 seconds every three bytes and no jump anywhere.
        const SLEEPS: usize = 40;
        let mut code = vec![0x13, 0xff, 0xff];
        for _ in 0..SLEEPS {
            code.extend([0x20, 0x40, CAP_TIME_SLEEP_MS as u8]);
        }
        code.push(0x21);

        // The smallest budget: one sleep per slice.
        let mut runtime: Runtime<FakeHal, 8, 4> = Runtime::new(FakeHal::new());
        let mut cursor = RunCursor::new();
        for slice in 1..=SLEEPS {
            let report = runtime
                .run_code_slice(&code, &mut cursor, 1, RunEnd::BACKGROUND)
                .unwrap();
            assert_eq!(report.status, RunStatus::BudgetExceeded, "slice {slice}");
            // The push, then two instructions per sleep.
            assert_eq!(report.instructions_executed as usize, 1 + 2 * slice);
            assert_eq!(cursor.ip, 3 + 3 * slice, "slice {slice}");
            assert_eq!(
                runtime.hal().events,
                vec![Event::Sleep(u16::MAX); slice],
                "slice {slice}"
            );
        }
        // After the last sleep only the DROP is left; nothing waits.
        let last = runtime
            .run_code_slice(&code, &mut cursor, 1, RunEnd::BACKGROUND)
            .unwrap();
        assert_eq!(last.status, RunStatus::Halted);
        assert_eq!(last.instructions_executed as usize, 1 + 2 * SLEEPS + 1);
        assert_eq!(runtime.hal().events.len(), SLEEPS);

        // A larger budget: no stop before it is reached, then the first
        // sleep to return ends the slice. Budget 6 is reached during the
        // third sleep's pair (1 + 2 + 2 = 5 after two sleeps, 7 after
        // three).
        let mut runtime: Runtime<FakeHal, 8, 4> = Runtime::new(FakeHal::new());
        let report = runtime.run_code(&code, 6).unwrap();
        assert_eq!(report.status, RunStatus::BudgetExceeded);
        assert_eq!(report.instructions_executed, 7);
        assert_eq!(runtime.hal().events.len(), 3);

        // A sleep that is the program's last instruction ends the program,
        // not the slice: there is nothing left to come back for.
        let mut runtime: Runtime<FakeHal, 8, 4> = Runtime::new(FakeHal::new());
        let report = runtime
            .run_code(&[0x12, 0x05, 0x40, CAP_TIME_SLEEP_MS as u8], 1)
            .unwrap();
        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.instructions_executed, 2);

        // A sleep that fails is its error, as before, not a pause.
        let mut runtime: Runtime<FakeHal, 8, 4> = Runtime::new(FakeHal::new());
        runtime.hal_mut().sleep_failures_remaining = 1;
        let error = runtime.run_code(&code, 1).unwrap_err();
        assert_eq!(error.ip, 4);
    }

    /// Which capabilities are check points, checked against BVM03's table
    /// written out by number: the four pin operations and `time.now_ms`
    /// return at once; every other id, including ones no board defines yet,
    /// may wait.
    #[test]
    fn only_the_pin_operations_and_the_clock_return_at_once() {
        for id in 0..=u16::MAX {
            let at_once = matches!(id, 0x01 | 0x02 | 0x03 | 0x04 | 0x11);
            assert_eq!(returns_at_once(id), at_once, "capability {id:#x}");
        }
    }

    /// A loop of calls that return at once keeps its one check per lap: the
    /// call check point does not cut a tight pin loop into pieces.
    #[test]
    fn a_pin_loop_is_only_stopped_where_it_closes() {
        // open(13, output); loop { DUP; TRUE; write; now_ms; DROP }
        let code = [
            0x12, 0x0d, 0x12, 0x01, 0x40, 0x01, // setup, 3 instructions
            0x20, 0x11, 0x40, 0x02, 0x40, 0x11, 0x21, // lap body, 5
            0x30, 0xf7, // back to offset 6
        ];
        let mut runtime: Runtime<FakeHal, 8, 4> = Runtime::new(FakeHal::new());
        let mut cursor = RunCursor::new();
        let first = runtime
            .run_code_slice(&code, &mut cursor, 1, RunEnd::BACKGROUND)
            .unwrap();
        assert_eq!(first.status, RunStatus::BudgetExceeded);
        assert_eq!(first.instructions_executed, 3 + 6);
        assert_eq!(cursor.ip, 6);
        let second = runtime
            .run_code_slice(&code, &mut cursor, 1, RunEnd::BACKGROUND)
            .unwrap();
        assert_eq!(second.instructions_executed, 3 + 6 + 6);
        assert_eq!(cursor.ip, 6);
    }

    #[test]
    fn run_module_slice_executes_wide_backward_branch_consistently() {
        let mut code = vec![0x01; 40_000];
        code[39_998..40_000].copy_from_slice(&[0x30, 0xfe]);
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &code,
            const_pool: &[],
        };
        let mut runtime: Runtime<FakeHal, 8, 4> = Runtime::new(FakeHal::new());
        let mut cursor = RunCursor {
            ip: 39_998,
            ..RunCursor::new()
        };

        let report = runtime
            .run_module_slice(&module, &mut cursor, 1, RunEnd::BACKGROUND)
            .unwrap();
        assert_eq!(report.status, RunStatus::BudgetExceeded);
        assert_eq!(cursor.ip, 39_998);
        assert_eq!(report.instructions_executed, 1);
    }

    #[test]
    fn run_module_slice_rejects_wide_out_of_bounds_branch_before_execution() {
        let mut code = vec![0x01; 65_520];
        code[65_518..65_520].copy_from_slice(&[0x30, 0x7f]);
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &code,
            const_pool: &[],
        };
        let mut runtime: Runtime<FakeHal, 8, 4> = Runtime::new(FakeHal::new());
        let mut cursor = RunCursor {
            ip: 65_518,
            ..RunCursor::new()
        };

        assert_eq!(
            runtime.run_module_slice(&module, &mut cursor, 1, RunEnd::BACKGROUND),
            Err(RuntimeError {
                ip: 0,
                kind: RuntimeErrorKind::ValidationFailed,
            })
        );
        // A resumed run that fails validation is over: its cursor is reset
        // and what it held released (here, nothing), so it cannot be
        // resumed into the bad branch.
        assert_eq!(cursor, RunCursor::new());
        assert_eq!(runtime.hal().events, vec![]);

        let mut legal_16_bit_module_code = vec![0x01; 32_755];
        legal_16_bit_module_code[32_753..32_755].copy_from_slice(&[0x30, 0x7f]);
        let legal_16_bit_module = Module {
            flags: 0,
            max_stack: 1,
            code: &legal_16_bit_module_code,
            const_pool: &[],
        };
        let mut narrow_cursor = RunCursor {
            ip: 32_753,
            ..RunCursor::new()
        };
        assert_eq!(
            runtime.run_module_slice(
                &legal_16_bit_module,
                &mut narrow_cursor,
                1,
                RunEnd::BACKGROUND
            ),
            Err(RuntimeError {
                ip: 0,
                kind: RuntimeErrorKind::ValidationFailed,
            })
        );
        assert_eq!(narrow_cursor, RunCursor::new());
        assert_eq!(runtime.hal().events, vec![]);
    }

    #[test]
    fn run_code_slice_rejects_branch_target_underflow() {
        let mut runtime: Runtime<FakeHal, 8, 4> = Runtime::new(FakeHal::new());
        let mut cursor = RunCursor::new();

        assert_eq!(
            runtime.run_code_slice(&[0x30, 0x80], &mut cursor, 1, RunEnd::BACKGROUND),
            Err(RuntimeError {
                ip: 0,
                kind: RuntimeErrorKind::InvalidBytecode,
            })
        );
        // A fault discards the cursor (BVM22).
        assert_eq!(cursor, RunCursor::new());
    }

    #[test]
    fn run_code_slice_rejects_positive_targets_beyond_slice() {
        let mut runtime: Runtime<FakeHal, 8, 4> = Runtime::new(FakeHal::new());
        let mut cursor = RunCursor::new();

        assert_eq!(
            runtime.run_code_slice(&[0x30, 0x7f], &mut cursor, 1, RunEnd::BACKGROUND),
            Err(RuntimeError {
                ip: 0,
                kind: RuntimeErrorKind::InvalidBytecode,
            })
        );
        // A fault discards the cursor (BVM22).
        assert_eq!(cursor, RunCursor::new());

        let mut legal_16_bit_code = vec![0x01; 32_755];
        legal_16_bit_code[32_753..32_755].copy_from_slice(&[0x30, 0x7f]);
        let mut narrow_cursor = RunCursor {
            ip: 32_753,
            ..RunCursor::new()
        };
        assert_eq!(
            runtime.run_code_slice(
                &legal_16_bit_code,
                &mut narrow_cursor,
                1,
                RunEnd::BACKGROUND
            ),
            Err(RuntimeError {
                ip: 32_753,
                kind: RuntimeErrorKind::InvalidBytecode,
            })
        );
        assert_eq!(narrow_cursor, RunCursor::new());
    }

    #[test]
    fn raw_conditional_jump_checks_out_of_slice_target_only_when_taken() {
        let mut runtime: Runtime<FakeHal, 8, 4> = Runtime::new(FakeHal::new());
        let mut taken_cursor = RunCursor::new();
        assert_eq!(
            runtime.run_code_slice(
                &[0x10, 0x31, 0x7f],
                &mut taken_cursor,
                2,
                RunEnd::BACKGROUND
            ),
            Err(RuntimeError {
                ip: 1,
                kind: RuntimeErrorKind::InvalidBytecode,
            })
        );
        // A fault discards the cursor (BVM22): it cannot be resumed.
        assert_eq!(taken_cursor, RunCursor::new());

        let mut untaken_cursor = RunCursor::new();
        let report = runtime
            .run_code_slice(
                &[0x11, 0x31, 0x7f],
                &mut untaken_cursor,
                2,
                RunEnd::BACKGROUND,
            )
            .unwrap();
        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(untaken_cursor.ip, 3);
    }

    #[test]
    fn run_code_slice_accepts_branch_to_exact_end_of_code() {
        let mut runtime: Runtime<FakeHal, 8, 4> = Runtime::new(FakeHal::new());
        let mut cursor = RunCursor::new();

        let report = runtime
            .run_code_slice(&[0x30, 0x00], &mut cursor, 1, RunEnd::BACKGROUND)
            .unwrap();
        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(cursor.ip, 2);
    }

    #[test]
    fn run_module_slice_accepts_branch_to_exact_end_of_code() {
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &[0x30, 0x00],
            const_pool: &[],
        };
        let mut runtime: Runtime<FakeHal, 8, 4> = Runtime::new(FakeHal::new());
        let mut cursor = RunCursor::new();

        let report = runtime
            .run_module_slice(&module, &mut cursor, 1, RunEnd::BACKGROUND)
            .unwrap();
        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(cursor.ip, 2);
        assert_eq!(report.instructions_executed, 1);
    }

    #[test]
    fn runtime_branch_arithmetic_matches_independent_u16_i8_oracle() {
        for next_ip in 0_u32..=u16::MAX as u32 {
            for offset in i8::MIN..=i8::MAX {
                let mathematical = next_ip as i32 + i32::from(offset);
                let expected = if mathematical >= 0 {
                    usize::try_from(mathematical).ok()
                } else {
                    None
                };
                assert_eq!(
                    checked_branch_target(next_ip as usize, offset),
                    expected,
                    "next_ip={next_ip}, offset={offset}"
                );
            }
        }

        let old_narrowing =
            |next_ip: u16, offset: i8| (next_ip as i16).wrapping_add(i16::from(offset));
        assert_eq!(old_narrowing(40_000, -2), -25_538);
        assert_eq!(old_narrowing(65_520, 127), 111);
        assert_eq!(old_narrowing(32_755, 127), -32_654);
    }

    #[test]
    fn run_code_slice_budget_is_independent_of_saturating_cursor_total() {
        let cursor_totals = [0, 1, u32::MAX - 1, u32::MAX];

        // Exhaust the small budget/length domain at ordinary and saturated
        // cursor totals. NOP streams keep instruction accounting independent
        // from stack or HAL behavior.
        for budget in 0..=5 {
            for code_len in 0..=6 {
                for instructions_executed in cursor_totals {
                    let code = vec![0x01; code_len];
                    let mut runtime: Runtime<FakeHal, 8, 4> = Runtime::new(FakeHal::new());
                    let mut cursor = RunCursor {
                        ip: 0,
                        instructions_executed,
                        return_value: Value::Unit,
                        ..RunCursor::new()
                    };

                    let report = runtime
                        .run_code_slice(&code, &mut cursor, budget, RunEnd::BACKGROUND)
                        .unwrap();
                    // A NOP stream has no backward jump, so the only check
                    // point is slice entry: a zero budget runs nothing and
                    // any other budget runs the whole stream.
                    let consumed = if budget == 0 { 0 } else { code_len as u32 };

                    assert_eq!(
                        cursor.ip, consumed as usize,
                        "budget={budget}, len={code_len}"
                    );
                    assert_eq!(
                        cursor.instructions_executed,
                        instructions_executed.saturating_add(consumed),
                        "budget={budget}, len={code_len}, start={instructions_executed}"
                    );
                    assert_eq!(
                        report.instructions_executed, cursor.instructions_executed,
                        "budget={budget}, len={code_len}, start={instructions_executed}"
                    );
                    assert_eq!(
                        report.status,
                        if budget == 0 && code_len > 0 {
                            RunStatus::BudgetExceeded
                        } else {
                            RunStatus::Halted
                        },
                        "budget={budget}, len={code_len}, start={instructions_executed}"
                    );
                }
            }
        }
    }

    #[test]
    fn run_code_slice_at_max_total_stops_at_the_first_check_point_past_its_budget() {
        let mut runtime: Runtime<FakeHal, 8, 4> = Runtime::new(FakeHal::new());
        let mut cursor = RunCursor {
            ip: 0,
            instructions_executed: u32::MAX,
            return_value: Value::Unit,
            ..RunCursor::new()
        };

        // NOP; JUMP -3 (to 0). Budget 1 is reached by the NOP; the slice
        // stops at the jump, the first check point after that.
        let report = runtime
            .run_code_slice(&[0x01, 0x30, 0xFD], &mut cursor, 1, RunEnd::BACKGROUND)
            .unwrap();

        assert_eq!(report.status, RunStatus::BudgetExceeded);
        assert_eq!(cursor.ip, 0);
        assert_eq!(cursor.instructions_executed, u32::MAX);

        // Straight-line code that makes no waiting call is not interrupted,
        // saturated total or not.
        let mut cursor = RunCursor {
            ip: 0,
            instructions_executed: u32::MAX,
            return_value: Value::Unit,
            ..RunCursor::new()
        };
        let report = runtime
            .run_code_slice(&[0x01, 0x01], &mut cursor, 1, RunEnd::BACKGROUND)
            .unwrap();
        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(cursor.ip, 2);
        assert_eq!(cursor.instructions_executed, u32::MAX);
    }

    #[test]
    fn run_code_slice_budget_bounds_loop_and_stack_operations_at_max_total() {
        let mut runtime: Runtime<FakeHal, 8, 4> = Runtime::new(FakeHal::new());
        let mut cursor = RunCursor {
            ip: 0,
            instructions_executed: u32::MAX,
            return_value: Value::Unit,
            ..RunCursor::new()
        };

        // A relative jump back to byte zero loops forever unless the current
        // slice budget is accounted independently from the cumulative total.
        let report = runtime
            .run_code_slice(&[0x30, 0xfe], &mut cursor, 3, RunEnd::BACKGROUND)
            .unwrap();
        assert_eq!(report.status, RunStatus::BudgetExceeded);
        assert_eq!(cursor.ip, 0);
        assert_eq!(cursor.instructions_executed, u32::MAX);

        // Stack and terminal instructions still consume one slot from the
        // independent slice budget even when the diagnostic total is full.
        let mut cursor = RunCursor {
            ip: 0,
            instructions_executed: u32::MAX,
            return_value: Value::Unit,
            ..RunCursor::new()
        };
        let report = runtime
            .run_code_slice(&[0x10, 0x11, 0x00], &mut cursor, 3, RunEnd::BACKGROUND)
            .unwrap();
        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(cursor.ip, 3);
        assert_eq!(cursor.instructions_executed, u32::MAX);
    }

    #[test]
    fn run_code_slice_budget_preserves_pause_resume_hal_trace_at_max_total() {
        let mut runtime: Runtime<FakeHal, 8, 4> = Runtime::new(FakeHal::new());
        let mut cursor = RunCursor {
            ip: 0,
            instructions_executed: u32::MAX - 2,
            return_value: Value::Unit,
            ..RunCursor::new()
        };

        let first = runtime
            .run_code_slice(BLINK_CODE, &mut cursor, 3, RunEnd::BACKGROUND)
            .unwrap();
        assert_eq!(first.status, RunStatus::BudgetExceeded);
        assert_eq!(cursor.instructions_executed, u32::MAX);
        // Setup and the lap's first half: open, a write, and the sleep
        // whose return ends the slice.
        assert_eq!(runtime.hal().events.len(), 3);
        assert_eq!(runtime.hal().events[0], Event::Open(13, GpioMode::Output));

        let second = runtime
            .run_code_slice(BLINK_CODE, &mut cursor, 10, RunEnd::BACKGROUND)
            .unwrap();
        assert_eq!(second.status, RunStatus::BudgetExceeded);
        assert_eq!(second.instructions_executed, u32::MAX);

        let mut reference_runtime: Runtime<FakeHal, 8, 4> = Runtime::new(FakeHal::new());
        let mut reference_cursor = RunCursor::new();
        let reference_first = reference_runtime
            .run_code_slice(BLINK_CODE, &mut reference_cursor, 3, RunEnd::BACKGROUND)
            .unwrap();
        let reference_second = reference_runtime
            .run_code_slice(BLINK_CODE, &mut reference_cursor, 10, RunEnd::BACKGROUND)
            .unwrap();
        assert_eq!(first.status, reference_first.status);
        assert_eq!(second.status, reference_second.status);
        assert_eq!(cursor.ip, reference_cursor.ip);
        assert_eq!(runtime.hal().events, reference_runtime.hal().events);
    }

    #[test]
    fn return_top_reports_value() {
        let mut runtime: Runtime<FakeHal, 4, 2> = Runtime::new(FakeHal::new());
        let report = runtime.run_code(&[0x13, 0x34, 0x12, 0x50], 10).unwrap();
        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.return_value, Value::U16(0x1234));
    }

    #[test]
    fn push_bytes_returns_const_pool_slice() {
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &[0x16, 0x01, 0x00, 0x03, 0x50],
            const_pool: &[0x00, 0xCA, 0xFE, 0x42],
        };
        let mut runtime: Runtime<FakeHal, 4, 2> = Runtime::new(FakeHal::new());

        let report = runtime.run_module(&module, 10).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        let expected = ByteBuffer::from_slice(&[0xCA, 0xFE, 0x42]).unwrap();
        assert_eq!(report.return_value, Value::Bytes(expected));
        match report.return_value {
            Value::Bytes(bytes) => assert_eq!(bytes.as_slice(), &[0xCA, 0xFE, 0x42]),
            other => panic!("unexpected return value: {other:?}"),
        }
    }

    #[test]
    fn led_matrix_frame_dispatches_three_words() {
        let mut runtime: Runtime<FakeHal, 4, 1> = Runtime::new(FakeHal::new());
        let code = [
            0x14,
            0x44,
            0xA4,
            0x84,
            0x31,
            0x14,
            0x81,
            0x20,
            0x04,
            0x44,
            0x14,
            0x40,
            0x00,
            0x0A,
            0x10,
            0x40,
            CAP_LED_MATRIX_FRAME as u8,
        ];

        let report = runtime.run_code(&code, 10).unwrap();

        // The halt (without keep) blanks the matrix it drove (BVM22).
        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(
            runtime.hal().events,
            vec![
                Event::LedMatrixFrame([0x3184_A444, 0x4404_2081, 0x100A_0040,]),
                Event::LedMatrixRelease,
            ]
        );
    }

    #[test]
    fn pwm_write_dispatches_pin_and_normalized_duty() {
        let mut runtime: Runtime<FakeHal, 4, 1> = Runtime::new(FakeHal::new());
        let code = [0x12, 3, 0x13, 0x00, 0x80, 0x40, CAP_PWM_WRITE as u8, 0x00];

        let report = runtime.run_code(&code, 10).unwrap();

        // The halt (without keep) releases the pin it drove (BVM22).
        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(
            runtime.hal().events,
            vec![Event::PwmWrite(3, 0x8000), Event::PwmRelease(3)]
        );
    }

    #[test]
    fn adc_read_dispatches_pin_and_returns_sample() {
        let mut runtime: Runtime<FakeHal, 4, 1> = Runtime::new(FakeHal::new());
        let code = [0x12, 14, 0x40, CAP_ADC_READ as u8, 0x50];

        let report = runtime.run_code(&code, 10).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.return_value, Value::U16(0x03ff));
        assert_eq!(runtime.hal().events, vec![Event::AdcRead(14)]);
    }

    #[test]
    fn dac_write_u12_dispatches_pin_and_sample() {
        let mut runtime: Runtime<FakeHal, 4, 1> = Runtime::new(FakeHal::new());
        let code = [
            0x12,
            14,
            0x13,
            0x00,
            0x08,
            0x40,
            CAP_DAC_WRITE_U12 as u8,
            0x00,
        ];

        let report = runtime.run_code(&code, 10).unwrap();

        // The halt (without keep) releases the pin it drove (BVM22).
        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(
            runtime.hal().events,
            vec![Event::DacWriteU12(14, 0x0800), Event::DacRelease(14)]
        );
    }

    #[test]
    fn i2c_open_dispatches_bus_and_returns_handle() {
        let mut runtime: Runtime<FakeHal, 4, 2> = Runtime::new(FakeHal::new());
        let code = [0x12, 0, 0x40, CAP_I2C_OPEN as u8, 0x50];

        let report = run_keeping(&mut runtime, &code, 10).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(
            report.return_value,
            Value::Handle(Handle {
                index: 0,
                generation: 1
            })
        );
        assert_eq!(report.open_handles, 1);
        assert_eq!(runtime.hal().events, vec![Event::I2cOpen(0)]);
    }

    /// The count a sleep in the middle of a slice records is the wrapping
    /// counter plus the block in progress: across the wrap too.
    #[test]
    fn the_exact_count_wraps_in_the_middle_of_a_slice() {
        // Forty NOPs; sleep(5); then a loop. The slice ends at the sleep.
        let mut code = [0x01; 49];
        code[40..46].copy_from_slice(&[0x13, 5, 0, 0x40, CAP_TIME_SLEEP_MS as u8, 0x01]);
        code[46..49].copy_from_slice(&[0x01, 0x30, 0xfc]);
        let limits = SliceLimits {
            instructions: 1_000,
            wall_ms: u32::MAX,
            poll_interval_ms: 10,
            stuck_clock_instructions: 30,
        };
        for k in 0..=64u32 {
            let mut runtime: Runtime<FakeHal, 8, 4> = Runtime::new(FakeHal::new());
            runtime.counter = u32::MAX - k;
            let mut cursor = RunCursor::new();
            for _ in 0..2 {
                runtime
                    .run_code_timed_slice(&code, &mut cursor, &limits, false)
                    .unwrap_or_else(|error| panic!("{k}: {error:?}"));
            }
        }
    }

    /// BVM27 L24: the stuck-clock test takes differences of a counter that
    /// wraps. Started anywhere near the wrap, on a clock that never moves,
    /// the run faults at the same count as from zero; and a run within the
    /// limit does not.
    #[test]
    fn the_wrapping_instruction_counter_may_start_anywhere() {
        let looping = [0x01, 0x01, 0x01, 0x30, 0xfb];
        let limits = SliceLimits {
            instructions: 13,
            wall_ms: u32::MAX,
            poll_interval_ms: 10,
            stuck_clock_instructions: 100,
        };
        for k in 0..=200u32 {
            let mut runtime: Runtime<FakeHal, 8, 4> = Runtime::new(FakeHal::new());
            runtime.counter = u32::MAX - k;
            let mut cursor = RunCursor::new();
            let mut last = 0;
            let error = loop {
                match runtime.run_code_timed_slice(&looping, &mut cursor, &limits, false) {
                    Ok(report) => last = report.instructions_executed,
                    Err(error) => break error,
                }
                assert!(last < 10_000, "{k}: no fault");
            };
            assert_eq!(error.kind, RuntimeErrorKind::ClockStuck, "{k}");
            assert_eq!(last, 104, "{k}");
        }
    }

    /// `fault_stop_and_abandon` runs the hook first, then forgets
    /// everything, reporting only the sockets it could not close.
    #[test]
    fn fault_stop_and_abandon_reports_sockets_and_forgets_pins() {
        let mut runtime: Runtime<FakeHal, 4, 4> = Runtime::new(FakeHal::new());
        let gpio = runtime.alloc_handle(0, HandleKind::Gpio, 2, 0);
        runtime.alloc_handle(1, HandleKind::NetworkTcp, 20, 0);
        runtime.alloc_handle(2, HandleKind::NetworkTcp, 21, 0);
        runtime.alloc_handle(3, HandleKind::NetworkUdp, 30, 0);
        runtime.pending_dns_udp = Some(31);
        runtime.pwm_driven.insert(9);
        runtime.dac_driven.insert(15);
        runtime.matrix_driven = true;
        let failures = [
            (CloseKind::Gpio, 2, HalError::BoardFault),
            (CloseKind::Tcp, 20, HalError::BoardFault),
            (CloseKind::Tcp, 21, HalError::BoardFault),
            (CloseKind::Udp, 30, HalError::BoardFault),
            (CloseKind::Udp, 31, HalError::BoardFault),
            // Every pin-driving record fails too, so the abandon, not the
            // release, is what clears them.
            (CloseKind::Pwm, 9, HalError::BoardFault),
            (CloseKind::Dac, 15, HalError::BoardFault),
            (CloseKind::Matrix, 0, HalError::BoardFault),
        ];
        runtime.hal_mut().close_failures.extend(failures);
        assert!(runtime.release_all().is_err());
        assert!(runtime.cleanup_pending());
        assert!(runtime.pwm_driven.contains(9) && runtime.dac_driven.contains(15));
        assert!(runtime.matrix_driven && runtime.cleanup_generation_bumped);
        runtime.hal_mut().events.clear();

        let abandoned = runtime.fault_stop_and_abandon();
        assert_eq!(
            abandoned,
            Abandoned {
                tcp_sockets: 2,
                udp_sockets: 1,
                dns_socket: true,
                pins_still_driven: false,
            }
        );
        assert!(!abandoned.is_empty());
        assert_eq!(runtime.hal().events, vec![Event::FaultStop]);
        assert!(!runtime.cleanup_pending());
        assert!(!runtime.holds_resources());
        assert!(runtime.pwm_driven.is_empty() && runtime.dac_driven.is_empty());
        assert!(!runtime.matrix_driven);
        assert!(!runtime.cleanup_generation_bumped);
        assert_eq!(
            runtime.handle_token(gpio, HandleKind::Gpio, 0),
            Err(RuntimeError {
                ip: 0,
                kind: RuntimeErrorKind::HandleNotFound,
            })
        );
        assert!(runtime.run_code(&[0x00], 1).is_ok());

        // With nothing held, nothing is abandoned.
        assert!(runtime.fault_stop_and_abandon().is_empty());
    }

    /// After an abandon, a later failed release must bump the generation of
    /// what is then open, as the first failed release did: the flag that
    /// stops a second bump within one pending episode is cleared with it.
    /// Otherwise a copy of a handle opened after the reset would still name
    /// its slot while the release is pending.
    #[test]
    fn a_failed_release_after_an_abandon_bumps_generations_again() {
        let mut runtime: Runtime<FakeHal, 4, 4> = Runtime::new(FakeHal::new());
        runtime.alloc_handle(0, HandleKind::Gpio, 2, 2);
        runtime
            .hal_mut()
            .close_failures
            .push((CloseKind::Gpio, 2, HalError::BoardFault));
        assert!(runtime.release_all().is_err());
        runtime.fault_stop_and_abandon();

        let handle = runtime.alloc_handle(0, HandleKind::Gpio, 3, 3);
        assert_eq!(runtime.handle_token(handle, HandleKind::Gpio, 0), Ok(3));
        runtime
            .hal_mut()
            .close_failures
            .push((CloseKind::Gpio, 3, HalError::BoardFault));
        assert!(runtime.release_all().is_err());
        assert_eq!(
            runtime.handle_token(handle, HandleKind::Gpio, 0),
            Err(RuntimeError {
                ip: 0,
                kind: RuntimeErrorKind::HandleNotFound,
            })
        );
    }

    /// A fault-stop hook that reports a release it could not make: the
    /// runtime still forgets everything (the board must not lock), and the
    /// report says a pin may still be driven, so it is never empty.
    #[test]
    fn a_failing_fault_stop_is_reported_and_still_resets() {
        let mut runtime: Runtime<FakeHal, 4, 4> = Runtime::new(FakeHal::new());
        runtime.alloc_handle(0, HandleKind::Gpio, 2, 2);
        runtime.pwm_driven.insert(9);
        runtime
            .hal_mut()
            .close_failures
            .push((CloseKind::Gpio, 2, HalError::BoardFault));
        assert!(runtime.release_all().is_err());
        runtime.hal_mut().fault_stop_fails = true;
        let abandoned = runtime.fault_stop_and_abandon();
        assert_eq!(
            abandoned,
            Abandoned {
                pins_still_driven: true,
                ..Abandoned::default()
            }
        );
        assert!(!abandoned.is_empty());
        assert!(!runtime.cleanup_pending());
        assert!(!runtime.holds_resources());
        assert!(runtime.run_code(&[0x00], 1).is_ok());
    }

    /// A halt without keep closes every bus handle the run left open,
    /// through its own kind's close, in handle-slot order (BVM22: no bus
    /// handle is freed without the hardware hearing of it).
    #[test]
    fn a_halt_without_keep_closes_every_bus_through_its_own_close() {
        let mut runtime: Runtime<FakeHal, 8, 4> = Runtime::new(FakeHal::new());
        let code = [
            0x12,
            0,
            0x40,
            CAP_I2C_OPEN as u8,
            0x12,
            0,
            0x40,
            CAP_SPI_OPEN as u8,
            0x12,
            0,
            0x40,
            CAP_UART_OPEN as u8,
            0x12,
            0,
            0x40,
            CAP_CAN_OPEN as u8,
            0x00,
        ];
        let report = runtime.run_code(&code, 20).unwrap();
        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!((report.open_handles, report.stack_depth), (0, 0));
        let closes: Vec<Event> = runtime
            .hal()
            .events
            .iter()
            .copied()
            .filter(|event| {
                matches!(
                    event,
                    Event::I2cClose(_)
                        | Event::SpiClose(_)
                        | Event::UartClose(_)
                        | Event::CanClose(_)
                )
            })
            .collect();
        assert!(
            matches!(
                closes.as_slice(),
                [
                    Event::I2cClose(_),
                    Event::SpiClose(_),
                    Event::UartClose(_),
                    Event::CanClose(_)
                ]
            ),
            "{closes:?}"
        );
        assert!(!runtime.holds_resources());
    }

    #[test]
    fn spi_open_dispatches_bus_and_returns_handle() {
        let mut runtime: Runtime<FakeHal, 4, 2> = Runtime::new(FakeHal::new());
        let code = [0x12, 0, 0x40, CAP_SPI_OPEN as u8, 0x50];

        let report = run_keeping(&mut runtime, &code, 10).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(
            report.return_value,
            Value::Handle(Handle {
                index: 0,
                generation: 1
            })
        );
        assert_eq!(report.open_handles, 1);
        assert_eq!(runtime.hal().events, vec![Event::SpiOpen(0)]);
    }

    #[test]
    fn uart_open_dispatches_bus_and_returns_handle() {
        let mut runtime: Runtime<FakeHal, 4, 2> = Runtime::new(FakeHal::new());
        let code = [0x12, 0, 0x40, CAP_UART_OPEN as u8, 0x50];

        let report = run_keeping(&mut runtime, &code, 10).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(
            report.return_value,
            Value::Handle(Handle {
                index: 0,
                generation: 1
            })
        );
        assert_eq!(report.open_handles, 1);
        assert_eq!(runtime.hal().events, vec![Event::UartOpen(0)]);
    }

    #[test]
    fn uart_write_dispatches_handle_and_byte() {
        let mut runtime: Runtime<FakeHal, 4, 2> = Runtime::new(FakeHal::new());
        let open = [0x12, 2, 0x40, CAP_UART_OPEN as u8, 0x20, 0x50];
        let write = [0x20, 0x12, 0xa5, 0x40, CAP_UART_WRITE as u8];

        run_keeping(&mut runtime, &open, 10).unwrap();
        let report = run_receiving(&mut runtime, &write, 10).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.open_handles, 1);
        assert_eq!(
            runtime.hal().events,
            vec![Event::UartOpen(2), Event::UartWrite(0x3_2002, 0xa5)]
        );
    }

    #[test]
    fn uart_read_dispatches_handle_and_returns_byte() {
        let mut runtime: Runtime<FakeHal, 4, 2> = Runtime::new(FakeHal::new());
        let open = [0x12, 2, 0x40, CAP_UART_OPEN as u8, 0x20, 0x50];
        let read = [0x20, 0x40, CAP_UART_READ as u8, 0x50];

        run_keeping(&mut runtime, &open, 10).unwrap();
        let report = run_receiving(&mut runtime, &read, 10).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.return_value, Value::U8(0x5a));
        assert_eq!(report.open_handles, 1);
        assert_eq!(
            runtime.hal().events,
            vec![Event::UartOpen(2), Event::UartRead(0x3_2002)]
        );
    }

    #[test]
    fn can_open_dispatches_bus_and_returns_handle() {
        let mut runtime: Runtime<FakeHal, 4, 2> = Runtime::new(FakeHal::new());
        let code = [0x12, 0, 0x40, CAP_CAN_OPEN as u8, 0x50];

        let report = run_keeping(&mut runtime, &code, 10).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(
            report.return_value,
            Value::Handle(Handle {
                index: 0,
                generation: 1
            })
        );
        assert_eq!(report.open_handles, 1);
        assert_eq!(runtime.hal().events, vec![Event::CanOpen(0)]);
    }

    #[test]
    fn can_write_dispatches_handle_and_byte() {
        let mut runtime: Runtime<FakeHal, 4, 2> = Runtime::new(FakeHal::new());
        let open = [0x12, 0, 0x40, CAP_CAN_OPEN as u8, 0x20, 0x50];
        let write = [0x20, 0x12, 0xa5, 0x40, CAP_CAN_WRITE as u8];

        run_keeping(&mut runtime, &open, 10).unwrap();
        let report = run_receiving(&mut runtime, &write, 10).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.open_handles, 1);
        assert_eq!(
            runtime.hal().events,
            vec![Event::CanOpen(0), Event::CanWrite(0x4_2000, 0xa5)]
        );
    }

    #[test]
    fn can_read_dispatches_handle_and_returns_byte() {
        let mut runtime: Runtime<FakeHal, 4, 2> = Runtime::new(FakeHal::new());
        let open = [0x12, 0, 0x40, CAP_CAN_OPEN as u8, 0x20, 0x50];
        let read = [0x20, 0x40, CAP_CAN_READ as u8, 0x50];

        run_keeping(&mut runtime, &open, 10).unwrap();
        let report = run_receiving(&mut runtime, &read, 10).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.return_value, Value::U8(0x5a));
        assert_eq!(report.open_handles, 1);
        assert_eq!(
            runtime.hal().events,
            vec![Event::CanOpen(0), Event::CanRead(0x4_2000)]
        );
    }

    #[test]
    fn rtc_now_dispatches_and_returns_epoch_seconds() {
        let mut runtime: Runtime<FakeHal, 2, 1> = Runtime::new(FakeHal::new());
        let code = [0x40, CAP_RTC_NOW as u8, 0x50];

        let report = runtime.run_code(&code, 10).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.return_value, Value::U32(1_700_000_000));
        assert_eq!(runtime.hal().events, vec![Event::RtcNow]);
    }

    #[test]
    fn rtc_set_dispatches_epoch_seconds() {
        let mut runtime: Runtime<FakeHal, 2, 1> = Runtime::new(FakeHal::new());
        let code = [0x14, 0x00, 0xf1, 0x53, 0x65, 0x40, CAP_RTC_SET as u8];

        let report = runtime.run_code(&code, 10).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.return_value, Value::Unit);
        assert_eq!(runtime.hal().events, vec![Event::RtcSet(1_700_000_000)]);
    }

    #[test]
    fn watchdog_configure_dispatches_timeout_ms() {
        let mut runtime: Runtime<FakeHal, 2, 1> = Runtime::new(FakeHal::new());
        let code = [
            0x14,
            0xd0,
            0x07,
            0x00,
            0x00,
            0x40,
            CAP_WATCHDOG_CONFIGURE as u8,
        ];

        let report = runtime.run_code(&code, 10).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.return_value, Value::Unit);
        assert_eq!(runtime.hal().events, vec![Event::WatchdogConfigure(2_000)]);
    }

    #[test]
    fn watchdog_kick_dispatches() {
        let mut runtime: Runtime<FakeHal, 2, 1> = Runtime::new(FakeHal::new());
        let code = [0x40, CAP_WATCHDOG_KICK as u8];

        let report = runtime.run_code(&code, 10).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.return_value, Value::Unit);
        assert_eq!(runtime.hal().events, vec![Event::WatchdogKick]);
    }

    #[test]
    fn storage_write_dispatches_region_offset_and_bytes() {
        let mut runtime: Runtime<FakeHal, 3, 1> = Runtime::new(FakeHal::new());
        let module = Module {
            flags: 0,
            max_stack: 3,
            code: &[
                0x12,
                0x00,
                0x13,
                0x10,
                0x00,
                0x16,
                0x00,
                0x00,
                0x02,
                0x40,
                CAP_STORAGE_WRITE as u8,
            ],
            const_pool: &[0xaa, 0x55],
        };

        let report = runtime.run_module(&module, 10).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.return_value, Value::Unit);
        assert_eq!(
            runtime.hal().events,
            vec![Event::StorageWrite(
                0,
                0x0010,
                ByteBuffer::from_slice(&[0xaa, 0x55]).unwrap()
            )]
        );
    }

    #[test]
    fn storage_read_dispatches_and_returns_bytes() {
        let mut runtime: Runtime<FakeHal, 3, 1> = Runtime::new(FakeHal::new());
        let code = [
            0x12,
            0x00,
            0x13,
            0x10,
            0x00,
            0x12,
            0x02,
            0x40,
            CAP_STORAGE_READ as u8,
            0x50,
        ];

        let report = runtime.run_code(&code, 10).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(
            report.return_value,
            Value::Bytes(ByteBuffer::from_slice(&[0xde, 0xad]).unwrap())
        );
        assert_eq!(runtime.hal().events, vec![Event::StorageRead(0, 0x0010, 2)]);
    }

    #[test]
    fn storage_size_dispatches_and_returns_region_bytes() {
        let mut runtime: Runtime<FakeHal, 1, 1> = Runtime::new(FakeHal::new());
        let code = [0x12, 0x00, 0x40, CAP_STORAGE_SIZE as u8, 0x50];

        let report = runtime.run_code(&code, 10).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.return_value, Value::U32(8192));
        assert_eq!(runtime.hal().events, vec![Event::StorageSize(0)]);
    }

    #[test]
    fn network_tcp_dispatches_socket_open_byte_io_and_close() {
        let mut runtime: Runtime<FakeHal, 4, 1> = Runtime::new(FakeHal::new());
        let code = [
            0x12,
            0x00,
            0x14,
            0x2a,
            0x01,
            0xa8,
            0xc0,
            0x13,
            0x90,
            0x1f,
            0x40,
            CAP_NETWORK_TCP_OPEN as u8,
            0x20,
            0x12,
            0x41,
            0x40,
            CAP_NETWORK_TCP_WRITE as u8,
            0x20,
            0x40,
            CAP_NETWORK_TCP_READ as u8,
            0x21,
            0x20,
            0x40,
            CAP_NETWORK_TCP_CONNECTED as u8,
            0x21,
            0x20,
            0x40,
            CAP_NETWORK_TCP_AVAILABLE as u8,
            0x21,
            0x40,
            CAP_NETWORK_TCP_CLOSE as u8,
        ];

        let module = Module {
            flags: 0,
            max_stack: 4,
            code: &code,
            const_pool: b"dns",
        };
        let report = runtime.run_module(&module, 32).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.open_handles, 0);
        assert_eq!(
            runtime.hal().events,
            vec![
                Event::NetworkTcpOpen(0, 0xc0a8_012a, 8080),
                Event::NetworkTcpWrite(0x5_2002, 0x41),
                Event::NetworkTcpRead(0x5_2002),
                Event::NetworkTcpConnected(0x5_2002),
                Event::NetworkTcpAvailable(0x5_2002),
                Event::NetworkTcpClose(0x5_2002),
            ]
        );
    }

    #[test]
    fn network_udp_dispatches_socket_open_byte_io_and_close() {
        let mut runtime: Runtime<FakeHal, 4, 1> = Runtime::new(FakeHal::new());
        let code = [
            0x12,
            0x00,
            0x14,
            0x2a,
            0x01,
            0xa8,
            0xc0,
            0x13,
            0x35,
            0x12,
            0x40,
            CAP_NETWORK_UDP_OPEN as u8,
            0x20,
            0x12,
            0x41,
            0x40,
            CAP_NETWORK_UDP_WRITE as u8,
            0x20,
            0x16,
            0x00,
            0x00,
            0x03,
            0x40,
            CAP_NETWORK_UDP_WRITE_BYTES as u8,
            0x20,
            0x40,
            CAP_NETWORK_UDP_AVAILABLE as u8,
            0x21,
            0x20,
            0x40,
            CAP_NETWORK_UDP_READ as u8,
            0x21,
            0x20,
            0x12,
            0x03,
            0x40,
            CAP_NETWORK_UDP_READ_BYTES as u8,
            0x21,
            0x40,
            CAP_NETWORK_UDP_CLOSE as u8,
        ];

        let module = Module {
            flags: 0,
            max_stack: 4,
            code: &code,
            const_pool: b"dns",
        };
        let report = runtime.run_module(&module, 32).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.open_handles, 0);
        assert_eq!(
            runtime.hal().events,
            vec![
                Event::NetworkUdpOpen(0, 0xc0a8_012a, 0x1235),
                Event::NetworkUdpWrite(0x6_2003, 0x41),
                Event::NetworkUdpWriteBytes(0x6_2003, ByteBuffer::from_slice(b"dns").unwrap()),
                Event::NetworkUdpAvailable(0x6_2003),
                Event::NetworkUdpRead(0x6_2003),
                Event::NetworkUdpReadBytes(0x6_2003, 3),
                Event::NetworkUdpClose(0x6_2003),
            ]
        );
    }

    #[test]
    fn network_wifi_dispatches_association_status_and_disconnect() {
        let mut runtime: Runtime<FakeHal, 3, 1> = Runtime::new(FakeHal::new());
        let module = Module {
            flags: 0,
            max_stack: 3,
            code: &[
                0x12,
                0x00,
                0x16,
                0x00,
                0x00,
                0x04,
                0x16,
                0x04,
                0x00,
                0x04,
                0x40,
                CAP_NETWORK_WIFI_ASSOCIATE as u8,
                0x21,
                0x12,
                0x00,
                0x40,
                CAP_NETWORK_WIFI_STATUS as u8,
                0x21,
                0x12,
                0x00,
                0x40,
                CAP_NETWORK_WIFI_DISCONNECT as u8,
            ],
            const_pool: b"ssidpass",
        };

        let report = runtime.run_module(&module, 20).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(
            runtime.hal().events,
            vec![
                Event::NetworkWifiAssociate(
                    0,
                    ByteBuffer::from_slice(b"ssid").unwrap(),
                    ByteBuffer::from_slice(b"pass").unwrap()
                ),
                Event::NetworkWifiStatus(0),
                Event::NetworkWifiDisconnect(0),
            ]
        );
    }

    #[test]
    fn network_dns_resolve_dispatches_hostname_and_returns_ipv4() {
        let mut runtime: Runtime<FakeHal, 2, 1> = Runtime::new(FakeHal::new());
        let module = Module {
            flags: 0,
            max_stack: 2,
            code: &[
                0x12,
                0x00,
                0x16,
                0x00,
                0x00,
                0x07,
                0x40,
                CAP_NETWORK_DNS_RESOLVE as u8,
                0x50,
            ],
            const_pool: b"example",
        };

        let report = runtime.run_module(&module, 10).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.return_value, Value::U32(0xc0a8_012a));
        assert_eq!(
            runtime.hal().events,
            vec![Event::NetworkDnsResolve(
                0,
                ByteBuffer::from_slice(b"example").unwrap()
            )]
        );
    }

    #[test]
    fn network_dns_set_server_dispatches_resolver_ipv4() {
        let mut runtime: Runtime<FakeHal, 2, 1> = Runtime::new(FakeHal::new());
        let module = Module {
            flags: 0,
            max_stack: 2,
            code: &[
                0x12,
                0x00,
                0x14,
                0x08,
                0x08,
                0x08,
                0x08,
                0x40,
                CAP_NETWORK_DNS_SET_SERVER as u8,
                0x00,
            ],
            const_pool: &[],
        };

        let report = runtime.run_module(&module, 10).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.return_value, Value::Unit);
        assert_eq!(
            runtime.hal().events,
            vec![Event::NetworkDnsSetServer(0, 0x0808_0808)]
        );
    }

    #[test]
    fn network_dns_query_encodes_bounded_a_record_message() {
        let mut runtime: Runtime<FakeHal, 2, 1> = Runtime::new(FakeHal::new());
        let module = Module {
            flags: 0,
            max_stack: 2,
            code: &[
                0x13,
                0x34,
                0x12,
                0x16,
                0x00,
                0x00,
                0x07,
                0x40,
                CAP_NETWORK_DNS_QUERY as u8,
                0x50,
            ],
            const_pool: b"example",
        };
        let expected = [
            0x12, 0x34, 0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x07, b'e',
            b'x', b'a', b'm', b'p', b'l', b'e', 0x00, 0x00, 0x01, 0x00, 0x01,
        ];

        let report = runtime.run_module(&module, 10).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(
            report.return_value,
            Value::Bytes(ByteBuffer::from_slice(&expected).unwrap())
        );
        assert!(runtime.hal().events.is_empty());
    }

    #[test]
    fn network_dns_exchange_udp_sends_query_and_returns_response_bytes() {
        let mut runtime: Runtime<FakeHal, 5, 1> = Runtime::new(FakeHal::new());
        let module = Module {
            flags: 0,
            max_stack: 5,
            code: &[
                0x12,
                0x00,
                0x14,
                0x08,
                0x08,
                0x08,
                0x08,
                0x13,
                0x34,
                0x12,
                0x16,
                0x00,
                0x00,
                0x07,
                0x12,
                0x20,
                0x40,
                CAP_NETWORK_DNS_EXCHANGE_UDP as u8,
                0x50,
            ],
            const_pool: b"example",
        };
        let expected_query = [
            0x12, 0x34, 0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x07, b'e',
            b'x', b'a', b'm', b'p', b'l', b'e', 0x00, 0x00, 0x01, 0x00, 0x01,
        ];
        let expected_response = dns_response_ipv4(0x1234, 0xC0A8_012A);

        let report = runtime.run_module(&module, 12).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(
            report.return_value,
            Value::Bytes(ByteBuffer::from_slice(&expected_response).unwrap())
        );
        assert_eq!(
            runtime.hal().events,
            vec![
                Event::NetworkUdpOpen(0, 0x0808_0808, 53),
                Event::NetworkUdpWriteBytes(
                    0x6_2003,
                    ByteBuffer::from_slice(&expected_query).unwrap()
                ),
                Event::NetworkUdpReadBytes(0x6_2003, MAX_BYTE_BUFFER_LEN as u8),
                Event::NetworkUdpClose(0x6_2003),
            ]
        );
    }

    #[test]
    fn network_dns_exchange_udp_retry_backs_off_after_transport_failure() {
        let mut runtime: Runtime<FakeHal, 7, 1> = Runtime::new(FakeHal::new());
        runtime.hal_mut().udp_read_failures_remaining = 1;
        let module = Module {
            flags: 0,
            max_stack: 7,
            code: &[
                0x12,
                0x00,
                0x14,
                0x08,
                0x08,
                0x08,
                0x08,
                0x13,
                0x34,
                0x12,
                0x16,
                0x00,
                0x00,
                0x07,
                0x12,
                0x20,
                0x12,
                0x02,
                0x13,
                0x19,
                0x00,
                0x40,
                CAP_NETWORK_DNS_EXCHANGE_UDP_RETRY as u8,
                0x50,
            ],
            const_pool: b"example",
        };
        let expected_query = [
            0x12, 0x34, 0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x07, b'e',
            b'x', b'a', b'm', b'p', b'l', b'e', 0x00, 0x00, 0x01, 0x00, 0x01,
        ];
        let expected_response = dns_response_ipv4(0x1234, 0xC0A8_012A);

        let report = runtime.run_module(&module, 16).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(
            report.return_value,
            Value::Bytes(ByteBuffer::from_slice(&expected_response).unwrap())
        );
        assert_eq!(
            runtime.hal().events,
            vec![
                Event::NetworkUdpOpen(0, 0x0808_0808, 53),
                Event::NetworkUdpWriteBytes(
                    0x6_2003,
                    ByteBuffer::from_slice(&expected_query).unwrap()
                ),
                Event::NetworkUdpReadBytes(0x6_2003, MAX_BYTE_BUFFER_LEN as u8),
                Event::NetworkUdpClose(0x6_2003),
                Event::Sleep(25),
                Event::NetworkUdpOpen(0, 0x0808_0808, 53),
                Event::NetworkUdpWriteBytes(
                    0x6_2003,
                    ByteBuffer::from_slice(&expected_query).unwrap()
                ),
                Event::NetworkUdpReadBytes(0x6_2003, MAX_BYTE_BUFFER_LEN as u8),
                Event::NetworkUdpClose(0x6_2003),
            ]
        );
    }

    #[test]
    fn network_dns_exchange_udp_fallback_tries_second_resolver_after_transport_failure() {
        let mut runtime: Runtime<FakeHal, 8, 1> = Runtime::new(FakeHal::new());
        runtime.hal_mut().udp_read_failures_remaining = 1;
        let module = Module {
            flags: 0,
            max_stack: 8,
            code: &[
                0x12,
                0x00,
                0x14,
                0x08,
                0x08,
                0x08,
                0x08,
                0x14,
                0x01,
                0x01,
                0x01,
                0x01,
                0x13,
                0x34,
                0x12,
                0x16,
                0x00,
                0x00,
                0x07,
                0x12,
                0x20,
                0x12,
                0x01,
                0x13,
                0x19,
                0x00,
                0x40,
                CAP_NETWORK_DNS_EXCHANGE_UDP_FALLBACK as u8,
                0x50,
            ],
            const_pool: b"example",
        };
        let expected_query = [
            0x12, 0x34, 0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x07, b'e',
            b'x', b'a', b'm', b'p', b'l', b'e', 0x00, 0x00, 0x01, 0x00, 0x01,
        ];
        let expected_response = dns_response_ipv4(0x1234, 0xC0A8_012A);

        let report = runtime.run_module(&module, 18).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(
            report.return_value,
            Value::Bytes(ByteBuffer::from_slice(&expected_response).unwrap())
        );
        assert_eq!(
            runtime.hal().events,
            vec![
                Event::NetworkUdpOpen(0, 0x0808_0808, 53),
                Event::NetworkUdpWriteBytes(
                    0x6_2003,
                    ByteBuffer::from_slice(&expected_query).unwrap()
                ),
                Event::NetworkUdpReadBytes(0x6_2003, MAX_BYTE_BUFFER_LEN as u8),
                Event::NetworkUdpClose(0x6_2003),
                Event::Sleep(25),
                Event::NetworkUdpOpen(0, 0x0101_0101, 53),
                Event::NetworkUdpWriteBytes(
                    0x6_2003,
                    ByteBuffer::from_slice(&expected_query).unwrap()
                ),
                Event::NetworkUdpReadBytes(0x6_2003, MAX_BYTE_BUFFER_LEN as u8),
                Event::NetworkUdpClose(0x6_2003),
            ]
        );
    }

    #[test]
    fn network_dns_response_ipv4_extracts_first_a_record() {
        let mut runtime: Runtime<FakeHal, 2, 1> = Runtime::new(FakeHal::new());
        let response = dns_response_ipv4(0x1234, 0xC0A8_012A);
        let module = Module {
            flags: 0,
            max_stack: 2,
            code: &[
                0x13,
                0x34,
                0x12,
                0x16,
                0x00,
                0x00,
                0x20,
                0x40,
                CAP_NETWORK_DNS_RESPONSE_IPV4 as u8,
                0x50,
            ],
            const_pool: &response,
        };

        let report = runtime.run_module(&module, 10).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.return_value, Value::U32(0xC0A8_012A));
        assert!(runtime.hal().events.is_empty());
    }

    #[test]
    fn spi_transfer_dispatches_handle_cs_pin_write_bytes_and_returns_bytes() {
        let mut runtime: Runtime<FakeHal, 5, 2> = Runtime::new(FakeHal::new());
        let open = [0x12, 0, 0x40, CAP_SPI_OPEN as u8, 0x20, 0x50];
        let transfer = Module {
            flags: board_vm_ir::FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES,
            max_stack: 5,
            code: &[
                0x20,
                0x13,
                0x0a,
                0x00,
                0x16,
                0x00,
                0x00,
                0x01,
                0x12,
                0x03,
                0x40,
                CAP_SPI_TRANSFER as u8,
                0x50,
            ],
            const_pool: &[0x9f],
        };

        run_keeping(&mut runtime, &open, 10).unwrap();
        let report = runtime.run_module(&transfer, 10).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.open_handles, 1);
        assert_eq!(
            report.return_value,
            Value::Bytes(ByteBuffer::from_slice(&[0x9f, 0x01, 0x02]).unwrap())
        );
        assert_eq!(
            runtime.hal().events,
            vec![
                Event::SpiOpen(0),
                Event::SpiTransfer(0x2_2000, 10, ByteBuffer::from_slice(&[0x9f]).unwrap(), 3)
            ]
        );
    }

    /// BVM22, "The SPI chip select": a chip-select pin an open GPIO handle
    /// holds is refused with `ResourceBusy` before the HAL is asked (the
    /// bus's close would undrive it under the handle); a free pin, or one
    /// whose GPIO handle was closed, reaches the HAL.
    #[test]
    fn spi_transfer_refuses_a_chip_select_a_gpio_handle_holds() {
        let program = |cs: u16, close_first: bool| {
            let mut ops = vec![
                Op::PushU16(10),
                Op::PushU8(1),
                Op::CallU16(CAP_GPIO_OPEN),
                Op::LocalSet(0),
                Op::PushU16(0),
                Op::CallU16(CAP_SPI_OPEN),
                Op::LocalSet(1),
            ];
            if close_first {
                ops.extend([Op::LocalGet(0), Op::CallU16(CAP_GPIO_CLOSE)]);
            }
            ops.extend([
                Op::LocalGet(1),
                Op::PushU16(cs),
                Op::PushBytes { offset: 0, len: 1 },
                Op::PushU8(1),
                Op::CallU16(CAP_SPI_TRANSFER),
                Op::Halt,
            ]);
            let mut code = Vec::new();
            for op in ops {
                let mut buffer = [0u8; 8];
                let len = board_vm_ir::encode_op(op, &mut buffer).unwrap();
                code.extend_from_slice(&buffer[..len]);
            }
            code
        };
        let transfers = |runtime: &Runtime<FakeHal, 8, 4>| {
            runtime
                .hal()
                .events
                .iter()
                .filter(|event| matches!(event, Event::SpiTransfer(..)))
                .count()
        };
        // Pin 0 is the SPI handle's own bus number: only a GPIO handle's pin
        // counts.
        for (cs, close_first, refused) in [
            (10, false, true),
            (9, false, false),
            (0, false, false),
            (10, true, false),
        ] {
            let code = program(cs, close_first);
            let module = Module {
                flags: 0,
                max_stack: 8,
                code: &code,
                const_pool: &[0x9f],
            };
            let mut runtime: Runtime<FakeHal, 8, 4> = Runtime::new(FakeHal::new());
            let result = runtime.run_module(&module, 100);
            if refused {
                let error = result.unwrap_err();
                assert_eq!(error.kind, RuntimeErrorKind::ResourceBusy, "cs {cs}");
                assert_eq!(transfers(&runtime), 0, "cs {cs}: the HAL was asked");
            } else {
                assert_eq!(result.unwrap().status, RunStatus::Halted, "cs {cs}");
                assert_eq!(transfers(&runtime), 1, "cs {cs}");
            }
            assert!(!runtime.holds_resources(), "cs {cs}");
        }
    }

    #[test]
    fn i2c_write_u8_dispatches_handle_address_and_byte() {
        let mut runtime: Runtime<FakeHal, 4, 2> = Runtime::new(FakeHal::new());
        let open = [0x12, 1, 0x40, CAP_I2C_OPEN as u8, 0x20, 0x50];
        let write = [0x20, 0x12, 0x3c, 0x12, 0xa5, 0x40, CAP_I2C_WRITE_U8 as u8];

        run_keeping(&mut runtime, &open, 10).unwrap();
        let report = run_receiving(&mut runtime, &write, 10).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.open_handles, 1);
        assert_eq!(
            runtime.hal().events,
            vec![Event::I2cOpen(1), Event::I2cWriteU8(0x1_2001, 0x3c, 0xa5)]
        );
    }

    #[test]
    fn i2c_read_u8_dispatches_handle_address_and_returns_byte() {
        let mut runtime: Runtime<FakeHal, 4, 2> = Runtime::new(FakeHal::new());
        let open = [0x12, 1, 0x40, CAP_I2C_OPEN as u8, 0x20, 0x50];
        let read = [0x20, 0x12, 0x3c, 0x40, CAP_I2C_READ_U8 as u8, 0x50];

        run_keeping(&mut runtime, &open, 10).unwrap();
        let report = run_receiving(&mut runtime, &read, 10).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.return_value, Value::U8(0x5a));
        assert_eq!(report.open_handles, 1);
        assert_eq!(
            runtime.hal().events,
            vec![Event::I2cOpen(1), Event::I2cReadU8(0x1_2001, 0x3c)]
        );
    }

    #[test]
    fn i2c_write_dispatches_handle_address_and_bytes() {
        let mut runtime: Runtime<FakeHal, 4, 2> = Runtime::new(FakeHal::new());
        let open = [0x12, 1, 0x40, CAP_I2C_OPEN as u8, 0x20, 0x50];
        let write = Module {
            flags: board_vm_ir::FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES,
            max_stack: 4,
            code: &[
                0x20,
                0x12,
                0x3c,
                0x16,
                0x00,
                0x00,
                0x03,
                0x40,
                CAP_I2C_WRITE as u8,
            ],
            const_pool: &[0xde, 0xad, 0xbe],
        };

        run_keeping(&mut runtime, &open, 10).unwrap();
        let report = runtime.run_module(&write, 10).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.open_handles, 1);
        assert_eq!(
            runtime.hal().events,
            vec![
                Event::I2cOpen(1),
                Event::I2cWrite(
                    0x1_2001,
                    0x3c,
                    ByteBuffer::from_slice(&[0xde, 0xad, 0xbe]).unwrap()
                )
            ]
        );
    }

    #[test]
    fn i2c_read_dispatches_handle_address_and_returns_bytes() {
        let mut runtime: Runtime<FakeHal, 4, 2> = Runtime::new(FakeHal::new());
        let open = [0x12, 1, 0x40, CAP_I2C_OPEN as u8, 0x20, 0x50];
        let read = [0x20, 0x12, 0x3c, 0x12, 0x03, 0x40, CAP_I2C_READ as u8, 0x50];

        run_keeping(&mut runtime, &open, 10).unwrap();
        let report = run_receiving(&mut runtime, &read, 10).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.open_handles, 1);
        assert_eq!(
            report.return_value,
            Value::Bytes(ByteBuffer::from_slice(&[0xca, 0xfe, 0x42]).unwrap())
        );
        assert_eq!(
            runtime.hal().events,
            vec![Event::I2cOpen(1), Event::I2cRead(0x1_2001, 0x3c, 3)]
        );
    }

    #[test]
    fn i2c_transfer_dispatches_handle_address_write_bytes_and_returns_bytes() {
        let mut runtime: Runtime<FakeHal, 5, 2> = Runtime::new(FakeHal::new());
        let open = [0x12, 1, 0x40, CAP_I2C_OPEN as u8, 0x20, 0x50];
        let transfer = Module {
            flags: board_vm_ir::FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES,
            max_stack: 5,
            code: &[
                0x20,
                0x12,
                0x3c,
                0x16,
                0x00,
                0x00,
                0x02,
                0x12,
                0x03,
                0x40,
                CAP_I2C_TRANSFER as u8,
                0x50,
            ],
            const_pool: &[0x00, 0x10],
        };

        run_keeping(&mut runtime, &open, 10).unwrap();
        let report = runtime.run_module(&transfer, 10).unwrap();

        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.open_handles, 1);
        assert_eq!(
            report.return_value,
            Value::Bytes(ByteBuffer::from_slice(&[0x11, 0x22, 0x33]).unwrap())
        );
        assert_eq!(
            runtime.hal().events,
            vec![
                Event::I2cOpen(1),
                Event::I2cTransfer(
                    0x1_2001,
                    0x3c,
                    ByteBuffer::from_slice(&[0x00, 0x10]).unwrap(),
                    3
                )
            ]
        );
    }

    #[test]
    fn successful_close_tombstones_exact_aliases_across_generations_and_stack_masks() {
        const STACK: usize = 8;
        const ACTIVE: usize = 6;
        const ALIAS_POSITIONS: usize = 4;
        let different_index = Value::Handle(Handle {
            index: 1,
            generation: 211,
        });

        for generation in 1..=u8::MAX {
            let different_generation = if generation == u8::MAX {
                generation - 1
            } else {
                generation + 1
            };
            let handle = Handle {
                index: 0,
                generation,
            };
            for alias_mask in 0..(1u8 << ALIAS_POSITIONS) {
                let mut runtime: Runtime<FakeHal, STACK, 2> = Runtime::new(FakeHal::new());
                runtime.handles[0] = HandleSlot {
                    generation,
                    kind: HandleKind::Gpio,
                    token: 13,
                    resource: 13,
                    open: true,
                };
                runtime.handles[1] = HandleSlot {
                    generation: 211,
                    kind: HandleKind::I2c,
                    token: 27,
                    resource: 27,
                    open: true,
                };
                runtime.stack_len = ACTIVE;
                let before: [Value; STACK] = core::array::from_fn(|position| {
                    match position {
                        0..=3 if alias_mask & (1 << position) != 0 => Value::Handle(handle),
                        0..=3 => Value::U8(position as u8),
                        4 => different_index,
                        5 => Value::Handle(Handle {
                            index: handle.index,
                            generation: different_generation,
                        }),
                        6 => Value::Handle(handle), // outside the active stack prefix
                        _ => Value::U8(0x55),
                    }
                });
                runtime.stack = before.map(|value| Slot::split(value).0);

                runtime.close_handle(handle, 0).unwrap();

                for position in 0..ACTIVE {
                    let expected = if alias_mask & (1 << position) != 0 {
                        Value::Handle(Handle {
                            index: handle.index,
                            generation: 0,
                        })
                    } else {
                        before[position]
                    };
                    assert_eq!(
                        runtime.stack[position],
                        Slot::split(expected).0,
                        "generation {generation}, alias mask {alias_mask:#06b}, position {position}"
                    );
                }
                for position in ACTIVE..STACK {
                    assert_eq!(
                        runtime.stack[position],
                        Slot::split(before[position]).0,
                        "inactive stack slot {position} changed for generation {generation}"
                    );
                }
                assert!(!runtime.handles[0].open, "matching slot remains open");
                assert_eq!(runtime.handles[0].token, 0, "closed slot retains token");
                assert!(runtime.handles[1].open, "unrelated live handle was changed");
                assert_eq!(runtime.handles[1].token, 27);
            }
        }
    }

    // --- Refusals, defaults and faults on the less-travelled paths --------
    //
    // The tests above mostly follow a capability down its working path. The
    // ones below take the other branches: a length the VM must refuse before
    // it asks the board for anything, a DNS response a hostile resolver
    // could send, a backoff sleep that fails, and a board that implements
    // only what it must.

    /// A capability that returns bytes takes the length to read as its top
    /// operand, and the VM has room for `MAX_BYTE_BUFFER_LEN` bytes. A longer
    /// request is refused at the call, before the remaining operands are
    /// looked at and before the board hears of it.
    #[test]
    fn oversized_read_lengths_are_refused_before_the_board_is_asked() {
        for cap in [
            CAP_I2C_READ,
            CAP_I2C_TRANSFER,
            CAP_SPI_TRANSFER,
            CAP_STORAGE_READ,
        ] {
            let too_long = MAX_BYTE_BUFFER_LEN as u8 + 1;
            let mut runtime: Runtime<FakeHal, 4, 1> = Runtime::new(FakeHal::new());
            assert_eq!(
                runtime.run_code(&[0x12, too_long, 0x40, cap as u8, 0x50], 10),
                Err(RuntimeError {
                    ip: 2,
                    kind: RuntimeErrorKind::ByteBufferTooLarge,
                }),
                "capability {cap:#x}"
            );
            assert!(runtime.hal().events.is_empty(), "capability {cap:#x}");

            // The boundary: the largest length passes this check. With no
            // other operand on the stack the call then fails for that
            // reason instead, still without reaching the board.
            let mut runtime: Runtime<FakeHal, 4, 1> = Runtime::new(FakeHal::new());
            let at_limit = runtime
                .run_code(&[0x12, too_long - 1, 0x40, cap as u8, 0x50], 10)
                .unwrap_err();
            assert_eq!(at_limit.ip, 2, "capability {cap:#x}");
            assert_eq!(
                at_limit.kind,
                RuntimeErrorKind::StackUnderflow,
                "capability {cap:#x}"
            );
            assert!(runtime.hal().events.is_empty(), "capability {cap:#x}");
        }
    }

    /// `PUSH_BYTES` copies a range of the constant pool into a byte buffer.
    /// A range inside the pool but longer than a buffer is refused.
    #[test]
    fn a_byte_constant_longer_than_a_buffer_is_refused() {
        let pool = [0xA5u8; MAX_BYTE_BUFFER_LEN + 8];
        for (len, fits) in [
            (MAX_BYTE_BUFFER_LEN as u8, true),
            (MAX_BYTE_BUFFER_LEN as u8 + 1, false),
        ] {
            let code = [0x16, 0x00, 0x00, len, 0x50];
            let mut cursor = RunCursor::new();
            let mut runtime: Runtime<FakeHal, 2, 1> = Runtime::new(FakeHal::new());
            let result = runtime.run_code_slice_with_const_pool(&code, &pool, &mut cursor, 10);
            if fits {
                let report = result.unwrap();
                assert_eq!(
                    report.return_value,
                    Value::Bytes(ByteBuffer::from_slice(&pool[..len as usize]).unwrap())
                );
            } else {
                assert_eq!(
                    result,
                    Err(RuntimeError {
                        ip: 0,
                        kind: RuntimeErrorKind::ByteBufferTooLarge,
                    })
                );
            }
        }
    }

    /// Every kind of value survives being split into a slot and joined
    /// again, which is what every push and pop does.
    #[test]
    fn every_kind_of_value_survives_its_slot() {
        let bytes = ByteBuffer::from_slice(&[1, 2, 3]).unwrap();
        for value in [
            Value::Unit,
            Value::Bool(true),
            Value::U8(0xFF),
            Value::U16(0xFFFF),
            Value::U32(0xFFFF_FFFF),
            Value::I16(-2),
            Value::Handle(Handle {
                index: 3,
                generation: 9,
            }),
            Value::Bytes(bytes),
        ] {
            let (slot, buffer) = Slot::split(value);
            assert_eq!(buffer.is_some(), matches!(value, Value::Bytes(_)));
            assert_eq!(slot.join(&buffer.unwrap_or_default()), value);
        }
    }

    /// The DNS response parser reads bytes that came from the network. Each
    /// row is a response a broken or hostile resolver could send; all but
    /// the last two must be refused, and none may read out of bounds.
    #[test]
    fn dns_responses_are_parsed_defensively() {
        const ID: u16 = 0x1234;
        const HEADER: [u8; 12] = [0x12, 0x34, 0x81, 0x80, 0, 1, 0, 1, 0, 0, 0, 0];
        const QUESTION: [u8; 5] = [0x00, 0x00, 0x01, 0x00, 0x01];
        // name, type, class, ttl, data length, data
        let a_record = |name: &[u8], ip: [u8; 4]| -> Vec<u8> {
            let mut record = name.to_vec();
            record.extend([0x00, 0x01, 0x00, 0x01, 0, 0, 0, 60, 0x00, 0x04]);
            record.extend(ip);
            record
        };
        let message = |header: [u8; 12], parts: &[&[u8]]| -> Vec<u8> {
            let mut out = header.to_vec();
            for part in parts {
                out.extend(*part);
            }
            out
        };
        let refused = Err(RuntimeErrorKind::InvalidBytecode);
        let good = message(HEADER, &[&QUESTION, &a_record(&[0x00], [192, 168, 1, 42])]);
        assert_eq!(parse_dns_response_ipv4(ID, &good), Ok(0xC0A8_012A));

        // Shorter than a header.
        assert_eq!(parse_dns_response_ipv4(ID, &good[..11]), refused);
        // An answer to somebody else's question.
        assert_eq!(parse_dns_response_ipv4(ID + 1, &good), refused);
        // A query, not a response.
        let mut query = good.clone();
        query[2] = 0x01;
        assert_eq!(parse_dns_response_ipv4(ID, &query), refused);
        // A response that reports an error (NXDOMAIN).
        let mut nxdomain = good.clone();
        nxdomain[3] = 0x83;
        assert_eq!(parse_dns_response_ipv4(ID, &nxdomain), refused);
        // Cut off at every length: never accepted, never a panic.
        for len in 0..good.len() {
            assert_eq!(parse_dns_response_ipv4(ID, &good[..len]), refused, "{len}");
        }
        // An answer count with no answers behind it.
        assert_eq!(
            parse_dns_response_ipv4(ID, &message(HEADER, &[&QUESTION])),
            refused
        );
        // Answers, but none of them an IPv4 address.
        let mut cname = a_record(&[0x00], [1, 2, 3, 4]);
        cname[2] = 0x05;
        assert_eq!(
            parse_dns_response_ipv4(ID, &message(HEADER, &[&QUESTION, &cname])),
            refused
        );
        // A compression pointer that points past the message.
        assert_eq!(
            parse_dns_response_ipv4(
                ID,
                &message(HEADER, &[&QUESTION, &a_record(&[0xC0, 0xFF], [1, 2, 3, 4])])
            ),
            refused
        );
        // A pointer cut off after its first byte.
        assert_eq!(
            parse_dns_response_ipv4(ID, &message(HEADER, &[&QUESTION, &[0xC0]])),
            refused
        );
        // A label length with a reserved top bit, and one that is too long.
        for bad_label in [0x40u8, 0x80] {
            assert_eq!(
                parse_dns_response_ipv4(
                    ID,
                    &message(
                        HEADER,
                        &[&QUESTION, &a_record(&[bad_label, 0x00], [1, 2, 3, 4])]
                    )
                ),
                refused
            );
        }
        // A label that claims more bytes than the message has.
        assert_eq!(
            parse_dns_response_ipv4(ID, &message(HEADER, &[&QUESTION, &[0x05, b'a']])),
            refused
        );

        // Accepted: a name written out as labels, or as a pointer to the
        // question, and an address that follows a record of another type.
        let mut two_answers = HEADER;
        two_answers[7] = 2;
        let spelled = [1, b'a', 2, b'b', b'c', 0];
        let mut spelled_question = spelled.to_vec();
        spelled_question.extend([0x00, 0x01, 0x00, 0x01]);
        assert_eq!(
            parse_dns_response_ipv4(
                ID,
                &message(
                    two_answers,
                    &[
                        &spelled_question,
                        &cname,
                        &a_record(&[0xC0, 0x0C], [10, 0, 0, 7])
                    ]
                )
            ),
            Ok(0x0A00_0007)
        );
    }

    /// The same parser reached the way a program reaches it: a response for
    /// another transaction is an error at the call.
    #[test]
    fn network_dns_response_ipv4_refuses_another_transactions_answer() {
        let mut runtime: Runtime<FakeHal, 2, 1> = Runtime::new(FakeHal::new());
        let response = dns_response_ipv4(0x4321, 0xC0A8_012A);
        let module = Module {
            flags: 0,
            max_stack: 2,
            code: &[
                0x13,
                0x34,
                0x12,
                0x16,
                0x00,
                0x00,
                0x20,
                0x40,
                CAP_NETWORK_DNS_RESPONSE_IPV4 as u8,
                0x50,
            ],
            const_pool: &response,
        };
        assert_eq!(
            runtime.run_module(&module, 10),
            Err(RuntimeError {
                ip: 7,
                kind: RuntimeErrorKind::InvalidBytecode,
            })
        );
    }

    /// A DNS exchange with arguments that cannot work is refused before a
    /// socket is opened.
    #[test]
    fn dns_exchanges_with_impossible_arguments_open_no_socket() {
        type Vm = Runtime<FakeHal, 4, 1>;
        type Exchange = fn(&mut Vm) -> Result<ByteBuffer, RuntimeError>;
        // A 30-byte name: header 12, length byte, name, root, type and class.
        const LONG_NAME: [u8; 30] = [b'a'; 30];
        assert!(12 + 1 + LONG_NAME.len() + 1 + 4 > MAX_BYTE_BUFFER_LEN);
        let cases: [(&str, Exchange, RuntimeErrorKind); 5] = [
            (
                "no attempts",
                |vm| vm.network_dns_exchange_udp_retry(0, 1, 2, b"example", 32, 0, 5, 9),
                RuntimeErrorKind::InvalidBytecode,
            ),
            (
                "no attempts, with a fallback that must not be tried",
                |vm| vm.network_dns_exchange_udp_fallback(0, 1, 7, 2, b"example", 32, 0, 5, 9),
                RuntimeErrorKind::InvalidBytecode,
            ),
            (
                "an empty response buffer",
                |vm| vm.network_dns_exchange_udp(0, 1, 2, b"example", 0, 9),
                RuntimeErrorKind::ByteBufferTooLarge,
            ),
            (
                "a response buffer longer than a byte buffer",
                |vm| {
                    vm.network_dns_exchange_udp(
                        0,
                        1,
                        2,
                        b"example",
                        MAX_BYTE_BUFFER_LEN as u8 + 1,
                        9,
                    )
                },
                RuntimeErrorKind::ByteBufferTooLarge,
            ),
            (
                "a name whose query does not fit a byte buffer",
                |vm| vm.network_dns_exchange_udp(0, 1, 2, &LONG_NAME, 32, 9),
                RuntimeErrorKind::ByteBufferTooLarge,
            ),
        ];
        for (what, call, kind) in cases {
            let mut runtime: Vm = Runtime::new(FakeHal::new());
            assert_eq!(
                call(&mut runtime),
                Err(RuntimeError { ip: 9, kind }),
                "{what}"
            );
            assert!(runtime.hal().events.is_empty(), "{what}");
            assert_eq!(runtime.pending_dns_udp, None, "{what}");
            assert!(!runtime.cleanup_pending, "{what}");
        }
    }

    /// When the first resolver answers, the fallback resolver is never
    /// contacted.
    #[test]
    fn dns_fallback_is_not_tried_when_the_primary_answers() {
        let mut runtime: Runtime<FakeHal, 4, 1> = Runtime::new(FakeHal::new());
        let response = runtime
            .network_dns_exchange_udp_fallback(
                0,
                0x0808_0808,
                0x0101_0101,
                0x1234,
                b"example",
                32,
                1,
                5,
                9,
            )
            .unwrap();
        assert_eq!(
            response,
            ByteBuffer::from_slice(&dns_response_ipv4(0x1234, 0xC0A8_012A)).unwrap()
        );
        let opens: Vec<_> = runtime
            .hal()
            .events
            .iter()
            .filter(|event| matches!(event, Event::NetworkUdpOpen(..)))
            .collect();
        assert_eq!(opens, [&Event::NetworkUdpOpen(0, 0x0808_0808, 53)]);
    }

    /// Between attempts the VM sleeps. If the board cannot sleep, the
    /// exchange ends with the board's error: it does not retry without the
    /// backoff, it does not move on to the fallback, and the socket of the
    /// failed attempt is already closed.
    #[test]
    fn a_failed_backoff_sleep_ends_the_dns_exchange() {
        for fallback in [false, true] {
            let mut runtime: Runtime<FakeHal, 4, 1> = Runtime::new(FakeHal::new());
            runtime.hal_mut().udp_read_failures_remaining = 1;
            runtime.hal_mut().sleep_failures_remaining = 1;
            let result = if fallback {
                // One attempt per resolver: the sleep is the one between
                // the primary and the fallback.
                runtime.network_dns_exchange_udp_fallback(
                    0,
                    0x0808_0808,
                    0x0101_0101,
                    0x1234,
                    b"example",
                    32,
                    1,
                    5,
                    9,
                )
            } else {
                runtime.network_dns_exchange_udp_retry(
                    0,
                    0x0808_0808,
                    0x1234,
                    b"example",
                    32,
                    3,
                    5,
                    9,
                )
            };
            assert_eq!(
                result,
                Err(RuntimeError {
                    ip: 9,
                    kind: RuntimeErrorKind::BoardFault,
                }),
                "fallback {fallback}"
            );
            let events = &runtime.hal().events;
            let count = |wanted: fn(&Event) -> bool| events.iter().filter(|e| wanted(e)).count();
            assert_eq!(count(|e| matches!(e, Event::NetworkUdpOpen(..))), 1);
            assert_eq!(count(|e| matches!(e, Event::NetworkUdpClose(..))), 1);
            assert_eq!(events.last(), Some(&Event::Sleep(5)));
            assert_eq!(runtime.pending_dns_udp, None);
            assert!(!runtime.cleanup_pending);

            // Recovery: the board sleeps again, and the same exchange works.
            assert!(runtime
                .network_dns_exchange_udp_retry(0, 0x0808_0808, 0x1234, b"example", 32, 3, 5, 9)
                .is_ok());
        }
    }

    /// A socket that will not close stops a fallback exchange as it stops a
    /// retry: the VM keeps the socket, opens no other, and a reset that also
    /// fails to close it reports that and keeps it for the next reset.
    #[test]
    fn dns_fallback_stops_at_a_socket_it_cannot_close_and_reset_retries() {
        let mut runtime: Runtime<FakeHal, 4, 1> = Runtime::new(FakeHal::new());
        runtime.hal_mut().udp_read_failures_remaining = 1;
        for _ in 0..2 {
            runtime
                .hal_mut()
                .close_failures
                .push((CloseKind::Udp, 0x6_2003, HalError::BoardFault));
        }
        let result = runtime.network_dns_exchange_udp_fallback(
            0,
            0x0808_0808,
            0x0101_0101,
            0x1234,
            b"example",
            32,
            1,
            5,
            9,
        );
        assert!(result.is_err());
        assert_eq!(runtime.pending_dns_udp, Some(0x6_2003));
        assert!(runtime.cleanup_pending);
        let opens = |runtime: &Runtime<FakeHal, 4, 1>| {
            runtime
                .hal()
                .events
                .iter()
                .filter(|event| matches!(event, Event::NetworkUdpOpen(..)))
                .count()
        };
        assert_eq!(opens(&runtime), 1, "the fallback resolver was not tried");

        // The first reset meets the second scripted close failure.
        assert_eq!(
            runtime.release_all(),
            Err(RuntimeError {
                ip: 0,
                kind: RuntimeErrorKind::BoardFault,
            })
        );
        assert_eq!(runtime.pending_dns_udp, Some(0x6_2003));
        assert!(runtime.cleanup_pending);
        // The second closes it, and the VM is usable again.
        assert_eq!(runtime.release_all(), Ok(()));
        assert_eq!(runtime.pending_dns_udp, None);
        assert!(!runtime.cleanup_pending);
        assert!(runtime
            .network_dns_exchange_udp(0, 0x0808_0808, 0x1234, b"example", 32, 9)
            .is_ok());
        assert_eq!(opens(&runtime), 2);
    }

    /// A handle names a slot and the generation it was opened in. Once the
    /// slot is closed, the same handle closes nothing: not the closed slot,
    /// and not whatever is opened in that slot next.
    #[test]
    fn a_closed_handle_closes_nothing() {
        let mut runtime: Runtime<FakeHal, 4, 2> = Runtime::new(FakeHal::new());
        let refused = Err(RuntimeError {
            ip: 5,
            kind: RuntimeErrorKind::HandleNotFound,
        });
        let first = runtime.alloc_handle(0, HandleKind::Gpio, 13, 0);
        assert_eq!(runtime.close_handle(first, 5), Ok(()));
        assert_eq!(runtime.close_handle(first, 5), refused);

        // The slot is opened again: a new generation, which the stale
        // handle does not name.
        let second = runtime.alloc_handle(0, HandleKind::Gpio, 14, 0);
        assert_eq!(second.index, first.index);
        assert_ne!(second.generation, first.generation);
        assert_eq!(runtime.close_handle(first, 5), refused);
        assert!(runtime.handles[0].open);
        assert_eq!(runtime.close_handle(second, 5), Ok(()));

        // A handle whose slot does not exist.
        let nowhere = Handle {
            index: 2,
            generation: 0,
        };
        assert_eq!(runtime.close_handle(nowhere, 5), refused);
    }

    /// A board implements seven methods and inherits the rest. What it
    /// inherits must refuse: a board that never said it can store a program,
    /// close a TCP socket or reboot into its bootloader must not appear to.
    #[test]
    fn a_board_that_implements_only_the_required_methods_refuses_the_rest() {
        struct BareHal;
        impl BoardHal for BareHal {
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
                true
            }

            /// No buses: nothing for a bus to hold.
            fn bus_lines(&self, _kind: crate::BusKind, _bus: u16) -> crate::BusLines {
                crate::BusLines::NONE
            }

            fn capabilities(&self) -> CapabilitySet {
                CapabilitySet::blink_mvp()
            }
            fn gpio_open(&mut self, _pin: u16, _mode: GpioMode) -> Result<u32, HalError> {
                Ok(1)
            }
            fn gpio_write(&mut self, _token: u32, _level: Level) -> Result<(), HalError> {
                Ok(())
            }
            fn gpio_read(&mut self, _token: u32) -> Result<Level, HalError> {
                Ok(Level::Low)
            }
            fn gpio_close(&mut self, _token: u32) -> Result<(), HalError> {
                Ok(())
            }
            fn sleep_ms(&mut self, _duration_ms: u16) -> Result<(), HalError> {
                Ok(())
            }
            fn now_ms(&self) -> u32 {
                0
            }
        }
        let mut hal = BareHal;
        // The release operations have no defaults: these are BareHal's own
        // answers, and a board that drives nothing has nothing to release.
        assert_eq!(hal.pwm_release(1), Ok(()));
        assert_eq!(hal.dac_release(1), Ok(()));
        assert_eq!(hal.led_matrix_release(), Ok(()));
        assert_eq!(hal.i2c_close(1), Ok(()));
        assert_eq!(hal.spi_close(1), Ok(()));
        assert_eq!(hal.uart_close(1), Ok(()));
        assert_eq!(hal.can_close(1), Ok(()));
        hal.fault_stop();
        let unsupported = Err(HalError::UnsupportedMode);
        assert_eq!(hal.network_tcp_close(1), unsupported);
        assert_eq!(hal.store_program(1, 0, 0, &[0x00]), unsupported);
        assert!(!hal.supports_bootloader_reboot());
        assert_eq!(hal.reboot_to_bootloader(), unsupported);
        // The required methods are this test's own; use them so that the
        // fake is not dead code.
        assert_eq!(hal.gpio_open(13, GpioMode::Output), Ok(1));
        assert_eq!(hal.gpio_write(1, Level::High), Ok(()));
        assert_eq!(hal.gpio_read(1), Ok(Level::Low));
        assert_eq!(hal.gpio_close(1), Ok(()));
        assert_eq!(hal.sleep_ms(1), Ok(()));
        assert_eq!(hal.now_ms(), 0);
        assert_eq!(hal.capabilities(), CapabilitySet::blink_mvp());
    }

    // -----------------------------------------------------------------
    // One capability call cannot wait without bound
    // -----------------------------------------------------------------

    /// A program that makes one DNS exchange call and returns its answer.
    /// `fallback` adds the second resolver, which makes the call the
    /// fallback capability.
    fn dns_call(fallback: bool, attempts: u8, backoff_ms: u16) -> Vec<u8> {
        let mut code = vec![0x12, 0x00]; // interface 0
        code.extend([0x14, 0x08, 0x08, 0x08, 0x08]); // resolver 8.8.8.8
        if fallback {
            code.extend([0x14, 0x01, 0x01, 0x01, 0x01]); // then 1.1.1.1
        }
        code.extend([0x13, 0x34, 0x12]); // transaction id
        code.extend([0x16, 0x00, 0x00, 0x07]); // hostname: 7 bytes of the pool
        code.extend([0x12, MAX_BYTE_BUFFER_LEN as u8]); // response length
        code.extend([0x12, attempts]);
        code.extend([0x13, backoff_ms as u8, (backoff_ms >> 8) as u8]);
        let capability = if fallback {
            CAP_NETWORK_DNS_EXCHANGE_UDP_FALLBACK
        } else {
            CAP_NETWORK_DNS_EXCHANGE_UDP_RETRY
        };
        code.extend([0x40, capability as u8, 0x50]);
        code
    }

    /// Run [`dns_call`] against a resolver that never answers (every read
    /// fails with a retryable error), which is the case that makes a call
    /// use every attempt and every sleep it was given. Returns the result,
    /// the number of sockets opened and every sleep made.
    fn dns_call_on_a_dead_network(
        fallback: bool,
        attempts: u8,
        backoff_ms: u16,
    ) -> (Result<RunStatus, RuntimeErrorKind>, usize, Vec<u16>) {
        let mut runtime: Runtime<FakeHal, 8, 1> = Runtime::new(FakeHal::new());
        runtime.hal_mut().udp_read_failures_remaining = u8::MAX;
        let code = dns_call(fallback, attempts, backoff_ms);
        let module = Module {
            flags: 0,
            max_stack: 8,
            code: &code,
            const_pool: b"example",
        };
        let result = runtime
            .run_module(&module, 16)
            .map(|report| report.status)
            .map_err(|error| error.kind);
        let events = &runtime.hal().events;
        let opened = events
            .iter()
            .filter(|event| matches!(event, Event::NetworkUdpOpen(..)))
            .count();
        let sleeps = events
            .iter()
            .filter_map(|event| match event {
                Event::Sleep(ms) => Some(*ms),
                _ => None,
            })
            .collect();
        // A refused call must not have touched the board at all.
        if result == Err(RuntimeErrorKind::InvalidBytecode) {
            assert!(events.is_empty(), "a refused call reached the board");
        }
        (result, opened, sleeps)
    }

    /// The rule for every argument there is, against the same rule written
    /// the long way in 64-bit arithmetic: all 256 attempt counts, one and
    /// two resolvers, all 65,536 backoffs.
    #[test]
    fn the_dns_wait_rule_is_right_for_every_argument() {
        for resolvers in [1u8, 2] {
            for attempts in 0..=u8::MAX {
                for backoff_ms in 0..=u16::MAX {
                    let exchanges = u64::from(attempts) * u64::from(resolvers);
                    let allowed = attempts >= 1
                        && exchanges <= 8
                        && (exchanges - 1) * u64::from(backoff_ms) <= 65_535;
                    assert_eq!(
                        dns_call_wait_is_bounded(attempts, resolvers, backoff_ms).is_ok(),
                        allowed,
                        "attempts {attempts} resolvers {resolvers} backoff {backoff_ms}"
                    );
                }
            }
        }
        assert_eq!(MAX_CALL_SLEEP_MS, 65_535);
        assert_eq!(MAX_DNS_EXCHANGES_PER_CALL, 8);
    }

    /// The boundary, through the interpreter and on a network where nothing
    /// answers. A call exactly at the cap runs, uses every attempt, and
    /// sleeps no more than one `time.sleep_ms` can; a call one over is
    /// refused with no socket opened and nothing slept.
    #[test]
    fn a_dns_call_at_the_wait_cap_runs_and_one_over_is_refused_untouched() {
        let refused = Err(RuntimeErrorKind::InvalidBytecode);
        // The resolver never answers, so an accepted call ends in the
        // board's own error after its last attempt.
        let exhausted = Err(RuntimeErrorKind::ResourceBusy);

        // Retry, most attempts: 7 sleeps. 7 * 9,362 = 65,534 fits and
        // 7 * 9,363 = 65,541 does not.
        let (result, opened, sleeps) = dns_call_on_a_dead_network(false, 8, 9_362);
        assert_eq!((result, opened), (exhausted, 8));
        assert_eq!(sleeps, vec![9_362; 7]);
        assert_eq!(
            dns_call_on_a_dead_network(false, 8, 9_363),
            (refused, 0, vec![])
        );

        // Retry, longest backoff: one sleep of exactly the cap.
        let (result, opened, sleeps) = dns_call_on_a_dead_network(false, 2, u16::MAX);
        assert_eq!((result, opened), (exhausted, 2));
        assert_eq!(sleeps, vec![u16::MAX]);
        assert_eq!(
            dns_call_on_a_dead_network(false, 3, u16::MAX),
            (refused, 0, vec![])
        );

        // Retry, the attempt cap by itself: nine exchanges are refused even
        // with nothing slept between them, because each waits on the board.
        let (result, opened, sleeps) = dns_call_on_a_dead_network(false, 8, 0);
        assert_eq!((result, opened, sleeps), (exhausted, 8, vec![]));
        assert_eq!(
            dns_call_on_a_dead_network(false, 9, 0),
            (refused, 0, vec![])
        );
        assert_eq!(
            dns_call_on_a_dead_network(false, u8::MAX, u16::MAX),
            (refused, 0, vec![])
        );
        assert_eq!(
            dns_call_on_a_dead_network(false, 0, 0),
            (refused, 0, vec![])
        );

        // Fallback: both resolvers count. Two attempts each are four
        // exchanges and three sleeps: 3 * 21,845 = 65,535 fits exactly and
        // 3 * 21,846 does not. Each resolver's share alone would fit.
        let (result, opened, sleeps) = dns_call_on_a_dead_network(true, 2, 21_845);
        assert_eq!((result, opened), (exhausted, 4));
        assert_eq!(sleeps, vec![21_845; 3]);
        assert_eq!(
            dns_call_on_a_dead_network(true, 2, 21_846),
            (refused, 0, vec![])
        );
        // Four attempts each are the eight exchanges allowed; five are ten.
        let (result, opened, sleeps) = dns_call_on_a_dead_network(true, 4, 9_362);
        assert_eq!((result, opened), (exhausted, 8));
        assert_eq!(sleeps, vec![9_362; 7]);
        assert_eq!(dns_call_on_a_dead_network(true, 5, 0), (refused, 0, vec![]));
        assert_eq!(dns_call_on_a_dead_network(true, 0, 0), (refused, 0, vec![]));
    }

    /// The claim itself, over every argument the rule accepts with a few
    /// backoffs each: on a dead network no accepted call sleeps more than
    /// one `time.sleep_ms` can or makes more than eight exchanges.
    #[test]
    fn no_accepted_dns_call_outwaits_one_sleep() {
        let mut accepted = 0;
        for fallback in [false, true] {
            for attempts in 0..=10u8 {
                for backoff_ms in [0, 1, 250, 9_362, 9_363, 21_845, 21_846, 32_768, u16::MAX] {
                    let (result, opened, sleeps) =
                        dns_call_on_a_dead_network(fallback, attempts, backoff_ms);
                    let slept: u32 = sleeps.iter().map(|&ms| u32::from(ms)).sum();
                    let context =
                        std::format!("fallback {fallback} attempts {attempts} {backoff_ms}");
                    assert!(slept <= 65_535, "{context}: slept {slept} ms");
                    assert!(opened <= 8, "{context}: {opened} exchanges");
                    if result != Err(RuntimeErrorKind::InvalidBytecode) {
                        accepted += 1;
                        // An accepted call on a dead network uses all it has.
                        let resolvers = if fallback { 2 } else { 1 };
                        assert_eq!(opened, usize::from(attempts) * resolvers, "{context}");
                    }
                }
            }
        }
        assert!(accepted > 40, "only {accepted} calls were accepted");
    }
}
