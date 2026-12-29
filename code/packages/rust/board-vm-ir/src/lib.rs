#![no_std]

use core::convert::TryFrom;

/// The feature registry, the call-to-bit map and the feature set (BVM22).
pub mod features;

pub const MODULE_MAGIC: [u8; 4] = *b"BVM1";
pub const MODULE_VERSION: u8 = 1;
pub const MAX_BYTE_BUFFER_LEN: usize = 32;

/// The most one capability call may sleep, in milliseconds: what one
/// `time.sleep_ms` can, whose argument is a `u16`.
///
/// A capability call is the unit an instruction budget cannot cut: the
/// runtime's check point is after the call returns (BVM03, "Instruction
/// Budget"). So a call that sleeps inside itself must not be able to sleep
/// longer than the one call that exists for sleeping, or "a slice makes at
/// most one waiting call" would bound nothing.
pub const MAX_CALL_SLEEP_MS: u32 = u16::MAX as u32;

/// The most DNS exchanges one capability call may make, over all its
/// attempts and both of its resolvers.
///
/// Each exchange is an open, a write, a read and a close on the board, and
/// the read waits for as long as the board's HAL lets it. The runtime cannot
/// see that timeout, so the number of exchanges is bounded instead: a call
/// waits for at most this many HAL read timeouts.
pub const MAX_DNS_EXCHANGES_PER_CALL: u32 = 8;

/// May a retrying DNS exchange call with these arguments be made?
///
/// `network.dns.exchange_udp_retry` (`resolvers` = 1) and
/// `network.dns.exchange_udp_fallback` (`resolvers` = 2) loop and sleep
/// inside one call, with the attempt count and the backoff taken from the
/// program's stack. Unchecked, 255 attempts 65,535 ms apart are 4.6 hours in
/// one call (9.3 with a fallback resolver), and a resolver that never
/// answers is all it takes.
///
/// ```text
///   exchanges = attempts * resolvers
///   sleeps    = exchanges - 1                 (one between any two exchanges)
///
///   refused when   attempts  = 0
///             or   resolvers = 0
///             or   exchanges > MAX_DNS_EXCHANGES_PER_CALL
///             or   sleeps * backoff_ms > MAX_CALL_SLEEP_MS
/// ```
///
/// | attempts | resolvers | backoff_ms | exchanges | total sleep | |
/// |----------|-----------|------------|-----------|-------------|---|
/// | 8        | 1         | 9,362      | 8         | 65,534      | accepted |
/// | 8        | 1         | 9,363      | 8         | 65,541      | refused |
/// | 9        | 1         | 0          | 9         | 0           | refused |
/// | 2        | 1         | 65,535     | 2         | 65,535      | accepted |
/// | 2        | 2         | 21,845     | 4         | 65,535      | accepted |
/// | 2        | 2         | 21,846     | 4         | 65,538      | refused |
/// | 5        | 2         | 0          | 10        | 0           | refused |
///
/// The sleeps counted are the most the call can make, whether or not a run
/// will make them: the answer depends only on the arguments, so a program is
/// refused the same way on a healthy network as on a dead one.
///
/// This is the one definition of the rule. The runtime applies it when the
/// call executes; the host's program writers apply it when they write the
/// call, so that a host does not emit what a board will refuse.
pub const fn dns_call_wait_is_bounded(attempts: u8, resolvers: u8, backoff_ms: u16) -> bool {
    // At most 255 * 255: far inside a u32.
    let exchanges = attempts as u32 * resolvers as u32;
    if exchanges == 0 || exchanges > MAX_DNS_EXCHANGES_PER_CALL {
        return false;
    }
    // At most 7 * 65,535.
    (exchanges - 1) * backoff_ms as u32 <= MAX_CALL_SLEEP_MS
}
/// Number of local slots a run owns (`LOCAL_GET`/`LOCAL_SET` index range).
///
/// Eight slots hold a loop counter, a few pieces of state and the handles of a
/// small program. Fixing the count keeps the runtime's memory static: the
/// interpreter reserves exactly this many values, whatever the module says.
pub const MAX_LOCALS: usize = 8;

pub const FLAG_PROGRAM_MAY_RUN_FOREVER: u8 = 0b0000_0001;
pub const FLAG_PROGRAM_USES_EVENTS: u8 = 0b0000_0010;
pub const FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES: u8 = 0b0000_0100;
const KNOWN_MODULE_FLAGS: u8 = FLAG_PROGRAM_MAY_RUN_FOREVER
    | FLAG_PROGRAM_USES_EVENTS
    | FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES;

pub const CAP_GPIO_OPEN: u16 = 0x01;
pub const CAP_GPIO_WRITE: u16 = 0x02;
pub const CAP_GPIO_READ: u16 = 0x03;
pub const CAP_GPIO_CLOSE: u16 = 0x04;
pub const CAP_TIME_SLEEP_MS: u16 = 0x10;
pub const CAP_TIME_NOW_MS: u16 = 0x11;
pub const CAP_PWM_WRITE: u16 = 0x20;
pub const CAP_ADC_READ: u16 = 0x21;
pub const CAP_DAC_WRITE_U12: u16 = 0x22;
pub const CAP_I2C_OPEN: u16 = 0x23;
pub const CAP_I2C_WRITE_U8: u16 = 0x24;
pub const CAP_I2C_READ_U8: u16 = 0x25;
pub const CAP_I2C_WRITE: u16 = 0x26;
pub const CAP_I2C_READ: u16 = 0x27;
pub const CAP_I2C_TRANSFER: u16 = 0x28;
pub const CAP_SPI_OPEN: u16 = 0x29;
pub const CAP_SPI_TRANSFER: u16 = 0x2A;
pub const CAP_UART_OPEN: u16 = 0x2B;
pub const CAP_UART_WRITE: u16 = 0x2C;
pub const CAP_UART_READ: u16 = 0x2D;
pub const CAP_LED_MATRIX_FRAME: u16 = 0x30;
pub const CAP_CAN_OPEN: u16 = 0x31;
pub const CAP_CAN_WRITE: u16 = 0x32;
pub const CAP_CAN_READ: u16 = 0x33;
pub const CAP_RTC_NOW: u16 = 0x34;
pub const CAP_RTC_SET: u16 = 0x35;
pub const CAP_WATCHDOG_CONFIGURE: u16 = 0x36;
pub const CAP_WATCHDOG_KICK: u16 = 0x37;
pub const CAP_STORAGE_WRITE: u16 = 0x38;
pub const CAP_STORAGE_READ: u16 = 0x39;
pub const CAP_NETWORK_TCP_OPEN: u16 = 0x3A;
pub const CAP_NETWORK_TCP_WRITE: u16 = 0x3B;
pub const CAP_NETWORK_TCP_READ: u16 = 0x3C;
pub const CAP_NETWORK_TCP_CLOSE: u16 = 0x3D;
pub const CAP_NETWORK_UDP_OPEN: u16 = 0x3E;
pub const CAP_NETWORK_UDP_WRITE: u16 = 0x3F;
pub const CAP_NETWORK_UDP_READ: u16 = 0x40;
pub const CAP_NETWORK_UDP_CLOSE: u16 = 0x41;
pub const CAP_NETWORK_WIFI_ASSOCIATE: u16 = 0x42;
pub const CAP_NETWORK_WIFI_DISCONNECT: u16 = 0x43;
pub const CAP_NETWORK_WIFI_STATUS: u16 = 0x44;
pub const CAP_NETWORK_DNS_RESOLVE: u16 = 0x45;
pub const CAP_NETWORK_TCP_CONNECTED: u16 = 0x46;
pub const CAP_NETWORK_UDP_AVAILABLE: u16 = 0x47;
pub const CAP_NETWORK_DNS_SET_SERVER: u16 = 0x48;
pub const CAP_NETWORK_TCP_AVAILABLE: u16 = 0x49;
pub const CAP_NETWORK_DNS_QUERY: u16 = 0x4A;
pub const CAP_NETWORK_DNS_RESPONSE_IPV4: u16 = 0x4B;
pub const CAP_NETWORK_UDP_WRITE_BYTES: u16 = 0x4C;
pub const CAP_NETWORK_UDP_READ_BYTES: u16 = 0x4D;
pub const CAP_NETWORK_DNS_EXCHANGE_UDP: u16 = 0x4E;
pub const CAP_NETWORK_DNS_EXCHANGE_UDP_RETRY: u16 = 0x4F;
pub const CAP_NETWORK_DNS_EXCHANGE_UDP_FALLBACK: u16 = 0x50;
pub const CAP_STORAGE_SIZE: u16 = 0x51;

const CAP_GPIO_OPEN_U8: u8 = CAP_GPIO_OPEN as u8;
const CAP_GPIO_WRITE_U8: u8 = CAP_GPIO_WRITE as u8;
const CAP_GPIO_READ_U8: u8 = CAP_GPIO_READ as u8;
const CAP_GPIO_CLOSE_U8: u8 = CAP_GPIO_CLOSE as u8;
const CAP_TIME_SLEEP_MS_U8: u8 = CAP_TIME_SLEEP_MS as u8;
const CAP_TIME_NOW_MS_U8: u8 = CAP_TIME_NOW_MS as u8;
const CAP_PWM_WRITE_U8: u8 = CAP_PWM_WRITE as u8;
const CAP_ADC_READ_U8: u8 = CAP_ADC_READ as u8;
const CAP_DAC_WRITE_U12_U8: u8 = CAP_DAC_WRITE_U12 as u8;
const CAP_I2C_OPEN_U8: u8 = CAP_I2C_OPEN as u8;
const CAP_I2C_WRITE_U8_U8: u8 = CAP_I2C_WRITE_U8 as u8;
const CAP_I2C_READ_U8_U8: u8 = CAP_I2C_READ_U8 as u8;
const CAP_I2C_WRITE_CAP_U8: u8 = CAP_I2C_WRITE as u8;
const CAP_I2C_READ_CAP_U8: u8 = CAP_I2C_READ as u8;
const CAP_I2C_TRANSFER_U8: u8 = CAP_I2C_TRANSFER as u8;
const CAP_SPI_OPEN_U8: u8 = CAP_SPI_OPEN as u8;
const CAP_SPI_TRANSFER_U8: u8 = CAP_SPI_TRANSFER as u8;
const CAP_UART_OPEN_U8: u8 = CAP_UART_OPEN as u8;
const CAP_UART_WRITE_U8: u8 = CAP_UART_WRITE as u8;
const CAP_UART_READ_U8: u8 = CAP_UART_READ as u8;
const CAP_LED_MATRIX_FRAME_U8: u8 = CAP_LED_MATRIX_FRAME as u8;
const CAP_CAN_OPEN_U8: u8 = CAP_CAN_OPEN as u8;
const CAP_CAN_WRITE_U8: u8 = CAP_CAN_WRITE as u8;
const CAP_CAN_READ_U8: u8 = CAP_CAN_READ as u8;
const CAP_RTC_NOW_U8: u8 = CAP_RTC_NOW as u8;
const CAP_RTC_SET_U8: u8 = CAP_RTC_SET as u8;
const CAP_WATCHDOG_CONFIGURE_U8: u8 = CAP_WATCHDOG_CONFIGURE as u8;
const CAP_WATCHDOG_KICK_U8: u8 = CAP_WATCHDOG_KICK as u8;
const CAP_STORAGE_WRITE_U8: u8 = CAP_STORAGE_WRITE as u8;
const CAP_STORAGE_READ_U8: u8 = CAP_STORAGE_READ as u8;
const CAP_STORAGE_SIZE_U8: u8 = CAP_STORAGE_SIZE as u8;
const CAP_NETWORK_TCP_OPEN_U8: u8 = CAP_NETWORK_TCP_OPEN as u8;
const CAP_NETWORK_TCP_WRITE_U8: u8 = CAP_NETWORK_TCP_WRITE as u8;
const CAP_NETWORK_TCP_READ_U8: u8 = CAP_NETWORK_TCP_READ as u8;
const CAP_NETWORK_TCP_CLOSE_U8: u8 = CAP_NETWORK_TCP_CLOSE as u8;
const CAP_NETWORK_UDP_OPEN_U8: u8 = CAP_NETWORK_UDP_OPEN as u8;
const CAP_NETWORK_UDP_WRITE_U8: u8 = CAP_NETWORK_UDP_WRITE as u8;
const CAP_NETWORK_UDP_READ_U8: u8 = CAP_NETWORK_UDP_READ as u8;
const CAP_NETWORK_UDP_CLOSE_U8: u8 = CAP_NETWORK_UDP_CLOSE as u8;
const CAP_NETWORK_WIFI_ASSOCIATE_U8: u8 = CAP_NETWORK_WIFI_ASSOCIATE as u8;
const CAP_NETWORK_WIFI_DISCONNECT_U8: u8 = CAP_NETWORK_WIFI_DISCONNECT as u8;
const CAP_NETWORK_WIFI_STATUS_U8: u8 = CAP_NETWORK_WIFI_STATUS as u8;
const CAP_NETWORK_DNS_RESOLVE_U8: u8 = CAP_NETWORK_DNS_RESOLVE as u8;
const CAP_NETWORK_TCP_CONNECTED_U8: u8 = CAP_NETWORK_TCP_CONNECTED as u8;
const CAP_NETWORK_UDP_AVAILABLE_U8: u8 = CAP_NETWORK_UDP_AVAILABLE as u8;
const CAP_NETWORK_DNS_SET_SERVER_U8: u8 = CAP_NETWORK_DNS_SET_SERVER as u8;
const CAP_NETWORK_TCP_AVAILABLE_U8: u8 = CAP_NETWORK_TCP_AVAILABLE as u8;
const CAP_NETWORK_DNS_QUERY_U8: u8 = CAP_NETWORK_DNS_QUERY as u8;
const CAP_NETWORK_DNS_RESPONSE_IPV4_U8: u8 = CAP_NETWORK_DNS_RESPONSE_IPV4 as u8;
const CAP_NETWORK_UDP_WRITE_BYTES_U8: u8 = CAP_NETWORK_UDP_WRITE_BYTES as u8;
const CAP_NETWORK_UDP_READ_BYTES_U8: u8 = CAP_NETWORK_UDP_READ_BYTES as u8;
const CAP_NETWORK_DNS_EXCHANGE_UDP_U8: u8 = CAP_NETWORK_DNS_EXCHANGE_UDP as u8;
const CAP_NETWORK_DNS_EXCHANGE_UDP_RETRY_U8: u8 = CAP_NETWORK_DNS_EXCHANGE_UDP_RETRY as u8;
const CAP_NETWORK_DNS_EXCHANGE_UDP_FALLBACK_U8: u8 = CAP_NETWORK_DNS_EXCHANGE_UDP_FALLBACK as u8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Halt,
    Nop,
    PushFalse,
    PushTrue,
    PushU8(u8),
    PushU16(u16),
    PushU32(u32),
    PushI16(i16),
    PushBytes { offset: u16, len: u8 },
    Dup,
    Drop,
    Swap,
    Over,
    JumpS8(i8),
    JumpIfFalseS8(i8),
    JumpIfTrueS8(i8),
    CallU8(u8),
    CallU16(u16),
    ReturnTop,
    // Locals: copy a slot onto the stack, or pop the stack into a slot.
    LocalGet(u8),
    LocalSet(u8),
    // Unsigned 32-bit operations. Operands may be u8/u16/u32 and are
    // zero-extended; arithmetic wraps modulo 2^32 like `u32::wrapping_*`.
    AddU32,
    SubU32,
    MulU32,
    AndU32,
    OrU32,
    XorU32,
    ShlU32,
    ShrU32,
    // Comparisons produce `bool`, which `JUMP_IF_*` and `gpio.write` consume.
    EqU32,
    LtU32,
    NezU32,
    // `false` -> 0, `true` -> 1, so a GPIO read can feed arithmetic.
    BoolToU32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeError {
    UnexpectedEof,
    UnknownOpcode(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModuleError {
    TooShort,
    BadMagic,
    UnsupportedVersion(u8),
    ReservedFlags(u8),
    ReservedHeaderByte(u8),
    TruncatedUleb,
    LengthOutOfBounds,
    TrailingBytes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidateError {
    Decode(DecodeError),
    MaxStackIsZero,
    DeclaredStackTooLarge,
    StackUnderflow(usize),
    StackOverflow(usize),
    JumpTargetOutOfBounds(usize),
    JumpTargetNotBoundary(usize),
    ConstPoolOutOfBounds(usize),
    ByteBufferTooLarge(usize),
    UnsupportedCapability(u16),
    /// A `LOCAL_GET`/`LOCAL_SET` at this instruction names a slot at or above
    /// [`MAX_LOCALS`].
    LocalOutOfRange(usize),
    /// Two paths reach the instruction at this position with different stack
    /// depths (BVM02, "Stack depth on every path").
    StackDepthMismatch(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RequiredCapabilitiesError {
    Decode(DecodeError),
    OutputTooSmall,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Module<'a> {
    pub flags: u8,
    pub max_stack: u8,
    pub code: &'a [u8],
    pub const_pool: &'a [u8],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CapabilitySet {
    pub gpio_digital: bool,
    pub time: bool,
    pub pwm: bool,
    pub adc: bool,
    pub dac: bool,
    pub i2c: bool,
    pub spi: bool,
    pub uart: bool,
    pub led_matrix: bool,
    pub can: bool,
    pub rtc: bool,
    pub watchdog: bool,
    pub storage: bool,
    pub network_tcp: bool,
    pub network_udp: bool,
    pub network_wifi: bool,
    pub network_dns: bool,
}

impl CapabilitySet {
    pub const fn empty() -> Self {
        Self {
            gpio_digital: false,
            time: false,
            pwm: false,
            adc: false,
            dac: false,
            i2c: false,
            spi: false,
            uart: false,
            led_matrix: false,
            can: false,
            rtc: false,
            watchdog: false,
            storage: false,
            network_tcp: false,
            network_udp: false,
            network_wifi: false,
            network_dns: false,
        }
    }

    pub const fn blink_mvp() -> Self {
        Self {
            gpio_digital: true,
            time: true,
            pwm: false,
            adc: false,
            dac: false,
            i2c: false,
            spi: false,
            uart: false,
            led_matrix: false,
            can: false,
            rtc: false,
            watchdog: false,
            storage: false,
            network_tcp: false,
            network_udp: false,
            network_wifi: false,
            network_dns: false,
        }
    }

    pub const fn with_pwm(self) -> Self {
        Self { pwm: true, ..self }
    }

    pub const fn with_adc(self) -> Self {
        Self { adc: true, ..self }
    }

    pub const fn with_dac(self) -> Self {
        Self { dac: true, ..self }
    }

    pub const fn with_i2c(self) -> Self {
        Self { i2c: true, ..self }
    }

    pub const fn with_spi(self) -> Self {
        Self { spi: true, ..self }
    }

    pub const fn with_uart(self) -> Self {
        Self { uart: true, ..self }
    }

    pub const fn with_led_matrix(self) -> Self {
        Self {
            led_matrix: true,
            ..self
        }
    }

    pub const fn with_can(self) -> Self {
        Self { can: true, ..self }
    }

    pub const fn with_rtc(self) -> Self {
        Self { rtc: true, ..self }
    }

    pub const fn with_watchdog(self) -> Self {
        Self {
            watchdog: true,
            ..self
        }
    }

    pub const fn with_storage(self) -> Self {
        Self {
            storage: true,
            ..self
        }
    }

    pub const fn with_network_tcp(self) -> Self {
        Self {
            network_tcp: true,
            ..self
        }
    }

    pub const fn with_network_udp(self) -> Self {
        Self {
            network_udp: true,
            ..self
        }
    }

    pub const fn with_network_wifi(self) -> Self {
        Self {
            network_wifi: true,
            ..self
        }
    }

    pub const fn with_network_dns(self) -> Self {
        Self {
            network_dns: true,
            ..self
        }
    }

    pub const fn supports(self, capability_id: u16) -> bool {
        match capability_id {
            CAP_GPIO_OPEN | CAP_GPIO_WRITE | CAP_GPIO_READ | CAP_GPIO_CLOSE => self.gpio_digital,
            CAP_TIME_SLEEP_MS | CAP_TIME_NOW_MS => self.time,
            CAP_PWM_WRITE => self.pwm,
            CAP_ADC_READ => self.adc,
            CAP_DAC_WRITE_U12 => self.dac,
            CAP_I2C_OPEN | CAP_I2C_WRITE_U8 | CAP_I2C_READ_U8 | CAP_I2C_WRITE | CAP_I2C_READ
            | CAP_I2C_TRANSFER => self.i2c,
            CAP_SPI_OPEN | CAP_SPI_TRANSFER => self.spi,
            CAP_UART_OPEN | CAP_UART_WRITE | CAP_UART_READ => self.uart,
            CAP_LED_MATRIX_FRAME => self.led_matrix,
            CAP_CAN_OPEN | CAP_CAN_WRITE | CAP_CAN_READ => self.can,
            CAP_RTC_NOW | CAP_RTC_SET => self.rtc,
            CAP_WATCHDOG_CONFIGURE | CAP_WATCHDOG_KICK => self.watchdog,
            CAP_STORAGE_WRITE | CAP_STORAGE_READ | CAP_STORAGE_SIZE => self.storage,
            CAP_NETWORK_TCP_OPEN
            | CAP_NETWORK_TCP_WRITE
            | CAP_NETWORK_TCP_READ
            | CAP_NETWORK_TCP_CLOSE
            | CAP_NETWORK_TCP_CONNECTED
            | CAP_NETWORK_TCP_AVAILABLE => self.network_tcp,
            CAP_NETWORK_UDP_OPEN
            | CAP_NETWORK_UDP_WRITE
            | CAP_NETWORK_UDP_READ
            | CAP_NETWORK_UDP_CLOSE
            | CAP_NETWORK_UDP_AVAILABLE
            | CAP_NETWORK_UDP_WRITE_BYTES
            | CAP_NETWORK_UDP_READ_BYTES => self.network_udp,
            CAP_NETWORK_WIFI_ASSOCIATE | CAP_NETWORK_WIFI_DISCONNECT | CAP_NETWORK_WIFI_STATUS => {
                self.network_wifi
            }
            CAP_NETWORK_DNS_RESOLVE
            | CAP_NETWORK_DNS_SET_SERVER
            | CAP_NETWORK_DNS_QUERY
            | CAP_NETWORK_DNS_RESPONSE_IPV4 => self.network_dns,
            CAP_NETWORK_DNS_EXCHANGE_UDP
            | CAP_NETWORK_DNS_EXCHANGE_UDP_RETRY
            | CAP_NETWORK_DNS_EXCHANGE_UDP_FALLBACK => self.network_dns && self.network_udp,
            _ => false,
        }
    }
}

/// Decode the instruction at `ip`; returns it and the next instruction's ip.
///
/// Always inlined. The interpreter calls this once per instruction and then
/// matches on the `Op` it returns. Called out of line, that is two dispatches
/// per instruction with an `Op` passed through memory in between; inlined,
/// the compiler folds them into one jump on the opcode byte, with operands
/// read directly by the code that uses them. That is how MicroPython's
/// interpreter dispatches (`goto *entry_table[*ip++]`, operands decoded in
/// each handler). Measured on an ESP32 at 240 MHz (BVM21 profiling,
/// 2026-12-28), in a speed-optimised runtime build with eight-byte values,
/// inlining cut the bench's `toggle` loop from 2,429 to 1,709 CPU cycles per
/// GPIO write. The decoder itself is unchanged, so every caller still gets
/// exactly the same results and errors.
#[inline(always)]
pub fn decode_next(code: &[u8], ip: usize) -> Result<(Op, usize), DecodeError> {
    let opcode = *code.get(ip).ok_or(DecodeError::UnexpectedEof)?;
    let next = ip + 1;
    match opcode {
        0x00 => Ok((Op::Halt, next)),
        0x01 => Ok((Op::Nop, next)),
        0x10 => Ok((Op::PushFalse, next)),
        0x11 => Ok((Op::PushTrue, next)),
        0x12 => Ok((Op::PushU8(read_u8(code, next)?), next + 1)),
        0x13 => Ok((Op::PushU16(read_u16(code, next)?), next + 2)),
        0x14 => Ok((Op::PushU32(read_u32(code, next)?), next + 4)),
        0x15 => Ok((Op::PushI16(read_u16(code, next)? as i16), next + 2)),
        0x16 => Ok((
            Op::PushBytes {
                offset: read_u16(code, next)?,
                len: read_u8(code, next + 2)?,
            },
            next + 3,
        )),
        0x20 => Ok((Op::Dup, next)),
        0x21 => Ok((Op::Drop, next)),
        0x22 => Ok((Op::Swap, next)),
        0x23 => Ok((Op::Over, next)),
        0x30 => Ok((Op::JumpS8(read_i8(code, next)?), next + 1)),
        0x31 => Ok((Op::JumpIfFalseS8(read_i8(code, next)?), next + 1)),
        0x32 => Ok((Op::JumpIfTrueS8(read_i8(code, next)?), next + 1)),
        0x40 => Ok((Op::CallU8(read_u8(code, next)?), next + 1)),
        0x41 => Ok((Op::CallU16(read_u16(code, next)?), next + 2)),
        0x50 => Ok((Op::ReturnTop, next)),
        0x24 => Ok((Op::LocalGet(read_u8(code, next)?), next + 1)),
        0x25 => Ok((Op::LocalSet(read_u8(code, next)?), next + 1)),
        0x60 => Ok((Op::AddU32, next)),
        0x61 => Ok((Op::SubU32, next)),
        0x62 => Ok((Op::MulU32, next)),
        0x63 => Ok((Op::AndU32, next)),
        0x64 => Ok((Op::OrU32, next)),
        0x65 => Ok((Op::XorU32, next)),
        0x66 => Ok((Op::ShlU32, next)),
        0x67 => Ok((Op::ShrU32, next)),
        0x68 => Ok((Op::EqU32, next)),
        0x69 => Ok((Op::LtU32, next)),
        0x6A => Ok((Op::NezU32, next)),
        0x6B => Ok((Op::BoolToU32, next)),
        unknown => Err(DecodeError::UnknownOpcode(unknown)),
    }
}

/// Encode one instruction, the exact inverse of [`decode_next`].
///
/// Returns the number of bytes written. `out` must hold at least
/// [`encoded_len`] bytes; a shorter buffer returns `None` and writes nothing,
/// so a builder can grow its buffer and retry.
pub fn encode_op(op: Op, out: &mut [u8]) -> Option<usize> {
    let len = encoded_len(op);
    if out.len() < len {
        return None;
    }
    let (opcode, operand): (u8, [u8; 4]) = match op {
        Op::Halt => (0x00, [0; 4]),
        Op::Nop => (0x01, [0; 4]),
        Op::PushFalse => (0x10, [0; 4]),
        Op::PushTrue => (0x11, [0; 4]),
        Op::PushU8(v) => (0x12, [v, 0, 0, 0]),
        Op::PushU16(v) => (0x13, widen(&v.to_le_bytes())),
        Op::PushU32(v) => (0x14, v.to_le_bytes()),
        Op::PushI16(v) => (0x15, widen(&v.to_le_bytes())),
        Op::PushBytes { offset, len } => {
            let o = offset.to_le_bytes();
            (0x16, [o[0], o[1], len, 0])
        }
        Op::Dup => (0x20, [0; 4]),
        Op::Drop => (0x21, [0; 4]),
        Op::Swap => (0x22, [0; 4]),
        Op::Over => (0x23, [0; 4]),
        Op::LocalGet(i) => (0x24, [i, 0, 0, 0]),
        Op::LocalSet(i) => (0x25, [i, 0, 0, 0]),
        Op::JumpS8(o) => (0x30, [o as u8, 0, 0, 0]),
        Op::JumpIfFalseS8(o) => (0x31, [o as u8, 0, 0, 0]),
        Op::JumpIfTrueS8(o) => (0x32, [o as u8, 0, 0, 0]),
        Op::CallU8(id) => (0x40, [id, 0, 0, 0]),
        Op::CallU16(id) => (0x41, widen(&id.to_le_bytes())),
        Op::ReturnTop => (0x50, [0; 4]),
        Op::AddU32 => (0x60, [0; 4]),
        Op::SubU32 => (0x61, [0; 4]),
        Op::MulU32 => (0x62, [0; 4]),
        Op::AndU32 => (0x63, [0; 4]),
        Op::OrU32 => (0x64, [0; 4]),
        Op::XorU32 => (0x65, [0; 4]),
        Op::ShlU32 => (0x66, [0; 4]),
        Op::ShrU32 => (0x67, [0; 4]),
        Op::EqU32 => (0x68, [0; 4]),
        Op::LtU32 => (0x69, [0; 4]),
        Op::NezU32 => (0x6A, [0; 4]),
        Op::BoolToU32 => (0x6B, [0; 4]),
    };
    out[0] = opcode;
    out[1..len].copy_from_slice(&operand[..len - 1]);
    Some(len)
}

/// Encoded size of an instruction: one opcode byte plus its immediate.
pub const fn encoded_len(op: Op) -> usize {
    match op {
        Op::PushU8(_)
        | Op::LocalGet(_)
        | Op::LocalSet(_)
        | Op::JumpS8(_)
        | Op::JumpIfFalseS8(_)
        | Op::JumpIfTrueS8(_)
        | Op::CallU8(_) => 2,
        Op::PushU16(_) | Op::PushI16(_) | Op::CallU16(_) => 3,
        Op::PushBytes { .. } => 4,
        Op::PushU32(_) => 5,
        _ => 1,
    }
}

const fn widen(two: &[u8; 2]) -> [u8; 4] {
    [two[0], two[1], 0, 0]
}

pub fn parse_module(bytes: &[u8]) -> Result<Module<'_>, ModuleError> {
    if bytes.len() < 8 {
        return Err(ModuleError::TooShort);
    }
    if bytes[0..4] != MODULE_MAGIC {
        return Err(ModuleError::BadMagic);
    }
    if bytes[4] != MODULE_VERSION {
        return Err(ModuleError::UnsupportedVersion(bytes[4]));
    }
    let flags = bytes[5];
    if flags & !KNOWN_MODULE_FLAGS != 0 {
        return Err(ModuleError::ReservedFlags(flags & !KNOWN_MODULE_FLAGS));
    }
    let max_stack = bytes[6];
    if bytes[7] != 0 {
        return Err(ModuleError::ReservedHeaderByte(bytes[7]));
    }

    let mut offset = 8;
    let code_len = checked_module_length::<usize>(read_uleb128(bytes, &mut offset)?)?;
    let code_end = offset
        .checked_add(code_len)
        .ok_or(ModuleError::LengthOutOfBounds)?;
    if code_end > bytes.len() {
        return Err(ModuleError::LengthOutOfBounds);
    }
    let code = &bytes[offset..code_end];
    offset = code_end;

    let const_len = checked_module_length::<usize>(read_uleb128(bytes, &mut offset)?)?;
    let const_end = offset
        .checked_add(const_len)
        .ok_or(ModuleError::LengthOutOfBounds)?;
    if const_end > bytes.len() {
        return Err(ModuleError::LengthOutOfBounds);
    }
    let const_pool = &bytes[offset..const_end];
    if const_end != bytes.len() {
        return Err(ModuleError::TrailingBytes);
    }

    Ok(Module {
        flags,
        max_stack,
        code,
        const_pool,
    })
}

/// Converts a decoded module length to the target's index type without
/// truncating values on targets whose `usize` is narrower than `u32`.
fn checked_module_length<T>(value: u32) -> Result<T, ModuleError>
where
    T: TryFrom<u32>,
{
    T::try_from(value).map_err(|_| ModuleError::LengthOutOfBounds)
}

pub fn validate(
    module: &Module<'_>,
    board_caps: CapabilitySet,
    board_max_stack: u8,
) -> Result<(), ValidateError> {
    if module.max_stack == 0 {
        return Err(ValidateError::MaxStackIsZero);
    }
    if module.max_stack > board_max_stack {
        return Err(ValidateError::DeclaredStackTooLarge);
    }

    let mut ip = 0;
    let mut depth: i16 = if module.flags & FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES != 0 {
        1
    } else {
        0
    };
    let mut boundaries = BoundaryWindow::new();
    let mut depths = DepthWindow::new();
    // Whether the instruction before this one can fall through into it.
    let mut falls_through = true;
    while ip < module.code.len() {
        let instruction_start = ip;
        depth = depths.arrive(instruction_start, depth, falls_through)?;
        let (op, next_ip) = decode_next(module.code, ip).map_err(ValidateError::Decode)?;
        validate_stack_effect(op, instruction_start, &mut depth, module.max_stack)?;
        validate_local_index(op, instruction_start)?;
        validate_capability(op, board_caps)?;
        validate_const_pool_access(module.const_pool, op, instruction_start)?;
        if let Some(target) = validate_jump_target(module.code, op, next_ip, &mut boundaries)? {
            depths.jump(instruction_start, target, depth)?;
        }
        falls_through = !matches!(op, Op::JumpS8(_) | Op::Halt | Op::ReturnTop);
        ip = next_ip;
    }
    Ok(())
}

pub fn collect_required_capabilities(
    module: &Module<'_>,
    out: &mut [u16],
) -> Result<usize, RequiredCapabilitiesError> {
    let mut ip = 0;
    let mut count = 0;
    while ip < module.code.len() {
        let (op, next_ip) =
            decode_next(module.code, ip).map_err(RequiredCapabilitiesError::Decode)?;
        if let Some(capability_id) = called_capability(op) {
            count = push_unique_capability(out, count, capability_id)?;
        }
        ip = next_ip;
    }
    Ok(count)
}

fn validate_stack_effect(
    op: Op,
    instruction_start: usize,
    depth: &mut i16,
    max_stack: u8,
) -> Result<(), ValidateError> {
    let (pops, pushes) = stack_effect(op);
    if *depth < pops {
        return Err(ValidateError::StackUnderflow(instruction_start));
    }
    *depth = *depth - pops + pushes;
    if *depth > max_stack as i16 {
        return Err(ValidateError::StackOverflow(instruction_start));
    }
    Ok(())
}

/// Reject a local slot the runtime does not have *before* execution, so the
/// interpreter never needs a bounds check that could fault mid-program.
fn validate_local_index(op: Op, instruction_start: usize) -> Result<(), ValidateError> {
    match op {
        Op::LocalGet(index) | Op::LocalSet(index) if index as usize >= MAX_LOCALS => {
            Err(ValidateError::LocalOutOfRange(instruction_start))
        }
        _ => Ok(()),
    }
}

fn validate_capability(op: Op, board_caps: CapabilitySet) -> Result<(), ValidateError> {
    let Some(capability_id) = called_capability(op) else {
        return Ok(());
    };
    if board_caps.supports(capability_id) {
        Ok(())
    } else {
        Err(ValidateError::UnsupportedCapability(capability_id))
    }
}

fn validate_const_pool_access(
    const_pool: &[u8],
    op: Op,
    instruction_start: usize,
) -> Result<(), ValidateError> {
    let Op::PushBytes { offset, len } = op else {
        return Ok(());
    };
    if len as usize > MAX_BYTE_BUFFER_LEN {
        return Err(ValidateError::ByteBufferTooLarge(instruction_start));
    }
    let offset = offset as usize;
    let end = offset
        .checked_add(len as usize)
        .ok_or(ValidateError::ConstPoolOutOfBounds(instruction_start))?;
    if end > const_pool.len() {
        return Err(ValidateError::ConstPoolOutOfBounds(instruction_start));
    }
    Ok(())
}

pub fn called_capability(op: Op) -> Option<u16> {
    match op {
        Op::CallU8(id) => Some(id as u16),
        Op::CallU16(id) => Some(id),
        _ => None,
    }
}

fn push_unique_capability(
    out: &mut [u16],
    count: usize,
    capability_id: u16,
) -> Result<usize, RequiredCapabilitiesError> {
    if out[..count].contains(&capability_id) {
        return Ok(count);
    }
    let Some(slot) = out.get_mut(count) else {
        return Err(RequiredCapabilitiesError::OutputTooSmall);
    };
    *slot = capability_id;
    Ok(count + 1)
}

/// Checks a jump's target, and returns it if the jump joins another
/// instruction (a target of `code.len()` ends the program and joins nothing).
fn validate_jump_target(
    code: &[u8],
    op: Op,
    next_ip: usize,
    boundaries: &mut BoundaryWindow,
) -> Result<Option<usize>, ValidateError> {
    let offset = match op {
        Op::JumpS8(offset) | Op::JumpIfFalseS8(offset) | Op::JumpIfTrueS8(offset) => offset,
        _ => return Ok(None),
    };
    let target =
        checked_branch_target(next_ip, offset).ok_or(ValidateError::JumpTargetOutOfBounds(0))?;
    if target > code.len() {
        return Err(ValidateError::JumpTargetOutOfBounds(target));
    }
    if target == code.len() {
        return Ok(None);
    }
    if !boundaries.is_boundary(code, target) {
        return Err(ValidateError::JumpTargetNotBoundary(target));
    }
    Ok(Some(target))
}

fn checked_branch_target(next_ip: usize, offset: i8) -> Option<usize> {
    next_ip.checked_add_signed(offset as isize)
}

/// How many code positions [`BoundaryWindow`] remembers. It must be at least
/// the span a jump can name, which is 256 (see below).
const WINDOW_BITS: usize = 256;

/// "Does an instruction start at this position?", answered in linear time and
/// constant memory.
///
/// Jumps may only land where an instruction starts, and the only way to know
/// where instructions start is to decode from position 0. Decoding from 0 again
/// for every jump costs `code length x jumps`, which a jump-dense upload turns
/// into seconds of a microcontroller's time. So the code is decoded **once**, by
/// a second cursor that runs ahead of the validator just far enough to answer
/// each question.
///
/// It need not remember every answer. A jump offset is an `i8`, so the target of
/// the jump ending at `next_ip` lies in a narrow span around it:
///
/// ```text
///            next_ip - 128        next_ip        next_ip + 127
///   code  ........[=====================|=====================]........
///                  <------------ 256 positions ------------->
/// ```
///
/// `next_ip` only grows, so a ring of 256 bits indexed by `position % 256`
/// always still holds any position a later jump can ask about: the cursor has
/// never gone beyond `next_ip + 127`, so the slot for a target (at least
/// `next_ip - 128`) has not yet been reused by `target + 256`. Eight `u32`
/// words (32 bytes) are therefore enough for code of *any* length, which matters
/// on boards with a 1 KB stack and no heap.
struct BoundaryWindow {
    bits: [u32; WINDOW_BITS / 32],
    /// Positions below this have their bit written.
    scanned: usize,
    /// Where the next instruction starts.
    next_start: usize,
    /// Set after an instruction fails to decode: nothing past it can be called
    /// an instruction start. (The failing position itself still is one.)
    lost: bool,
}

impl BoundaryWindow {
    const fn new() -> Self {
        Self {
            bits: [0; WINDOW_BITS / 32],
            scanned: 0,
            next_start: 0,
            lost: false,
        }
    }

    /// Whether an instruction starts at `target`, which must be below
    /// `code.len()` and within one jump of the instruction being validated.
    fn is_boundary(&mut self, code: &[u8], target: usize) -> bool {
        while self.scanned <= target {
            let position = self.scanned;
            let starts = !self.lost && position == self.next_start;
            let (word, mask) = Self::slot(position);
            if starts {
                self.bits[word] |= mask;
                match decode_next(code, position) {
                    Ok((_, next)) => self.next_start = next,
                    Err(_) => self.lost = true,
                }
            } else {
                // The slot held `position - 256`; overwrite that answer.
                self.bits[word] &= !mask;
            }
            self.scanned += 1;
        }
        let (word, mask) = Self::slot(target);
        self.bits[word] & mask != 0
    }

    const fn slot(position: usize) -> (usize, u32) {
        let bit = position % WINDOW_BITS;
        (bit / 32, 1 << (bit % 32))
    }
}

/// "Which stack depth reaches this instruction?", answered in one forward
/// pass and constant memory, the same way [`BoundaryWindow`] answers "does an
/// instruction start here?".
///
/// Every path into an instruction must bring the same depth (BVM02, "Stack
/// depth on every path"). Paths come from three places:
///
/// | Edge                     | When the pass sees it           | What it does                      |
/// | ------------------------ | ------------------------------- | --------------------------------- |
/// | fall-through             | arriving at the instruction     | compares with any pending depth   |
/// | forward jump (target > ) | before arriving                 | leaves a pending depth, or agrees |
/// | backward jump (target <=)| after arriving                  | compares with the recorded depth  |
///
/// A jump's target is within `next_ip - 128 ..= next_ip + 127`, so, as for
/// boundaries, a ring of 256 positions indexed by `position % 256` holds every
/// depth a later jump can ask about or leave behind:
///
/// * Recording position `p` overwrites `p - 256`, which no jump can reach
///   any more: the lowest target from now on is above `p - 128`.
/// * A pending depth for a forward target `t` overwrites `t - 256`. That jump
///   ends at `next_ip >= t - 127`, so the lowest target from now on is at
///   least `t - 255`.
///
/// A slot holds a recorded depth (positions already passed) or a pending one
/// (positions ahead); the `pending` bits say which. A depth is at most
/// `max_stack`, a `u8`, so the whole window is 256 + 32 bytes.
///
/// Example: `PUSH_TRUE; JUMP -3` records depth 0 at position 0, then jumps
/// back to 0 with depth 1, so it is refused: each lap would push one more.
struct DepthWindow {
    depth: [u8; WINDOW_BITS],
    pending: [u32; WINDOW_BITS / 32],
}

impl DepthWindow {
    const fn new() -> Self {
        Self {
            depth: [0; WINDOW_BITS],
            pending: [0; WINDOW_BITS / 32],
        }
    }

    /// The depth the instruction at `position` starts with. `depth` is the
    /// depth after the instruction before it, and `falls_through` says
    /// whether that instruction can continue into this one.
    ///
    /// When it cannot, and no forward jump has named this position, nothing
    /// known reaches it: the pass keeps `depth` as an assumption. Any jump
    /// that later reaches this code is checked against the depths recorded
    /// under that assumption, so it is never trusted unchecked.
    fn arrive(
        &mut self,
        position: usize,
        depth: i16,
        falls_through: bool,
    ) -> Result<i16, ValidateError> {
        let (slot, word, mask) = Self::slot(position);
        let depth = if self.pending[word] & mask != 0 {
            self.pending[word] &= !mask;
            let expected = i16::from(self.depth[slot]);
            if falls_through && depth != expected {
                return Err(ValidateError::StackDepthMismatch(position));
            }
            expected
        } else {
            depth
        };
        // 0 <= depth <= max_stack <= u8::MAX, kept so by validate_stack_effect.
        self.depth[slot] = depth as u8;
        Ok(depth)
    }

    /// The jump at `from` goes to `target` (an instruction start, checked by
    /// the caller) with `depth` on the stack after the jump's own pops.
    fn jump(&mut self, from: usize, target: usize, depth: i16) -> Result<(), ValidateError> {
        let (slot, word, mask) = Self::slot(target);
        let agreed = if target <= from {
            // Backward, or to itself: the pass has recorded the target's depth.
            i16::from(self.depth[slot]) == depth
        } else if self.pending[word] & mask != 0 {
            // Forward, and an earlier forward jump already named this target.
            i16::from(self.depth[slot]) == depth
        } else {
            self.pending[word] |= mask;
            self.depth[slot] = depth as u8;
            true
        };
        if agreed {
            Ok(())
        } else {
            Err(ValidateError::StackDepthMismatch(target))
        }
    }

    const fn slot(position: usize) -> (usize, usize, u32) {
        let slot = position % WINDOW_BITS;
        (slot, slot / 32, 1 << (slot % 32))
    }
}

/// How many values an instruction pops and then pushes, as `(pops, pushes)`.
///
/// Branches report the effect on the fall-through path; a conditional jump pops
/// its condition on both paths. Unknown capability ids report `(0, 0)` because
/// validation rejects them separately.
pub fn stack_effect(op: Op) -> (i16, i16) {
    match op {
        Op::Halt | Op::Nop | Op::JumpS8(_) => (0, 0),
        Op::PushFalse
        | Op::PushTrue
        | Op::PushU8(_)
        | Op::PushU16(_)
        | Op::PushU32(_)
        | Op::PushI16(_)
        | Op::PushBytes { .. } => (0, 1),
        Op::Dup => (1, 2),
        Op::Drop => (1, 0),
        Op::Swap => (2, 2),
        Op::Over => (2, 3),
        Op::JumpIfFalseS8(_) | Op::JumpIfTrueS8(_) => (1, 0),
        Op::CallU8(CAP_GPIO_OPEN_U8) | Op::CallU16(CAP_GPIO_OPEN) => (2, 1),
        Op::CallU8(CAP_GPIO_WRITE_U8) | Op::CallU16(CAP_GPIO_WRITE) => (2, 0),
        Op::CallU8(CAP_GPIO_READ_U8) | Op::CallU16(CAP_GPIO_READ) => (1, 1),
        Op::CallU8(CAP_GPIO_CLOSE_U8) | Op::CallU16(CAP_GPIO_CLOSE) => (1, 0),
        Op::CallU8(CAP_TIME_SLEEP_MS_U8) | Op::CallU16(CAP_TIME_SLEEP_MS) => (1, 0),
        Op::CallU8(CAP_TIME_NOW_MS_U8) | Op::CallU16(CAP_TIME_NOW_MS) => (0, 1),
        Op::CallU8(CAP_PWM_WRITE_U8) | Op::CallU16(CAP_PWM_WRITE) => (2, 0),
        Op::CallU8(CAP_ADC_READ_U8) | Op::CallU16(CAP_ADC_READ) => (1, 1),
        Op::CallU8(CAP_DAC_WRITE_U12_U8) | Op::CallU16(CAP_DAC_WRITE_U12) => (2, 0),
        Op::CallU8(CAP_I2C_OPEN_U8) | Op::CallU16(CAP_I2C_OPEN) => (1, 1),
        Op::CallU8(CAP_I2C_WRITE_U8_U8) | Op::CallU16(CAP_I2C_WRITE_U8) => (3, 0),
        Op::CallU8(CAP_I2C_READ_U8_U8) | Op::CallU16(CAP_I2C_READ_U8) => (2, 1),
        Op::CallU8(CAP_I2C_WRITE_CAP_U8) | Op::CallU16(CAP_I2C_WRITE) => (3, 0),
        Op::CallU8(CAP_I2C_READ_CAP_U8) | Op::CallU16(CAP_I2C_READ) => (3, 1),
        Op::CallU8(CAP_I2C_TRANSFER_U8) | Op::CallU16(CAP_I2C_TRANSFER) => (4, 1),
        Op::CallU8(CAP_SPI_OPEN_U8) | Op::CallU16(CAP_SPI_OPEN) => (1, 1),
        Op::CallU8(CAP_SPI_TRANSFER_U8) | Op::CallU16(CAP_SPI_TRANSFER) => (4, 1),
        Op::CallU8(CAP_UART_OPEN_U8) | Op::CallU16(CAP_UART_OPEN) => (1, 1),
        Op::CallU8(CAP_UART_WRITE_U8) | Op::CallU16(CAP_UART_WRITE) => (2, 0),
        Op::CallU8(CAP_UART_READ_U8) | Op::CallU16(CAP_UART_READ) => (1, 1),
        Op::CallU8(CAP_LED_MATRIX_FRAME_U8) | Op::CallU16(CAP_LED_MATRIX_FRAME) => (3, 0),
        Op::CallU8(CAP_CAN_OPEN_U8) | Op::CallU16(CAP_CAN_OPEN) => (1, 1),
        Op::CallU8(CAP_CAN_WRITE_U8) | Op::CallU16(CAP_CAN_WRITE) => (2, 0),
        Op::CallU8(CAP_CAN_READ_U8) | Op::CallU16(CAP_CAN_READ) => (1, 1),
        Op::CallU8(CAP_RTC_NOW_U8) | Op::CallU16(CAP_RTC_NOW) => (0, 1),
        Op::CallU8(CAP_RTC_SET_U8) | Op::CallU16(CAP_RTC_SET) => (1, 0),
        Op::CallU8(CAP_WATCHDOG_CONFIGURE_U8) | Op::CallU16(CAP_WATCHDOG_CONFIGURE) => (1, 0),
        Op::CallU8(CAP_WATCHDOG_KICK_U8) | Op::CallU16(CAP_WATCHDOG_KICK) => (0, 0),
        Op::CallU8(CAP_STORAGE_WRITE_U8) | Op::CallU16(CAP_STORAGE_WRITE) => (3, 0),
        Op::CallU8(CAP_STORAGE_READ_U8) | Op::CallU16(CAP_STORAGE_READ) => (3, 1),
        Op::CallU8(CAP_STORAGE_SIZE_U8) | Op::CallU16(CAP_STORAGE_SIZE) => (1, 1),
        Op::CallU8(CAP_NETWORK_TCP_OPEN_U8) | Op::CallU16(CAP_NETWORK_TCP_OPEN) => (3, 1),
        Op::CallU8(CAP_NETWORK_TCP_WRITE_U8) | Op::CallU16(CAP_NETWORK_TCP_WRITE) => (2, 0),
        Op::CallU8(CAP_NETWORK_TCP_READ_U8) | Op::CallU16(CAP_NETWORK_TCP_READ) => (1, 1),
        Op::CallU8(CAP_NETWORK_TCP_CLOSE_U8) | Op::CallU16(CAP_NETWORK_TCP_CLOSE) => (1, 0),
        Op::CallU8(CAP_NETWORK_TCP_CONNECTED_U8) | Op::CallU16(CAP_NETWORK_TCP_CONNECTED) => (1, 1),
        Op::CallU8(CAP_NETWORK_TCP_AVAILABLE_U8) | Op::CallU16(CAP_NETWORK_TCP_AVAILABLE) => (1, 1),
        Op::CallU8(CAP_NETWORK_UDP_OPEN_U8) | Op::CallU16(CAP_NETWORK_UDP_OPEN) => (3, 1),
        Op::CallU8(CAP_NETWORK_UDP_WRITE_U8) | Op::CallU16(CAP_NETWORK_UDP_WRITE) => (2, 0),
        Op::CallU8(CAP_NETWORK_UDP_READ_U8) | Op::CallU16(CAP_NETWORK_UDP_READ) => (1, 1),
        Op::CallU8(CAP_NETWORK_UDP_CLOSE_U8) | Op::CallU16(CAP_NETWORK_UDP_CLOSE) => (1, 0),
        Op::CallU8(CAP_NETWORK_UDP_AVAILABLE_U8) | Op::CallU16(CAP_NETWORK_UDP_AVAILABLE) => (1, 1),
        Op::CallU8(CAP_NETWORK_UDP_WRITE_BYTES_U8) | Op::CallU16(CAP_NETWORK_UDP_WRITE_BYTES) => {
            (2, 0)
        }
        Op::CallU8(CAP_NETWORK_UDP_READ_BYTES_U8) | Op::CallU16(CAP_NETWORK_UDP_READ_BYTES) => {
            (2, 1)
        }
        Op::CallU8(CAP_NETWORK_WIFI_ASSOCIATE_U8) | Op::CallU16(CAP_NETWORK_WIFI_ASSOCIATE) => {
            (3, 1)
        }
        Op::CallU8(CAP_NETWORK_WIFI_DISCONNECT_U8) | Op::CallU16(CAP_NETWORK_WIFI_DISCONNECT) => {
            (1, 0)
        }
        Op::CallU8(CAP_NETWORK_WIFI_STATUS_U8) | Op::CallU16(CAP_NETWORK_WIFI_STATUS) => (1, 1),
        Op::CallU8(CAP_NETWORK_DNS_RESOLVE_U8) | Op::CallU16(CAP_NETWORK_DNS_RESOLVE) => (2, 1),
        Op::CallU8(CAP_NETWORK_DNS_SET_SERVER_U8) | Op::CallU16(CAP_NETWORK_DNS_SET_SERVER) => {
            (2, 0)
        }
        Op::CallU8(CAP_NETWORK_DNS_QUERY_U8) | Op::CallU16(CAP_NETWORK_DNS_QUERY) => (2, 1),
        Op::CallU8(CAP_NETWORK_DNS_RESPONSE_IPV4_U8)
        | Op::CallU16(CAP_NETWORK_DNS_RESPONSE_IPV4) => (2, 1),
        Op::CallU8(CAP_NETWORK_DNS_EXCHANGE_UDP_U8) | Op::CallU16(CAP_NETWORK_DNS_EXCHANGE_UDP) => {
            (5, 1)
        }
        Op::CallU8(CAP_NETWORK_DNS_EXCHANGE_UDP_RETRY_U8)
        | Op::CallU16(CAP_NETWORK_DNS_EXCHANGE_UDP_RETRY) => (7, 1),
        Op::CallU8(CAP_NETWORK_DNS_EXCHANGE_UDP_FALLBACK_U8)
        | Op::CallU16(CAP_NETWORK_DNS_EXCHANGE_UDP_FALLBACK) => (8, 1),
        Op::CallU8(_) | Op::CallU16(_) => (0, 0),
        Op::ReturnTop => (1, 0),
        //                      pops pushes
        Op::LocalGet(_) => (0, 1),
        Op::LocalSet(_) => (1, 0),
        Op::AddU32
        | Op::SubU32
        | Op::MulU32
        | Op::AndU32
        | Op::OrU32
        | Op::XorU32
        | Op::ShlU32
        | Op::ShrU32
        | Op::EqU32
        | Op::LtU32 => (2, 1),
        Op::NezU32 | Op::BoolToU32 => (1, 1),
    }
}

#[inline(always)]
fn read_u8(code: &[u8], offset: usize) -> Result<u8, DecodeError> {
    code.get(offset).copied().ok_or(DecodeError::UnexpectedEof)
}

#[inline(always)]
fn read_i8(code: &[u8], offset: usize) -> Result<i8, DecodeError> {
    read_u8(code, offset).map(|value| value as i8)
}

#[inline(always)]
fn read_u16(code: &[u8], offset: usize) -> Result<u16, DecodeError> {
    let low = *code.get(offset).ok_or(DecodeError::UnexpectedEof)? as u16;
    let high = *code.get(offset + 1).ok_or(DecodeError::UnexpectedEof)? as u16;
    Ok(low | (high << 8))
}

#[inline(always)]
fn read_u32(code: &[u8], offset: usize) -> Result<u32, DecodeError> {
    let b0 = *code.get(offset).ok_or(DecodeError::UnexpectedEof)? as u32;
    let b1 = *code.get(offset + 1).ok_or(DecodeError::UnexpectedEof)? as u32;
    let b2 = *code.get(offset + 2).ok_or(DecodeError::UnexpectedEof)? as u32;
    let b3 = *code.get(offset + 3).ok_or(DecodeError::UnexpectedEof)? as u32;
    Ok(b0 | (b1 << 8) | (b2 << 16) | (b3 << 24))
}

fn read_uleb128(bytes: &[u8], offset: &mut usize) -> Result<u32, ModuleError> {
    let mut result = 0u32;
    let mut shift = 0u32;
    loop {
        let byte = *bytes.get(*offset).ok_or(ModuleError::TruncatedUleb)?;
        *offset += 1;
        if shift == 28 && byte & 0xF0 != 0 {
            return Err(ModuleError::TruncatedUleb);
        }
        result |= ((byte & 0x7f) as u32) << shift;
        if byte & 0x80 == 0 {
            return Ok(result);
        }
        shift += 7;
        if shift >= 32 {
            return Err(ModuleError::TruncatedUleb);
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use std::vec;

    const BLINK_CODE: &[u8] = &[
        0x12, 0x0d, 0x12, 0x01, 0x40, 0x01, 0x20, 0x11, 0x40, 0x02, 0x13, 0xfa, 0x00, 0x40, 0x10,
        0x20, 0x10, 0x40, 0x02, 0x13, 0xfa, 0x00, 0x40, 0x10, 0x30, 0xec,
    ];

    // --- Locals and u32 operations (BVM02 "Locals and unsigned integer
    // operations"). Each opcode byte below is written out by hand from the
    // spec table, so these tests check the decoder against the spec rather
    // than against the encoder.
    const NEW_OPS: &[(u8, Op)] = &[
        (0x60, Op::AddU32),
        (0x61, Op::SubU32),
        (0x62, Op::MulU32),
        (0x63, Op::AndU32),
        (0x64, Op::OrU32),
        (0x65, Op::XorU32),
        (0x66, Op::ShlU32),
        (0x67, Op::ShrU32),
        (0x68, Op::EqU32),
        (0x69, Op::LtU32),
        (0x6A, Op::NezU32),
        (0x6B, Op::BoolToU32),
    ];

    fn module_with(code: &[u8], max_stack: u8) -> std::vec::Vec<u8> {
        let mut bytes = vec![b'B', b'V', b'M', b'1', 1, 0, max_stack, 0, code.len() as u8];
        bytes.extend_from_slice(code);
        bytes.push(0);
        bytes
    }

    // --- Jump targets: the windowed check against the obvious one.

    /// The obvious definition: decode from the start until `target` is reached.
    /// Quadratic over a whole module, which is why only the tests use it.
    fn reference_is_boundary(code: &[u8], target: usize) -> bool {
        let mut ip = 0;
        while ip < code.len() {
            if ip == target {
                return true;
            }
            match decode_next(code, ip) {
                Ok((_, next_ip)) => ip = next_ip,
                Err(_) => return false,
            }
        }
        target == code.len()
    }

    /// [`validate`] with the jump-target rule replaced by the quadratic
    /// reference and the depth window by maps with no size limit: the same
    /// rule, so it must give exactly the same answer, error included.
    fn reference_validate(
        module: &Module<'_>,
        board_caps: CapabilitySet,
        board_max_stack: u8,
    ) -> Result<(), ValidateError> {
        if module.max_stack == 0 {
            return Err(ValidateError::MaxStackIsZero);
        }
        if module.max_stack > board_max_stack {
            return Err(ValidateError::DeclaredStackTooLarge);
        }
        let mut ip = 0;
        let mut depth = i16::from(module.flags & FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES != 0);
        let mut recorded = std::collections::HashMap::new();
        let mut pending = std::collections::HashMap::new();
        let mut falls_through = true;
        while ip < module.code.len() {
            if let Some(expected) = pending.remove(&ip) {
                if falls_through && depth != expected {
                    return Err(ValidateError::StackDepthMismatch(ip));
                }
                depth = expected;
            }
            recorded.insert(ip, depth);
            let (op, next_ip) = decode_next(module.code, ip).map_err(ValidateError::Decode)?;
            validate_stack_effect(op, ip, &mut depth, module.max_stack)?;
            validate_local_index(op, ip)?;
            validate_capability(op, board_caps)?;
            validate_const_pool_access(module.const_pool, op, ip)?;
            if let Op::JumpS8(offset) | Op::JumpIfFalseS8(offset) | Op::JumpIfTrueS8(offset) = op {
                let target = checked_branch_target(next_ip, offset)
                    .ok_or(ValidateError::JumpTargetOutOfBounds(0))?;
                if target > module.code.len() {
                    return Err(ValidateError::JumpTargetOutOfBounds(target));
                }
                if target != module.code.len() && !reference_is_boundary(module.code, target) {
                    return Err(ValidateError::JumpTargetNotBoundary(target));
                }
                if target != module.code.len() {
                    let known = if target <= ip {
                        recorded.get(&target).copied()
                    } else {
                        pending.get(&target).copied()
                    };
                    match known {
                        Some(other) if other != depth => {
                            return Err(ValidateError::StackDepthMismatch(target));
                        }
                        Some(_) => {}
                        None => {
                            pending.insert(target, depth);
                        }
                    }
                }
            }
            falls_through = !matches!(op, Op::JumpS8(_) | Op::Halt | Op::ReturnTop);
            ip = next_ip;
        }
        Ok(())
    }

    /// The textbook form of the property, independent of the one-pass rule:
    /// follow every path from instruction 0 with a worklist, and report
    /// whether each reachable instruction has one depth, never underflows and
    /// never passes `max_stack`. Unreachable code is not examined.
    fn every_path_is_stack_safe(module: &Module<'_>) -> bool {
        let start = i16::from(module.flags & FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES != 0);
        let mut depth_at = std::collections::HashMap::new();
        let mut work = vec![(0usize, start)];
        while let Some((ip, depth)) = work.pop() {
            if ip >= module.code.len() {
                continue;
            }
            match depth_at.get(&ip) {
                Some(&known) if known == depth => continue,
                Some(_) => return false,
                None => {
                    depth_at.insert(ip, depth);
                }
            }
            let Ok((op, next_ip)) = decode_next(module.code, ip) else {
                return false;
            };
            let (pops, pushes) = stack_effect(op);
            if depth < pops || depth - pops + pushes > i16::from(module.max_stack) {
                return false;
            }
            let after = depth - pops + pushes;
            if let Op::JumpS8(offset) | Op::JumpIfFalseS8(offset) | Op::JumpIfTrueS8(offset) = op {
                match checked_branch_target(next_ip, offset) {
                    Some(target) if target <= module.code.len() => work.push((target, after)),
                    _ => return false,
                }
            }
            if !matches!(op, Op::JumpS8(_) | Op::Halt | Op::ReturnTop) {
                work.push((next_ip, after));
            }
        }
        true
    }

    /// Code whose pieces change the depth, so that paths join with different
    /// depths: pushes, drops, conditional and unconditional jumps, halts. Long
    /// enough to wrap the 256-position windows several times.
    fn random_join_code(state: &mut u64) -> std::vec::Vec<u8> {
        let length = (next_random(state) % 900) as usize;
        let mut code = std::vec::Vec::new();
        let mut starts = std::vec::Vec::new();
        let mut jumps = std::vec::Vec::new();
        while code.len() < length {
            let piece = next_random(state) % 10;
            if piece >= 6 {
                // PUSH_TRUE then a conditional jump: depth-neutral, so most
                // programs stay admissible and the joins get exercised.
                starts.push(code.len());
                code.push(0x11);
            }
            starts.push(code.len());
            match piece {
                0 => code.push(0x01),
                1 => code.push(0x11),
                2 => code.push(0x21),
                3 => code.extend_from_slice(&[0x12, 0x30, 0x21]),
                4 => code.push(0x00),
                5 | 6 => {
                    jumps.push(code.len());
                    code.extend_from_slice(&[0x30, 0]);
                }
                7 | 8 => {
                    jumps.push(code.len());
                    code.extend_from_slice(&[0x31, 0]);
                }
                _ => {
                    jumps.push(code.len());
                    code.extend_from_slice(&[0x32, 0]);
                }
            }
        }
        for &at in &jumps {
            let next = at + 2;
            let low = starts.partition_point(|&s| s + 128 < next);
            let high = starts.partition_point(|&s| s <= next + 127);
            let pick = low + next_random(state) as usize % (high - low);
            code[at + 1] = (starts[pick] as isize - next as isize) as i8 as u8;
        }
        code
    }

    #[test]
    fn depth_window_matches_the_unbounded_rule_and_admits_only_safe_programs() {
        let mut state = 0xD1B5_4A32_D192_ED03u64;
        // Accepted, depth mismatch, underflow, overflow.
        let mut seen = [0usize; 4];
        for case in 0..20_000 {
            let code = random_join_code(&mut state);
            for flags in [0, FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES] {
                let module = Module {
                    flags,
                    max_stack: 3,
                    code: &code,
                    const_pool: &[],
                };
                let expected = reference_validate(&module, CapabilitySet::empty(), 8);
                assert_eq!(
                    validate(&module, CapabilitySet::empty(), 8),
                    expected,
                    "case {case} flags {flags}: {code:02x?}"
                );
                match expected {
                    Ok(()) => {
                        assert!(
                            every_path_is_stack_safe(&module),
                            "admitted but unsafe, case {case} flags {flags}: {code:02x?}"
                        );
                        seen[0] += 1;
                    }
                    Err(ValidateError::StackDepthMismatch(_)) => seen[1] += 1,
                    Err(ValidateError::StackUnderflow(_)) => seen[2] += 1,
                    Err(ValidateError::StackOverflow(_)) => seen[3] += 1,
                    Err(_) => {}
                }
            }
        }
        assert!(seen.iter().all(|&count| count > 100), "{seen:?}");
    }

    fn admit(code: &[u8], max_stack: u8) -> Result<(), ValidateError> {
        let module = Module {
            flags: 0,
            max_stack,
            code,
            const_pool: &[],
        };
        validate(&module, CapabilitySet::empty(), 8)
    }

    #[test]
    fn refuses_a_backward_jump_that_grows_the_stack() {
        // PUSH_TRUE; JUMP -3 (back to 0): each lap would push one more. The
        // linear depth never exceeds 1, which is all the old check looked at.
        assert_eq!(
            admit(&[0x11, 0x30, 0xFD], 1),
            Err(ValidateError::StackDepthMismatch(0))
        );
    }

    #[test]
    fn refuses_a_forward_jump_over_a_push() {
        // JUMP +1 (to the DROP); PUSH_TRUE; DROP. The DROP would pop an empty
        // stack, but in text order it follows the push.
        assert_eq!(
            admit(&[0x30, 0x01, 0x11, 0x21], 1),
            Err(ValidateError::StackDepthMismatch(3))
        );
    }

    #[test]
    fn refuses_forward_jumps_that_disagree() {
        // PUSH_TRUE; JUMP_IF_TRUE +2 (depth 0); PUSH_TRUE; JUMP +0 (depth 1),
        // both to the HALT.
        assert_eq!(
            admit(&[0x11, 0x32, 0x03, 0x11, 0x30, 0x00, 0x00], 2),
            Err(ValidateError::StackDepthMismatch(6))
        );
    }

    #[test]
    fn admits_a_loop_entered_by_jumping_to_its_test() {
        // JUMP to the test; body: NOP; test: PUSH_TRUE; JUMP_IF_TRUE back to
        // the body. The body is reached only backward, at the depth the pass
        // assumed for it, and the backward jump confirms that depth.
        assert_eq!(admit(&[0x30, 0x01, 0x01, 0x11, 0x32, 0xFC], 1), Ok(()));
    }

    #[test]
    fn checks_code_reached_only_backward_against_the_assumed_depth() {
        // 0 PUSH_TRUE; 1 JUMP to 4 (depth 1); 3 DROP; 4 PUSH_TRUE;
        // 5 JUMP_IF_TRUE back to 3; 7 HALT. Nothing falls into 3, so the pass
        // assumes depth 1 there; the DROP then reaches 4 with depth 0, while
        // the jump from 1 reaches it with 1. Execution really does reach 4
        // with both depths, so it is refused.
        //
        // 0 PUSH_TRUE; 1 JUMP to 5 (depth 1); 3 DROP; 4 PUSH_TRUE;
        // 5 PUSH_TRUE; 6 JUMP_IF_TRUE back to 3 (depth 1). Every path agrees:
        // admitted.
        assert_eq!(
            admit(&[0x11, 0x30, 0x01, 0x21, 0x11, 0x32, 0xFC, 0x00], 2),
            Err(ValidateError::StackDepthMismatch(4))
        );
        assert_eq!(
            admit(&[0x11, 0x30, 0x02, 0x21, 0x11, 0x11, 0x32, 0xFB], 2),
            Ok(())
        );
    }

    /// xorshift64: seeded, so a failure names a case that can be replayed.
    fn next_random(state: &mut u64) -> u64 {
        *state ^= *state << 13;
        *state ^= *state >> 7;
        *state ^= *state << 17;
        *state
    }

    /// Mostly valid code, long enough to wrap the 256-bit window several times,
    /// with multi-byte instructions for jumps to land inside of.
    fn random_code(state: &mut u64) -> std::vec::Vec<u8> {
        let length = (next_random(state) % 900) as usize;
        let mut code = std::vec::Vec::new();
        let mut starts = std::vec::Vec::new();
        let mut jumps = std::vec::Vec::new();
        while code.len() < length {
            starts.push(code.len());
            match next_random(state) % 6 {
                0 => code.push(0x01),
                // push_u32; drop
                1 => code.extend_from_slice(&[0x14, 0x30, 0x6C, 0x14, 0x30, 0x21]),
                // push_u8; drop
                2 => code.extend_from_slice(&[0x12, 0x30, 0x21]),
                _ => {
                    jumps.push(code.len());
                    code.extend_from_slice(&[0x30, 0]);
                }
            }
        }
        // Aim each jump at a real instruction start within reach ...
        for &at in &jumps {
            let next = at + 2;
            let low = starts.partition_point(|&s| s + 128 < next);
            let high = starts.partition_point(|&s| s <= next + 127);
            let pick = low + next_random(state) as usize % (high - low);
            code[at + 1] = (starts[pick] as isize - next as isize) as i8 as u8;
        }
        // ... then, usually, damage a few bytes so targets miss, run off either
        // end, or follow something that no longer decodes.
        if !code.is_empty() && !next_random(state).is_multiple_of(4) {
            for _ in 0..=next_random(state) % 3 {
                let at = next_random(state) as usize % code.len();
                let byte = next_random(state) as u8;
                if !jumps.is_empty() && next_random(state).is_multiple_of(2) {
                    let jump = jumps[next_random(state) as usize % jumps.len()];
                    code[jump + 1] = byte;
                } else {
                    code[at] = byte;
                }
            }
        }
        code
    }

    #[test]
    fn windowed_jump_check_matches_the_quadratic_reference() {
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        // Accepted, not a boundary, out of bounds, undecodable.
        let mut seen = [0usize; 4];
        for case in 0..20_000 {
            let code = random_code(&mut state);
            let module = Module {
                flags: 0,
                max_stack: 4,
                code: &code,
                const_pool: &[],
            };
            let expected = reference_validate(&module, CapabilitySet::blink_mvp(), 8);
            assert_eq!(
                validate(&module, CapabilitySet::blink_mvp(), 8),
                expected,
                "case {case}: {code:02x?}"
            );
            match expected {
                Ok(()) => seen[0] += 1,
                Err(ValidateError::JumpTargetNotBoundary(_)) => seen[1] += 1,
                Err(ValidateError::JumpTargetOutOfBounds(_)) => seen[2] += 1,
                Err(ValidateError::Decode(_)) => seen[3] += 1,
                Err(_) => {}
            }
        }
        assert!(seen.iter().all(|&count| count > 100), "{seen:?}");
    }

    #[test]
    fn jump_check_window_holds_both_extremes_of_an_offset() {
        // For each distance the far jump can cover, in both directions, with the
        // landing byte first an instruction start and then an operand.
        for lead in 0..600usize {
            for offset in [-128i8, -127, 126, 127] {
                let mut code = vec![0x01u8; lead + 300];
                let jump = lead + 140;
                code[jump] = 0x30;
                code[jump + 1] = offset as u8;
                let target = (jump + 2).checked_add_signed(offset as isize).unwrap();
                // A second, earlier far jump leaves the cursor well ahead.
                code[lead] = 0x30;
                code[lead + 1] = 127;
                for operand in [false, true] {
                    let mut code = code.clone();
                    if operand {
                        code[target - 1] = 0x12;
                    }
                    let module = Module {
                        flags: 0,
                        max_stack: 4,
                        code: &code,
                        const_pool: &[],
                    };
                    assert_eq!(
                        validate(&module, CapabilitySet::empty(), 8),
                        reference_validate(&module, CapabilitySet::empty(), 8),
                        "lead {lead} offset {offset} operand {operand}"
                    );
                }
            }
        }
    }

    #[test]
    fn jump_target_behind_an_undecodable_byte_is_not_a_boundary() {
        // The forward jump is judged before the decoder ever reaches 0xFF.
        let code = [0x30, 0x02, 0xFF, 0x01, 0x01];
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &code,
            const_pool: &[],
        };
        assert_eq!(
            validate(&module, CapabilitySet::empty(), 8),
            Err(ValidateError::JumpTargetNotBoundary(4))
        );
    }

    #[test]
    fn validates_a_large_jump_dense_module_quickly() {
        // A mebibyte of back-to-back jumps, far beyond any board's program
        // buffer. Re-decoding from 0 per jump would be about 10^11 decodes; the
        // generous limit only separates that from one linear pass.
        let code: std::vec::Vec<u8> = [0x30u8, 0x00].repeat(512 * 1024);
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &code,
            const_pool: &[],
        };
        let started = std::time::Instant::now();
        assert_eq!(validate(&module, CapabilitySet::empty(), 8), Ok(()));
        assert!(started.elapsed() < std::time::Duration::from_secs(20));
    }

    #[test]
    fn decodes_u32_operations_from_spec_bytes() {
        for &(byte, op) in NEW_OPS {
            assert_eq!(decode_next(&[byte], 0), Ok((op, 1)), "opcode {byte:#04x}");
        }
        assert_eq!(decode_next(&[0x24, 7], 0), Ok((Op::LocalGet(7), 2)));
        assert_eq!(decode_next(&[0x25, 0], 0), Ok((Op::LocalSet(0), 2)));
        assert_eq!(decode_next(&[0x24], 0), Err(DecodeError::UnexpectedEof));
        assert_eq!(
            decode_next(&[0x6C], 0),
            Err(DecodeError::UnknownOpcode(0x6C))
        );
    }

    #[test]
    fn encode_op_inverts_decode_for_every_instruction_shape() {
        let ops = [
            Op::Halt,
            Op::Nop,
            Op::PushFalse,
            Op::PushTrue,
            Op::PushU8(0xA5),
            Op::PushU16(0xBEEF),
            Op::PushU32(0xDEAD_BEEF),
            Op::PushI16(-2),
            Op::PushBytes {
                offset: 0x0102,
                len: 3,
            },
            Op::Dup,
            Op::Drop,
            Op::Swap,
            Op::Over,
            Op::LocalGet(3),
            Op::LocalSet(7),
            Op::JumpS8(-128),
            Op::JumpIfFalseS8(127),
            Op::JumpIfTrueS8(-1),
            Op::CallU8(0x02),
            Op::CallU16(0x0123),
            Op::ReturnTop,
        ];
        for op in ops.iter().copied().chain(NEW_OPS.iter().map(|&(_, op)| op)) {
            let mut buf = [0xFFu8; 8];
            let len = encode_op(op, &mut buf).unwrap();
            assert_eq!(len, encoded_len(op));
            assert_eq!(decode_next(&buf[..len], 0), Ok((op, len)), "{op:?}");
            // A one-byte-short buffer is refused without writing.
            let mut short = [0xEEu8; 8];
            assert_eq!(encode_op(op, &mut short[..len - 1]), None);
            assert!(short.iter().all(|&b| b == 0xEE));
        }
    }

    #[test]
    fn validates_counted_loop_with_locals_and_arithmetic() {
        // l0 = 3; loop: l0 = l0 - 1; if l0 != 0 goto loop; return l0
        let code = [
            0x12, 3, 0x25, 0, // PUSH_U8 3; LOCAL_SET 0
            0x24, 0, 0x12, 1, 0x61, 0x25, 0, // LOCAL_GET 0; PUSH_U8 1; SUB; LOCAL_SET 0
            0x24, 0, 0x6A, 0x32, 0xF4, // LOCAL_GET 0; NEZ; JUMP_IF_TRUE -12 (back to 4)
            0x24, 0, 0x50, // LOCAL_GET 0; RETURN_TOP
        ];
        let bytes = module_with(&code, 2);
        let module = parse_module(&bytes).unwrap();
        assert_eq!(validate(&module, CapabilitySet::empty(), 8), Ok(()));
    }

    #[test]
    fn rejects_local_index_at_max_locals_before_execution() {
        let bytes = module_with(&[0x12, 1, 0x25, MAX_LOCALS as u8], 1);
        let module = parse_module(&bytes).unwrap();
        assert_eq!(
            validate(&module, CapabilitySet::empty(), 8),
            Err(ValidateError::LocalOutOfRange(2))
        );
        let bytes = module_with(&[0x24, 0xFF, 0x21], 1);
        let module = parse_module(&bytes).unwrap();
        assert_eq!(
            validate(&module, CapabilitySet::empty(), 8),
            Err(ValidateError::LocalOutOfRange(0))
        );
        // The last valid slot is accepted.
        let bytes = module_with(&[0x24, MAX_LOCALS as u8 - 1, 0x21], 1);
        let module = parse_module(&bytes).unwrap();
        assert_eq!(validate(&module, CapabilitySet::empty(), 8), Ok(()));
    }

    #[test]
    fn binary_u32_operation_needs_two_operands() {
        let bytes = module_with(&[0x12, 1, 0x60], 2);
        let module = parse_module(&bytes).unwrap();
        assert_eq!(
            validate(&module, CapabilitySet::empty(), 8),
            Err(ValidateError::StackUnderflow(2))
        );
        let bytes = module_with(&[0x6A], 1);
        let module = parse_module(&bytes).unwrap();
        assert_eq!(
            validate(&module, CapabilitySet::empty(), 8),
            Err(ValidateError::StackUnderflow(0))
        );
    }

    #[test]
    fn new_operations_have_documented_stack_effects() {
        for &(_, op) in &NEW_OPS[..10] {
            assert_eq!(stack_effect(op), (2, 1), "{op:?}");
        }
        assert_eq!(stack_effect(Op::NezU32), (1, 1));
        assert_eq!(stack_effect(Op::BoolToU32), (1, 1));
        assert_eq!(stack_effect(Op::LocalGet(0)), (0, 1));
        assert_eq!(stack_effect(Op::LocalSet(0)), (1, 0));
    }

    #[test]
    fn decodes_push_u16() {
        let (op, next) = decode_next(&[0x13, 0xfa, 0x00], 0).unwrap();
        assert_eq!(op, Op::PushU16(250));
        assert_eq!(next, 3);
    }

    #[test]
    fn decodes_push_bytes() {
        let (op, next) = decode_next(&[0x16, 0x34, 0x12, 0x03], 0).unwrap();
        assert_eq!(
            op,
            Op::PushBytes {
                offset: 0x1234,
                len: 3
            }
        );
        assert_eq!(next, 4);
    }

    #[test]
    fn parses_blink_module() {
        let module_bytes = [
            0x42, 0x56, 0x4d, 0x31, 0x01, 0x01, 0x04, 0x00, 0x1a, 0x12, 0x0d, 0x12, 0x01, 0x40,
            0x01, 0x20, 0x11, 0x40, 0x02, 0x13, 0xfa, 0x00, 0x40, 0x10, 0x20, 0x10, 0x40, 0x02,
            0x13, 0xfa, 0x00, 0x40, 0x10, 0x30, 0xec, 0x00,
        ];
        let module = parse_module(&module_bytes).unwrap();
        assert_eq!(module.flags, FLAG_PROGRAM_MAY_RUN_FOREVER);
        assert_eq!(module.max_stack, 4);
        assert_eq!(module.code, BLINK_CODE);
        assert!(module.const_pool.is_empty());
    }

    #[test]
    fn checked_module_length_exhausts_u16_values_and_high_word_aliases() {
        for value in 0..=u16::MAX as u32 {
            assert_eq!(checked_module_length::<u16>(value), Ok(value as u16));
        }

        for high_word in [1u32, u16::MAX as u32] {
            for low_word in 0..=u16::MAX as u32 {
                let value = (high_word << 16) | low_word;
                assert_eq!(
                    checked_module_length::<u16>(value),
                    Err(ModuleError::LengthOutOfBounds),
                    "must reject u32 length {value:#010x} rather than alias its low half"
                );
            }
        }

        assert_eq!(
            checked_module_length::<u16>(u32::MAX),
            Err(ModuleError::LengthOutOfBounds)
        );
    }

    #[test]
    fn checked_module_length_preserves_full_native_usize_range() {
        if usize::BITS > u16::BITS {
            assert_eq!(
                checked_module_length::<usize>(u16::MAX as u32 + 1).map(|value| value as u32),
                Ok(65_536u32)
            );
        }
        if usize::BITS >= u32::BITS {
            assert_eq!(
                checked_module_length::<usize>(u32::MAX).map(|value| value as u32),
                Ok(u32::MAX)
            );
        }
    }

    #[test]
    fn uleb_fifth_byte_matches_u64_oracle_and_public_length_paths() {
        let mut encoded = [0x80, 0x80, 0x80, 0x80, 0];
        let mut code_length_module = [0; 13];
        code_length_module[..4].copy_from_slice(&MODULE_MAGIC);
        code_length_module[4] = MODULE_VERSION;
        code_length_module[6] = 1;
        code_length_module[8..12].fill(0x80);

        let mut const_length_module = [0; 14];
        const_length_module[..4].copy_from_slice(&MODULE_MAGIC);
        const_length_module[4] = MODULE_VERSION;
        const_length_module[6] = 1;
        const_length_module[9..13].fill(0x80);

        for fifth_byte in 0..=u8::MAX {
            encoded[4] = fifth_byte;
            let wide_value = u64::from(fifth_byte & 0x7F) << 28;
            let terminates = fifth_byte & 0x80 == 0;
            let representable = terminates && wide_value <= u64::from(u32::MAX);
            let expected = if representable {
                Ok(wide_value as u32)
            } else {
                Err(ModuleError::TruncatedUleb)
            };
            let mut offset = 0;
            assert_eq!(
                read_uleb128(&encoded, &mut offset),
                expected,
                "fifth byte {fifth_byte:#04x}"
            );

            code_length_module[12] = fifth_byte;
            let expected_code_result = if !representable || wide_value == 0 {
                Err(ModuleError::TruncatedUleb)
            } else {
                Err(ModuleError::LengthOutOfBounds)
            };
            assert_eq!(
                parse_module(&code_length_module),
                expected_code_result,
                "code_len fifth byte {fifth_byte:#04x}"
            );

            const_length_module[13] = fifth_byte;
            let expected_const_result = if !representable {
                Err(ModuleError::TruncatedUleb)
            } else if wide_value == 0 {
                Ok((0, 0))
            } else {
                Err(ModuleError::LengthOutOfBounds)
            };
            assert_eq!(
                parse_module(&const_length_module)
                    .map(|module| (module.code.len(), module.const_pool.len())),
                expected_const_result,
                "const_len fifth byte {fifth_byte:#04x}"
            );
        }
    }

    #[test]
    fn uleb_fifth_byte_accepts_u32_maximum_and_rejects_next_value() {
        let mut offset = 0;
        assert_eq!(
            read_uleb128(&[0xFF, 0xFF, 0xFF, 0xFF, 0x0F], &mut offset),
            Ok(u32::MAX)
        );

        let mut invalid_offset = 0;
        assert_eq!(
            read_uleb128(&[0xFF, 0xFF, 0xFF, 0xFF, 0x10], &mut invalid_offset),
            Err(ModuleError::TruncatedUleb)
        );

        let mut code_length_module = [0; 13];
        code_length_module[..4].copy_from_slice(&MODULE_MAGIC);
        code_length_module[4] = MODULE_VERSION;
        code_length_module[6] = 1;
        code_length_module[8..12].fill(0xFF);
        code_length_module[12] = 0x0F;
        assert_eq!(
            parse_module(&code_length_module),
            Err(ModuleError::LengthOutOfBounds)
        );

        let mut const_length_module = [0; 14];
        const_length_module[..4].copy_from_slice(&MODULE_MAGIC);
        const_length_module[4] = MODULE_VERSION;
        const_length_module[6] = 1;
        const_length_module[9..13].fill(0xFF);
        const_length_module[13] = 0x0F;
        assert_eq!(
            parse_module(&const_length_module),
            Err(ModuleError::LengthOutOfBounds)
        );
    }

    #[test]
    fn module_length_failures_keep_serialized_error_precedence() {
        let code_length_without_const_length = [
            MODULE_MAGIC[0],
            MODULE_MAGIC[1],
            MODULE_MAGIC[2],
            MODULE_MAGIC[3],
            MODULE_VERSION,
            0,
            1,
            0,
            0xFF,
            0xFF,
            0xFF,
            0xFF,
            0x0F,
        ];
        assert_eq!(
            parse_module(&code_length_without_const_length),
            Err(ModuleError::LengthOutOfBounds)
        );

        let const_length_out_of_bounds = [
            MODULE_MAGIC[0],
            MODULE_MAGIC[1],
            MODULE_MAGIC[2],
            MODULE_MAGIC[3],
            MODULE_VERSION,
            0,
            1,
            0,
            0,
            0xFF,
            0xFF,
            0xFF,
            0xFF,
            0x0F,
        ];
        assert_eq!(
            parse_module(&const_length_out_of_bounds),
            Err(ModuleError::LengthOutOfBounds)
        );

        let truncated_code_length = [
            MODULE_MAGIC[0],
            MODULE_MAGIC[1],
            MODULE_MAGIC[2],
            MODULE_MAGIC[3],
            MODULE_VERSION,
            0,
            1,
            0,
            0x80,
        ];
        assert_eq!(
            parse_module(&truncated_code_length),
            Err(ModuleError::TruncatedUleb)
        );

        let trailing_after_empty_module = [
            MODULE_MAGIC[0],
            MODULE_MAGIC[1],
            MODULE_MAGIC[2],
            MODULE_MAGIC[3],
            MODULE_VERSION,
            0,
            1,
            0,
            0,
            0,
            0xAA,
        ];
        assert_eq!(
            parse_module(&trailing_after_empty_module),
            Err(ModuleError::TrailingBytes)
        );
    }

    #[test]
    fn validates_blink_code() {
        let module = Module {
            flags: FLAG_PROGRAM_MAY_RUN_FOREVER,
            max_stack: 4,
            code: BLINK_CODE,
            const_pool: &[],
        };
        validate(&module, CapabilitySet::blink_mvp(), 8).unwrap();
    }

    #[test]
    fn validates_push_bytes_const_pool_slice() {
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &[0x16, 0x01, 0x00, 0x02, 0x50],
            const_pool: &[0xAA, 0xBE, 0xEF],
        };

        validate(&module, CapabilitySet::empty(), 8).unwrap();
    }

    #[test]
    fn rejects_push_bytes_const_pool_out_of_bounds() {
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &[0x16, 0x02, 0x00, 0x02],
            const_pool: &[0xAA],
        };

        assert_eq!(
            validate(&module, CapabilitySet::empty(), 8),
            Err(ValidateError::ConstPoolOutOfBounds(0))
        );
    }

    #[test]
    fn rejects_push_bytes_larger_than_vm_buffer() {
        let const_pool = [0u8; MAX_BYTE_BUFFER_LEN + 1];
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &[0x16, 0x00, 0x00, (MAX_BYTE_BUFFER_LEN + 1) as u8],
            const_pool: &const_pool,
        };

        assert_eq!(
            validate(&module, CapabilitySet::empty(), 8),
            Err(ValidateError::ByteBufferTooLarge(0))
        );
    }

    #[test]
    fn collects_unique_required_capabilities() {
        let module = Module {
            flags: FLAG_PROGRAM_MAY_RUN_FOREVER,
            max_stack: 4,
            code: BLINK_CODE,
            const_pool: &[],
        };
        let mut capabilities = [0u16; 4];

        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();

        assert_eq!(count, 3);
        assert_eq!(
            &capabilities[..count],
            &[CAP_GPIO_OPEN, CAP_GPIO_WRITE, CAP_TIME_SLEEP_MS]
        );
    }

    #[test]
    fn collects_call_u16_capabilities() {
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &[0x41, 0x34, 0x12, 0x41, 0x34, 0x12],
            const_pool: &[],
        };
        let mut capabilities = [0u16; 2];

        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();

        assert_eq!(count, 1);
        assert_eq!(capabilities[0], 0x1234);
    }

    #[test]
    fn validates_led_matrix_frame_capability() {
        let module = Module {
            flags: 0,
            max_stack: 3,
            code: &[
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
            ],
            const_pool: &[],
        };

        validate(&module, CapabilitySet::blink_mvp().with_led_matrix(), 3).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_LED_MATRIX_FRAME]);
    }

    #[test]
    fn validates_pwm_write_capability() {
        let module = Module {
            flags: 0,
            max_stack: 2,
            code: &[0x12, 3, 0x13, 0x00, 0x80, 0x40, CAP_PWM_WRITE as u8],
            const_pool: &[],
        };

        validate(&module, CapabilitySet::blink_mvp().with_pwm(), 2).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_PWM_WRITE]);
    }

    #[test]
    fn validates_adc_read_capability() {
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &[0x12, 14, 0x40, CAP_ADC_READ as u8, 0x50],
            const_pool: &[],
        };

        validate(&module, CapabilitySet::blink_mvp().with_adc(), 1).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_ADC_READ]);
    }

    #[test]
    fn validates_dac_write_u12_capability() {
        let module = Module {
            flags: 0,
            max_stack: 2,
            code: &[0x12, 14, 0x13, 0x00, 0x08, 0x40, CAP_DAC_WRITE_U12 as u8],
            const_pool: &[],
        };

        validate(&module, CapabilitySet::blink_mvp().with_dac(), 2).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_DAC_WRITE_U12]);
    }

    #[test]
    fn validates_i2c_open_capability() {
        let module = Module {
            flags: 0,
            max_stack: 2,
            code: &[0x12, 0, 0x40, CAP_I2C_OPEN as u8, 0x50],
            const_pool: &[],
        };

        validate(&module, CapabilitySet::blink_mvp().with_i2c(), 2).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_I2C_OPEN]);
    }

    #[test]
    fn validates_i2c_write_u8_capability() {
        let module = Module {
            flags: FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES,
            max_stack: 4,
            code: &[0x20, 0x12, 0x3c, 0x12, 0xa5, 0x40, CAP_I2C_WRITE_U8 as u8],
            const_pool: &[],
        };

        validate(&module, CapabilitySet::blink_mvp().with_i2c(), 4).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_I2C_WRITE_U8]);
    }

    #[test]
    fn validates_i2c_read_u8_capability() {
        let module = Module {
            flags: FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES,
            max_stack: 3,
            code: &[0x20, 0x12, 0x3c, 0x40, CAP_I2C_READ_U8 as u8, 0x50],
            const_pool: &[],
        };

        validate(&module, CapabilitySet::blink_mvp().with_i2c(), 4).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_I2C_READ_U8]);
    }

    #[test]
    fn validates_i2c_write_capability() {
        let module = Module {
            flags: FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES,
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

        validate(&module, CapabilitySet::blink_mvp().with_i2c(), 4).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_I2C_WRITE]);
    }

    #[test]
    fn validates_i2c_read_capability() {
        let module = Module {
            flags: FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES,
            max_stack: 4,
            code: &[0x20, 0x12, 0x3c, 0x12, 0x03, 0x40, CAP_I2C_READ as u8, 0x50],
            const_pool: &[],
        };

        validate(&module, CapabilitySet::blink_mvp().with_i2c(), 4).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_I2C_READ]);
    }

    #[test]
    fn validates_spi_open_capability() {
        let module = Module {
            flags: 0,
            max_stack: 2,
            code: &[0x12, 0, 0x40, CAP_SPI_OPEN as u8, 0x50],
            const_pool: &[],
        };

        validate(&module, CapabilitySet::blink_mvp().with_spi(), 2).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_SPI_OPEN]);
    }

    #[test]
    fn validates_uart_open_capability() {
        let module = Module {
            flags: 0,
            max_stack: 2,
            code: &[0x12, 0, 0x40, CAP_UART_OPEN as u8, 0x50],
            const_pool: &[],
        };

        validate(&module, CapabilitySet::blink_mvp().with_uart(), 2).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_UART_OPEN]);
    }

    #[test]
    fn validates_uart_write_capability() {
        let module = Module {
            flags: FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES,
            max_stack: 3,
            code: &[0x20, 0x12, 0xa5, 0x40, CAP_UART_WRITE as u8],
            const_pool: &[],
        };

        validate(&module, CapabilitySet::blink_mvp().with_uart(), 3).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_UART_WRITE]);
    }

    #[test]
    fn validates_uart_read_capability() {
        let module = Module {
            flags: FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES,
            max_stack: 2,
            code: &[0x20, 0x40, CAP_UART_READ as u8, 0x50],
            const_pool: &[],
        };

        validate(&module, CapabilitySet::blink_mvp().with_uart(), 2).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_UART_READ]);
    }

    #[test]
    fn validates_can_open_capability() {
        let module = Module {
            flags: 0,
            max_stack: 2,
            code: &[0x12, 0, 0x40, CAP_CAN_OPEN as u8, 0x50],
            const_pool: &[],
        };

        validate(&module, CapabilitySet::blink_mvp().with_can(), 2).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_CAN_OPEN]);
    }

    #[test]
    fn validates_can_write_capability() {
        let module = Module {
            flags: FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES,
            max_stack: 3,
            code: &[0x20, 0x12, 0xa5, 0x40, CAP_CAN_WRITE as u8],
            const_pool: &[],
        };

        validate(&module, CapabilitySet::blink_mvp().with_can(), 3).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_CAN_WRITE]);
    }

    #[test]
    fn validates_can_read_capability() {
        let module = Module {
            flags: FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES,
            max_stack: 2,
            code: &[0x20, 0x40, CAP_CAN_READ as u8, 0x50],
            const_pool: &[],
        };

        validate(&module, CapabilitySet::blink_mvp().with_can(), 2).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_CAN_READ]);
    }

    #[test]
    fn validates_rtc_now_capability() {
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &[0x40, CAP_RTC_NOW as u8, 0x50],
            const_pool: &[],
        };

        validate(&module, CapabilitySet::blink_mvp().with_rtc(), 1).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_RTC_NOW]);
    }

    #[test]
    fn validates_rtc_set_capability() {
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &[0x14, 0x00, 0xf1, 0x53, 0x65, 0x40, CAP_RTC_SET as u8],
            const_pool: &[],
        };

        validate(&module, CapabilitySet::blink_mvp().with_rtc(), 1).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_RTC_SET]);
    }

    #[test]
    fn validates_watchdog_configure_capability() {
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &[
                0x14,
                0xd0,
                0x07,
                0x00,
                0x00,
                0x40,
                CAP_WATCHDOG_CONFIGURE as u8,
            ],
            const_pool: &[],
        };

        validate(&module, CapabilitySet::blink_mvp().with_watchdog(), 1).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_WATCHDOG_CONFIGURE]);
    }

    #[test]
    fn validates_watchdog_kick_capability() {
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &[0x40, CAP_WATCHDOG_KICK as u8],
            const_pool: &[],
        };

        validate(&module, CapabilitySet::blink_mvp().with_watchdog(), 1).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_WATCHDOG_KICK]);
    }

    #[test]
    fn validates_storage_write_capability() {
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

        validate(&module, CapabilitySet::blink_mvp().with_storage(), 3).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_STORAGE_WRITE]);
    }

    #[test]
    fn validates_storage_read_capability() {
        let module = Module {
            flags: 0,
            max_stack: 3,
            code: &[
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
            ],
            const_pool: &[],
        };

        validate(&module, CapabilitySet::blink_mvp().with_storage(), 3).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_STORAGE_READ]);
    }

    #[test]
    fn validates_storage_size_capability() {
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &[0x12, 0x00, 0x40, CAP_STORAGE_SIZE as u8, 0x50],
            const_pool: &[],
        };

        validate(&module, CapabilitySet::blink_mvp().with_storage(), 1).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_STORAGE_SIZE]);
    }

    #[test]
    fn validates_network_wifi_association_capability() {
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
                0x50,
            ],
            const_pool: b"ssidpass",
        };

        validate(&module, CapabilitySet::blink_mvp().with_network_wifi(), 3).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_NETWORK_WIFI_ASSOCIATE]);
    }

    #[test]
    fn validates_network_wifi_status_and_disconnect_capabilities() {
        let status = Module {
            flags: 0,
            max_stack: 1,
            code: &[0x12, 0x00, 0x40, CAP_NETWORK_WIFI_STATUS as u8, 0x50],
            const_pool: &[],
        };
        let disconnect = Module {
            flags: 0,
            max_stack: 1,
            code: &[0x12, 0x00, 0x40, CAP_NETWORK_WIFI_DISCONNECT as u8],
            const_pool: &[],
        };

        validate(&status, CapabilitySet::blink_mvp().with_network_wifi(), 1).unwrap();
        validate(
            &disconnect,
            CapabilitySet::blink_mvp().with_network_wifi(),
            1,
        )
        .unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&status, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_NETWORK_WIFI_STATUS]);
        let count = collect_required_capabilities(&disconnect, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_NETWORK_WIFI_DISCONNECT]);
    }

    #[test]
    fn validates_network_dns_resolve_capability() {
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

        validate(&module, CapabilitySet::blink_mvp().with_network_dns(), 2).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_NETWORK_DNS_RESOLVE]);
    }

    #[test]
    fn validates_network_dns_set_server_capability() {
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
            ],
            const_pool: &[],
        };

        validate(&module, CapabilitySet::blink_mvp().with_network_dns(), 2).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_NETWORK_DNS_SET_SERVER]);
    }

    #[test]
    fn validates_network_dns_query_capability() {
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

        validate(&module, CapabilitySet::blink_mvp().with_network_dns(), 2).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_NETWORK_DNS_QUERY]);
    }

    #[test]
    fn validates_network_dns_response_ipv4_capability() {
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
            const_pool: &[0; MAX_BYTE_BUFFER_LEN],
        };

        validate(&module, CapabilitySet::blink_mvp().with_network_dns(), 2).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_NETWORK_DNS_RESPONSE_IPV4]);
    }

    #[test]
    fn validates_network_tcp_connected_capability() {
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &[0x12, 0x00, 0x40, CAP_NETWORK_TCP_CONNECTED as u8, 0x50],
            const_pool: &[],
        };

        validate(&module, CapabilitySet::blink_mvp().with_network_tcp(), 1).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_NETWORK_TCP_CONNECTED]);
    }

    #[test]
    fn validates_network_tcp_available_capability() {
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &[0x12, 0x00, 0x40, CAP_NETWORK_TCP_AVAILABLE as u8, 0x50],
            const_pool: &[],
        };

        validate(&module, CapabilitySet::blink_mvp().with_network_tcp(), 1).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_NETWORK_TCP_AVAILABLE]);
    }

    #[test]
    fn validates_network_udp_available_capability() {
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &[0x12, 0x00, 0x40, CAP_NETWORK_UDP_AVAILABLE as u8, 0x50],
            const_pool: &[],
        };

        validate(&module, CapabilitySet::blink_mvp().with_network_udp(), 1).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_NETWORK_UDP_AVAILABLE]);
    }

    #[test]
    fn validates_network_udp_buffer_capabilities() {
        let write = Module {
            flags: 0,
            max_stack: 2,
            code: &[
                0x12,
                0x00,
                0x16,
                0x00,
                0x00,
                0x03,
                0x40,
                CAP_NETWORK_UDP_WRITE_BYTES as u8,
            ],
            const_pool: b"dns",
        };
        let read = Module {
            flags: 0,
            max_stack: 2,
            code: &[
                0x12,
                0x00,
                0x12,
                0x03,
                0x40,
                CAP_NETWORK_UDP_READ_BYTES as u8,
                0x50,
            ],
            const_pool: &[],
        };

        validate(&write, CapabilitySet::blink_mvp().with_network_udp(), 2).unwrap();
        validate(&read, CapabilitySet::blink_mvp().with_network_udp(), 2).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&write, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_NETWORK_UDP_WRITE_BYTES]);
        let count = collect_required_capabilities(&read, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_NETWORK_UDP_READ_BYTES]);
    }

    #[test]
    fn validates_network_dns_udp_exchange_capability() {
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

        validate(
            &module,
            CapabilitySet::blink_mvp()
                .with_network_dns()
                .with_network_udp(),
            5,
        )
        .unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_NETWORK_DNS_EXCHANGE_UDP]);
    }

    #[test]
    fn validates_network_dns_udp_exchange_retry_capability() {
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
                0x03,
                0x13,
                0x19,
                0x00,
                0x40,
                CAP_NETWORK_DNS_EXCHANGE_UDP_RETRY as u8,
                0x50,
            ],
            const_pool: b"example",
        };

        validate(
            &module,
            CapabilitySet::blink_mvp()
                .with_network_dns()
                .with_network_udp(),
            7,
        )
        .unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(
            &capabilities[..count],
            &[CAP_NETWORK_DNS_EXCHANGE_UDP_RETRY]
        );
    }

    #[test]
    fn validates_network_dns_udp_exchange_fallback_capability() {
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

        validate(
            &module,
            CapabilitySet::blink_mvp()
                .with_network_dns()
                .with_network_udp(),
            8,
        )
        .unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(
            &capabilities[..count],
            &[CAP_NETWORK_DNS_EXCHANGE_UDP_FALLBACK]
        );
    }

    #[test]
    fn validates_spi_transfer_capability() {
        let module = Module {
            flags: FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES,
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

        validate(&module, CapabilitySet::blink_mvp().with_spi(), 5).unwrap();
        let mut capabilities = [0u16; 1];
        let count = collect_required_capabilities(&module, &mut capabilities).unwrap();
        assert_eq!(&capabilities[..count], &[CAP_SPI_TRANSFER]);
    }

    #[test]
    fn rejects_pwm_write_without_capability() {
        let module = Module {
            flags: 0,
            max_stack: 2,
            code: &[0x12, 3, 0x13, 0x00, 0x80, 0x40, CAP_PWM_WRITE as u8],
            const_pool: &[],
        };

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 2),
            Err(ValidateError::UnsupportedCapability(CAP_PWM_WRITE))
        );
    }

    #[test]
    fn rejects_adc_read_without_capability() {
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &[0x12, 14, 0x40, CAP_ADC_READ as u8, 0x50],
            const_pool: &[],
        };

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 1),
            Err(ValidateError::UnsupportedCapability(CAP_ADC_READ))
        );
    }

    #[test]
    fn rejects_dac_write_u12_without_capability() {
        let module = Module {
            flags: 0,
            max_stack: 2,
            code: &[0x12, 14, 0x13, 0x00, 0x08, 0x40, CAP_DAC_WRITE_U12 as u8],
            const_pool: &[],
        };

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 2),
            Err(ValidateError::UnsupportedCapability(CAP_DAC_WRITE_U12))
        );
    }

    #[test]
    fn rejects_i2c_open_without_capability() {
        let module = Module {
            flags: 0,
            max_stack: 2,
            code: &[0x12, 0, 0x40, CAP_I2C_OPEN as u8, 0x50],
            const_pool: &[],
        };

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 2),
            Err(ValidateError::UnsupportedCapability(CAP_I2C_OPEN))
        );
    }

    #[test]
    fn rejects_spi_open_without_capability() {
        let module = Module {
            flags: 0,
            max_stack: 2,
            code: &[0x12, 0, 0x40, CAP_SPI_OPEN as u8, 0x50],
            const_pool: &[],
        };

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 2),
            Err(ValidateError::UnsupportedCapability(CAP_SPI_OPEN))
        );
    }

    #[test]
    fn rejects_uart_open_without_capability() {
        let module = Module {
            flags: 0,
            max_stack: 2,
            code: &[0x12, 0, 0x40, CAP_UART_OPEN as u8, 0x50],
            const_pool: &[],
        };

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 2),
            Err(ValidateError::UnsupportedCapability(CAP_UART_OPEN))
        );
    }

    #[test]
    fn rejects_uart_write_without_capability() {
        let module = Module {
            flags: FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES,
            max_stack: 3,
            code: &[0x20, 0x12, 0xa5, 0x40, CAP_UART_WRITE as u8],
            const_pool: &[],
        };

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 3),
            Err(ValidateError::UnsupportedCapability(CAP_UART_WRITE))
        );
    }

    #[test]
    fn rejects_uart_read_without_capability() {
        let module = Module {
            flags: FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES,
            max_stack: 2,
            code: &[0x20, 0x40, CAP_UART_READ as u8, 0x50],
            const_pool: &[],
        };

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 2),
            Err(ValidateError::UnsupportedCapability(CAP_UART_READ))
        );
    }

    #[test]
    fn rejects_can_open_without_capability() {
        let module = Module {
            flags: 0,
            max_stack: 2,
            code: &[0x12, 0, 0x40, CAP_CAN_OPEN as u8, 0x50],
            const_pool: &[],
        };

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 2),
            Err(ValidateError::UnsupportedCapability(CAP_CAN_OPEN))
        );
    }

    #[test]
    fn rejects_can_write_without_capability() {
        let module = Module {
            flags: FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES,
            max_stack: 3,
            code: &[0x20, 0x12, 0xa5, 0x40, CAP_CAN_WRITE as u8],
            const_pool: &[],
        };

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 3),
            Err(ValidateError::UnsupportedCapability(CAP_CAN_WRITE))
        );
    }

    #[test]
    fn rejects_can_read_without_capability() {
        let module = Module {
            flags: FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES,
            max_stack: 2,
            code: &[0x20, 0x40, CAP_CAN_READ as u8, 0x50],
            const_pool: &[],
        };

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 2),
            Err(ValidateError::UnsupportedCapability(CAP_CAN_READ))
        );
    }

    #[test]
    fn rejects_rtc_now_without_capability() {
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &[0x40, CAP_RTC_NOW as u8, 0x50],
            const_pool: &[],
        };

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 1),
            Err(ValidateError::UnsupportedCapability(CAP_RTC_NOW))
        );
    }

    #[test]
    fn rejects_rtc_set_without_capability() {
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &[0x14, 0x00, 0xf1, 0x53, 0x65, 0x40, CAP_RTC_SET as u8],
            const_pool: &[],
        };

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 1),
            Err(ValidateError::UnsupportedCapability(CAP_RTC_SET))
        );
    }

    #[test]
    fn rejects_watchdog_configure_without_capability() {
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &[
                0x14,
                0xd0,
                0x07,
                0x00,
                0x00,
                0x40,
                CAP_WATCHDOG_CONFIGURE as u8,
            ],
            const_pool: &[],
        };

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 1),
            Err(ValidateError::UnsupportedCapability(CAP_WATCHDOG_CONFIGURE))
        );
    }

    #[test]
    fn rejects_watchdog_kick_without_capability() {
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &[0x40, CAP_WATCHDOG_KICK as u8],
            const_pool: &[],
        };

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 1),
            Err(ValidateError::UnsupportedCapability(CAP_WATCHDOG_KICK))
        );
    }

    #[test]
    fn rejects_storage_write_without_capability() {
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

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 3),
            Err(ValidateError::UnsupportedCapability(CAP_STORAGE_WRITE))
        );
    }

    #[test]
    fn rejects_storage_read_without_capability() {
        let module = Module {
            flags: 0,
            max_stack: 3,
            code: &[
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
            ],
            const_pool: &[],
        };

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 3),
            Err(ValidateError::UnsupportedCapability(CAP_STORAGE_READ))
        );
    }

    #[test]
    fn rejects_storage_size_without_capability() {
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &[0x12, 0x00, 0x40, CAP_STORAGE_SIZE as u8, 0x50],
            const_pool: &[],
        };

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 1),
            Err(ValidateError::UnsupportedCapability(CAP_STORAGE_SIZE))
        );
    }

    #[test]
    fn rejects_network_wifi_associate_without_capability() {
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
                0x50,
            ],
            const_pool: b"ssidpass",
        };

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 3),
            Err(ValidateError::UnsupportedCapability(
                CAP_NETWORK_WIFI_ASSOCIATE
            ))
        );
    }

    #[test]
    fn rejects_network_dns_resolve_without_capability() {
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

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 2),
            Err(ValidateError::UnsupportedCapability(
                CAP_NETWORK_DNS_RESOLVE
            ))
        );
    }

    #[test]
    fn rejects_network_dns_set_server_without_capability() {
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
            ],
            const_pool: &[],
        };

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 2),
            Err(ValidateError::UnsupportedCapability(
                CAP_NETWORK_DNS_SET_SERVER
            ))
        );
    }

    #[test]
    fn rejects_network_dns_query_without_capability() {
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

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 2),
            Err(ValidateError::UnsupportedCapability(CAP_NETWORK_DNS_QUERY))
        );
    }

    #[test]
    fn rejects_network_dns_response_ipv4_without_capability() {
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
            const_pool: &[0; MAX_BYTE_BUFFER_LEN],
        };

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 2),
            Err(ValidateError::UnsupportedCapability(
                CAP_NETWORK_DNS_RESPONSE_IPV4
            ))
        );
    }

    #[test]
    fn rejects_network_tcp_connected_without_capability() {
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &[0x12, 0x00, 0x40, CAP_NETWORK_TCP_CONNECTED as u8, 0x50],
            const_pool: &[],
        };

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 1),
            Err(ValidateError::UnsupportedCapability(
                CAP_NETWORK_TCP_CONNECTED
            ))
        );
    }

    #[test]
    fn rejects_network_tcp_available_without_capability() {
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &[0x12, 0x00, 0x40, CAP_NETWORK_TCP_AVAILABLE as u8, 0x50],
            const_pool: &[],
        };

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 1),
            Err(ValidateError::UnsupportedCapability(
                CAP_NETWORK_TCP_AVAILABLE
            ))
        );
    }

    #[test]
    fn rejects_network_udp_available_without_capability() {
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &[0x12, 0x00, 0x40, CAP_NETWORK_UDP_AVAILABLE as u8, 0x50],
            const_pool: &[],
        };

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 1),
            Err(ValidateError::UnsupportedCapability(
                CAP_NETWORK_UDP_AVAILABLE
            ))
        );
    }

    #[test]
    fn rejects_network_udp_buffers_without_capability() {
        let write = Module {
            flags: 0,
            max_stack: 2,
            code: &[
                0x12,
                0x00,
                0x16,
                0x00,
                0x00,
                0x03,
                0x40,
                CAP_NETWORK_UDP_WRITE_BYTES as u8,
            ],
            const_pool: b"dns",
        };
        let read = Module {
            flags: 0,
            max_stack: 2,
            code: &[
                0x12,
                0x00,
                0x12,
                0x03,
                0x40,
                CAP_NETWORK_UDP_READ_BYTES as u8,
                0x50,
            ],
            const_pool: &[],
        };

        assert_eq!(
            validate(&write, CapabilitySet::blink_mvp(), 2),
            Err(ValidateError::UnsupportedCapability(
                CAP_NETWORK_UDP_WRITE_BYTES
            ))
        );
        assert_eq!(
            validate(&read, CapabilitySet::blink_mvp(), 2),
            Err(ValidateError::UnsupportedCapability(
                CAP_NETWORK_UDP_READ_BYTES
            ))
        );
    }

    #[test]
    fn rejects_network_dns_udp_exchange_without_both_capabilities() {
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

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 5),
            Err(ValidateError::UnsupportedCapability(
                CAP_NETWORK_DNS_EXCHANGE_UDP
            ))
        );
        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp().with_network_dns(), 5),
            Err(ValidateError::UnsupportedCapability(
                CAP_NETWORK_DNS_EXCHANGE_UDP
            ))
        );
        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp().with_network_udp(), 5),
            Err(ValidateError::UnsupportedCapability(
                CAP_NETWORK_DNS_EXCHANGE_UDP
            ))
        );
    }

    #[test]
    fn rejects_network_dns_udp_exchange_retry_without_both_capabilities() {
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
                0x03,
                0x13,
                0x19,
                0x00,
                0x40,
                CAP_NETWORK_DNS_EXCHANGE_UDP_RETRY as u8,
                0x50,
            ],
            const_pool: b"example",
        };

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 7),
            Err(ValidateError::UnsupportedCapability(
                CAP_NETWORK_DNS_EXCHANGE_UDP_RETRY
            ))
        );
        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp().with_network_dns(), 7),
            Err(ValidateError::UnsupportedCapability(
                CAP_NETWORK_DNS_EXCHANGE_UDP_RETRY
            ))
        );
        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp().with_network_udp(), 7),
            Err(ValidateError::UnsupportedCapability(
                CAP_NETWORK_DNS_EXCHANGE_UDP_RETRY
            ))
        );
    }

    #[test]
    fn rejects_network_dns_udp_exchange_fallback_without_both_capabilities() {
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

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 8),
            Err(ValidateError::UnsupportedCapability(
                CAP_NETWORK_DNS_EXCHANGE_UDP_FALLBACK
            ))
        );
        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp().with_network_dns(), 8),
            Err(ValidateError::UnsupportedCapability(
                CAP_NETWORK_DNS_EXCHANGE_UDP_FALLBACK
            ))
        );
        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp().with_network_udp(), 8),
            Err(ValidateError::UnsupportedCapability(
                CAP_NETWORK_DNS_EXCHANGE_UDP_FALLBACK
            ))
        );
    }

    #[test]
    fn rejects_spi_transfer_without_capability() {
        let module = Module {
            flags: FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES,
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

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 5),
            Err(ValidateError::UnsupportedCapability(CAP_SPI_TRANSFER))
        );
    }

    #[test]
    fn rejects_i2c_write_u8_without_capability() {
        let module = Module {
            flags: FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES,
            max_stack: 4,
            code: &[0x20, 0x12, 0x3c, 0x12, 0xa5, 0x40, CAP_I2C_WRITE_U8 as u8],
            const_pool: &[],
        };

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 4),
            Err(ValidateError::UnsupportedCapability(CAP_I2C_WRITE_U8))
        );
    }

    #[test]
    fn rejects_i2c_read_u8_without_capability() {
        let module = Module {
            flags: FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES,
            max_stack: 3,
            code: &[0x20, 0x12, 0x3c, 0x40, CAP_I2C_READ_U8 as u8, 0x50],
            const_pool: &[],
        };

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 4),
            Err(ValidateError::UnsupportedCapability(CAP_I2C_READ_U8))
        );
    }

    #[test]
    fn rejects_i2c_write_without_capability() {
        let module = Module {
            flags: FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES,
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

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 4),
            Err(ValidateError::UnsupportedCapability(CAP_I2C_WRITE))
        );
    }

    #[test]
    fn rejects_i2c_read_without_capability() {
        let module = Module {
            flags: FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES,
            max_stack: 4,
            code: &[0x20, 0x12, 0x3c, 0x12, 0x03, 0x40, CAP_I2C_READ as u8, 0x50],
            const_pool: &[],
        };

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 4),
            Err(ValidateError::UnsupportedCapability(CAP_I2C_READ))
        );
    }

    #[test]
    fn rejects_i2c_transfer_without_capability() {
        let module = Module {
            flags: FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES,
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

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 5),
            Err(ValidateError::UnsupportedCapability(CAP_I2C_TRANSFER))
        );
    }

    #[test]
    fn rejects_led_matrix_frame_without_capability() {
        let module = Module {
            flags: 0,
            max_stack: 3,
            code: &[
                0x14,
                0,
                0,
                0,
                0,
                0x14,
                0,
                0,
                0,
                0,
                0x14,
                0,
                0,
                0,
                0,
                0x40,
                CAP_LED_MATRIX_FRAME as u8,
            ],
            const_pool: &[],
        };

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 3),
            Err(ValidateError::UnsupportedCapability(CAP_LED_MATRIX_FRAME))
        );
    }

    #[test]
    fn persistent_handle_modules_validate_with_existing_stack_handle() {
        let module = Module {
            flags: FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES,
            max_stack: 1,
            code: &[0x40, CAP_GPIO_CLOSE as u8],
            const_pool: &[],
        };

        validate(&module, CapabilitySet::blink_mvp(), 8).unwrap();
    }

    #[test]
    fn handle_stack_modules_without_persistent_flag_still_underflow() {
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &[0x40, CAP_GPIO_CLOSE as u8],
            const_pool: &[],
        };

        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 8),
            Err(ValidateError::StackUnderflow(0))
        );
    }

    #[test]
    fn rejects_capability_output_overflow() {
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &[0x40, 0x01, 0x40, 0x02],
            const_pool: &[],
        };
        let mut capabilities = [0u16; 1];

        assert_eq!(
            collect_required_capabilities(&module, &mut capabilities),
            Err(RequiredCapabilitiesError::OutputTooSmall)
        );
    }

    #[test]
    fn reports_decode_error_while_collecting_capabilities() {
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &[0x41, 0x01],
            const_pool: &[],
        };
        let mut capabilities = [0u16; 1];

        assert_eq!(
            collect_required_capabilities(&module, &mut capabilities),
            Err(RequiredCapabilitiesError::Decode(
                DecodeError::UnexpectedEof
            ))
        );
    }

    #[test]
    fn rejects_jump_into_operand() {
        let code = [0x12, 0x01, 0x30, 0xfd];
        let module = Module {
            flags: 0,
            max_stack: 2,
            code: &code,
            const_pool: &[],
        };
        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 8),
            Err(ValidateError::JumpTargetNotBoundary(1))
        );
    }

    #[test]
    fn accepts_branch_target_at_exact_end_of_code() {
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &[0x30, 0x00],
            const_pool: &[],
        };
        assert_eq!(validate(&module, CapabilitySet::blink_mvp(), 1), Ok(()));
    }

    #[test]
    fn rejects_branch_target_underflow() {
        let module = Module {
            flags: 0,
            max_stack: 1,
            code: &[0x30, 0x80],
            const_pool: &[],
        };
        assert_eq!(
            validate(&module, CapabilitySet::blink_mvp(), 1),
            Err(ValidateError::JumpTargetOutOfBounds(0))
        );
    }

    #[test]
    fn validates_wide_branch_targets_with_public_api() {
        let mut valid_code = vec![0x01; 40_000];
        valid_code[39_998..40_000].copy_from_slice(&[0x30, 0xfe]);
        let valid_module = Module {
            flags: 0,
            max_stack: 1,
            code: &valid_code,
            const_pool: &[],
        };
        assert_eq!(
            validate(&valid_module, CapabilitySet::blink_mvp(), 1),
            Ok(())
        );

        let mut oob_code = vec![0x01; 65_520];
        oob_code[65_518..65_520].copy_from_slice(&[0x30, 0x7f]);
        let oob_module = Module {
            flags: 0,
            max_stack: 1,
            code: &oob_code,
            const_pool: &[],
        };
        assert_eq!(
            validate(&oob_module, CapabilitySet::blink_mvp(), 1),
            Err(ValidateError::JumpTargetOutOfBounds(65_647))
        );

        let mut legal_16_bit_module_code = vec![0x01; 32_755];
        legal_16_bit_module_code[32_753..32_755].copy_from_slice(&[0x30, 0x7f]);
        let legal_16_bit_module = Module {
            flags: 0,
            max_stack: 1,
            code: &legal_16_bit_module_code,
            const_pool: &[],
        };
        assert_eq!(
            validate(&legal_16_bit_module, CapabilitySet::blink_mvp(), 1),
            Err(ValidateError::JumpTargetOutOfBounds(32_882))
        );
    }

    #[test]
    fn checked_branch_target_matches_independent_u16_i8_oracle() {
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
        assert_eq!(40_000_i32 - 2, 39_998);
        assert_eq!(old_narrowing(40_000, -2), -25_538);
        assert_eq!(65_520_i32 + 127, 65_647);
        assert_eq!(old_narrowing(65_520, 127), 111);
        assert_eq!(32_755_i32 + 127, 32_882);
        assert_eq!(old_narrowing(32_755, 127), -32_654);
    }

    #[test]
    fn rejects_missing_capability() {
        let module = Module {
            flags: 0,
            max_stack: 2,
            code: &[0x13, 0x01, 0x00, 0x40, 0x10],
            const_pool: &[],
        };
        assert_eq!(
            validate(&module, CapabilitySet::empty(), 8),
            Err(ValidateError::UnsupportedCapability(CAP_TIME_SLEEP_MS))
        );
    }

    /// The rule against itself written the long way, in 64-bit arithmetic
    /// that cannot overflow: every attempt count and every backoff, for no
    /// resolver, one, two and the most a `u8` holds.
    #[test]
    fn the_dns_wait_rule_matches_the_arithmetic_for_every_argument() {
        for resolvers in [0u8, 1, 2, u8::MAX] {
            for attempts in 0..=u8::MAX {
                for backoff_ms in 0..=u16::MAX {
                    let exchanges = u64::from(attempts) * u64::from(resolvers);
                    let allowed = (1..=8).contains(&exchanges)
                        && (exchanges - 1) * u64::from(backoff_ms) <= 65_535;
                    assert_eq!(
                        dns_call_wait_is_bounded(attempts, resolvers, backoff_ms),
                        allowed,
                        "attempts {attempts} resolvers {resolvers} backoff {backoff_ms}"
                    );
                }
            }
        }
        assert_eq!(MAX_CALL_SLEEP_MS, 65_535);
        assert_eq!(MAX_DNS_EXCHANGES_PER_CALL, 8);
        // Usable where a constant is needed: these two are evaluated by the
        // compiler, and the build fails if either is wrong.
        const _: () = assert!(dns_call_wait_is_bounded(2, 2, 21_845));
        const _: () = assert!(!dns_call_wait_is_bounded(2, 2, 21_846));
    }
}
