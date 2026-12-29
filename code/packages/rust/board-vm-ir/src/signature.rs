//! # The typed signature table (BVM25, "One signature table, built first")
//!
//! What does `gpio.open` take off the stack, what does it leave, and how can
//! it fail? Before this module the answer was written in three places: the
//! interpreter's arm (`pop_u16`, `pop_gpio_mode`, ...), the validator's
//! stack-effect match, and whoever's head. This module writes it down once,
//! as data, for every instruction and every capability.
//!
//! ```text
//!                      +---------------------------+
//!                      |  signature (this module)  |
//!                      +---------------------------+
//!        reads pops/pushes |                  | checked against, by
//!                          v                  v  test and compile assert
//!              validate / stack_effect   the stack interpreter's arms
//!              (this crate)              (board-vm-runtime)
//! ```
//!
//! The validator *reads* the table. The interpreter is *checked against* it:
//! its dispatch loop is the hot path of the whole project, so it is left as it
//! is, and `board-vm-runtime`'s tests drive every row through the real loop.
//! BVM25's type pass and translator are the table's next readers.
//!
//! ## Pop order
//!
//! Operands are listed in the order they are **popped**: index 0 is the top of
//! the stack. A program that writes
//!
//! ```text
//!   PUSH_U8 13      pin
//!   PUSH_U8 1       mode
//!   CALL gpio.open
//! ```
//!
//! has its `gpio.open` row's operand 0 = mode, operand 1 = pin.
//!
//! ## Two kinds of fault
//!
//! * **Type faults** follow from the operand list, so no row repeats them. The
//!   interpreter pops one operand at a time; if operand `i` is not in its
//!   accepted set the run ends with `TypeMismatch` and `i + 1` operands
//!   popped. ([`FaultKind::TypeMismatch`])
//! * **Value faults** depend on what an accepted operand *holds*, or on the
//!   board: a GPIO mode of 4, a closed handle, a HAL error. Each row lists
//!   them in the order the interpreter tests them, with how many operands are
//!   popped when each is raised ([`Fault`]).
//!
//! One exception to "in the order they are tested": the DNS rows list
//! `HostnameMalformed` before `QueryTooLong`, but the encoder walks the
//! hostname once, label by label, and reports whichever problem it meets
//! first. `aaaaaaaaaaaaaaaaaaaa..b` is too long before it is malformed. The
//! two differ in error kind, and both leave the same operands popped.
//!
//! ## Value ranges
//!
//! Some value faults are a test of one operand's number: a GPIO mode, a read
//! length, a pin. For those the fault names the operand ([`Fault::operand`])
//! and [`FaultCause::admits`] is the test, built from the `const fn`
//! predicates below. The interpreter calls the same predicates, so a type
//! pass or translator that folds a constant does not write the rule again.
//! The one range over two operands, `WaitUnbounded`, is
//! [`dns_call_wait_is_bounded`]: operand 1 is the attempts, operand 0 the
//! backoff, and the capability gives the resolver count.
//!
//! Stack underflow and overflow are not listed: `validate` proves a module
//! free of both. Instructions other than `CALL` have no value faults in a
//! validated module.
//!
//! ## Keys
//!
//! Capability rows are keyed by the call ids (`CAP_*`). BVM22 step 3 will
//! restructure capability dispatch; this module is kept separate so the rows
//! can be re-keyed there without touching the instruction set.

use crate::*;

/// A set of value types, one bit per kind of [`Value`] a slot can hold.
///
/// ```text
///   bit     7     6      5    4    3    2    1     0
///         bytes handle  i16  u32  u16  u8  bool  unit
/// ```
///
/// BVM25's type pass works with the low seven; `BYTES` is here because
/// capability operands and results name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TypeSet(u8);

impl TypeSet {
    pub const UNIT: Self = Self(1 << 0);
    pub const BOOL: Self = Self(1 << 1);
    pub const U8: Self = Self(1 << 2);
    pub const U16: Self = Self(1 << 3);
    pub const U32: Self = Self(1 << 4);
    pub const I16: Self = Self(1 << 5);
    pub const HANDLE: Self = Self(1 << 6);
    pub const BYTES: Self = Self(1 << 7);
    /// What a pin number, bus number, duty or address may be: `u8` or `u16`.
    pub const SHORT: Self = Self::U8.union(Self::U16);
    /// What arithmetic accepts: any unsigned integer, zero-extended.
    pub const INT: Self = Self::SHORT.union(Self::U32);
    /// Every type: what `DUP`, `DROP`, `LOCAL_SET` and friends accept.
    pub const ANY: Self = Self(0xFF);

    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Whether every type in `other` is also in `self`. This is the test an
    /// operand must pass: its set a *subset* of the accepted set.
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// The single-type sets this set is made of, low bit first.
    pub fn members(self) -> impl Iterator<Item = TypeSet> {
        (0..8)
            .map(|bit| TypeSet(1 << bit))
            .filter(move |&one| self.contains(one))
    }
}

/// The four GPIO modes are 0 to 3: input, output, pull-up, pull-down.
#[cfg_attr(not(debug_assertions), inline(always))]
pub const fn gpio_mode_is_valid(mode: u32) -> bool {
    mode <= 3
}

/// A read may ask for no more than a byte buffer holds. Zero is allowed.
#[cfg_attr(not(debug_assertions), inline(always))]
pub const fn read_length_fits(len: u32) -> bool {
    len as usize <= MAX_BYTE_BUFFER_LEN
}

/// A DNS response must be asked for with a length, and one that fits.
#[cfg_attr(not(debug_assertions), inline(always))]
pub const fn dns_response_length_fits(len: u32) -> bool {
    len != 0 && read_length_fits(len)
}

/// Whether a board whose pins are numbered below `pin_count` has `pin`.
#[cfg_attr(not(debug_assertions), inline(always))]
pub const fn pin_exists(pin: u32, pin_count: u16) -> bool {
    pin < pin_count as u32
}

/// The kind of resource a handle names. A call that takes a handle accepts
/// only the kind its row names; any other is `HandleNotFound`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandleKind {
    Gpio,
    I2c,
    Spi,
    Uart,
    Can,
    NetworkTcp,
    NetworkUdp,
}

/// The run-time error a fault is reported as. The names are those of
/// `board_vm_runtime::RuntimeErrorKind`, which this crate cannot depend on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaultKind {
    TypeMismatch,
    ResourceBusy,
    HandleNotFound,
    ByteBufferTooLarge,
    InvalidPin,
    InvalidBytecode,
    /// Whatever `HalError` the board returned: `InvalidPin`,
    /// `UnsupportedMode`, `ResourceBusy` or `BoardFault`.
    Hal,
}

/// Why a call faults, when the operands have the right types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaultCause {
    /// `gpio.open` with a `u8` mode above 3.
    GpioModeOutOfRange,
    /// A read length above [`MAX_BYTE_BUFFER_LEN`].
    LengthAboveBuffer,
    /// An open with no free handle slot, or whose pin or bus is already held.
    ResourceUnavailable,
    /// A pin another owner holds.
    PinOwned,
    /// `pwm.write` or `dac.write_u12` on a pin the board does not have.
    PinOutOfRange,
    /// A handle that is closed, stale or of another kind.
    HandleNotLive,
    /// A DNS response length of 0 or above [`MAX_BYTE_BUFFER_LEN`].
    ResponseLengthOutOfRange,
    /// A hostname that is empty or has an empty or over-long label.
    HostnameMalformed,
    /// A hostname whose query does not fit a byte buffer.
    QueryTooLong,
    /// DNS bytes that are not an answer to this query with an `A` record.
    ResponseRejected,
    /// Retry arguments [`dns_call_wait_is_bounded`] refuses.
    WaitUnbounded,
    /// The board's HAL returned an error. For a close, the handle stays open.
    Hal,
}

impl FaultCause {
    pub const fn kind(self) -> FaultKind {
        match self {
            Self::GpioModeOutOfRange => FaultKind::TypeMismatch,
            Self::LengthAboveBuffer | Self::ResponseLengthOutOfRange | Self::QueryTooLong => {
                FaultKind::ByteBufferTooLarge
            }
            Self::ResourceUnavailable | Self::PinOwned => FaultKind::ResourceBusy,
            Self::PinOutOfRange => FaultKind::InvalidPin,
            Self::HandleNotLive => FaultKind::HandleNotFound,
            Self::HostnameMalformed | Self::ResponseRejected | Self::WaitUnbounded => {
                FaultKind::InvalidBytecode
            }
            Self::Hal => FaultKind::Hal,
        }
    }

    /// For a cause that is a range of one operand: whether `value` is inside
    /// it, on a board with `pin_count` pins. `None` for every other cause,
    /// which no operand value alone decides.
    pub const fn admits(self, value: u32, pin_count: u16) -> Option<bool> {
        match self {
            Self::GpioModeOutOfRange => Some(gpio_mode_is_valid(value)),
            Self::LengthAboveBuffer => Some(read_length_fits(value)),
            Self::ResponseLengthOutOfRange => Some(dns_response_length_fits(value)),
            Self::PinOutOfRange => Some(pin_exists(value, pin_count)),
            Self::ResourceUnavailable
            | Self::PinOwned
            | Self::HandleNotLive
            | Self::HostnameMalformed
            | Self::QueryTooLong
            | Self::ResponseRejected
            | Self::WaitUnbounded
            | Self::Hal => None,
        }
    }
}

/// One value-dependent fault of a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fault {
    pub cause: FaultCause,
    /// How many operands are off the stack when it is raised.
    pub popped: u8,
    /// For a range fault, which operand (pop order) holds the number
    /// [`FaultCause::admits`] tests.
    pub operand: Option<u8>,
}

impl Fault {
    pub const fn new(cause: FaultCause, popped: u8) -> Self {
        Self {
            cause,
            popped,
            operand: None,
        }
    }

    /// The same fault, decided by operand `operand`.
    pub const fn on(self, operand: u8) -> Self {
        Self {
            operand: Some(operand),
            ..self
        }
    }
}

/// What a successful call pushes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallResult {
    /// A value of this type.
    Value(TypeSet),
    /// A new handle of this kind.
    Handle(HandleKind),
}

/// The row of one capability.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CallSignature {
    pub id: u16,
    pub name: &'static str,
    /// Accepted type sets, in pop order.
    pub operands: &'static [TypeSet],
    pub result: Option<CallResult>,
    /// Value faults, in the order they are tested.
    pub faults: &'static [Fault],
    /// The kind the handle operand must be, for a call that takes one.
    pub handle: Option<HandleKind>,
    /// A successful call closes its handle operand, and no other entry. A
    /// failed one leaves it open.
    pub closes_handle: bool,
    /// The call never waits, so its return is not a budget check point.
    pub returns_at_once: bool,
}

/// Declare the capability rows once. A row reads
///
/// ```text
///   CAP_GPIO_WRITE => "gpio.write" {
///       pops:    [BOOL, HANDLE],   accepted sets, top of stack first
///       pushes:  None,             what success leaves
///       faults:  [HandleNotLive => 2, Hal => 2],   cause => operands popped
///                (a range fault names its operand: `LengthAboveBuffer(0) => 1`)
///       handle:  Some(..Gpio),     the kind the handle operand must be
///       closes:  false,            closes that handle
///       at_once: true,             never waits
///   }
/// ```
///
/// From the rows come the list ([`CALLS`]), the lookup by id
/// ([`call_signature`]) and the validator's stack effect. The stack effect is
/// evaluated at compile time, so the validator on a board carries two small
/// numbers per capability and none of the rows. Two rows with one id are an
/// unreachable pattern, which the build's lints refuse.
macro_rules! calls {
    ($(
        $id:ident => $name:literal {
            pops: [$($pop:ident),*],
            pushes: $push:expr,
            faults: [$($cause:ident $(($operand:literal))? => $popped:literal),*$(,)?],
            handle: $handle:expr,
            closes: $closes:literal,
            at_once: $at_once:literal,
        }
    )*) => {
        /// Every capability's row, one per call id.
        pub const CALLS: &[CallSignature] = &[$(
            CallSignature {
                id: $id,
                name: $name,
                operands: &[$(TypeSet::$pop),*],
                result: $push,
                faults: &[$(Fault::new(FaultCause::$cause, $popped)$(.on($operand))?),*],
                handle: $handle,
                closes_handle: $closes,
                returns_at_once: $at_once,
            }
        ),*];

        /// The row of capability `id`, or `None` for an id no capability has.
        pub const fn call_signature(id: u16) -> Option<&'static CallSignature> {
            match id {
                $(
                    $id => {
                        const ROW: &CallSignature = &CallSignature {
                            id: $id,
                            name: $name,
                            operands: &[$(TypeSet::$pop),*],
                            result: $push,
                            faults: &[$(Fault::new(FaultCause::$cause, $popped)$(.on($operand))?),*],
                            handle: $handle,
                            closes_handle: $closes,
                            returns_at_once: $at_once,
                        };
                        Some(ROW)
                    }
                )*
                _ => None,
            }
        }

        /// `(pops, pushes)` of capability `id`.
        pub(crate) const fn call_stack_effect(id: u16) -> Option<(i16, i16)> {
            match id {
                $(
                    $id => {
                        const EFFECT: (i16, i16) = {
                            let pops: &[TypeSet] = &[$(TypeSet::$pop),*];
                            let push: Option<CallResult> = $push;
                            (pops.len() as i16, push.is_some() as i16)
                        };
                        Some(EFFECT)
                    }
                )*
                _ => None,
            }
        }
    };
}

calls! {
    // Pops the mode, then the pin. A mode above 3 is refused with the pin still on the stack.
    CAP_GPIO_OPEN => "gpio.open" {
        pops: [U8, SHORT],
        pushes: Some(CallResult::Handle(HandleKind::Gpio)),
        faults: [GpioModeOutOfRange(0) => 1, ResourceUnavailable => 2, Hal => 2],
        handle: None,
        closes: false,
        at_once: true,
    }
    CAP_GPIO_WRITE => "gpio.write" {
        pops: [BOOL, HANDLE],
        pushes: None,
        faults: [HandleNotLive => 2, Hal => 2],
        handle: Some(HandleKind::Gpio),
        closes: false,
        at_once: true,
    }
    CAP_GPIO_READ => "gpio.read" {
        pops: [HANDLE],
        pushes: Some(CallResult::Value(TypeSet::BOOL)),
        faults: [HandleNotLive => 1, Hal => 1],
        handle: Some(HandleKind::Gpio),
        closes: false,
        at_once: true,
    }
    CAP_GPIO_CLOSE => "gpio.close" {
        pops: [HANDLE],
        pushes: None,
        faults: [HandleNotLive => 1, Hal => 1],
        handle: Some(HandleKind::Gpio),
        closes: true,
        at_once: true,
    }
    CAP_TIME_SLEEP_MS => "time.sleep_ms" {
        pops: [SHORT],
        pushes: None,
        faults: [Hal => 1],
        handle: None,
        closes: false,
        at_once: false,
    }
    CAP_TIME_NOW_MS => "time.now_ms" {
        pops: [],
        pushes: Some(CallResult::Value(TypeSet::U32)),
        faults: [],
        handle: None,
        closes: false,
        at_once: true,
    }
    // Pops the duty, then the pin.
    CAP_PWM_WRITE => "pwm.write" {
        pops: [SHORT, SHORT],
        pushes: None,
        faults: [PinOutOfRange(1) => 2, PinOwned => 2, Hal => 2],
        handle: None,
        closes: false,
        at_once: false,
    }
    CAP_ADC_READ => "adc.read" {
        pops: [SHORT],
        pushes: Some(CallResult::Value(TypeSet::U16)),
        faults: [PinOwned => 1, Hal => 1],
        handle: None,
        closes: false,
        at_once: false,
    }
    // Pops the sample, then the pin.
    CAP_DAC_WRITE_U12 => "dac.write_u12" {
        pops: [SHORT, SHORT],
        pushes: None,
        faults: [PinOutOfRange(1) => 2, PinOwned => 2, Hal => 2],
        handle: None,
        closes: false,
        at_once: false,
    }
    CAP_I2C_OPEN => "i2c.open" {
        pops: [SHORT],
        pushes: Some(CallResult::Handle(HandleKind::I2c)),
        faults: [ResourceUnavailable => 1, Hal => 1],
        handle: None,
        closes: false,
        at_once: false,
    }
    // Pops the byte, the address, the handle.
    CAP_I2C_WRITE_U8 => "i2c.write_u8" {
        pops: [U8, SHORT, HANDLE],
        pushes: None,
        faults: [HandleNotLive => 3, Hal => 3],
        handle: Some(HandleKind::I2c),
        closes: false,
        at_once: false,
    }
    CAP_I2C_READ_U8 => "i2c.read_u8" {
        pops: [SHORT, HANDLE],
        pushes: Some(CallResult::Value(TypeSet::U8)),
        faults: [HandleNotLive => 2, Hal => 2],
        handle: Some(HandleKind::I2c),
        closes: false,
        at_once: false,
    }
    CAP_I2C_WRITE => "i2c.write" {
        pops: [BYTES, SHORT, HANDLE],
        pushes: None,
        faults: [HandleNotLive => 3, Hal => 3],
        handle: Some(HandleKind::I2c),
        closes: false,
        at_once: false,
    }
    // The length is tested as soon as it is popped.
    CAP_I2C_READ => "i2c.read" {
        pops: [U8, SHORT, HANDLE],
        pushes: Some(CallResult::Value(TypeSet::BYTES)),
        faults: [LengthAboveBuffer(0) => 1, HandleNotLive => 3, Hal => 3],
        handle: Some(HandleKind::I2c),
        closes: false,
        at_once: false,
    }
    CAP_I2C_TRANSFER => "i2c.transfer" {
        pops: [U8, BYTES, SHORT, HANDLE],
        pushes: Some(CallResult::Value(TypeSet::BYTES)),
        faults: [LengthAboveBuffer(0) => 1, HandleNotLive => 4, Hal => 4],
        handle: Some(HandleKind::I2c),
        closes: false,
        at_once: false,
    }
    CAP_SPI_OPEN => "spi.open" {
        pops: [SHORT],
        pushes: Some(CallResult::Handle(HandleKind::Spi)),
        faults: [ResourceUnavailable => 1, Hal => 1],
        handle: None,
        closes: false,
        at_once: false,
    }
    // Pops the read length, the bytes, the chip-select pin, the handle.
    CAP_SPI_TRANSFER => "spi.transfer" {
        pops: [U8, BYTES, SHORT, HANDLE],
        pushes: Some(CallResult::Value(TypeSet::BYTES)),
        faults: [LengthAboveBuffer(0) => 1, HandleNotLive => 4, PinOwned => 4, Hal => 4],
        handle: Some(HandleKind::Spi),
        closes: false,
        at_once: false,
    }
    CAP_UART_OPEN => "uart.open" {
        pops: [SHORT],
        pushes: Some(CallResult::Handle(HandleKind::Uart)),
        faults: [ResourceUnavailable => 1, Hal => 1],
        handle: None,
        closes: false,
        at_once: false,
    }
    CAP_UART_WRITE => "uart.write" {
        pops: [U8, HANDLE],
        pushes: None,
        faults: [HandleNotLive => 2, Hal => 2],
        handle: Some(HandleKind::Uart),
        closes: false,
        at_once: false,
    }
    CAP_UART_READ => "uart.read" {
        pops: [HANDLE],
        pushes: Some(CallResult::Value(TypeSet::U8)),
        faults: [HandleNotLive => 1, Hal => 1],
        handle: Some(HandleKind::Uart),
        closes: false,
        at_once: false,
    }
    CAP_CAN_OPEN => "can.open" {
        pops: [SHORT],
        pushes: Some(CallResult::Handle(HandleKind::Can)),
        faults: [ResourceUnavailable => 1, Hal => 1],
        handle: None,
        closes: false,
        at_once: false,
    }
    CAP_CAN_WRITE => "can.write" {
        pops: [U8, HANDLE],
        pushes: None,
        faults: [HandleNotLive => 2, Hal => 2],
        handle: Some(HandleKind::Can),
        closes: false,
        at_once: false,
    }
    CAP_CAN_READ => "can.read" {
        pops: [HANDLE],
        pushes: Some(CallResult::Value(TypeSet::U8)),
        faults: [HandleNotLive => 1, Hal => 1],
        handle: Some(HandleKind::Can),
        closes: false,
        at_once: false,
    }
    CAP_LED_MATRIX_FRAME => "led_matrix.frame" {
        pops: [INT, INT, INT],
        pushes: None,
        faults: [Hal => 3],
        handle: None,
        closes: false,
        at_once: false,
    }
    CAP_RTC_NOW => "rtc.now" {
        pops: [],
        pushes: Some(CallResult::Value(TypeSet::U32)),
        faults: [Hal => 0],
        handle: None,
        closes: false,
        at_once: false,
    }
    CAP_RTC_SET => "rtc.set" {
        pops: [INT],
        pushes: None,
        faults: [Hal => 1],
        handle: None,
        closes: false,
        at_once: false,
    }
    CAP_WATCHDOG_CONFIGURE => "watchdog.configure" {
        pops: [INT],
        pushes: None,
        faults: [Hal => 1],
        handle: None,
        closes: false,
        at_once: false,
    }
    CAP_WATCHDOG_KICK => "watchdog.kick" {
        pops: [],
        pushes: None,
        faults: [Hal => 0],
        handle: None,
        closes: false,
        at_once: false,
    }
    CAP_STORAGE_WRITE => "storage.write" {
        pops: [BYTES, SHORT, SHORT],
        pushes: None,
        faults: [Hal => 3],
        handle: None,
        closes: false,
        at_once: false,
    }
    CAP_STORAGE_READ => "storage.read" {
        pops: [U8, SHORT, SHORT],
        pushes: Some(CallResult::Value(TypeSet::BYTES)),
        faults: [LengthAboveBuffer(0) => 1, Hal => 3],
        handle: None,
        closes: false,
        at_once: false,
    }
    CAP_STORAGE_SIZE => "storage.size" {
        pops: [SHORT],
        pushes: Some(CallResult::Value(TypeSet::U32)),
        faults: [Hal => 1],
        handle: None,
        closes: false,
        at_once: false,
    }
    // Pops the remote port, the remote address, the interface.
    CAP_NETWORK_TCP_OPEN => "network.tcp.open" {
        pops: [SHORT, INT, SHORT],
        pushes: Some(CallResult::Handle(HandleKind::NetworkTcp)),
        faults: [ResourceUnavailable => 3, Hal => 3],
        handle: None,
        closes: false,
        at_once: false,
    }
    CAP_NETWORK_TCP_WRITE => "network.tcp.write" {
        pops: [U8, HANDLE],
        pushes: None,
        faults: [HandleNotLive => 2, Hal => 2],
        handle: Some(HandleKind::NetworkTcp),
        closes: false,
        at_once: false,
    }
    CAP_NETWORK_TCP_READ => "network.tcp.read" {
        pops: [HANDLE],
        pushes: Some(CallResult::Value(TypeSet::U8)),
        faults: [HandleNotLive => 1, Hal => 1],
        handle: Some(HandleKind::NetworkTcp),
        closes: false,
        at_once: false,
    }
    CAP_NETWORK_TCP_CLOSE => "network.tcp.close" {
        pops: [HANDLE],
        pushes: None,
        faults: [HandleNotLive => 1, Hal => 1],
        handle: Some(HandleKind::NetworkTcp),
        closes: true,
        at_once: false,
    }
    CAP_NETWORK_TCP_CONNECTED => "network.tcp.connected" {
        pops: [HANDLE],
        pushes: Some(CallResult::Value(TypeSet::BOOL)),
        faults: [HandleNotLive => 1, Hal => 1],
        handle: Some(HandleKind::NetworkTcp),
        closes: false,
        at_once: false,
    }
    CAP_NETWORK_TCP_AVAILABLE => "network.tcp.available" {
        pops: [HANDLE],
        pushes: Some(CallResult::Value(TypeSet::BOOL)),
        faults: [HandleNotLive => 1, Hal => 1],
        handle: Some(HandleKind::NetworkTcp),
        closes: false,
        at_once: false,
    }
    // Pops the remote port, the remote address, the interface.
    CAP_NETWORK_UDP_OPEN => "network.udp.open" {
        pops: [SHORT, INT, SHORT],
        pushes: Some(CallResult::Handle(HandleKind::NetworkUdp)),
        faults: [ResourceUnavailable => 3, Hal => 3],
        handle: None,
        closes: false,
        at_once: false,
    }
    CAP_NETWORK_UDP_WRITE => "network.udp.write" {
        pops: [U8, HANDLE],
        pushes: None,
        faults: [HandleNotLive => 2, Hal => 2],
        handle: Some(HandleKind::NetworkUdp),
        closes: false,
        at_once: false,
    }
    CAP_NETWORK_UDP_READ => "network.udp.read" {
        pops: [HANDLE],
        pushes: Some(CallResult::Value(TypeSet::U8)),
        faults: [HandleNotLive => 1, Hal => 1],
        handle: Some(HandleKind::NetworkUdp),
        closes: false,
        at_once: false,
    }
    CAP_NETWORK_UDP_CLOSE => "network.udp.close" {
        pops: [HANDLE],
        pushes: None,
        faults: [HandleNotLive => 1, Hal => 1],
        handle: Some(HandleKind::NetworkUdp),
        closes: true,
        at_once: false,
    }
    CAP_NETWORK_UDP_AVAILABLE => "network.udp.available" {
        pops: [HANDLE],
        pushes: Some(CallResult::Value(TypeSet::BOOL)),
        faults: [HandleNotLive => 1, Hal => 1],
        handle: Some(HandleKind::NetworkUdp),
        closes: false,
        at_once: false,
    }
    CAP_NETWORK_UDP_WRITE_BYTES => "network.udp.write_bytes" {
        pops: [BYTES, HANDLE],
        pushes: None,
        faults: [HandleNotLive => 2, Hal => 2],
        handle: Some(HandleKind::NetworkUdp),
        closes: false,
        at_once: false,
    }
    CAP_NETWORK_UDP_READ_BYTES => "network.udp.read_bytes" {
        pops: [U8, HANDLE],
        pushes: Some(CallResult::Value(TypeSet::BYTES)),
        faults: [LengthAboveBuffer(0) => 1, HandleNotLive => 2, Hal => 2],
        handle: Some(HandleKind::NetworkUdp),
        closes: false,
        at_once: false,
    }
    // Pops the passphrase, the SSID, the interface.
    CAP_NETWORK_WIFI_ASSOCIATE => "network.wifi.associate" {
        pops: [BYTES, BYTES, SHORT],
        pushes: Some(CallResult::Value(TypeSet::U8)),
        faults: [Hal => 3],
        handle: None,
        closes: false,
        at_once: false,
    }
    CAP_NETWORK_WIFI_DISCONNECT => "network.wifi.disconnect" {
        pops: [SHORT],
        pushes: None,
        faults: [Hal => 1],
        handle: None,
        closes: false,
        at_once: false,
    }
    CAP_NETWORK_WIFI_STATUS => "network.wifi.status" {
        pops: [SHORT],
        pushes: Some(CallResult::Value(TypeSet::U8)),
        faults: [Hal => 1],
        handle: None,
        closes: false,
        at_once: false,
    }
    CAP_NETWORK_DNS_RESOLVE => "network.dns.resolve" {
        pops: [BYTES, SHORT],
        pushes: Some(CallResult::Value(TypeSet::U32)),
        faults: [Hal => 2],
        handle: None,
        closes: false,
        at_once: false,
    }
    CAP_NETWORK_DNS_SET_SERVER => "network.dns.set_server" {
        pops: [INT, SHORT],
        pushes: None,
        faults: [Hal => 2],
        handle: None,
        closes: false,
        at_once: false,
    }
    // HostnameMalformed against QueryTooLong: whichever the encoder meets
    // first in the hostname (module doc, "Two kinds of fault").
    CAP_NETWORK_DNS_QUERY => "network.dns.query" {
        pops: [BYTES, SHORT],
        pushes: Some(CallResult::Value(TypeSet::BYTES)),
        faults: [HostnameMalformed => 2, QueryTooLong => 2],
        handle: None,
        closes: false,
        at_once: false,
    }
    CAP_NETWORK_DNS_RESPONSE_IPV4 => "network.dns.response_ipv4" {
        pops: [BYTES, SHORT],
        pushes: Some(CallResult::Value(TypeSet::U32)),
        faults: [ResponseRejected => 2],
        handle: None,
        closes: false,
        at_once: false,
    }
    // Pops the response length, hostname, transaction id, resolver, interface.
    // HostnameMalformed against QueryTooLong: whichever the encoder meets
    // first in the hostname (module doc, "Two kinds of fault").
    CAP_NETWORK_DNS_EXCHANGE_UDP => "network.dns.exchange_udp" {
        pops: [U8, BYTES, SHORT, INT, SHORT],
        pushes: Some(CallResult::Value(TypeSet::BYTES)),
        faults: [
            ResponseLengthOutOfRange(0) => 5,
            HostnameMalformed => 5,
            QueryTooLong => 5,
            Hal => 5,
        ],
        handle: None,
        closes: false,
        at_once: false,
    }
    // Pops the backoff and attempts, then `exchange_udp`'s five.
    // HostnameMalformed against QueryTooLong: whichever the encoder meets
    // first in the hostname (module doc, "Two kinds of fault").
    CAP_NETWORK_DNS_EXCHANGE_UDP_RETRY => "network.dns.exchange_udp_retry" {
        pops: [SHORT, U8, U8, BYTES, SHORT, INT, SHORT],
        pushes: Some(CallResult::Value(TypeSet::BYTES)),
        faults: [
            WaitUnbounded => 7,
            ResponseLengthOutOfRange(2) => 7,
            HostnameMalformed => 7,
            QueryTooLong => 7,
            Hal => 7,
        ],
        handle: None,
        closes: false,
        at_once: false,
    }
    // As `exchange_udp_retry`, with a fallback resolver popped before the primary.
    // HostnameMalformed against QueryTooLong: whichever the encoder meets
    // first in the hostname (module doc, "Two kinds of fault").
    CAP_NETWORK_DNS_EXCHANGE_UDP_FALLBACK => "network.dns.exchange_udp_fallback" {
        pops: [SHORT, U8, U8, BYTES, SHORT, INT, INT, SHORT],
        pushes: Some(CallResult::Value(TypeSet::BYTES)),
        faults: [
            WaitUnbounded => 8,
            ResponseLengthOutOfRange(2) => 8,
            HostnameMalformed => 8,
            QueryTooLong => 8,
            Hal => 8,
        ],
        handle: None,
        closes: false,
        at_once: false,
    }
}

/// Where a value an instruction pushes comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Output {
    /// A new value of this type.
    Of(TypeSet),
    /// A copy of operand `n` (pop order), type and value.
    Operand(u8),
    /// The local the instruction names: any type, `unit` if never assigned.
    Local,
}

/// How an instruction uses the stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstructionEffect {
    Stack {
        /// Accepted type sets, in pop order.
        operands: &'static [TypeSet],
        /// Pushed values, in push order: the last one ends on top.
        results: &'static [Output],
    },
    /// `CALL_U8` and `CALL_U16`: the row is the capability's
    /// ([`call_signature`]).
    Call,
}

/// The row of one instruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstructionSignature {
    pub name: &'static str,
    /// The instruction with zero immediates, so tools can walk the table.
    pub example: Op,
    pub effect: InstructionEffect,
}

/// As `calls!`, for the instruction set. The `match` over [`Op`] has no
/// wildcard, so an instruction added without a row does not compile.
macro_rules! instructions {
    ($(
        $pattern:pat => $example:expr, $name:literal, $effect:expr;
    )*) => {
        /// Every instruction's row, one per [`Op`] variant.
        pub const INSTRUCTIONS: &[InstructionSignature] = &[$(
            InstructionSignature { name: $name, example: $example, effect: $effect }
        ),*];

        /// The row of `op`.
        pub const fn instruction_signature(op: Op) -> &'static InstructionSignature {
            match op {
                $(
                    $pattern => &InstructionSignature {
                        name: $name,
                        example: $example,
                        effect: $effect,
                    },
                )*
            }
        }

        /// `(pops, pushes)` of a non-call instruction; `None` for a call.
        pub(crate) const fn instruction_stack_effect(op: Op) -> Option<(i16, i16)> {
            match op {
                $(
                    $pattern => {
                        const EFFECT: Option<(i16, i16)> = match $effect {
                            InstructionEffect::Stack { operands, results } => {
                                Some((operands.len() as i16, results.len() as i16))
                            }
                            InstructionEffect::Call => None,
                        };
                        EFFECT
                    }
                )*
            }
        }
    };
}

/// An instruction's effect, written `[pops] => [pushes]`.
macro_rules! stack {
    ([$($pop:expr),*] => [$($push:expr),*]) => {
        InstructionEffect::Stack {
            operands: &[$($pop),*],
            results: &[$($push),*],
        }
    };
}

const ANY: TypeSet = TypeSet::ANY;
const BOOL: TypeSet = TypeSet::BOOL;
const INT: TypeSet = TypeSet::INT;

/// Two integers in, one `u32` out: the arithmetic and bit operations. They
/// wrap, so they have no value faults.
const BINARY: InstructionEffect = stack!([INT, INT] => [Output::Of(TypeSet::U32)]);
/// Two integers in, one `bool` out.
const COMPARE: InstructionEffect = stack!([INT, INT] => [Output::Of(BOOL)]);

instructions! {
    Op::Halt => Op::Halt, "HALT", stack!([] => []);
    Op::Nop => Op::Nop, "NOP", stack!([] => []);
    Op::PushFalse => Op::PushFalse, "PUSH_FALSE", stack!([] => [Output::Of(BOOL)]);
    Op::PushTrue => Op::PushTrue, "PUSH_TRUE", stack!([] => [Output::Of(BOOL)]);
    Op::PushU8(_) => Op::PushU8(0), "PUSH_U8", stack!([] => [Output::Of(TypeSet::U8)]);
    Op::PushU16(_) => Op::PushU16(0), "PUSH_U16", stack!([] => [Output::Of(TypeSet::U16)]);
    Op::PushU32(_) => Op::PushU32(0), "PUSH_U32", stack!([] => [Output::Of(TypeSet::U32)]);
    Op::PushI16(_) => Op::PushI16(0), "PUSH_I16", stack!([] => [Output::Of(TypeSet::I16)]);
    Op::PushBytes { .. } => Op::PushBytes { offset: 0, len: 0 }, "PUSH_BYTES",
        stack!([] => [Output::Of(TypeSet::BYTES)]);
    // `DUP` and `OVER` read their operands without popping them; written as
    // pop-then-push-back, the effect on the stack is the same.
    Op::Dup => Op::Dup, "DUP", stack!([ANY] => [Output::Operand(0), Output::Operand(0)]);
    Op::Drop => Op::Drop, "DROP", stack!([ANY] => []);
    Op::Swap => Op::Swap, "SWAP", stack!([ANY, ANY] => [Output::Operand(0), Output::Operand(1)]);
    Op::Over => Op::Over, "OVER",
        stack!([ANY, ANY] => [Output::Operand(1), Output::Operand(0), Output::Operand(1)]);
    Op::JumpS8(_) => Op::JumpS8(0), "JUMP_S8", stack!([] => []);
    Op::JumpIfFalseS8(_) => Op::JumpIfFalseS8(0), "JUMP_IF_FALSE_S8", stack!([BOOL] => []);
    Op::JumpIfTrueS8(_) => Op::JumpIfTrueS8(0), "JUMP_IF_TRUE_S8", stack!([BOOL] => []);
    Op::CallU8(_) => Op::CallU8(0), "CALL_U8", InstructionEffect::Call;
    Op::CallU16(_) => Op::CallU16(0), "CALL_U16", InstructionEffect::Call;
    Op::ReturnTop => Op::ReturnTop, "RETURN_TOP", stack!([ANY] => []);
    Op::LocalGet(_) => Op::LocalGet(0), "LOCAL_GET", stack!([] => [Output::Local]);
    Op::LocalSet(_) => Op::LocalSet(0), "LOCAL_SET", stack!([ANY] => []);
    Op::AddU32 => Op::AddU32, "ADD_U32", BINARY;
    Op::SubU32 => Op::SubU32, "SUB_U32", BINARY;
    Op::MulU32 => Op::MulU32, "MUL_U32", BINARY;
    Op::AndU32 => Op::AndU32, "AND_U32", BINARY;
    Op::OrU32 => Op::OrU32, "OR_U32", BINARY;
    Op::XorU32 => Op::XorU32, "XOR_U32", BINARY;
    Op::ShlU32 => Op::ShlU32, "SHL_U32", BINARY;
    Op::ShrU32 => Op::ShrU32, "SHR_U32", BINARY;
    Op::EqU32 => Op::EqU32, "EQ_U32", COMPARE;
    Op::LtU32 => Op::LtU32, "LT_U32", COMPARE;
    Op::NezU32 => Op::NezU32, "NEZ_U32", stack!([INT] => [Output::Of(BOOL)]);
    Op::BoolToU32 => Op::BoolToU32, "BOOL_TO_U32", stack!([BOOL] => [Output::Of(TypeSet::U32)]);
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use std::vec::Vec;

    #[test]
    fn type_sets_are_bit_sets() {
        assert!(TypeSet::INT.contains(TypeSet::SHORT));
        assert!(!TypeSet::SHORT.contains(TypeSet::INT));
        assert_eq!(
            TypeSet::INT.members().collect::<Vec<_>>(),
            [TypeSet::U8, TypeSet::U16, TypeSet::U32]
        );
        assert_eq!(TypeSet::ANY.members().count(), 8);
    }

    #[test]
    fn there_is_one_row_per_instruction_and_each_finds_itself() {
        assert_eq!(INSTRUCTIONS.len(), 33);
        for (index, row) in INSTRUCTIONS.iter().enumerate() {
            assert_eq!(instruction_signature(row.example), row, "{}", row.name);
            // No two rows are one instruction: each has its own opcode.
            let mut first = [0; 8];
            encode_op(row.example, &mut first).expect("encodes");
            for other in &INSTRUCTIONS[index + 1..] {
                let mut second = [0; 8];
                encode_op(other.example, &mut second).expect("encodes");
                assert_ne!(first[0], second[0], "{} and {}", row.name, other.name);
            }
        }
    }

    /// The lookup by id and the list are the same rows, and between them they
    /// cover exactly the ids a fully equipped board supports.
    #[test]
    fn the_capability_rows_are_the_capabilities() {
        let all = FeatureSet::blink_mvp()
            .with(Feature::Pwm)
            .with(Feature::Adc)
            .with(Feature::Dac)
            .with(Feature::I2c)
            .with(Feature::Spi)
            .with(Feature::Uart)
            .with(Feature::LedMatrix)
            .with(Feature::Can)
            .with(Feature::Rtc)
            .with(Feature::Watchdog)
            .with(Feature::Storage)
            .with(Feature::Tcp)
            .with(Feature::Udp)
            .with(Feature::Wifi)
            .with(Feature::Dns);
        assert_eq!(CALLS.len(), 54);
        for row in CALLS {
            assert_eq!(call_signature(row.id), Some(row), "{}", row.name);
        }
        for id in 0..=u16::MAX {
            let listed = CALLS.iter().filter(|row| row.id == id).count();
            assert_eq!(listed, usize::from(all.supports_call(id)), "id {id:#x}");
            assert_eq!(listed == 1, call_signature(id).is_some(), "id {id:#x}");
        }
    }

    /// The validator's `stack_effect` is the table's operand and result
    /// counts; an id with no row has none.
    #[test]
    fn the_validator_takes_its_stack_effects_from_the_table() {
        for row in INSTRUCTIONS {
            let InstructionEffect::Stack { operands, results } = row.effect else {
                continue;
            };
            let effect = (operands.len() as i16, results.len() as i16);
            assert_eq!(stack_effect(row.example), effect, "{}", row.name);
        }
        for id in 0..=u16::MAX {
            let effect = call_signature(id).map_or((0, 0), |row| {
                (row.operands.len() as i16, i16::from(row.result.is_some()))
            });
            assert_eq!(stack_effect(Op::CallU16(id)), effect, "id {id:#x}");
            if let Ok(short) = u8::try_from(id) {
                assert_eq!(stack_effect(Op::CallU8(short)), effect, "id {id:#x}");
            }
        }
    }

    /// Each cause is reported as one error kind, and two faults are built from
    /// the same parts the rows use.
    #[test]
    fn every_cause_is_reported_as_its_kind() {
        use FaultCause as C;
        use FaultKind as K;
        for (cause, kind) in [
            (C::GpioModeOutOfRange, K::TypeMismatch),
            (C::LengthAboveBuffer, K::ByteBufferTooLarge),
            (C::ResourceUnavailable, K::ResourceBusy),
            (C::PinOwned, K::ResourceBusy),
            (C::PinOutOfRange, K::InvalidPin),
            (C::HandleNotLive, K::HandleNotFound),
            (C::ResponseLengthOutOfRange, K::ByteBufferTooLarge),
            (C::HostnameMalformed, K::InvalidBytecode),
            (C::QueryTooLong, K::ByteBufferTooLarge),
            (C::ResponseRejected, K::InvalidBytecode),
            (C::WaitUnbounded, K::InvalidBytecode),
            (C::Hal, K::Hal),
        ] {
            assert_eq!(cause.kind(), kind, "{cause:?}");
            let plain = Fault {
                cause,
                popped: 2,
                operand: None,
            };
            assert_eq!(Fault::new(cause, 2), plain);
            assert_eq!(Fault::new(cause, 2).on(1).operand, Some(1));
        }
        let either = TypeSet::BOOL.union(TypeSet::I16);
        assert_eq!(
            either.members().collect::<Vec<_>>(),
            [TypeSet::BOOL, TypeSet::I16]
        );
    }

    #[test]
    fn the_ranges_end_where_they_say() {
        for (cause, last_in, first_out) in [
            (FaultCause::GpioModeOutOfRange, 3, 4),
            (FaultCause::LengthAboveBuffer, 32, 33),
            (FaultCause::ResponseLengthOutOfRange, 32, 33),
            (FaultCause::PinOutOfRange, 63, 64),
        ] {
            assert_eq!(cause.admits(last_in, 64), Some(true), "{cause:?}");
            assert_eq!(cause.admits(first_out, 64), Some(false), "{cause:?}");
        }
        assert_eq!(
            FaultCause::ResponseLengthOutOfRange.admits(0, 0),
            Some(false)
        );
        assert_eq!(FaultCause::LengthAboveBuffer.admits(0, 0), Some(true));
        assert_eq!(FaultCause::Hal.admits(0, 0), None);
    }

    /// Internal consistency of every row, whatever the interpreter does.
    #[test]
    fn every_row_is_consistent() {
        for row in CALLS {
            // One handle operand exactly when the row names a kind: a close
            // and the handle test have no way to say which of two.
            let handles = row
                .operands
                .iter()
                .filter(|&&set| set == TypeSet::HANDLE)
                .count();
            assert_eq!(handles, usize::from(row.handle.is_some()), "{}", row.name);
            let takes_handle = handles == 1;
            assert_eq!(
                row.faults
                    .iter()
                    .any(|fault| fault.cause == FaultCause::HandleNotLive),
                takes_handle,
                "{}",
                row.name
            );
            assert!(!row.closes_handle || takes_handle, "{}", row.name);
            let mut before = 0;
            for fault in row.faults {
                assert!(
                    usize::from(fault.popped) <= row.operands.len(),
                    "{}",
                    row.name
                );
                assert!(fault.popped >= before, "{}: test order", row.name);
                // Exactly the range causes name an operand, and it is one of
                // those popped by then.
                assert_eq!(
                    fault.operand.is_some(),
                    fault.cause.admits(0, 0).is_some(),
                    "{}: {fault:?}",
                    row.name
                );
                if let Some(operand) = fault.operand {
                    assert!(operand < fault.popped, "{}: {fault:?}", row.name);
                }
                before = fault.popped;
            }
        }
    }
}
