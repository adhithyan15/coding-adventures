#![no_std]

#[cfg(test)]
extern crate std;

#[cfg(feature = "fast-form")]
mod live_fast;

#[cfg(feature = "fast-form")]
use board_vm_runtime::fast::Port;

use board_vm_ir::features::{call_feature, CALL_FEATURES};
use board_vm_ir::{
    called_capability, decode_next, parse_module, validate, FeatureSet, CAP_ADC_READ, CAP_CAN_OPEN,
    CAP_CAN_READ, CAP_CAN_WRITE, CAP_DAC_WRITE_U12, CAP_GPIO_CLOSE, CAP_GPIO_OPEN, CAP_GPIO_READ,
    CAP_GPIO_WRITE, CAP_I2C_OPEN, CAP_I2C_READ, CAP_I2C_READ_U8, CAP_I2C_TRANSFER, CAP_I2C_WRITE,
    CAP_I2C_WRITE_U8, CAP_LED_MATRIX_FRAME, CAP_NETWORK_DNS_EXCHANGE_UDP,
    CAP_NETWORK_DNS_EXCHANGE_UDP_FALLBACK, CAP_NETWORK_DNS_EXCHANGE_UDP_RETRY,
    CAP_NETWORK_DNS_QUERY, CAP_NETWORK_DNS_RESOLVE, CAP_NETWORK_DNS_RESPONSE_IPV4,
    CAP_NETWORK_DNS_SET_SERVER, CAP_NETWORK_TCP_AVAILABLE, CAP_NETWORK_TCP_CLOSE,
    CAP_NETWORK_TCP_CONNECTED, CAP_NETWORK_TCP_OPEN, CAP_NETWORK_TCP_READ, CAP_NETWORK_TCP_WRITE,
    CAP_NETWORK_UDP_AVAILABLE, CAP_NETWORK_UDP_CLOSE, CAP_NETWORK_UDP_OPEN, CAP_NETWORK_UDP_READ,
    CAP_NETWORK_UDP_READ_BYTES, CAP_NETWORK_UDP_WRITE, CAP_NETWORK_UDP_WRITE_BYTES,
    CAP_NETWORK_WIFI_ASSOCIATE, CAP_NETWORK_WIFI_DISCONNECT, CAP_NETWORK_WIFI_STATUS,
    CAP_PWM_WRITE, CAP_RTC_NOW, CAP_RTC_SET, CAP_SPI_OPEN, CAP_SPI_TRANSFER, CAP_STORAGE_READ,
    CAP_STORAGE_SIZE, CAP_STORAGE_WRITE, CAP_TIME_NOW_MS, CAP_TIME_SLEEP_MS, CAP_UART_OPEN,
    CAP_UART_READ, CAP_UART_WRITE, CAP_WATCHDOG_CONFIGURE, CAP_WATCHDOG_KICK,
};
use core::convert::Infallible;

use board_vm_protocol::{
    decode_frame, decode_hello, decode_program_begin, decode_program_chunk, decode_program_end,
    decode_run_request, decode_store_program, decode_wire_frame, encode_caps_report,
    encode_error_payload, encode_frame, encode_hello_ack, encode_program_begin,
    encode_program_chunk, encode_program_end, encode_run_report_header, encode_value,
    encode_wire_frame, CapabilityDescriptor, CapsReportHeader, ErrorPayload, Frame, HelloAck,
    MessageType, ProgramBegin, ProgramChunk, ProgramEnd, ProtocolError, RunReportHeader,
    RunRequest, RunStatus as ProtocolRunStatus, Value as ProtocolValue, CAP_FLAG_BYTECODE_CALLABLE,
    CAP_FLAG_PROTOCOL_FEATURE, CAP_PROGRAM_RAM_EXEC, CAP_PROGRAM_STORE, FLAG_IS_ERROR_RESPONSE,
    FLAG_IS_RESPONSE, NO_BYTECODE_OFFSET, NO_PROGRAM_ID, RUN_FLAG_BACKGROUND_RUN,
    RUN_FLAG_KEEP_HANDLES_AFTER_RUN, RUN_FLAG_RESET_VM_BEFORE_RUN,
};
use board_vm_runtime::{
    Abandoned, BoardHal, HalError, RunCursor, RunEnd, RunReport as RuntimeRunReport,
    RunStatus as RuntimeRunStatus, Runtime, RuntimeError, Value as RuntimeValue,
};

pub const DEFAULT_DEVICE_RUNTIME_ID: &str = "board-vm-device";
pub const DEFAULT_MAX_FRAME_PAYLOAD: u16 = 256;
/// The instruction budget of one background slice, and the most a caller of
/// `poll_background` can ask for.
///
/// The runtime checks a budget only at slice entry, after a taken backward
/// jump, and when a capability call that may have waited returns (BVM03,
/// "Instruction Budget"), so a budget of 1 does not mean "one instruction".
/// It means "stop at the first check point": a slice runs from where the
/// program is to the end of the lap it is in, or to the return of the first
/// call that may wait (a sleep, a bus transfer, a socket), or to the
/// program's end, whichever comes first. That is the smallest unit a slice
/// can be, and the device takes the smallest so that it returns to its
/// transport as often as the program allows. Any larger budget `b` would run
/// two laps of a loop `b - 1` instructions long, and a lap's sleeps with it.
///
/// What this bounds: a background slice executes at most as many
/// instructions as the program has bytes, and makes at most one waiting
/// call. `poll_background` is synchronous, so that one call is also the
/// longest the device can be away from `STOP`, `RESET_VM` and `PING`. The
/// runtime lets no call sleep for more than 65.535 seconds in total (one
/// `time.sleep_ms`, or all the backoff of one retrying DNS call, which also
/// makes at most 8 exchanges). Beyond sleeping, a call is HAL calls whose
/// timeouts the board owns, at most 32 of them: with `T` the longest one HAL
/// call may block, a slice is away for at most `65.535 s + 32 * T` plus the
/// dispatch of one program length (BVM03, "The wall-time bound"). A HAL
/// that can block for ever makes that infinite, so a board that must answer
/// its host needs a HAL with timeouts. The device cannot shorten a single
/// call; a deployment that needs a tighter answer time bounds it in its HAL
/// or refuses the program at admission.
///
/// What it costs: a program whose laps are very short does little work
/// between two looks at the transport.
pub const DEFAULT_BACKGROUND_INSTRUCTION_SLICE: u32 = 1;

/// What a run ended by a stopped clock is told (BVM27 2.2).
const CLOCK_STUCK_MESSAGE: &str = "board clock is not advancing";

pub const ERROR_INVALID_FRAME: u16 = 0x0001;
pub const ERROR_UNSUPPORTED_MESSAGE: u16 = 0x0003;
pub const ERROR_PAYLOAD_TOO_LARGE: u16 = 0x0004;
pub const ERROR_BAD_CRC: u16 = 0x0005;
pub const ERROR_INVALID_PROGRAM: u16 = 0x0200;
pub const ERROR_INVALID_BYTECODE: u16 = 0x0201;
pub const ERROR_BOARD_FAULT: u16 = 0x0400;

const GPIO_OPEN_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_GPIO_OPEN,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "gpio.open",
};
const GPIO_WRITE_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_GPIO_WRITE,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "gpio.write",
};
const GPIO_READ_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_GPIO_READ,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "gpio.read",
};
const GPIO_CLOSE_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_GPIO_CLOSE,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "gpio.close",
};
const TIME_SLEEP_MS_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_TIME_SLEEP_MS,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "time.sleep_ms",
};
const TIME_NOW_MS_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_TIME_NOW_MS,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "time.now_ms",
};
const PWM_WRITE_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_PWM_WRITE,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "pwm.write",
};
const ADC_READ_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_ADC_READ,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "adc.read",
};
const DAC_WRITE_U12_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_DAC_WRITE_U12,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "dac.write_u12",
};
const I2C_OPEN_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_I2C_OPEN,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "i2c.open",
};
const I2C_WRITE_U8_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_I2C_WRITE_U8,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "i2c.write_u8",
};
const I2C_READ_U8_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_I2C_READ_U8,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "i2c.read_u8",
};
const I2C_WRITE_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_I2C_WRITE,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "i2c.write",
};
const I2C_READ_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_I2C_READ,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "i2c.read",
};
const I2C_TRANSFER_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_I2C_TRANSFER,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "i2c.transfer",
};
const SPI_OPEN_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_SPI_OPEN,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "spi.open",
};
const SPI_TRANSFER_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_SPI_TRANSFER,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "spi.transfer",
};
const UART_OPEN_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_UART_OPEN,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "uart.open",
};
const UART_WRITE_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_UART_WRITE,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "uart.write",
};
const UART_READ_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_UART_READ,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "uart.read",
};
const CAN_OPEN_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_CAN_OPEN,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "can.open",
};
const CAN_WRITE_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_CAN_WRITE,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "can.write",
};
const CAN_READ_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_CAN_READ,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "can.read",
};
const RTC_NOW_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_RTC_NOW,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "rtc.now",
};
const RTC_SET_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_RTC_SET,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "rtc.set",
};
const WATCHDOG_CONFIGURE_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_WATCHDOG_CONFIGURE,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "watchdog.configure",
};
const WATCHDOG_KICK_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_WATCHDOG_KICK,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "watchdog.kick",
};
const STORAGE_WRITE_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_STORAGE_WRITE,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "storage.write",
};
const STORAGE_READ_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_STORAGE_READ,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "storage.read",
};
const STORAGE_SIZE_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_STORAGE_SIZE,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "storage.size",
};
const NETWORK_TCP_OPEN_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_NETWORK_TCP_OPEN,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "network.tcp.open",
};
const NETWORK_TCP_WRITE_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_NETWORK_TCP_WRITE,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "network.tcp.write",
};
const NETWORK_TCP_READ_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_NETWORK_TCP_READ,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "network.tcp.read",
};
const NETWORK_TCP_CLOSE_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_NETWORK_TCP_CLOSE,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "network.tcp.close",
};
const NETWORK_TCP_CONNECTED_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_NETWORK_TCP_CONNECTED,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "network.tcp.connected",
};
const NETWORK_TCP_AVAILABLE_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_NETWORK_TCP_AVAILABLE,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "network.tcp.available",
};
const NETWORK_UDP_OPEN_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_NETWORK_UDP_OPEN,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "network.udp.open",
};
const NETWORK_UDP_WRITE_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_NETWORK_UDP_WRITE,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "network.udp.write",
};
const NETWORK_UDP_READ_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_NETWORK_UDP_READ,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "network.udp.read",
};
const NETWORK_UDP_WRITE_BYTES_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_NETWORK_UDP_WRITE_BYTES,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "network.udp.write_bytes",
};
const NETWORK_UDP_READ_BYTES_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_NETWORK_UDP_READ_BYTES,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "network.udp.read_bytes",
};
const NETWORK_UDP_AVAILABLE_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_NETWORK_UDP_AVAILABLE,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "network.udp.available",
};
const NETWORK_UDP_CLOSE_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_NETWORK_UDP_CLOSE,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "network.udp.close",
};
const NETWORK_WIFI_ASSOCIATE_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_NETWORK_WIFI_ASSOCIATE,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "network.wifi.associate",
};
const NETWORK_WIFI_DISCONNECT_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_NETWORK_WIFI_DISCONNECT,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "network.wifi.disconnect",
};
const NETWORK_WIFI_STATUS_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_NETWORK_WIFI_STATUS,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "network.wifi.status",
};
const NETWORK_DNS_RESOLVE_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_NETWORK_DNS_RESOLVE,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "network.dns.resolve",
};
const NETWORK_DNS_SET_SERVER_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_NETWORK_DNS_SET_SERVER,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "network.dns.set_server",
};
const NETWORK_DNS_QUERY_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_NETWORK_DNS_QUERY,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "network.dns.query",
};
const NETWORK_DNS_RESPONSE_IPV4_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_NETWORK_DNS_RESPONSE_IPV4,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "network.dns.response_ipv4",
};
const NETWORK_DNS_EXCHANGE_UDP_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_NETWORK_DNS_EXCHANGE_UDP,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "network.dns.exchange_udp",
};
const NETWORK_DNS_EXCHANGE_UDP_RETRY_DESCRIPTOR: CapabilityDescriptor<'static> =
    CapabilityDescriptor {
        id: CAP_NETWORK_DNS_EXCHANGE_UDP_RETRY,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "network.dns.exchange_udp_retry",
    };
const NETWORK_DNS_EXCHANGE_UDP_FALLBACK_DESCRIPTOR: CapabilityDescriptor<'static> =
    CapabilityDescriptor {
        id: CAP_NETWORK_DNS_EXCHANGE_UDP_FALLBACK,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "network.dns.exchange_udp_fallback",
    };
const LED_MATRIX_FRAME_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_LED_MATRIX_FRAME,
    version: 1,
    flags: CAP_FLAG_BYTECODE_CALLABLE,
    name: "led_matrix.frame",
};
const PROGRAM_RAM_EXEC_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_PROGRAM_RAM_EXEC,
    version: 1,
    flags: CAP_FLAG_PROTOCOL_FEATURE,
    name: "program.ram_exec",
};
const PROGRAM_STORE_DESCRIPTOR: CapabilityDescriptor<'static> = CapabilityDescriptor {
    id: CAP_PROGRAM_STORE,
    version: 1,
    flags: CAP_FLAG_PROTOCOL_FEATURE,
    name: "program.store",
};

pub const BLINK_MVP_CAPABILITIES: [CapabilityDescriptor<'static>; 7] = [
    CapabilityDescriptor {
        id: CAP_GPIO_OPEN,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.open",
    },
    CapabilityDescriptor {
        id: CAP_GPIO_WRITE,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.write",
    },
    CapabilityDescriptor {
        id: CAP_GPIO_READ,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.read",
    },
    CapabilityDescriptor {
        id: CAP_GPIO_CLOSE,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.close",
    },
    CapabilityDescriptor {
        id: CAP_TIME_SLEEP_MS,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "time.sleep_ms",
    },
    CapabilityDescriptor {
        id: CAP_TIME_NOW_MS,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "time.now_ms",
    },
    CapabilityDescriptor {
        id: CAP_PROGRAM_RAM_EXEC,
        version: 1,
        flags: CAP_FLAG_PROTOCOL_FEATURE,
        name: "program.ram_exec",
    },
];

pub const BLINK_MVP_WITH_LED_MATRIX_CAPABILITIES: [CapabilityDescriptor<'static>; 8] = [
    CapabilityDescriptor {
        id: CAP_GPIO_OPEN,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.open",
    },
    CapabilityDescriptor {
        id: CAP_GPIO_WRITE,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.write",
    },
    CapabilityDescriptor {
        id: CAP_GPIO_READ,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.read",
    },
    CapabilityDescriptor {
        id: CAP_GPIO_CLOSE,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.close",
    },
    CapabilityDescriptor {
        id: CAP_TIME_SLEEP_MS,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "time.sleep_ms",
    },
    CapabilityDescriptor {
        id: CAP_TIME_NOW_MS,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "time.now_ms",
    },
    CapabilityDescriptor {
        id: CAP_LED_MATRIX_FRAME,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "led_matrix.frame",
    },
    CapabilityDescriptor {
        id: CAP_PROGRAM_RAM_EXEC,
        version: 1,
        flags: CAP_FLAG_PROTOCOL_FEATURE,
        name: "program.ram_exec",
    },
];

pub const BLINK_MVP_WITH_PWM_CAPABILITIES: [CapabilityDescriptor<'static>; 8] = [
    CapabilityDescriptor {
        id: CAP_GPIO_OPEN,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.open",
    },
    CapabilityDescriptor {
        id: CAP_GPIO_WRITE,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.write",
    },
    CapabilityDescriptor {
        id: CAP_GPIO_READ,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.read",
    },
    CapabilityDescriptor {
        id: CAP_GPIO_CLOSE,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.close",
    },
    CapabilityDescriptor {
        id: CAP_TIME_SLEEP_MS,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "time.sleep_ms",
    },
    CapabilityDescriptor {
        id: CAP_TIME_NOW_MS,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "time.now_ms",
    },
    CapabilityDescriptor {
        id: CAP_PWM_WRITE,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "pwm.write",
    },
    CapabilityDescriptor {
        id: CAP_PROGRAM_RAM_EXEC,
        version: 1,
        flags: CAP_FLAG_PROTOCOL_FEATURE,
        name: "program.ram_exec",
    },
];

pub const BLINK_MVP_WITH_ADC_CAPABILITIES: [CapabilityDescriptor<'static>; 8] = [
    CapabilityDescriptor {
        id: CAP_GPIO_OPEN,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.open",
    },
    CapabilityDescriptor {
        id: CAP_GPIO_WRITE,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.write",
    },
    CapabilityDescriptor {
        id: CAP_GPIO_READ,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.read",
    },
    CapabilityDescriptor {
        id: CAP_GPIO_CLOSE,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.close",
    },
    CapabilityDescriptor {
        id: CAP_TIME_SLEEP_MS,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "time.sleep_ms",
    },
    CapabilityDescriptor {
        id: CAP_TIME_NOW_MS,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "time.now_ms",
    },
    CapabilityDescriptor {
        id: CAP_ADC_READ,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "adc.read",
    },
    CapabilityDescriptor {
        id: CAP_PROGRAM_RAM_EXEC,
        version: 1,
        flags: CAP_FLAG_PROTOCOL_FEATURE,
        name: "program.ram_exec",
    },
];

pub const BLINK_MVP_WITH_PWM_AND_ADC_CAPABILITIES: [CapabilityDescriptor<'static>; 9] = [
    CapabilityDescriptor {
        id: CAP_GPIO_OPEN,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.open",
    },
    CapabilityDescriptor {
        id: CAP_GPIO_WRITE,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.write",
    },
    CapabilityDescriptor {
        id: CAP_GPIO_READ,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.read",
    },
    CapabilityDescriptor {
        id: CAP_GPIO_CLOSE,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.close",
    },
    CapabilityDescriptor {
        id: CAP_TIME_SLEEP_MS,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "time.sleep_ms",
    },
    CapabilityDescriptor {
        id: CAP_TIME_NOW_MS,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "time.now_ms",
    },
    CapabilityDescriptor {
        id: CAP_PWM_WRITE,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "pwm.write",
    },
    CapabilityDescriptor {
        id: CAP_ADC_READ,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "adc.read",
    },
    CapabilityDescriptor {
        id: CAP_PROGRAM_RAM_EXEC,
        version: 1,
        flags: CAP_FLAG_PROTOCOL_FEATURE,
        name: "program.ram_exec",
    },
];

pub const BLINK_MVP_WITH_PWM_AND_LED_MATRIX_CAPABILITIES: [CapabilityDescriptor<'static>; 9] = [
    CapabilityDescriptor {
        id: CAP_GPIO_OPEN,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.open",
    },
    CapabilityDescriptor {
        id: CAP_GPIO_WRITE,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.write",
    },
    CapabilityDescriptor {
        id: CAP_GPIO_READ,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.read",
    },
    CapabilityDescriptor {
        id: CAP_GPIO_CLOSE,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.close",
    },
    CapabilityDescriptor {
        id: CAP_TIME_SLEEP_MS,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "time.sleep_ms",
    },
    CapabilityDescriptor {
        id: CAP_TIME_NOW_MS,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "time.now_ms",
    },
    CapabilityDescriptor {
        id: CAP_PWM_WRITE,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "pwm.write",
    },
    CapabilityDescriptor {
        id: CAP_LED_MATRIX_FRAME,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "led_matrix.frame",
    },
    CapabilityDescriptor {
        id: CAP_PROGRAM_RAM_EXEC,
        version: 1,
        flags: CAP_FLAG_PROTOCOL_FEATURE,
        name: "program.ram_exec",
    },
];

pub const BLINK_MVP_WITH_ADC_AND_LED_MATRIX_CAPABILITIES: [CapabilityDescriptor<'static>; 9] = [
    CapabilityDescriptor {
        id: CAP_GPIO_OPEN,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.open",
    },
    CapabilityDescriptor {
        id: CAP_GPIO_WRITE,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.write",
    },
    CapabilityDescriptor {
        id: CAP_GPIO_READ,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.read",
    },
    CapabilityDescriptor {
        id: CAP_GPIO_CLOSE,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.close",
    },
    CapabilityDescriptor {
        id: CAP_TIME_SLEEP_MS,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "time.sleep_ms",
    },
    CapabilityDescriptor {
        id: CAP_TIME_NOW_MS,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "time.now_ms",
    },
    CapabilityDescriptor {
        id: CAP_ADC_READ,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "adc.read",
    },
    CapabilityDescriptor {
        id: CAP_LED_MATRIX_FRAME,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "led_matrix.frame",
    },
    CapabilityDescriptor {
        id: CAP_PROGRAM_RAM_EXEC,
        version: 1,
        flags: CAP_FLAG_PROTOCOL_FEATURE,
        name: "program.ram_exec",
    },
];

pub const BLINK_MVP_WITH_PWM_ADC_AND_LED_MATRIX_CAPABILITIES: [CapabilityDescriptor<'static>; 10] = [
    CapabilityDescriptor {
        id: CAP_GPIO_OPEN,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.open",
    },
    CapabilityDescriptor {
        id: CAP_GPIO_WRITE,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.write",
    },
    CapabilityDescriptor {
        id: CAP_GPIO_READ,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.read",
    },
    CapabilityDescriptor {
        id: CAP_GPIO_CLOSE,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "gpio.close",
    },
    CapabilityDescriptor {
        id: CAP_TIME_SLEEP_MS,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "time.sleep_ms",
    },
    CapabilityDescriptor {
        id: CAP_TIME_NOW_MS,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "time.now_ms",
    },
    CapabilityDescriptor {
        id: CAP_PWM_WRITE,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "pwm.write",
    },
    CapabilityDescriptor {
        id: CAP_ADC_READ,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "adc.read",
    },
    CapabilityDescriptor {
        id: CAP_LED_MATRIX_FRAME,
        version: 1,
        flags: CAP_FLAG_BYTECODE_CALLABLE,
        name: "led_matrix.frame",
    },
    CapabilityDescriptor {
        id: CAP_PROGRAM_RAM_EXEC,
        version: 1,
        flags: CAP_FLAG_PROTOCOL_FEATURE,
        name: "program.ram_exec",
    },
];

pub const BLINK_MVP_WITH_DAC_CAPABILITIES: [CapabilityDescriptor<'static>; 8] = [
    GPIO_OPEN_DESCRIPTOR,
    GPIO_WRITE_DESCRIPTOR,
    GPIO_READ_DESCRIPTOR,
    GPIO_CLOSE_DESCRIPTOR,
    TIME_SLEEP_MS_DESCRIPTOR,
    TIME_NOW_MS_DESCRIPTOR,
    DAC_WRITE_U12_DESCRIPTOR,
    PROGRAM_RAM_EXEC_DESCRIPTOR,
];

pub const BLINK_MVP_WITH_PWM_AND_DAC_CAPABILITIES: [CapabilityDescriptor<'static>; 9] = [
    GPIO_OPEN_DESCRIPTOR,
    GPIO_WRITE_DESCRIPTOR,
    GPIO_READ_DESCRIPTOR,
    GPIO_CLOSE_DESCRIPTOR,
    TIME_SLEEP_MS_DESCRIPTOR,
    TIME_NOW_MS_DESCRIPTOR,
    PWM_WRITE_DESCRIPTOR,
    DAC_WRITE_U12_DESCRIPTOR,
    PROGRAM_RAM_EXEC_DESCRIPTOR,
];

pub const BLINK_MVP_WITH_ADC_AND_DAC_CAPABILITIES: [CapabilityDescriptor<'static>; 9] = [
    GPIO_OPEN_DESCRIPTOR,
    GPIO_WRITE_DESCRIPTOR,
    GPIO_READ_DESCRIPTOR,
    GPIO_CLOSE_DESCRIPTOR,
    TIME_SLEEP_MS_DESCRIPTOR,
    TIME_NOW_MS_DESCRIPTOR,
    ADC_READ_DESCRIPTOR,
    DAC_WRITE_U12_DESCRIPTOR,
    PROGRAM_RAM_EXEC_DESCRIPTOR,
];

pub const BLINK_MVP_WITH_PWM_ADC_AND_DAC_CAPABILITIES: [CapabilityDescriptor<'static>; 10] = [
    GPIO_OPEN_DESCRIPTOR,
    GPIO_WRITE_DESCRIPTOR,
    GPIO_READ_DESCRIPTOR,
    GPIO_CLOSE_DESCRIPTOR,
    TIME_SLEEP_MS_DESCRIPTOR,
    TIME_NOW_MS_DESCRIPTOR,
    PWM_WRITE_DESCRIPTOR,
    ADC_READ_DESCRIPTOR,
    DAC_WRITE_U12_DESCRIPTOR,
    PROGRAM_RAM_EXEC_DESCRIPTOR,
];

pub const BLINK_MVP_WITH_I2C_CAPABILITIES: [CapabilityDescriptor<'static>; 13] = [
    GPIO_OPEN_DESCRIPTOR,
    GPIO_WRITE_DESCRIPTOR,
    GPIO_READ_DESCRIPTOR,
    GPIO_CLOSE_DESCRIPTOR,
    TIME_SLEEP_MS_DESCRIPTOR,
    TIME_NOW_MS_DESCRIPTOR,
    I2C_OPEN_DESCRIPTOR,
    I2C_WRITE_U8_DESCRIPTOR,
    I2C_READ_U8_DESCRIPTOR,
    I2C_WRITE_DESCRIPTOR,
    I2C_READ_DESCRIPTOR,
    I2C_TRANSFER_DESCRIPTOR,
    PROGRAM_RAM_EXEC_DESCRIPTOR,
];

pub const BLINK_MVP_WITH_I2C_PWM_CAPABILITIES: [CapabilityDescriptor<'static>; 14] = [
    GPIO_OPEN_DESCRIPTOR,
    GPIO_WRITE_DESCRIPTOR,
    GPIO_READ_DESCRIPTOR,
    GPIO_CLOSE_DESCRIPTOR,
    TIME_SLEEP_MS_DESCRIPTOR,
    TIME_NOW_MS_DESCRIPTOR,
    PWM_WRITE_DESCRIPTOR,
    I2C_OPEN_DESCRIPTOR,
    I2C_WRITE_U8_DESCRIPTOR,
    I2C_READ_U8_DESCRIPTOR,
    I2C_WRITE_DESCRIPTOR,
    I2C_READ_DESCRIPTOR,
    I2C_TRANSFER_DESCRIPTOR,
    PROGRAM_RAM_EXEC_DESCRIPTOR,
];

pub const BLINK_MVP_WITH_I2C_ADC_CAPABILITIES: [CapabilityDescriptor<'static>; 14] = [
    GPIO_OPEN_DESCRIPTOR,
    GPIO_WRITE_DESCRIPTOR,
    GPIO_READ_DESCRIPTOR,
    GPIO_CLOSE_DESCRIPTOR,
    TIME_SLEEP_MS_DESCRIPTOR,
    TIME_NOW_MS_DESCRIPTOR,
    ADC_READ_DESCRIPTOR,
    I2C_OPEN_DESCRIPTOR,
    I2C_WRITE_U8_DESCRIPTOR,
    I2C_READ_U8_DESCRIPTOR,
    I2C_WRITE_DESCRIPTOR,
    I2C_READ_DESCRIPTOR,
    I2C_TRANSFER_DESCRIPTOR,
    PROGRAM_RAM_EXEC_DESCRIPTOR,
];

pub const BLINK_MVP_WITH_I2C_PWM_ADC_CAPABILITIES: [CapabilityDescriptor<'static>; 15] = [
    GPIO_OPEN_DESCRIPTOR,
    GPIO_WRITE_DESCRIPTOR,
    GPIO_READ_DESCRIPTOR,
    GPIO_CLOSE_DESCRIPTOR,
    TIME_SLEEP_MS_DESCRIPTOR,
    TIME_NOW_MS_DESCRIPTOR,
    PWM_WRITE_DESCRIPTOR,
    ADC_READ_DESCRIPTOR,
    I2C_OPEN_DESCRIPTOR,
    I2C_WRITE_U8_DESCRIPTOR,
    I2C_READ_U8_DESCRIPTOR,
    I2C_WRITE_DESCRIPTOR,
    I2C_READ_DESCRIPTOR,
    I2C_TRANSFER_DESCRIPTOR,
    PROGRAM_RAM_EXEC_DESCRIPTOR,
];

pub const BLINK_MVP_WITH_PWM_ADC_DAC_AND_I2C_CAPABILITIES: [CapabilityDescriptor<'static>; 16] = [
    GPIO_OPEN_DESCRIPTOR,
    GPIO_WRITE_DESCRIPTOR,
    GPIO_READ_DESCRIPTOR,
    GPIO_CLOSE_DESCRIPTOR,
    TIME_SLEEP_MS_DESCRIPTOR,
    TIME_NOW_MS_DESCRIPTOR,
    PWM_WRITE_DESCRIPTOR,
    ADC_READ_DESCRIPTOR,
    DAC_WRITE_U12_DESCRIPTOR,
    I2C_OPEN_DESCRIPTOR,
    I2C_WRITE_U8_DESCRIPTOR,
    I2C_READ_U8_DESCRIPTOR,
    I2C_WRITE_DESCRIPTOR,
    I2C_READ_DESCRIPTOR,
    I2C_TRANSFER_DESCRIPTOR,
    PROGRAM_RAM_EXEC_DESCRIPTOR,
];

pub const BLINK_MVP_WITH_PWM_ADC_DAC_I2C_AND_SPI_CAPABILITIES: [CapabilityDescriptor<'static>; 18] = [
    GPIO_OPEN_DESCRIPTOR,
    GPIO_WRITE_DESCRIPTOR,
    GPIO_READ_DESCRIPTOR,
    GPIO_CLOSE_DESCRIPTOR,
    TIME_SLEEP_MS_DESCRIPTOR,
    TIME_NOW_MS_DESCRIPTOR,
    PWM_WRITE_DESCRIPTOR,
    ADC_READ_DESCRIPTOR,
    DAC_WRITE_U12_DESCRIPTOR,
    I2C_OPEN_DESCRIPTOR,
    I2C_WRITE_U8_DESCRIPTOR,
    I2C_READ_U8_DESCRIPTOR,
    I2C_WRITE_DESCRIPTOR,
    I2C_READ_DESCRIPTOR,
    I2C_TRANSFER_DESCRIPTOR,
    SPI_OPEN_DESCRIPTOR,
    SPI_TRANSFER_DESCRIPTOR,
    PROGRAM_RAM_EXEC_DESCRIPTOR,
];

pub const BLINK_MVP_WITH_PWM_ADC_DAC_I2C_SPI_AND_UART_CAPABILITIES: [CapabilityDescriptor<
    'static,
>; 21] = [
    GPIO_OPEN_DESCRIPTOR,
    GPIO_WRITE_DESCRIPTOR,
    GPIO_READ_DESCRIPTOR,
    GPIO_CLOSE_DESCRIPTOR,
    TIME_SLEEP_MS_DESCRIPTOR,
    TIME_NOW_MS_DESCRIPTOR,
    PWM_WRITE_DESCRIPTOR,
    ADC_READ_DESCRIPTOR,
    DAC_WRITE_U12_DESCRIPTOR,
    I2C_OPEN_DESCRIPTOR,
    I2C_WRITE_U8_DESCRIPTOR,
    I2C_READ_U8_DESCRIPTOR,
    I2C_WRITE_DESCRIPTOR,
    I2C_READ_DESCRIPTOR,
    I2C_TRANSFER_DESCRIPTOR,
    SPI_OPEN_DESCRIPTOR,
    SPI_TRANSFER_DESCRIPTOR,
    UART_OPEN_DESCRIPTOR,
    UART_WRITE_DESCRIPTOR,
    UART_READ_DESCRIPTOR,
    PROGRAM_RAM_EXEC_DESCRIPTOR,
];

pub const BLINK_MVP_WITH_PWM_ADC_DAC_I2C_SPI_UART_AND_CAN_CAPABILITIES: [CapabilityDescriptor<
    'static,
>; 24] = [
    GPIO_OPEN_DESCRIPTOR,
    GPIO_WRITE_DESCRIPTOR,
    GPIO_READ_DESCRIPTOR,
    GPIO_CLOSE_DESCRIPTOR,
    TIME_SLEEP_MS_DESCRIPTOR,
    TIME_NOW_MS_DESCRIPTOR,
    PWM_WRITE_DESCRIPTOR,
    ADC_READ_DESCRIPTOR,
    DAC_WRITE_U12_DESCRIPTOR,
    I2C_OPEN_DESCRIPTOR,
    I2C_WRITE_U8_DESCRIPTOR,
    I2C_READ_U8_DESCRIPTOR,
    I2C_WRITE_DESCRIPTOR,
    I2C_READ_DESCRIPTOR,
    I2C_TRANSFER_DESCRIPTOR,
    SPI_OPEN_DESCRIPTOR,
    SPI_TRANSFER_DESCRIPTOR,
    UART_OPEN_DESCRIPTOR,
    UART_WRITE_DESCRIPTOR,
    UART_READ_DESCRIPTOR,
    CAN_OPEN_DESCRIPTOR,
    CAN_WRITE_DESCRIPTOR,
    CAN_READ_DESCRIPTOR,
    PROGRAM_RAM_EXEC_DESCRIPTOR,
];

pub const BLINK_MVP_WITH_PWM_ADC_DAC_I2C_SPI_UART_AND_RTC_CAPABILITIES: [CapabilityDescriptor<
    'static,
>; 23] = [
    GPIO_OPEN_DESCRIPTOR,
    GPIO_WRITE_DESCRIPTOR,
    GPIO_READ_DESCRIPTOR,
    GPIO_CLOSE_DESCRIPTOR,
    TIME_SLEEP_MS_DESCRIPTOR,
    TIME_NOW_MS_DESCRIPTOR,
    PWM_WRITE_DESCRIPTOR,
    ADC_READ_DESCRIPTOR,
    DAC_WRITE_U12_DESCRIPTOR,
    I2C_OPEN_DESCRIPTOR,
    I2C_WRITE_U8_DESCRIPTOR,
    I2C_READ_U8_DESCRIPTOR,
    I2C_WRITE_DESCRIPTOR,
    I2C_READ_DESCRIPTOR,
    I2C_TRANSFER_DESCRIPTOR,
    SPI_OPEN_DESCRIPTOR,
    SPI_TRANSFER_DESCRIPTOR,
    UART_OPEN_DESCRIPTOR,
    UART_WRITE_DESCRIPTOR,
    UART_READ_DESCRIPTOR,
    RTC_NOW_DESCRIPTOR,
    RTC_SET_DESCRIPTOR,
    PROGRAM_RAM_EXEC_DESCRIPTOR,
];

pub const BLINK_MVP_WITH_PWM_ADC_DAC_I2C_SPI_UART_CAN_AND_RTC_CAPABILITIES: [CapabilityDescriptor<
    'static,
>; 26] = [
    GPIO_OPEN_DESCRIPTOR,
    GPIO_WRITE_DESCRIPTOR,
    GPIO_READ_DESCRIPTOR,
    GPIO_CLOSE_DESCRIPTOR,
    TIME_SLEEP_MS_DESCRIPTOR,
    TIME_NOW_MS_DESCRIPTOR,
    PWM_WRITE_DESCRIPTOR,
    ADC_READ_DESCRIPTOR,
    DAC_WRITE_U12_DESCRIPTOR,
    I2C_OPEN_DESCRIPTOR,
    I2C_WRITE_U8_DESCRIPTOR,
    I2C_READ_U8_DESCRIPTOR,
    I2C_WRITE_DESCRIPTOR,
    I2C_READ_DESCRIPTOR,
    I2C_TRANSFER_DESCRIPTOR,
    SPI_OPEN_DESCRIPTOR,
    SPI_TRANSFER_DESCRIPTOR,
    UART_OPEN_DESCRIPTOR,
    UART_WRITE_DESCRIPTOR,
    UART_READ_DESCRIPTOR,
    CAN_OPEN_DESCRIPTOR,
    CAN_WRITE_DESCRIPTOR,
    CAN_READ_DESCRIPTOR,
    RTC_NOW_DESCRIPTOR,
    RTC_SET_DESCRIPTOR,
    PROGRAM_RAM_EXEC_DESCRIPTOR,
];

pub const BLINK_MVP_WITH_PWM_ADC_DAC_I2C_SPI_UART_CAN_RTC_AND_WATCHDOG_CAPABILITIES:
    [CapabilityDescriptor<'static>; 28] = [
    GPIO_OPEN_DESCRIPTOR,
    GPIO_WRITE_DESCRIPTOR,
    GPIO_READ_DESCRIPTOR,
    GPIO_CLOSE_DESCRIPTOR,
    TIME_SLEEP_MS_DESCRIPTOR,
    TIME_NOW_MS_DESCRIPTOR,
    PWM_WRITE_DESCRIPTOR,
    ADC_READ_DESCRIPTOR,
    DAC_WRITE_U12_DESCRIPTOR,
    I2C_OPEN_DESCRIPTOR,
    I2C_WRITE_U8_DESCRIPTOR,
    I2C_READ_U8_DESCRIPTOR,
    I2C_WRITE_DESCRIPTOR,
    I2C_READ_DESCRIPTOR,
    I2C_TRANSFER_DESCRIPTOR,
    SPI_OPEN_DESCRIPTOR,
    SPI_TRANSFER_DESCRIPTOR,
    UART_OPEN_DESCRIPTOR,
    UART_WRITE_DESCRIPTOR,
    UART_READ_DESCRIPTOR,
    CAN_OPEN_DESCRIPTOR,
    CAN_WRITE_DESCRIPTOR,
    CAN_READ_DESCRIPTOR,
    RTC_NOW_DESCRIPTOR,
    RTC_SET_DESCRIPTOR,
    WATCHDOG_CONFIGURE_DESCRIPTOR,
    WATCHDOG_KICK_DESCRIPTOR,
    PROGRAM_RAM_EXEC_DESCRIPTOR,
];

pub const BLINK_MVP_WITH_PWM_ADC_DAC_I2C_SPI_UART_CAN_RTC_WATCHDOG_AND_STORAGE_CAPABILITIES:
    [CapabilityDescriptor<'static>; 32] = [
    GPIO_OPEN_DESCRIPTOR,
    GPIO_WRITE_DESCRIPTOR,
    GPIO_READ_DESCRIPTOR,
    GPIO_CLOSE_DESCRIPTOR,
    TIME_SLEEP_MS_DESCRIPTOR,
    TIME_NOW_MS_DESCRIPTOR,
    PWM_WRITE_DESCRIPTOR,
    ADC_READ_DESCRIPTOR,
    DAC_WRITE_U12_DESCRIPTOR,
    I2C_OPEN_DESCRIPTOR,
    I2C_WRITE_U8_DESCRIPTOR,
    I2C_READ_U8_DESCRIPTOR,
    I2C_WRITE_DESCRIPTOR,
    I2C_READ_DESCRIPTOR,
    I2C_TRANSFER_DESCRIPTOR,
    SPI_OPEN_DESCRIPTOR,
    SPI_TRANSFER_DESCRIPTOR,
    UART_OPEN_DESCRIPTOR,
    UART_WRITE_DESCRIPTOR,
    UART_READ_DESCRIPTOR,
    CAN_OPEN_DESCRIPTOR,
    CAN_WRITE_DESCRIPTOR,
    CAN_READ_DESCRIPTOR,
    RTC_NOW_DESCRIPTOR,
    RTC_SET_DESCRIPTOR,
    WATCHDOG_CONFIGURE_DESCRIPTOR,
    WATCHDOG_KICK_DESCRIPTOR,
    STORAGE_WRITE_DESCRIPTOR,
    STORAGE_READ_DESCRIPTOR,
    STORAGE_SIZE_DESCRIPTOR,
    PROGRAM_RAM_EXEC_DESCRIPTOR,
    PROGRAM_STORE_DESCRIPTOR,
];

pub const BLINK_MVP_WITH_DAC_AND_LED_MATRIX_CAPABILITIES: [CapabilityDescriptor<'static>; 9] = [
    GPIO_OPEN_DESCRIPTOR,
    GPIO_WRITE_DESCRIPTOR,
    GPIO_READ_DESCRIPTOR,
    GPIO_CLOSE_DESCRIPTOR,
    TIME_SLEEP_MS_DESCRIPTOR,
    TIME_NOW_MS_DESCRIPTOR,
    DAC_WRITE_U12_DESCRIPTOR,
    LED_MATRIX_FRAME_DESCRIPTOR,
    PROGRAM_RAM_EXEC_DESCRIPTOR,
];

pub const BLINK_MVP_WITH_PWM_DAC_AND_LED_MATRIX_CAPABILITIES: [CapabilityDescriptor<'static>; 10] = [
    GPIO_OPEN_DESCRIPTOR,
    GPIO_WRITE_DESCRIPTOR,
    GPIO_READ_DESCRIPTOR,
    GPIO_CLOSE_DESCRIPTOR,
    TIME_SLEEP_MS_DESCRIPTOR,
    TIME_NOW_MS_DESCRIPTOR,
    PWM_WRITE_DESCRIPTOR,
    DAC_WRITE_U12_DESCRIPTOR,
    LED_MATRIX_FRAME_DESCRIPTOR,
    PROGRAM_RAM_EXEC_DESCRIPTOR,
];

pub const BLINK_MVP_WITH_ADC_DAC_AND_LED_MATRIX_CAPABILITIES: [CapabilityDescriptor<'static>; 10] = [
    GPIO_OPEN_DESCRIPTOR,
    GPIO_WRITE_DESCRIPTOR,
    GPIO_READ_DESCRIPTOR,
    GPIO_CLOSE_DESCRIPTOR,
    TIME_SLEEP_MS_DESCRIPTOR,
    TIME_NOW_MS_DESCRIPTOR,
    ADC_READ_DESCRIPTOR,
    DAC_WRITE_U12_DESCRIPTOR,
    LED_MATRIX_FRAME_DESCRIPTOR,
    PROGRAM_RAM_EXEC_DESCRIPTOR,
];

pub const BLINK_MVP_WITH_PWM_ADC_DAC_AND_LED_MATRIX_CAPABILITIES: [CapabilityDescriptor<'static>;
    11] = [
    GPIO_OPEN_DESCRIPTOR,
    GPIO_WRITE_DESCRIPTOR,
    GPIO_READ_DESCRIPTOR,
    GPIO_CLOSE_DESCRIPTOR,
    TIME_SLEEP_MS_DESCRIPTOR,
    TIME_NOW_MS_DESCRIPTOR,
    PWM_WRITE_DESCRIPTOR,
    ADC_READ_DESCRIPTOR,
    DAC_WRITE_U12_DESCRIPTOR,
    LED_MATRIX_FRAME_DESCRIPTOR,
    PROGRAM_RAM_EXEC_DESCRIPTOR,
];

pub const BLINK_MVP_WITH_PWM_ADC_DAC_I2C_AND_LED_MATRIX_CAPABILITIES: [CapabilityDescriptor<
    'static,
>; 17] = [
    GPIO_OPEN_DESCRIPTOR,
    GPIO_WRITE_DESCRIPTOR,
    GPIO_READ_DESCRIPTOR,
    GPIO_CLOSE_DESCRIPTOR,
    TIME_SLEEP_MS_DESCRIPTOR,
    TIME_NOW_MS_DESCRIPTOR,
    PWM_WRITE_DESCRIPTOR,
    ADC_READ_DESCRIPTOR,
    DAC_WRITE_U12_DESCRIPTOR,
    I2C_OPEN_DESCRIPTOR,
    I2C_WRITE_U8_DESCRIPTOR,
    I2C_READ_U8_DESCRIPTOR,
    I2C_WRITE_DESCRIPTOR,
    I2C_READ_DESCRIPTOR,
    I2C_TRANSFER_DESCRIPTOR,
    LED_MATRIX_FRAME_DESCRIPTOR,
    PROGRAM_RAM_EXEC_DESCRIPTOR,
];

pub const BLINK_MVP_WITH_PWM_ADC_DAC_I2C_SPI_AND_LED_MATRIX_CAPABILITIES: [CapabilityDescriptor<
    'static,
>; 19] = [
    GPIO_OPEN_DESCRIPTOR,
    GPIO_WRITE_DESCRIPTOR,
    GPIO_READ_DESCRIPTOR,
    GPIO_CLOSE_DESCRIPTOR,
    TIME_SLEEP_MS_DESCRIPTOR,
    TIME_NOW_MS_DESCRIPTOR,
    PWM_WRITE_DESCRIPTOR,
    ADC_READ_DESCRIPTOR,
    DAC_WRITE_U12_DESCRIPTOR,
    I2C_OPEN_DESCRIPTOR,
    I2C_WRITE_U8_DESCRIPTOR,
    I2C_READ_U8_DESCRIPTOR,
    I2C_WRITE_DESCRIPTOR,
    I2C_READ_DESCRIPTOR,
    I2C_TRANSFER_DESCRIPTOR,
    SPI_OPEN_DESCRIPTOR,
    SPI_TRANSFER_DESCRIPTOR,
    LED_MATRIX_FRAME_DESCRIPTOR,
    PROGRAM_RAM_EXEC_DESCRIPTOR,
];

pub const BLINK_MVP_WITH_PWM_ADC_DAC_I2C_SPI_UART_AND_LED_MATRIX_CAPABILITIES:
    [CapabilityDescriptor<'static>; 22] = [
    GPIO_OPEN_DESCRIPTOR,
    GPIO_WRITE_DESCRIPTOR,
    GPIO_READ_DESCRIPTOR,
    GPIO_CLOSE_DESCRIPTOR,
    TIME_SLEEP_MS_DESCRIPTOR,
    TIME_NOW_MS_DESCRIPTOR,
    PWM_WRITE_DESCRIPTOR,
    ADC_READ_DESCRIPTOR,
    DAC_WRITE_U12_DESCRIPTOR,
    I2C_OPEN_DESCRIPTOR,
    I2C_WRITE_U8_DESCRIPTOR,
    I2C_READ_U8_DESCRIPTOR,
    I2C_WRITE_DESCRIPTOR,
    I2C_READ_DESCRIPTOR,
    I2C_TRANSFER_DESCRIPTOR,
    SPI_OPEN_DESCRIPTOR,
    SPI_TRANSFER_DESCRIPTOR,
    UART_OPEN_DESCRIPTOR,
    UART_WRITE_DESCRIPTOR,
    UART_READ_DESCRIPTOR,
    LED_MATRIX_FRAME_DESCRIPTOR,
    PROGRAM_RAM_EXEC_DESCRIPTOR,
];

pub const BLINK_MVP_WITH_PWM_ADC_DAC_I2C_SPI_UART_CAN_AND_LED_MATRIX_CAPABILITIES:
    [CapabilityDescriptor<'static>; 25] = [
    GPIO_OPEN_DESCRIPTOR,
    GPIO_WRITE_DESCRIPTOR,
    GPIO_READ_DESCRIPTOR,
    GPIO_CLOSE_DESCRIPTOR,
    TIME_SLEEP_MS_DESCRIPTOR,
    TIME_NOW_MS_DESCRIPTOR,
    PWM_WRITE_DESCRIPTOR,
    ADC_READ_DESCRIPTOR,
    DAC_WRITE_U12_DESCRIPTOR,
    I2C_OPEN_DESCRIPTOR,
    I2C_WRITE_U8_DESCRIPTOR,
    I2C_READ_U8_DESCRIPTOR,
    I2C_WRITE_DESCRIPTOR,
    I2C_READ_DESCRIPTOR,
    I2C_TRANSFER_DESCRIPTOR,
    SPI_OPEN_DESCRIPTOR,
    SPI_TRANSFER_DESCRIPTOR,
    UART_OPEN_DESCRIPTOR,
    UART_WRITE_DESCRIPTOR,
    UART_READ_DESCRIPTOR,
    CAN_OPEN_DESCRIPTOR,
    CAN_WRITE_DESCRIPTOR,
    CAN_READ_DESCRIPTOR,
    LED_MATRIX_FRAME_DESCRIPTOR,
    PROGRAM_RAM_EXEC_DESCRIPTOR,
];

pub const BLINK_MVP_WITH_PWM_ADC_DAC_I2C_SPI_UART_RTC_AND_LED_MATRIX_CAPABILITIES:
    [CapabilityDescriptor<'static>; 24] = [
    GPIO_OPEN_DESCRIPTOR,
    GPIO_WRITE_DESCRIPTOR,
    GPIO_READ_DESCRIPTOR,
    GPIO_CLOSE_DESCRIPTOR,
    TIME_SLEEP_MS_DESCRIPTOR,
    TIME_NOW_MS_DESCRIPTOR,
    PWM_WRITE_DESCRIPTOR,
    ADC_READ_DESCRIPTOR,
    DAC_WRITE_U12_DESCRIPTOR,
    I2C_OPEN_DESCRIPTOR,
    I2C_WRITE_U8_DESCRIPTOR,
    I2C_READ_U8_DESCRIPTOR,
    I2C_WRITE_DESCRIPTOR,
    I2C_READ_DESCRIPTOR,
    I2C_TRANSFER_DESCRIPTOR,
    SPI_OPEN_DESCRIPTOR,
    SPI_TRANSFER_DESCRIPTOR,
    UART_OPEN_DESCRIPTOR,
    UART_WRITE_DESCRIPTOR,
    UART_READ_DESCRIPTOR,
    RTC_NOW_DESCRIPTOR,
    RTC_SET_DESCRIPTOR,
    LED_MATRIX_FRAME_DESCRIPTOR,
    PROGRAM_RAM_EXEC_DESCRIPTOR,
];

pub const BLINK_MVP_WITH_PWM_ADC_DAC_I2C_SPI_UART_CAN_RTC_AND_LED_MATRIX_CAPABILITIES:
    [CapabilityDescriptor<'static>; 27] = [
    GPIO_OPEN_DESCRIPTOR,
    GPIO_WRITE_DESCRIPTOR,
    GPIO_READ_DESCRIPTOR,
    GPIO_CLOSE_DESCRIPTOR,
    TIME_SLEEP_MS_DESCRIPTOR,
    TIME_NOW_MS_DESCRIPTOR,
    PWM_WRITE_DESCRIPTOR,
    ADC_READ_DESCRIPTOR,
    DAC_WRITE_U12_DESCRIPTOR,
    I2C_OPEN_DESCRIPTOR,
    I2C_WRITE_U8_DESCRIPTOR,
    I2C_READ_U8_DESCRIPTOR,
    I2C_WRITE_DESCRIPTOR,
    I2C_READ_DESCRIPTOR,
    I2C_TRANSFER_DESCRIPTOR,
    SPI_OPEN_DESCRIPTOR,
    SPI_TRANSFER_DESCRIPTOR,
    UART_OPEN_DESCRIPTOR,
    UART_WRITE_DESCRIPTOR,
    UART_READ_DESCRIPTOR,
    CAN_OPEN_DESCRIPTOR,
    CAN_WRITE_DESCRIPTOR,
    CAN_READ_DESCRIPTOR,
    RTC_NOW_DESCRIPTOR,
    RTC_SET_DESCRIPTOR,
    LED_MATRIX_FRAME_DESCRIPTOR,
    PROGRAM_RAM_EXEC_DESCRIPTOR,
];

pub const BLINK_MVP_WITH_PWM_ADC_DAC_I2C_SPI_UART_CAN_RTC_WATCHDOG_AND_LED_MATRIX_CAPABILITIES:
    [CapabilityDescriptor<'static>; 29] = [
    GPIO_OPEN_DESCRIPTOR,
    GPIO_WRITE_DESCRIPTOR,
    GPIO_READ_DESCRIPTOR,
    GPIO_CLOSE_DESCRIPTOR,
    TIME_SLEEP_MS_DESCRIPTOR,
    TIME_NOW_MS_DESCRIPTOR,
    PWM_WRITE_DESCRIPTOR,
    ADC_READ_DESCRIPTOR,
    DAC_WRITE_U12_DESCRIPTOR,
    I2C_OPEN_DESCRIPTOR,
    I2C_WRITE_U8_DESCRIPTOR,
    I2C_READ_U8_DESCRIPTOR,
    I2C_WRITE_DESCRIPTOR,
    I2C_READ_DESCRIPTOR,
    I2C_TRANSFER_DESCRIPTOR,
    SPI_OPEN_DESCRIPTOR,
    SPI_TRANSFER_DESCRIPTOR,
    UART_OPEN_DESCRIPTOR,
    UART_WRITE_DESCRIPTOR,
    UART_READ_DESCRIPTOR,
    CAN_OPEN_DESCRIPTOR,
    CAN_WRITE_DESCRIPTOR,
    CAN_READ_DESCRIPTOR,
    RTC_NOW_DESCRIPTOR,
    RTC_SET_DESCRIPTOR,
    WATCHDOG_CONFIGURE_DESCRIPTOR,
    WATCHDOG_KICK_DESCRIPTOR,
    LED_MATRIX_FRAME_DESCRIPTOR,
    PROGRAM_RAM_EXEC_DESCRIPTOR,
];

pub const BLINK_MVP_WITH_PWM_ADC_DAC_I2C_SPI_UART_CAN_RTC_WATCHDOG_STORAGE_AND_LED_MATRIX_CAPABILITIES:
    [CapabilityDescriptor<'static>; 33] = [
    GPIO_OPEN_DESCRIPTOR,
    GPIO_WRITE_DESCRIPTOR,
    GPIO_READ_DESCRIPTOR,
    GPIO_CLOSE_DESCRIPTOR,
    TIME_SLEEP_MS_DESCRIPTOR,
    TIME_NOW_MS_DESCRIPTOR,
    PWM_WRITE_DESCRIPTOR,
    ADC_READ_DESCRIPTOR,
    DAC_WRITE_U12_DESCRIPTOR,
    I2C_OPEN_DESCRIPTOR,
    I2C_WRITE_U8_DESCRIPTOR,
    I2C_READ_U8_DESCRIPTOR,
    I2C_WRITE_DESCRIPTOR,
    I2C_READ_DESCRIPTOR,
    I2C_TRANSFER_DESCRIPTOR,
    SPI_OPEN_DESCRIPTOR,
    SPI_TRANSFER_DESCRIPTOR,
    UART_OPEN_DESCRIPTOR,
    UART_WRITE_DESCRIPTOR,
    UART_READ_DESCRIPTOR,
    CAN_OPEN_DESCRIPTOR,
    CAN_WRITE_DESCRIPTOR,
    CAN_READ_DESCRIPTOR,
    RTC_NOW_DESCRIPTOR,
    RTC_SET_DESCRIPTOR,
    WATCHDOG_CONFIGURE_DESCRIPTOR,
    WATCHDOG_KICK_DESCRIPTOR,
    STORAGE_WRITE_DESCRIPTOR,
    STORAGE_READ_DESCRIPTOR,
    STORAGE_SIZE_DESCRIPTOR,
    LED_MATRIX_FRAME_DESCRIPTOR,
    PROGRAM_RAM_EXEC_DESCRIPTOR,
    PROGRAM_STORE_DESCRIPTOR,
];

pub const BLINK_MVP_WITH_PWM_ADC_DAC_I2C_SPI_UART_CAN_RTC_WATCHDOG_STORAGE_NETWORK_TCP_AND_LED_MATRIX_CAPABILITIES:
    [CapabilityDescriptor<'static>; 39] = [
    GPIO_OPEN_DESCRIPTOR,
    GPIO_WRITE_DESCRIPTOR,
    GPIO_READ_DESCRIPTOR,
    GPIO_CLOSE_DESCRIPTOR,
    TIME_SLEEP_MS_DESCRIPTOR,
    TIME_NOW_MS_DESCRIPTOR,
    PWM_WRITE_DESCRIPTOR,
    ADC_READ_DESCRIPTOR,
    DAC_WRITE_U12_DESCRIPTOR,
    I2C_OPEN_DESCRIPTOR,
    I2C_WRITE_U8_DESCRIPTOR,
    I2C_READ_U8_DESCRIPTOR,
    I2C_WRITE_DESCRIPTOR,
    I2C_READ_DESCRIPTOR,
    I2C_TRANSFER_DESCRIPTOR,
    SPI_OPEN_DESCRIPTOR,
    SPI_TRANSFER_DESCRIPTOR,
    UART_OPEN_DESCRIPTOR,
    UART_WRITE_DESCRIPTOR,
    UART_READ_DESCRIPTOR,
    CAN_OPEN_DESCRIPTOR,
    CAN_WRITE_DESCRIPTOR,
    CAN_READ_DESCRIPTOR,
    RTC_NOW_DESCRIPTOR,
    RTC_SET_DESCRIPTOR,
    WATCHDOG_CONFIGURE_DESCRIPTOR,
    WATCHDOG_KICK_DESCRIPTOR,
    STORAGE_WRITE_DESCRIPTOR,
    STORAGE_READ_DESCRIPTOR,
    STORAGE_SIZE_DESCRIPTOR,
    NETWORK_TCP_OPEN_DESCRIPTOR,
    NETWORK_TCP_WRITE_DESCRIPTOR,
    NETWORK_TCP_READ_DESCRIPTOR,
    NETWORK_TCP_CLOSE_DESCRIPTOR,
    NETWORK_TCP_CONNECTED_DESCRIPTOR,
    NETWORK_TCP_AVAILABLE_DESCRIPTOR,
    LED_MATRIX_FRAME_DESCRIPTOR,
    PROGRAM_RAM_EXEC_DESCRIPTOR,
    PROGRAM_STORE_DESCRIPTOR,
];

pub const BLINK_MVP_WITH_PWM_ADC_DAC_I2C_SPI_UART_CAN_RTC_WATCHDOG_STORAGE_NETWORK_TCP_UDP_AND_LED_MATRIX_CAPABILITIES:
    [CapabilityDescriptor<'static>; 46] = [
    GPIO_OPEN_DESCRIPTOR,
    GPIO_WRITE_DESCRIPTOR,
    GPIO_READ_DESCRIPTOR,
    GPIO_CLOSE_DESCRIPTOR,
    TIME_SLEEP_MS_DESCRIPTOR,
    TIME_NOW_MS_DESCRIPTOR,
    PWM_WRITE_DESCRIPTOR,
    ADC_READ_DESCRIPTOR,
    DAC_WRITE_U12_DESCRIPTOR,
    I2C_OPEN_DESCRIPTOR,
    I2C_WRITE_U8_DESCRIPTOR,
    I2C_READ_U8_DESCRIPTOR,
    I2C_WRITE_DESCRIPTOR,
    I2C_READ_DESCRIPTOR,
    I2C_TRANSFER_DESCRIPTOR,
    SPI_OPEN_DESCRIPTOR,
    SPI_TRANSFER_DESCRIPTOR,
    UART_OPEN_DESCRIPTOR,
    UART_WRITE_DESCRIPTOR,
    UART_READ_DESCRIPTOR,
    CAN_OPEN_DESCRIPTOR,
    CAN_WRITE_DESCRIPTOR,
    CAN_READ_DESCRIPTOR,
    RTC_NOW_DESCRIPTOR,
    RTC_SET_DESCRIPTOR,
    WATCHDOG_CONFIGURE_DESCRIPTOR,
    WATCHDOG_KICK_DESCRIPTOR,
    STORAGE_WRITE_DESCRIPTOR,
    STORAGE_READ_DESCRIPTOR,
    STORAGE_SIZE_DESCRIPTOR,
    NETWORK_TCP_OPEN_DESCRIPTOR,
    NETWORK_TCP_WRITE_DESCRIPTOR,
    NETWORK_TCP_READ_DESCRIPTOR,
    NETWORK_TCP_CLOSE_DESCRIPTOR,
    NETWORK_TCP_CONNECTED_DESCRIPTOR,
    NETWORK_TCP_AVAILABLE_DESCRIPTOR,
    NETWORK_UDP_OPEN_DESCRIPTOR,
    NETWORK_UDP_WRITE_DESCRIPTOR,
    NETWORK_UDP_READ_DESCRIPTOR,
    NETWORK_UDP_WRITE_BYTES_DESCRIPTOR,
    NETWORK_UDP_READ_BYTES_DESCRIPTOR,
    NETWORK_UDP_AVAILABLE_DESCRIPTOR,
    NETWORK_UDP_CLOSE_DESCRIPTOR,
    LED_MATRIX_FRAME_DESCRIPTOR,
    PROGRAM_RAM_EXEC_DESCRIPTOR,
    PROGRAM_STORE_DESCRIPTOR,
];

pub const BLINK_MVP_WITH_PWM_ADC_DAC_I2C_SPI_UART_CAN_RTC_WATCHDOG_STORAGE_NETWORK_TCP_UDP_WIFI_DNS_AND_LED_MATRIX_CAPABILITIES:
    [CapabilityDescriptor<'static>; 56] = [
    GPIO_OPEN_DESCRIPTOR,
    GPIO_WRITE_DESCRIPTOR,
    GPIO_READ_DESCRIPTOR,
    GPIO_CLOSE_DESCRIPTOR,
    TIME_SLEEP_MS_DESCRIPTOR,
    TIME_NOW_MS_DESCRIPTOR,
    PWM_WRITE_DESCRIPTOR,
    ADC_READ_DESCRIPTOR,
    DAC_WRITE_U12_DESCRIPTOR,
    I2C_OPEN_DESCRIPTOR,
    I2C_WRITE_U8_DESCRIPTOR,
    I2C_READ_U8_DESCRIPTOR,
    I2C_WRITE_DESCRIPTOR,
    I2C_READ_DESCRIPTOR,
    I2C_TRANSFER_DESCRIPTOR,
    SPI_OPEN_DESCRIPTOR,
    SPI_TRANSFER_DESCRIPTOR,
    UART_OPEN_DESCRIPTOR,
    UART_WRITE_DESCRIPTOR,
    UART_READ_DESCRIPTOR,
    CAN_OPEN_DESCRIPTOR,
    CAN_WRITE_DESCRIPTOR,
    CAN_READ_DESCRIPTOR,
    RTC_NOW_DESCRIPTOR,
    RTC_SET_DESCRIPTOR,
    WATCHDOG_CONFIGURE_DESCRIPTOR,
    WATCHDOG_KICK_DESCRIPTOR,
    STORAGE_WRITE_DESCRIPTOR,
    STORAGE_READ_DESCRIPTOR,
    STORAGE_SIZE_DESCRIPTOR,
    NETWORK_TCP_OPEN_DESCRIPTOR,
    NETWORK_TCP_WRITE_DESCRIPTOR,
    NETWORK_TCP_READ_DESCRIPTOR,
    NETWORK_TCP_CLOSE_DESCRIPTOR,
    NETWORK_TCP_CONNECTED_DESCRIPTOR,
    NETWORK_TCP_AVAILABLE_DESCRIPTOR,
    NETWORK_UDP_OPEN_DESCRIPTOR,
    NETWORK_UDP_WRITE_DESCRIPTOR,
    NETWORK_UDP_READ_DESCRIPTOR,
    NETWORK_UDP_WRITE_BYTES_DESCRIPTOR,
    NETWORK_UDP_READ_BYTES_DESCRIPTOR,
    NETWORK_UDP_AVAILABLE_DESCRIPTOR,
    NETWORK_UDP_CLOSE_DESCRIPTOR,
    NETWORK_WIFI_ASSOCIATE_DESCRIPTOR,
    NETWORK_WIFI_DISCONNECT_DESCRIPTOR,
    NETWORK_WIFI_STATUS_DESCRIPTOR,
    NETWORK_DNS_RESOLVE_DESCRIPTOR,
    NETWORK_DNS_SET_SERVER_DESCRIPTOR,
    NETWORK_DNS_QUERY_DESCRIPTOR,
    NETWORK_DNS_RESPONSE_IPV4_DESCRIPTOR,
    NETWORK_DNS_EXCHANGE_UDP_DESCRIPTOR,
    NETWORK_DNS_EXCHANGE_UDP_RETRY_DESCRIPTOR,
    NETWORK_DNS_EXCHANGE_UDP_FALLBACK_DESCRIPTOR,
    LED_MATRIX_FRAME_DESCRIPTOR,
    PROGRAM_RAM_EXEC_DESCRIPTOR,
    PROGRAM_STORE_DESCRIPTOR,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceError {
    Protocol(ProtocolError),
    OutputTooSmall,
    InvalidRequestEnvelope,
}

/// Policy hooks for callers that need a refusal point before device dispatch.
///
/// The payload check runs on the validated frame before message-specific
/// decoding. For a valid RUN request, `admit_run` receives the single decoded
/// value that dispatch will later consume.
///
/// # A fuel limit is rounded up to a check point
///
/// A policy that admits a foreground run with `instruction_budget <= b` has
/// not capped the run at `b` instructions. The runtime stops a run at the
/// first check point at or after its budget (BVM03, "Instruction Budget"),
/// so the run executes at most `b - 1 + L`, where `L` is the program's code
/// length in bytes and so at most the device's `MAX_PROGRAM_BYTES`.
///
/// ```text
///   wanted: never more than c instructions
///   admit:  instruction_budget <= c - MAX_PROGRAM_BYTES + 1
/// ```
///
/// A policy that only needs "about `b`" can admit `b` and say that its limit
/// is rounded up by less than one program length.
pub trait DeviceRequestAdmission {
    type Refusal;

    fn admit_payload(&mut self, frame: Frame<'_>) -> Result<(), Self::Refusal>;

    fn admit_run(&mut self, _frame: Frame<'_>, _run: RunRequest) -> Result<(), Self::Refusal> {
        Ok(())
    }
}

/// Error returned by the opt-in request path, kept separate from `DeviceError`
/// so existing device and stream error enums retain their variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceAdmissionError<E> {
    Device(DeviceError),
    Refused(E),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PreparedRequest<'a> {
    Frame(Frame<'a>),
    Run {
        frame: Frame<'a>,
        request: RunRequest,
    },
}

impl<'a> PreparedRequest<'a> {
    fn frame(self) -> Frame<'a> {
        match self {
            Self::Frame(frame) | Self::Run { frame, .. } => frame,
        }
    }
}

struct AllowAllAdmission;

impl DeviceRequestAdmission for AllowAllAdmission {
    type Refusal = Infallible;

    fn admit_payload(&mut self, _frame: Frame<'_>) -> Result<(), Self::Refusal> {
        Ok(())
    }
}

impl From<ProtocolError> for DeviceError {
    fn from(value: ProtocolError) -> Self {
        match value {
            ProtocolError::OutputTooSmall => Self::OutputTooSmall,
            other => Self::Protocol(other),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceDescriptor<'a> {
    pub board_id: &'a str,
    pub runtime_id: &'a str,
    pub board_nonce: u32,
    pub max_frame_payload: u16,
    pub supports_store_program: bool,
    pub capabilities: &'a [CapabilityDescriptor<'a>],
}

impl<'a> DeviceDescriptor<'a> {
    pub const fn blink_mvp(board_id: &'a str, board_nonce: u32) -> Self {
        Self {
            board_id,
            runtime_id: DEFAULT_DEVICE_RUNTIME_ID,
            board_nonce,
            max_frame_payload: DEFAULT_MAX_FRAME_PAYLOAD,
            supports_store_program: false,
            capabilities: &BLINK_MVP_CAPABILITIES,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct UploadState {
    program_id: u16,
    expected_len: usize,
    expected_crc32: u32,
    received_len: usize,
    active: bool,
}

impl UploadState {
    /// No upload in progress; the same value as `Default`, usable in `const`.
    const IDLE: Self = Self {
        program_id: 0,
        expected_len: 0,
        expected_crc32: 0,
        received_len: 0,
        active: false,
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BackgroundRun {
    program_id: u16,
    cursor: RunCursor,
    /// The board clock (`now_ms`) when the RUN that started this run began.
    /// Every slice's report gives `elapsed_ms` from here, so a background run
    /// reports how long it has been running, not the board's uptime.
    started_ms: u32,
    /// The RUN asked to keep handles, stack and outputs when the run halts
    /// (`RUN_FLAG_KEEP_HANDLES_AFTER_RUN`).
    keep: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackgroundRunReport {
    pub program_id: u16,
    pub status: ProtocolRunStatus,
    pub instructions_executed: u32,
    pub elapsed_ms: u32,
    pub stack_depth: u8,
    pub open_handles: u8,
    pub return_value: RuntimeValue,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackgroundRunError {
    InvalidProgram,
    InvalidBytecode,
    Runtime(RuntimeError),
}

impl BackgroundRunReport {
    fn from_runtime(program_id: u16, report: RuntimeRunReport, elapsed_ms: u32) -> Self {
        Self {
            program_id,
            status: protocol_status_from_runtime(report.status),
            instructions_executed: report.instructions_executed,
            elapsed_ms,
            stack_depth: report.stack_depth,
            open_handles: report.open_handles,
            return_value: report.return_value,
        }
    }

    fn from_background(program_id: u16, report: RuntimeRunReport, elapsed_ms: u32) -> Self {
        let status = match report.status {
            RuntimeRunStatus::BudgetExceeded => ProtocolRunStatus::Running,
            other => protocol_status_from_runtime(other),
        };
        Self {
            program_id,
            status,
            instructions_executed: report.instructions_executed,
            elapsed_ms,
            stack_depth: report.stack_depth,
            open_handles: report.open_handles,
            return_value: report.return_value,
        }
    }
}

pub struct BoardVmDevice<
    'a,
    H,
    const MAX_PROGRAM_BYTES: usize,
    const MAX_STACK: usize,
    const MAX_HANDLES: usize,
> where
    H: BoardHal,
{
    descriptor: DeviceDescriptor<'a>,
    runtime: Runtime<H, MAX_STACK, MAX_HANDLES>,
    program: [u8; MAX_PROGRAM_BYTES],
    program_len: usize,
    program_id: u16,
    upload: UploadState,
    #[cfg(feature = "fast-form")]
    fast: live_fast::LiveFast<'a>,
    background: Option<BackgroundRun>,
    bootloader_reboot_requested: bool,
    /// How many times a program has been validated; lets tests see that it is
    /// once per upload, and never at a RUN.
    #[cfg(test)]
    validations: u32,
}

impl<'a, H, const MAX_PROGRAM_BYTES: usize, const MAX_STACK: usize, const MAX_HANDLES: usize>
    BoardVmDevice<'a, H, MAX_PROGRAM_BYTES, MAX_STACK, MAX_HANDLES>
where
    H: BoardHal,
{
    /// Build a device with no program loaded.
    ///
    /// This is a `const fn` so firmware can write
    /// `static mut DEVICE: Device = BoardVmDevice::new(DESCRIPTOR, Hal);` and
    /// have the image lay the device out in memory. Calling it at boot
    /// instead builds the whole device, program buffer included, as a stack
    /// temporary before moving it: with an 8 KB program buffer that overflowed
    /// the ESP32 Arduino core's 8 KB loop stack, and would silently overrun
    /// the Uno R4 WiFi's 1 KB main stack. Set the per-boot nonce afterwards
    /// with [`Self::set_board_nonce`].
    pub const fn new(descriptor: DeviceDescriptor<'a>, hal: H) -> Self {
        Self {
            descriptor,
            runtime: Runtime::new(hal),
            program: [0; MAX_PROGRAM_BYTES],
            program_len: 0,
            program_id: 0,
            upload: UploadState::IDLE,
            #[cfg(feature = "fast-form")]
            fast: live_fast::LiveFast::new(),
            background: None,
            bootloader_reboot_requested: false,
            #[cfg(test)]
            validations: 0,
        }
    }

    /// Attach the board's cache storage to this device. The device's
    /// static constructor already laid out the translation workspace.
    /// Attach at boot to translate the first upload. A replacement cache
    /// starts empty and the currently admitted program still runs in the
    /// stack interpreter until the next successful upload.
    #[cfg(feature = "fast-form")]
    pub fn attach_fast_cache(&mut self, words: &'a mut [u32], read_cycles: Option<fn() -> u32>) {
        self.fast.attach(words, read_cycles);
    }

    /// Cycle-counter difference across the most recent admitted upload's
    /// translation and independent image check. A refused translation is
    /// still an attempt. None means no clock or no attempt since the last
    /// successful PROGRAM_BEGIN or cache attachment.
    #[cfg(feature = "fast-form")]
    pub fn last_translation_cycles(&self) -> Option<u32> {
        self.fast.last_translation_cycles()
    }

    /// Set the per-boot session nonce that HELLO reports.
    ///
    /// Only the nonce changes: the board id, the advertised capabilities and
    /// every other descriptor field stay what the device was built with, so
    /// this cannot widen what the board admits. It is for a device built at
    /// compile time (see [`Self::new`]) whose nonce is known only at boot.
    pub fn set_board_nonce(&mut self, board_nonce: u32) {
        self.descriptor.board_nonce = board_nonce;
    }

    pub fn descriptor(&self) -> DeviceDescriptor<'a> {
        self.descriptor
    }

    pub fn runtime(&self) -> &Runtime<H, MAX_STACK, MAX_HANDLES> {
        &self.runtime
    }

    pub fn runtime_mut(&mut self) -> &mut Runtime<H, MAX_STACK, MAX_HANDLES> {
        &mut self.runtime
    }

    /// Stop any background execution and release all VM-owned HAL resources.
    ///
    /// The runtime remains in place when cleanup fails so a caller can retry
    /// without losing custody of resources whose close operation failed; the
    /// board's fault-stop hook has undriven its pins meanwhile (see
    /// [`Self::release_everything`]).
    pub fn stop_and_reset(&mut self) -> Result<(), RuntimeError> {
        self.background = None;
        self.release_everything()
    }

    /// `release_all`, and if it fails, the HAL's fault-stop hook (BVM22,
    /// "When release fails"). A failed release means something may still be
    /// driven, and a live device may wait any length of time for the host's
    /// `STOP` or `RESET_VM`: until then, nothing a program drove is left
    /// driven. The runtime keeps its records (and refuses runs with
    /// `CleanupPending`) so that the host still learns of the failure and
    /// retries the release itself.
    fn release_everything(&mut self) -> Result<(), RuntimeError> {
        let released = self.runtime.release_all();
        if released.is_err() {
            self.runtime.hal_mut().fault_stop();
        }
        released
    }

    /// The fault-stop hook for a run whose own release failed: the runtime
    /// answers `CleanupFailed` after trying to release at the end of a run,
    /// and the device stops the pins exactly as [`Self::release_everything`]
    /// does.
    fn after_run(
        &mut self,
        result: Result<RuntimeRunReport, RuntimeError>,
    ) -> Result<RuntimeRunReport, BoardFault> {
        if let Err(error) = result {
            if error.kind == board_vm_runtime::RuntimeErrorKind::CleanupFailed {
                self.runtime.hal_mut().fault_stop();
            }
        }
        result.map_err(BoardFault::from_runtime)
    }

    /// Drop a paused background run, if there is one, releasing everything
    /// it holds first (BVM22: a paused run discarded for any reason other
    /// than its own resume is released; keep does not apply). With no
    /// background run this does nothing: what a finished run kept stays.
    ///
    /// If the release fails the run is still dropped (its cursor is
    /// meaningless once the caller goes on), the runtime keeps custody of
    /// what it could not release, and the error is `BoardFault::Cleanup`.
    fn discard_background(&mut self) -> Result<(), BoardFault> {
        if self.background.take().is_some() {
            self.release_everything().map_err(BoardFault::Cleanup)?;
        }
        Ok(())
    }

    pub fn hal(&self) -> &H {
        self.runtime.hal()
    }

    pub fn hal_mut(&mut self) -> &mut H {
        self.runtime.hal_mut()
    }

    pub fn loaded_program_id(&self) -> Option<u16> {
        if self.program_len == 0 {
            None
        } else {
            Some(self.program_id)
        }
    }

    pub fn background_program_id(&self) -> Option<u16> {
        self.background.map(|run| run.program_id)
    }

    pub fn is_background_running(&self) -> bool {
        self.background.is_some()
    }

    pub fn take_bootloader_reboot_requested(&mut self) -> bool {
        let requested = self.bootloader_reboot_requested;
        self.bootloader_reboot_requested = false;
        requested
    }

    pub fn poll_background(
        &mut self,
        instruction_budget: u32,
    ) -> Result<Option<BackgroundRunReport>, BackgroundRunError> {
        if self.background.is_none() {
            return Ok(None);
        }
        self.run_background_slice(limit_background_budget(instruction_budget))
            .map(Some)
            .map_err(map_background_run_error)
    }

    pub fn handle_raw_frame(
        &mut self,
        raw_frame: &[u8],
        payload_out: &mut [u8],
        frame_out: &mut [u8],
    ) -> Result<usize, DeviceError> {
        match self.handle_raw_frame_with_admission(
            raw_frame,
            payload_out,
            frame_out,
            &mut AllowAllAdmission,
        ) {
            Ok(len) => Ok(len),
            Err(DeviceAdmissionError::Device(error)) => Err(error),
            Err(DeviceAdmissionError::Refused(never)) => match never {},
        }
    }

    /// Handle a frame with a caller-supplied, opt-in admission policy.
    ///
    /// The policy sees the single CRC/version/length-validated `Frame` before
    /// payload decoding, and a valid RUN value before dispatch. Returning a
    /// refusal never writes a protocol response or mutates device state.
    pub fn handle_raw_frame_with_admission<A: DeviceRequestAdmission>(
        &mut self,
        raw_frame: &[u8],
        payload_out: &mut [u8],
        frame_out: &mut [u8],
        admission: &mut A,
    ) -> Result<usize, DeviceAdmissionError<A::Refusal>> {
        let request = match decode_frame(raw_frame) {
            Ok(request) => request,
            Err(error) => {
                return self
                    .write_error_response(
                        0,
                        NO_PROGRAM_ID,
                        BoardFault::Protocol(error),
                        payload_out,
                        frame_out,
                    )
                    .map_err(DeviceAdmissionError::Device);
            }
        };
        if !is_board_request(request) {
            return Err(DeviceAdmissionError::Device(
                DeviceError::InvalidRequestEnvelope,
            ));
        }
        admission
            .admit_payload(request)
            .map_err(DeviceAdmissionError::Refused)?;

        let prepared = if request.message_type == MessageType::RUN {
            let run = match decode_run_request(request.payload) {
                Ok(run) => run,
                Err(error) => {
                    return self
                        .write_error_response(
                            request.request_id,
                            self.program_id,
                            BoardFault::Protocol(error),
                            payload_out,
                            frame_out,
                        )
                        .map_err(DeviceAdmissionError::Device);
                }
            };
            admission
                .admit_run(request, run)
                .map_err(DeviceAdmissionError::Refused)?;
            PreparedRequest::Run {
                frame: request,
                request: run,
            }
        } else {
            PreparedRequest::Frame(request)
        };

        let request = prepared.frame();
        let result = self.dispatch(prepared, payload_out, frame_out);
        match result {
            Ok(len) => Ok(len),
            Err(error) => {
                let error_program_id = if request.message_type == MessageType::PING {
                    NO_PROGRAM_ID
                } else {
                    self.program_id
                };
                self.write_error_response(
                    request.request_id,
                    error_program_id,
                    error,
                    payload_out,
                    frame_out,
                )
                .map_err(DeviceAdmissionError::Device)
            }
        }
    }

    fn dispatch(
        &mut self,
        request: PreparedRequest<'_>,
        payload_out: &mut [u8],
        frame_out: &mut [u8],
    ) -> Result<usize, BoardFault> {
        match request {
            PreparedRequest::Run { frame, request } => {
                self.handle_run(frame, request, payload_out, frame_out)
            }
            PreparedRequest::Frame(frame) => self.dispatch_non_run(frame, payload_out, frame_out),
        }
    }

    fn dispatch_non_run(
        &mut self,
        request: Frame<'_>,
        payload_out: &mut [u8],
        frame_out: &mut [u8],
    ) -> Result<usize, BoardFault> {
        match request.message_type {
            MessageType::HELLO => self.handle_hello(request, payload_out, frame_out),
            MessageType::CAPS_QUERY => self.handle_caps_query(request, payload_out, frame_out),
            MessageType::PROGRAM_BEGIN => {
                self.handle_program_begin(request, payload_out, frame_out)
            }
            MessageType::PROGRAM_CHUNK => {
                self.handle_program_chunk(request, payload_out, frame_out)
            }
            MessageType::PROGRAM_END => self.handle_program_end(request, payload_out, frame_out),
            MessageType::STORE_PROGRAM => {
                self.handle_store_program(request, payload_out, frame_out)
            }
            MessageType::RUN => unreachable!("RUN requests use the prepared request variant"),
            MessageType::STOP => self.handle_stop(request, payload_out, frame_out),
            MessageType::RESET_VM => self.handle_reset_vm(request, frame_out),
            MessageType::PING => self.handle_ping(request, frame_out),
            MessageType::BOOTLOADER_REBOOT => {
                self.handle_bootloader_reboot(request, payload_out, frame_out)
            }
            _ => Err(BoardFault::UnsupportedMessage),
        }
    }

    fn handle_hello(
        &mut self,
        request: Frame<'_>,
        payload_out: &mut [u8],
        frame_out: &mut [u8],
    ) -> Result<usize, BoardFault> {
        let hello = decode_hello(request.payload)?;
        if hello.min_version > 1 || hello.max_version < 1 {
            return Err(BoardFault::InvalidFrame);
        }
        let payload_len = encode_hello_ack(
            &HelloAck {
                selected_version: 1,
                board_name: self.descriptor.board_id,
                runtime_name: self.descriptor.runtime_id,
                host_nonce: hello.host_nonce,
                board_nonce: self.descriptor.board_nonce,
                max_frame_payload: self.descriptor.max_frame_payload,
            },
            payload_out,
        )?;
        write_response(
            MessageType::HELLO_ACK,
            request.request_id,
            &payload_out[..payload_len],
            frame_out,
        )
    }

    fn handle_caps_query(
        &mut self,
        request: Frame<'_>,
        payload_out: &mut [u8],
        frame_out: &mut [u8],
    ) -> Result<usize, BoardFault> {
        if !request.payload.is_empty() {
            return Err(BoardFault::InvalidFrame);
        }
        let payload_len = encode_caps_report(
            &CapsReportHeader {
                board_id: self.descriptor.board_id,
                runtime_id: self.descriptor.runtime_id,
                max_program_bytes: MAX_PROGRAM_BYTES as u32,
                max_stack_values: MAX_STACK as u8,
                max_handles: MAX_HANDLES.min(u8::MAX as usize) as u8,
                supports_store_program: self.descriptor.supports_store_program,
                capability_count: self.descriptor.capabilities.len() as u32,
            },
            self.descriptor.capabilities,
            payload_out,
        )?;
        write_response(
            MessageType::CAPS_REPORT,
            request.request_id,
            &payload_out[..payload_len],
            frame_out,
        )
    }

    fn handle_program_begin(
        &mut self,
        request: Frame<'_>,
        payload_out: &mut [u8],
        frame_out: &mut [u8],
    ) -> Result<usize, BoardFault> {
        let begin = decode_program_begin(request.payload)?;
        if begin.total_len as usize > MAX_PROGRAM_BYTES {
            return Err(BoardFault::PayloadTooLarge);
        }
        self.stop_and_reset().map_err(BoardFault::Cleanup)?;
        #[cfg(feature = "fast-form")]
        self.fast.invalidate();
        self.upload = UploadState {
            program_id: begin.program_id,
            expected_len: begin.total_len as usize,
            expected_crc32: begin.program_crc32,
            received_len: 0,
            active: true,
        };
        self.program_len = 0;
        write_program_begin_response(begin, request.request_id, payload_out, frame_out)
    }

    fn handle_program_chunk(
        &mut self,
        request: Frame<'_>,
        payload_out: &mut [u8],
        frame_out: &mut [u8],
    ) -> Result<usize, BoardFault> {
        let chunk = decode_program_chunk(request.payload)?;
        if !self.upload.active || chunk.program_id != self.upload.program_id {
            return Err(BoardFault::InvalidProgram);
        }
        let offset = chunk.offset as usize;
        let end = offset
            .checked_add(chunk.bytes.len())
            .ok_or(BoardFault::PayloadTooLarge)?;
        if end > self.upload.expected_len || end > MAX_PROGRAM_BYTES {
            return Err(BoardFault::PayloadTooLarge);
        }
        // A paused run describes the old bytes: its admission and its cursor
        // are both meaningless once they are overwritten, so it is
        // discarded, and like every discard it releases what it holds.
        // (PROGRAM_BEGIN has already stopped it; this keeps the rule where
        // the write is.)
        self.discard_background()?;
        self.program[offset..end].copy_from_slice(chunk.bytes);
        self.upload.received_len = self.upload.received_len.max(end);
        write_program_chunk_response(chunk, request.request_id, payload_out, frame_out)
    }

    fn handle_program_end(
        &mut self,
        request: Frame<'_>,
        payload_out: &mut [u8],
        frame_out: &mut [u8],
    ) -> Result<usize, BoardFault> {
        let end = decode_program_end(request.payload)?;
        if !self.upload.active || end.program_id != self.upload.program_id {
            return Err(BoardFault::InvalidProgram);
        }
        if self.upload.received_len != self.upload.expected_len {
            return Err(BoardFault::InvalidProgram);
        }
        let program = &self.program[..self.upload.expected_len];
        if crc32_ieee(program) != self.upload.expected_crc32 {
            return Err(BoardFault::InvalidProgram);
        }
        // The admission validation of this upload. Every later STORE_PROGRAM
        // and RUN relies on it: what a board can run is a constant of its HAL, and
        // `program_len` is nonzero only while these bytes are the ones
        // validated here (PROGRAM_BEGIN clears it, and a chunk is refused
        // once PROGRAM_END has succeeded).
        self.validate_program(self.upload.expected_len)?;
        self.discard_background()?;
        #[cfg(feature = "fast-form")]
        if self.fast.is_attached() {
            let module = parse_module(&self.program[..self.upload.expected_len])
                .map_err(|_| BoardFault::InvalidBytecode)?;
            self.fast.translate(
                &module,
                H::FEATURES,
                Port::for_max_stack(MAX_STACK as u8, H::PIN_COUNT),
            );
        }
        self.program_len = self.upload.expected_len;
        self.program_id = end.program_id;
        self.upload.active = false;
        write_program_end_response(end, request.request_id, payload_out, frame_out)
    }

    fn handle_store_program(
        &mut self,
        request: Frame<'_>,
        _payload_out: &mut [u8],
        frame_out: &mut [u8],
    ) -> Result<usize, BoardFault> {
        if !self.descriptor.supports_store_program {
            return Err(BoardFault::UnsupportedMessage);
        }
        let store = decode_store_program(request.payload)?;
        if store.program_id != self.program_id || self.program_len == 0 {
            return Err(BoardFault::InvalidProgram);
        }

        // What is persisted is what PROGRAM_END validated.
        self.discard_background()?;
        let program = &self.program[..self.program_len];
        self.runtime
            .hal_mut()
            .store_program(store.program_id, store.slot, store.boot_policy, program)
            .map_err(BoardFault::Hal)?;
        write_response(
            MessageType::STORE_PROGRAM,
            request.request_id,
            &[],
            frame_out,
        )
    }

    fn handle_run(
        &mut self,
        request: Frame<'_>,
        run: RunRequest,
        payload_out: &mut [u8],
        frame_out: &mut [u8],
    ) -> Result<usize, BoardFault> {
        if run.program_id != self.program_id || self.program_len == 0 {
            return Err(BoardFault::InvalidProgram);
        }
        if run.flags & RUN_FLAG_RESET_VM_BEFORE_RUN != 0 {
            self.stop_and_reset().map_err(BoardFault::Cleanup)?;
        }
        // A paused background run is released before the new run's entry
        // check; a refused release refuses this RUN.
        self.discard_background()?;
        let keep = run.flags & RUN_FLAG_KEEP_HANDLES_AFTER_RUN != 0;
        // Whatever the runtime still holds now, after the optional reset and
        // the discard, an earlier run kept. If this run is then refused a
        // pin or bus with `ResourceBusy`, the answer says so and names the
        // way out (see `BoardFault::KeptBusy`).
        let kept_before = self.runtime.holds_resources();

        let module = parse_module(&self.program[..self.program_len])
            .map_err(|_| BoardFault::InvalidBytecode)?;
        // `elapsed_ms` in every report is the time since this point, on the
        // board's millisecond clock. The clock wraps after about 49.7 days,
        // so the difference is taken with wrapping arithmetic: a run that
        // spans the wrap still reports its true length (under 49.7 days).
        let started_ms = self.runtime.hal().now_ms();
        if run.flags & RUN_FLAG_BACKGROUND_RUN != 0 {
            self.background = Some(BackgroundRun {
                program_id: run.program_id,
                cursor: RunCursor::new(),
                started_ms,
                keep,
            });
            let report = self
                .run_background_slice(limit_background_budget(run.instruction_budget))
                .map_err(|fault| fault.blaming_kept_handles(kept_before))?;
            return write_run_report_response(report, request.request_id, payload_out, frame_out);
        }

        let end = RunEnd {
            background: false,
            keep,
        };
        #[cfg(feature = "fast-form")]
        let fast = if run.time_budget_ms == 0 && run.instruction_budget > 0 {
            self.fast
                .run(&mut self.runtime, &module, run.instruction_budget, end)
        } else {
            None
        };
        #[cfg(not(feature = "fast-form"))]
        let fast = None;
        let result = fast.unwrap_or_else(|| {
            self.runtime.run_admitted_module_slice(
                &module,
                &mut RunCursor::new(),
                run.instruction_budget,
                end,
            )
        });
        let report = self
            .after_run(result)
            .map_err(|fault| fault.blaming_kept_handles(kept_before))?;
        write_run_report_response(
            BackgroundRunReport::from_runtime(
                run.program_id,
                report,
                self.runtime.hal().now_ms().wrapping_sub(started_ms),
            ),
            request.request_id,
            payload_out,
            frame_out,
        )
    }

    fn handle_stop(
        &mut self,
        request: Frame<'_>,
        payload_out: &mut [u8],
        frame_out: &mut [u8],
    ) -> Result<usize, BoardFault> {
        if !request.payload.is_empty() {
            return Err(BoardFault::InvalidFrame);
        }
        // How long the stopped background run had been running; 0 if none
        // was. Read before the reset drops the run.
        let elapsed_ms = self.background.as_ref().map_or(0, |background| {
            self.runtime
                .hal()
                .now_ms()
                .wrapping_sub(background.started_ms)
        });
        self.stop_and_reset().map_err(BoardFault::Cleanup)?;
        let payload_len = encode_run_report_header(
            &RunReportHeader {
                program_id: self.program_id,
                status: ProtocolRunStatus::Stopped,
                instructions_executed: 0,
                elapsed_ms,
                stack_depth: 0,
                open_handles: 0,
                return_count: 0,
            },
            payload_out,
        )?;
        write_response(
            MessageType::RUN_REPORT,
            request.request_id,
            &payload_out[..payload_len],
            frame_out,
        )
    }

    fn handle_reset_vm(
        &mut self,
        request: Frame<'_>,
        frame_out: &mut [u8],
    ) -> Result<usize, BoardFault> {
        if !request.payload.is_empty()
            || request.request_id == 0
            || request.flags & (FLAG_IS_RESPONSE | FLAG_IS_ERROR_RESPONSE) != 0
        {
            return Err(BoardFault::InvalidFrame);
        }
        // RESET_VM is the host's last word on what the program held (BVM22,
        // "When release fails"). If the release fails again, the fault-stop
        // hook undrives every pin, and the runtime forgets everything: the
        // pins are safe, and what a fault-stop cannot reach (sockets) is
        // abandoned and reported. If the hook itself reports a release it
        // could not make, a pin may still be driven, and that is reported
        // too. Either way the VM is reset and runs are no longer refused; a
        // report is an error answer, since the empty RESET_VM answer cannot
        // carry it.
        self.background = None;
        if self.runtime.release_all().is_err() {
            let abandoned = self.runtime.fault_stop_and_abandon();
            if !abandoned.is_empty() {
                return Err(BoardFault::Abandoned(abandoned));
            }
        }
        write_response(MessageType::RESET_VM, request.request_id, &[], frame_out)
    }

    fn handle_ping(
        &mut self,
        request: Frame<'_>,
        frame_out: &mut [u8],
    ) -> Result<usize, BoardFault> {
        if !matches!(request.payload.len(), 0 | 4) {
            return Err(BoardFault::InvalidFrame);
        }
        write_response(
            MessageType::PONG,
            request.request_id,
            request.payload,
            frame_out,
        )
    }

    fn handle_bootloader_reboot(
        &mut self,
        request: Frame<'_>,
        _payload_out: &mut [u8],
        frame_out: &mut [u8],
    ) -> Result<usize, BoardFault> {
        if !request.payload.is_empty() {
            return Err(BoardFault::InvalidFrame);
        }
        if !self.runtime.hal().supports_bootloader_reboot() {
            return Err(BoardFault::UnsupportedMessage);
        }
        // A board that cannot release must still be reflashable: if the
        // release fails, the fault-stop hook (inside `stop_and_reset`) has
        // undriven every pin, and the reboot goes ahead. The reboot clears
        // whatever the runtime still recorded.
        let _ = self.stop_and_reset();
        self.bootloader_reboot_requested = true;
        write_response(
            MessageType::BOOTLOADER_REBOOT,
            request.request_id,
            &[],
            frame_out,
        )
    }

    fn run_background_slice(
        &mut self,
        instruction_budget: u32,
    ) -> Result<BackgroundRunReport, BoardFault> {
        let Some(mut background) = self.background.take() else {
            return Err(BoardFault::InvalidProgram);
        };
        // From here every refusal discards the paused run, so it releases
        // what the run holds first (see `discard_background`).
        if background.program_id != self.program_id || self.program_len == 0 {
            return Err(self.release_discarded(BoardFault::InvalidProgram));
        }

        let Ok(module) = parse_module(&self.program[..self.program_len]) else {
            return Err(self.release_discarded(BoardFault::InvalidBytecode));
        };
        let result = self.runtime.run_admitted_module_slice(
            &module,
            &mut background.cursor,
            instruction_budget,
            RunEnd {
                background: true,
                keep: background.keep,
            },
        );
        let report = self.after_run(result)?;
        let report = BackgroundRunReport::from_background(
            background.program_id,
            report,
            self.runtime
                .hal()
                .now_ms()
                .wrapping_sub(background.started_ms),
        );
        if report.status == ProtocolRunStatus::Running {
            self.background = Some(background);
        } else {
            self.background = None;
        }
        Ok(report)
    }

    /// The answer for a paused run dropped by `refusal`: release what it
    /// holds, and if that fails, report the failed release instead.
    fn release_discarded(&mut self, refusal: BoardFault) -> BoardFault {
        match self.release_everything() {
            Ok(()) => refusal,
            Err(error) => BoardFault::Cleanup(error),
        }
    }

    /// Validate the first `len` program bytes against what this board runs
    /// (see [`check_program`]).
    fn validate_program(&mut self, len: usize) -> Result<(), BoardFault> {
        #[cfg(test)]
        {
            self.validations += 1;
        }
        check_program(&self.program[..len], H::FEATURES, MAX_STACK as u8)
    }

    fn write_error_response(
        &self,
        request_id: u16,
        program_id: u16,
        error: BoardFault,
        payload_out: &mut [u8],
        frame_out: &mut [u8],
    ) -> Result<usize, DeviceError> {
        let payload_len = encode_error_payload(
            &ErrorPayload {
                code: error.code(),
                request_id,
                program_id,
                bytecode_offset: error.bytecode_offset(),
                message: error.message(),
            },
            payload_out,
        )?;
        Ok(encode_frame(
            &Frame {
                flags: FLAG_IS_RESPONSE | FLAG_IS_ERROR_RESPONSE,
                message_type: MessageType::ERROR,
                request_id,
                payload: &payload_out[..payload_len],
            },
            frame_out,
        )?)
    }
}

pub trait DeviceByteStream {
    type Error;

    fn read_byte(&mut self) -> Result<u8, Self::Error>;

    fn try_read_byte(&mut self) -> Result<Option<u8>, Self::Error> {
        self.read_byte().map(Some)
    }

    fn write_all(&mut self, bytes: &[u8]) -> Result<(), Self::Error>;

    fn flush(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceStreamError<E> {
    Stream(E),
    IncomingWireFrameTooLarge,
    RawFrameTooLarge,
    ResponseWireFrameTooLarge,
    Protocol(ProtocolError),
    Device(DeviceError),
}

/// Error returned only by the opt-in stream admission method.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceStreamAdmissionError<E, A> {
    Stream(DeviceStreamError<E>),
    Refused(A),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceStreamPoll {
    Idle,
    Served(usize),
}

pub struct DeviceStreamEndpoint<
    S,
    const WIRE_BYTES: usize = 1024,
    const RAW_BYTES: usize = 512,
    const PAYLOAD_BYTES: usize = 256,
> {
    stream: S,
    wire: [u8; WIRE_BYTES],
    raw_request: [u8; RAW_BYTES],
    raw_response: [u8; RAW_BYTES],
    payload: [u8; PAYLOAD_BYTES],
    wire_len: usize,
    discarding_oversize: bool,
}

impl<S, const WIRE_BYTES: usize, const RAW_BYTES: usize, const PAYLOAD_BYTES: usize>
    DeviceStreamEndpoint<S, WIRE_BYTES, RAW_BYTES, PAYLOAD_BYTES>
{
    /// A `const fn`, for the same reason as [`BoardVmDevice::new`]: its
    /// buffers belong in memory the image lays out, not on a boot stack.
    pub const fn new(stream: S) -> Self {
        Self {
            stream,
            wire: [0; WIRE_BYTES],
            raw_request: [0; RAW_BYTES],
            raw_response: [0; RAW_BYTES],
            payload: [0; PAYLOAD_BYTES],
            wire_len: 0,
            discarding_oversize: false,
        }
    }

    pub fn into_inner(self) -> S {
        self.stream
    }

    pub fn inner(&self) -> &S {
        &self.stream
    }

    pub fn inner_mut(&mut self) -> &mut S {
        &mut self.stream
    }
}

impl<S, const WIRE_BYTES: usize, const RAW_BYTES: usize, const PAYLOAD_BYTES: usize>
    DeviceStreamEndpoint<S, WIRE_BYTES, RAW_BYTES, PAYLOAD_BYTES>
where
    S: DeviceByteStream,
{
    pub fn serve_one<
        'a,
        H,
        const MAX_PROGRAM_BYTES: usize,
        const MAX_STACK: usize,
        const MAX_HANDLES: usize,
    >(
        &mut self,
        device: &mut BoardVmDevice<'a, H, MAX_PROGRAM_BYTES, MAX_STACK, MAX_HANDLES>,
    ) -> Result<usize, DeviceStreamError<S::Error>>
    where
        H: BoardHal,
    {
        let wire_len = self.read_wire_frame()?;
        self.handle_wire_frame(device, wire_len)
    }

    pub fn serve_available<
        'a,
        H,
        const MAX_PROGRAM_BYTES: usize,
        const MAX_STACK: usize,
        const MAX_HANDLES: usize,
    >(
        &mut self,
        device: &mut BoardVmDevice<'a, H, MAX_PROGRAM_BYTES, MAX_STACK, MAX_HANDLES>,
    ) -> Result<DeviceStreamPoll, DeviceStreamError<S::Error>>
    where
        H: BoardHal,
    {
        let Some(wire_len) = self.read_available_wire_frame()? else {
            return Ok(DeviceStreamPoll::Idle);
        };
        let write_len = self.handle_wire_frame(device, wire_len)?;
        Ok(DeviceStreamPoll::Served(write_len))
    }

    /// Serve at most one available frame using an opt-in pre-dispatch policy.
    /// A policy refusal is returned without writing or flushing a response.
    pub fn serve_available_with_admission<
        'a,
        H,
        A: DeviceRequestAdmission,
        const MAX_PROGRAM_BYTES: usize,
        const MAX_STACK: usize,
        const MAX_HANDLES: usize,
    >(
        &mut self,
        device: &mut BoardVmDevice<'a, H, MAX_PROGRAM_BYTES, MAX_STACK, MAX_HANDLES>,
        admission: &mut A,
    ) -> Result<DeviceStreamPoll, DeviceStreamAdmissionError<S::Error, A::Refusal>>
    where
        H: BoardHal,
    {
        let wire_len = self
            .read_available_wire_frame()
            .map_err(DeviceStreamAdmissionError::Stream)?;
        let Some(wire_len) = wire_len else {
            return Ok(DeviceStreamPoll::Idle);
        };
        let write_len = self
            .handle_wire_frame_with_admission(device, wire_len, admission)
            .map_err(|error| match error {
                DeviceStreamAdmissionError::Stream(error) => {
                    DeviceStreamAdmissionError::Stream(error)
                }
                DeviceStreamAdmissionError::Refused(refusal) => {
                    DeviceStreamAdmissionError::Refused(refusal)
                }
            })?;
        Ok(DeviceStreamPoll::Served(write_len))
    }

    fn read_available_wire_frame(&mut self) -> Result<Option<usize>, DeviceStreamError<S::Error>> {
        // Stop after one frame, even when the transport is continuously ready,
        // so callers can run background VM work between polls. The capacity plus
        // one bound also covers an incomplete full buffer becoming oversize.
        let read_budget = self.wire.len().saturating_add(1).max(1);
        for _ in 0..read_budget {
            let Some(byte) = self
                .stream
                .try_read_byte()
                .map_err(DeviceStreamError::Stream)?
            else {
                return Ok(None);
            };
            let was_discarding = self.discarding_oversize;
            if let Some(wire_len) = self.ingest_wire_byte(byte)? {
                return Ok(Some(wire_len));
            }
            if was_discarding && !self.discarding_oversize {
                // The delimiter ends the rejected frame. Start a new poll before
                // considering following bytes, keeping discard recovery bounded.
                return Ok(None);
            }
        }
        Ok(None)
    }

    fn read_wire_frame(&mut self) -> Result<usize, DeviceStreamError<S::Error>> {
        if self.discarding_oversize {
            self.discard_oversize_blocking()?;
        }
        loop {
            let byte = self.stream.read_byte().map_err(DeviceStreamError::Stream)?;
            if let Some(wire_len) = self.append_wire_byte(byte)? {
                return Ok(wire_len);
            }
        }
    }

    fn ingest_wire_byte(&mut self, byte: u8) -> Result<Option<usize>, DeviceStreamError<S::Error>> {
        if self.discarding_oversize {
            if byte == 0 {
                self.discarding_oversize = false;
            }
            return Ok(None);
        }
        self.append_wire_byte(byte)
    }

    fn append_wire_byte(&mut self, byte: u8) -> Result<Option<usize>, DeviceStreamError<S::Error>> {
        if self.wire_len >= self.wire.len() {
            self.wire_len = 0;
            self.discarding_oversize = byte != 0;
            return Err(DeviceStreamError::IncomingWireFrameTooLarge);
        }
        self.wire[self.wire_len] = byte;
        self.wire_len += 1;
        if byte == 0 {
            let wire_len = self.wire_len;
            self.wire_len = 0;
            return Ok(Some(wire_len));
        }
        Ok(None)
    }

    fn discard_oversize_blocking(&mut self) -> Result<(), DeviceStreamError<S::Error>> {
        while self.discarding_oversize {
            let byte = self.stream.read_byte().map_err(DeviceStreamError::Stream)?;
            self.ingest_wire_byte(byte)?;
        }
        Ok(())
    }

    fn handle_wire_frame<
        'a,
        H,
        const MAX_PROGRAM_BYTES: usize,
        const MAX_STACK: usize,
        const MAX_HANDLES: usize,
    >(
        &mut self,
        device: &mut BoardVmDevice<'a, H, MAX_PROGRAM_BYTES, MAX_STACK, MAX_HANDLES>,
        wire_len: usize,
    ) -> Result<usize, DeviceStreamError<S::Error>>
    where
        H: BoardHal,
    {
        let request_len = decode_wire_frame(&self.wire[..wire_len], &mut self.raw_request)
            .map_err(map_decode_wire_error)?;
        let response_len = device
            .handle_raw_frame(
                &self.raw_request[..request_len],
                &mut self.payload,
                &mut self.raw_response,
            )
            .map_err(map_device_stream_error)?;
        let write_len = encode_wire_frame(&self.raw_response[..response_len], &mut self.wire)
            .map_err(map_encode_wire_error)?;
        self.stream
            .write_all(&self.wire[..write_len])
            .map_err(DeviceStreamError::Stream)?;
        self.stream.flush().map_err(DeviceStreamError::Stream)?;
        Ok(write_len)
    }

    fn handle_wire_frame_with_admission<
        'a,
        H,
        A: DeviceRequestAdmission,
        const MAX_PROGRAM_BYTES: usize,
        const MAX_STACK: usize,
        const MAX_HANDLES: usize,
    >(
        &mut self,
        device: &mut BoardVmDevice<'a, H, MAX_PROGRAM_BYTES, MAX_STACK, MAX_HANDLES>,
        wire_len: usize,
        admission: &mut A,
    ) -> Result<usize, DeviceStreamAdmissionError<S::Error, A::Refusal>>
    where
        H: BoardHal,
    {
        let request_len = decode_wire_frame(&self.wire[..wire_len], &mut self.raw_request)
            .map_err(|error| DeviceStreamAdmissionError::Stream(map_decode_wire_error(error)))?;
        let response_len = device
            .handle_raw_frame_with_admission(
                &self.raw_request[..request_len],
                &mut self.payload,
                &mut self.raw_response,
                admission,
            )
            .map_err(|error| match error {
                DeviceAdmissionError::Device(error) => {
                    DeviceStreamAdmissionError::Stream(map_device_stream_error(error))
                }
                DeviceAdmissionError::Refused(refusal) => {
                    DeviceStreamAdmissionError::Refused(refusal)
                }
            })?;
        let write_len = encode_wire_frame(&self.raw_response[..response_len], &mut self.wire)
            .map_err(|error| DeviceStreamAdmissionError::Stream(map_encode_wire_error(error)))?;
        self.stream
            .write_all(&self.wire[..write_len])
            .map_err(|error| {
                DeviceStreamAdmissionError::Stream(DeviceStreamError::Stream(error))
            })?;
        self.stream.flush().map_err(|error| {
            DeviceStreamAdmissionError::Stream(DeviceStreamError::Stream(error))
        })?;
        Ok(write_len)
    }
}

fn is_board_request(frame: Frame<'_>) -> bool {
    if frame.request_id == 0 || frame.flags & (FLAG_IS_RESPONSE | FLAG_IS_ERROR_RESPONSE) != 0 {
        return false;
    }
    !matches!(
        frame.message_type,
        MessageType::HELLO_ACK
            | MessageType::CAPS_REPORT
            | MessageType::RUN_REPORT
            | MessageType::STATE_REPORT
            | MessageType::EVENT
            | MessageType::LOG
            | MessageType::ERROR
    )
}

fn map_decode_wire_error<E>(error: ProtocolError) -> DeviceStreamError<E> {
    match error {
        ProtocolError::OutputTooSmall | ProtocolError::PayloadTooLarge => {
            DeviceStreamError::RawFrameTooLarge
        }
        other => DeviceStreamError::Protocol(other),
    }
}

fn map_encode_wire_error<E>(error: ProtocolError) -> DeviceStreamError<E> {
    match error {
        ProtocolError::OutputTooSmall | ProtocolError::PayloadTooLarge => {
            DeviceStreamError::ResponseWireFrameTooLarge
        }
        other => DeviceStreamError::Protocol(other),
    }
}

fn map_device_stream_error<E>(error: DeviceError) -> DeviceStreamError<E> {
    match error {
        DeviceError::OutputTooSmall => DeviceStreamError::RawFrameTooLarge,
        other => DeviceStreamError::Device(other),
    }
}

fn map_background_run_error(error: BoardFault) -> BackgroundRunError {
    match error {
        BoardFault::InvalidProgram => BackgroundRunError::InvalidProgram,
        BoardFault::InvalidBytecode | BoardFault::UnsupportedCapability { .. } => {
            BackgroundRunError::InvalidBytecode
        }
        BoardFault::Runtime(error) | BoardFault::Cleanup(error) => {
            BackgroundRunError::Runtime(error)
        }
        _ => BackgroundRunError::InvalidProgram,
    }
}

fn protocol_status_from_runtime(status: RuntimeRunStatus) -> ProtocolRunStatus {
    match status {
        RuntimeRunStatus::Halted => ProtocolRunStatus::Halted,
        RuntimeRunStatus::BudgetExceeded => ProtocolRunStatus::BudgetExceeded,
        RuntimeRunStatus::Faulted => ProtocolRunStatus::Faulted,
    }
}

fn limit_background_budget(instruction_budget: u32) -> u32 {
    // Equivalent to `.max(1).min(DEFAULT_…)`; `DEFAULT_BACKGROUND_INSTRUCTION_SLICE`
    // is 1, so `clamp`'s min ≤ max precondition holds and every background
    // slice is one lap whatever was asked for. The clamp stays so that the
    // cap can be raised in one place.
    instruction_budget.clamp(1, DEFAULT_BACKGROUND_INSTRUCTION_SLICE)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BoardFault {
    Protocol(ProtocolError),
    InvalidFrame,
    UnsupportedMessage,
    PayloadTooLarge,
    InvalidProgram,
    InvalidBytecode,
    UnsupportedCapability {
        ip: usize,
    },
    Hal(HalError),
    Runtime(RuntimeError),
    /// A `ResourceBusy` in a run that started while something an earlier
    /// run kept (with `RUN_FLAG_KEEP_HANDLES_AFTER_RUN`) was still held.
    /// The usual cause is "open, write, keep" run twice: the second run's
    /// open of the same pin finds the kept handle (BVM22, "One owner per
    /// pin"). The code and offset are those of any `ResourceBusy` run fault;
    /// only the words differ, so the host is told the cause and the way out
    /// (STOP or RESET_VM between the runs, or close the handle first)
    /// instead of "resource busy". The fault's release has already freed
    /// what was kept.
    KeptBusy(RuntimeError),
    Cleanup(RuntimeError),
    /// `RESET_VM` reset the VM, but only by abandoning these.
    Abandoned(Abandoned),
}

/// Whether `table` offers bytecode exactly the calls a HAL with `features`
/// runs: what a board advertises in `CAPS_REPORT` and what it admits are two
/// statements of one fact, and each board crate's tests hold them together.
/// Entries that are not bytecode-callable (protocol features) are ignored.
/// BVM22a, step 3.4 deletes the tables, and this with them.
#[doc(hidden)]
pub fn table_lists_exactly(table: &[CapabilityDescriptor<'_>], features: FeatureSet) -> bool {
    let callable =
        |capability: &&CapabilityDescriptor<'_>| capability.flags & CAP_FLAG_BYTECODE_CALLABLE != 0;
    let listed = |id| table.iter().filter(callable).any(|entry| entry.id == id);
    CALL_FEATURES
        .iter()
        .all(|call| listed(call.id) == features.runs_call(call.id))
        && table
            .iter()
            .filter(callable)
            .all(|entry| call_feature(entry.id).is_some())
}

/// Whether a board with `features` may run `program`.
///
/// Every `CALL` in the code is checked, reachable or not, before anything
/// runs, so a refused program never gets as far as its first hardware
/// operation. The walk over the calls comes first so that a refusal can say
/// where the call is; it fails closed, since an instruction that cannot be
/// decoded leaves the set of calls unknown. [`validate`] then checks the
/// calls again along with the module's structure.
fn check_program(program: &[u8], features: FeatureSet, max_stack: u8) -> Result<(), BoardFault> {
    let module = parse_module(program).map_err(|_| BoardFault::InvalidBytecode)?;
    let mut ip = 0;
    while ip < module.code.len() {
        let (op, next_ip) =
            decode_next(module.code, ip).map_err(|_| BoardFault::InvalidBytecode)?;
        if let Some(id) = called_capability(op) {
            if !features.runs_call(id) {
                return Err(BoardFault::UnsupportedCapability { ip });
            }
        }
        ip = next_ip;
    }
    validate(&module, features, max_stack).map_err(|_| BoardFault::InvalidBytecode)
}

impl From<ProtocolError> for BoardFault {
    fn from(value: ProtocolError) -> Self {
        Self::Protocol(value)
    }
}

impl BoardFault {
    /// A run's `ResourceBusy`, told apart when the run started holding what
    /// an earlier run kept (`kept_before`); every other fault is unchanged.
    ///
    /// | fault                  | kept_before | becomes        |
    /// |------------------------|-------------|----------------|
    /// | `Runtime(ResourceBusy)`| true        | `KeptBusy`     |
    /// | `Runtime(ResourceBusy)`| false       | itself         |
    /// | anything else          | either      | itself         |
    fn blaming_kept_handles(self, kept_before: bool) -> Self {
        match self {
            Self::Runtime(error)
                if kept_before
                    && error.kind == board_vm_runtime::RuntimeErrorKind::ResourceBusy =>
            {
                Self::KeptBusy(error)
            }
            other => other,
        }
    }

    /// How a run's runtime error reaches the host.
    ///
    /// A run the runtime refused to *start* because the operand stack is not
    /// at the module's entry depth (BVM22, "Run entry state") is the host's
    /// mistake in sequencing runs, not a fault in the program: it is
    /// `InvalidProgram`, with no bytecode offset, and nothing ran. Every other
    /// runtime error is a fault of the run and keeps its offset.
    fn from_runtime(error: RuntimeError) -> Self {
        match error.kind {
            board_vm_runtime::RuntimeErrorKind::EntryDepthMismatch => Self::InvalidProgram,
            board_vm_runtime::RuntimeErrorKind::CleanupFailed
            | board_vm_runtime::RuntimeErrorKind::CleanupPending => Self::Cleanup(error),
            _ => Self::Runtime(error),
        }
    }

    fn code(self) -> u16 {
        match self {
            Self::Protocol(ProtocolError::BadCrc) => ERROR_BAD_CRC,
            // Only the response encoders return OutputTooSmall: the request
            // was fine, and the board cannot fit its answer in its own
            // payload buffer. That is the board's fault, not the frame's; an
            // "invalid frame" here sends the host looking at the wire.
            Self::Protocol(ProtocolError::OutputTooSmall) => ERROR_BOARD_FAULT,
            Self::Protocol(_) | Self::InvalidFrame => ERROR_INVALID_FRAME,
            Self::UnsupportedMessage => ERROR_UNSUPPORTED_MESSAGE,
            Self::PayloadTooLarge => ERROR_PAYLOAD_TOO_LARGE,
            Self::InvalidProgram => ERROR_INVALID_PROGRAM,
            // A capability refusal keeps the code hosts already see for it;
            // the message and bytecode offset say which refusal this is.
            Self::InvalidBytecode | Self::UnsupportedCapability { .. } => ERROR_INVALID_BYTECODE,
            Self::Hal(
                HalError::InvalidPin | HalError::UnsupportedMode | HalError::ResourceBusy,
            ) => ERROR_INVALID_PROGRAM,
            Self::Hal(HalError::BoardFault) => ERROR_BOARD_FAULT,
            Self::Cleanup(_) | Self::Abandoned(_) => ERROR_BOARD_FAULT,
            Self::KeptBusy(_) => ERROR_INVALID_PROGRAM,
            Self::Runtime(error) => match error.kind {
                board_vm_runtime::RuntimeErrorKind::InvalidBytecode
                | board_vm_runtime::RuntimeErrorKind::ValidationFailed => ERROR_INVALID_BYTECODE,
                board_vm_runtime::RuntimeErrorKind::BoardFault
                | board_vm_runtime::RuntimeErrorKind::ClockStuck => ERROR_BOARD_FAULT,
                _ => ERROR_INVALID_PROGRAM,
            },
        }
    }

    fn bytecode_offset(self) -> u32 {
        match self {
            Self::Runtime(error) | Self::KeptBusy(error) => error.ip as u32,
            // A release that failed at the end of a run keeps the offset
            // where the run stopped; any other cleanup failure has none.
            Self::Cleanup(error)
                if error.kind == board_vm_runtime::RuntimeErrorKind::CleanupFailed =>
            {
                error.ip as u32
            }
            Self::UnsupportedCapability { ip } => ip as u32,
            _ => NO_BYTECODE_OFFSET,
        }
    }

    fn message(self) -> &'static str {
        match self {
            Self::Protocol(ProtocolError::OutputTooSmall) => "response too large for the board",
            Self::Protocol(_) | Self::InvalidFrame => "invalid frame",
            Self::UnsupportedMessage => "unsupported message",
            Self::PayloadTooLarge => "payload too large",
            Self::InvalidProgram => "invalid program",
            Self::InvalidBytecode => "invalid bytecode",
            Self::UnsupportedCapability { .. } => "capability not callable on this board",
            Self::Hal(HalError::InvalidPin) => "invalid program",
            Self::Hal(HalError::UnsupportedMode) => "unsupported mode",
            Self::Hal(HalError::ResourceBusy) => "resource busy",
            Self::Hal(HalError::BoardFault) => "board fault",
            Self::Cleanup(_) => "resource cleanup failed",
            Self::Abandoned(abandoned) => abandoned_message(abandoned),
            Self::KeptBusy(_) => KEPT_BUSY_MESSAGE,
            Self::Runtime(error) => match error.kind {
                board_vm_runtime::RuntimeErrorKind::InvalidBytecode
                | board_vm_runtime::RuntimeErrorKind::ValidationFailed => "invalid bytecode",
                board_vm_runtime::RuntimeErrorKind::BoardFault => "board fault",
                board_vm_runtime::RuntimeErrorKind::ClockStuck => CLOCK_STUCK_MESSAGE,
                // A pin, bus or handle slot this run already holds.
                board_vm_runtime::RuntimeErrorKind::ResourceBusy => "resource busy",
                _ => "runtime rejected program",
            },
        }
    }
}

/// The words of a run refused a pin or bus while something an earlier run
/// kept is still held ([`BoardFault::KeptBusy`]). They say what is true
/// whenever they are sent (an earlier run's handles or PWM, DAC or matrix
/// outputs are held) and the way out, without claiming that a kept handle is
/// the owner the run collided with: the runtime's `ResourceBusy` does not say
/// which owner it found.
pub const KEPT_BUSY_MESSAGE: &str =
    "resource busy while kept handles or outputs are held: STOP, RESET_VM or close them";

/// The error message for a `RESET_VM` that reset the VM by abandoning
/// resources the fault-stop hook cannot reach: which kinds, in words.
/// The words of a `RESET_VM` that reset the VM but could not leave the
/// board in the safe state, indexed by four bits: a pin still driven (the
/// fault-stop hook reported a failed release; 8), then abandoned TCP (4),
/// UDP (2) and DNS (1) sockets. A still-driven pin comes first: it is what
/// needs action.
const ABANDONED_MESSAGES: [&str; 16] = [
    // Never built: `handle_reset_vm` answers success for nothing.
    "reset",
    "reset; abandoned dns socket",
    "reset; abandoned udp sockets",
    "reset; abandoned udp and dns sockets",
    "reset; abandoned tcp sockets",
    "reset; abandoned tcp sockets and dns socket",
    "reset; abandoned tcp and udp sockets",
    "reset; abandoned tcp, udp and dns sockets",
    "reset; pins may still be driven",
    "reset; pins may still be driven; abandoned dns socket",
    "reset; pins may still be driven; abandoned udp sockets",
    "reset; pins may still be driven; abandoned udp and dns sockets",
    "reset; pins may still be driven; abandoned tcp sockets",
    "reset; pins may still be driven; abandoned tcp sockets and dns socket",
    "reset; pins may still be driven; abandoned tcp and udp sockets",
    "reset; pins may still be driven; abandoned tcp, udp and dns sockets",
];

fn abandoned_message(abandoned: Abandoned) -> &'static str {
    let index = usize::from(abandoned.pins_still_driven) << 3
        | usize::from(abandoned.tcp_sockets != 0) << 2
        | usize::from(abandoned.udp_sockets != 0) << 1
        | usize::from(abandoned.dns_socket);
    ABANDONED_MESSAGES[index]
}

fn write_response(
    message_type: MessageType,
    request_id: u16,
    payload: &[u8],
    frame_out: &mut [u8],
) -> Result<usize, BoardFault> {
    Ok(encode_frame(
        &Frame {
            flags: FLAG_IS_RESPONSE,
            message_type,
            request_id,
            payload,
        },
        frame_out,
    )?)
}

fn write_program_begin_response(
    begin: ProgramBegin,
    request_id: u16,
    payload_out: &mut [u8],
    frame_out: &mut [u8],
) -> Result<usize, BoardFault> {
    let payload_len = encode_program_begin(&begin, payload_out)?;
    write_response(
        MessageType::PROGRAM_BEGIN,
        request_id,
        &payload_out[..payload_len],
        frame_out,
    )
}

fn write_program_chunk_response(
    chunk: ProgramChunk<'_>,
    request_id: u16,
    payload_out: &mut [u8],
    frame_out: &mut [u8],
) -> Result<usize, BoardFault> {
    let payload_len = encode_program_chunk(&chunk, payload_out)?;
    write_response(
        MessageType::PROGRAM_CHUNK,
        request_id,
        &payload_out[..payload_len],
        frame_out,
    )
}

fn write_program_end_response(
    end: ProgramEnd,
    request_id: u16,
    payload_out: &mut [u8],
    frame_out: &mut [u8],
) -> Result<usize, BoardFault> {
    let payload_len = encode_program_end(&end, payload_out)?;
    write_response(
        MessageType::PROGRAM_END,
        request_id,
        &payload_out[..payload_len],
        frame_out,
    )
}

fn write_run_report_response(
    report: BackgroundRunReport,
    request_id: u16,
    payload_out: &mut [u8],
    frame_out: &mut [u8],
) -> Result<usize, BoardFault> {
    let return_count = runtime_return_count(report.status, report.return_value);
    let mut payload_len = encode_run_report_header(
        &RunReportHeader {
            program_id: report.program_id,
            status: report.status,
            instructions_executed: report.instructions_executed,
            elapsed_ms: report.elapsed_ms,
            stack_depth: report.stack_depth,
            open_handles: report.open_handles,
            return_count,
        },
        payload_out,
    )?;
    if return_count == 1 {
        let value = protocol_value_from_runtime(&report.return_value);
        payload_len += encode_value(&value, &mut payload_out[payload_len..])?;
    }
    write_response(
        MessageType::RUN_REPORT,
        request_id,
        &payload_out[..payload_len],
        frame_out,
    )
}

fn runtime_return_count(status: ProtocolRunStatus, value: RuntimeValue) -> u32 {
    if status == ProtocolRunStatus::Halted && value != RuntimeValue::Unit {
        1
    } else {
        0
    }
}

fn protocol_value_from_runtime(value: &RuntimeValue) -> ProtocolValue<'_> {
    match value {
        RuntimeValue::Unit => ProtocolValue::Unit,
        RuntimeValue::Bool(value) => ProtocolValue::Bool(*value),
        RuntimeValue::U8(value) => ProtocolValue::U8(*value),
        RuntimeValue::U16(value) => ProtocolValue::U16(*value),
        RuntimeValue::U32(value) => ProtocolValue::U32(*value),
        RuntimeValue::I16(value) => ProtocolValue::I16(*value),
        RuntimeValue::Handle(value) => {
            ProtocolValue::Handle(u16::from(value.index) | (u16::from(value.generation) << 8))
        }
        RuntimeValue::Bytes(value) => ProtocolValue::Bytes(value.as_slice()),
    }
}

fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for byte in bytes {
        crc ^= *byte as u32;
        for _ in 0..8 {
            if crc & 1 != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

/// The one fake HAL, shared with every crate's tests.
#[cfg(test)]
#[path = "../../board-vm-runtime/tests/support/fake_hal.rs"]
mod fake_hal;
#[cfg(test)]
use board_vm_runtime as hal_runtime;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake_hal::{FakeHal as SharedFake, HalModel};
    use board_vm_host::{
        write_blink_module, write_module, write_time_now_module, BlinkProgram, HostSession,
        ModuleSpec, TimeNowProgram, DEFAULT_PROGRAM_ID,
    };
    use board_vm_ir::{Feature, FeatureSet};
    use board_vm_protocol::{
        decode_caps_report_header, decode_error_payload, decode_frame, decode_hello_ack,
        decode_run_report_header, decode_wire_frame, encode_run_request, encode_wire_frame,
        RunRequest, RunStatus, Value, BOOT_RUN_AT_BOOT,
    };
    use board_vm_runtime::{GpioMode, HalError, Level};
    use std::vec::Vec;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Event {
        GpioOpen {
            pin: u16,
            mode: GpioMode,
        },
        GpioWrite {
            token: u32,
            level: Level,
        },
        GpioClose(u32),
        SleepMs(u16),
        BootloaderReboot,
        StoreProgram {
            program_id: u16,
            slot: u8,
            boot_policy: u8,
            module_len: usize,
            first_byte: u8,
            last_byte: u8,
        },
    }

    type FakeHal = SharedFake<FakeHalModel>;

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct FakeHalModel {
        now_ms: u32,
        next_token: u32,
        events: [Option<Event>; 128],
        event_len: usize,
        supports_bootloader_reboot: bool,
        gpio_open_count: usize,
        gpio_close_count: usize,
        gpio_close_success_count: usize,
        gpio_close_failures_remaining: u8,
        /// How many times the device called the fault-stop hook.
        fault_stops: usize,
    }

    impl FakeHal {
        fn new() -> Self {
            SharedFake::new_with(Self::fresh_model())
        }

        fn fresh_model() -> FakeHalModel {
            FakeHalModel {
                now_ms: 0,
                next_token: 1,
                events: [None; 128],
                event_len: 0,
                supports_bootloader_reboot: false,
                gpio_open_count: 0,
                gpio_close_count: 0,
                gpio_close_success_count: 0,
                gpio_close_failures_remaining: 0,
                fault_stops: 0,
            }
        }

        fn with_bootloader_reboot(mut self) -> Self {
            self.supports_bootloader_reboot = true;
            self
        }
    }

    impl FakeHalModel {
        fn push_event(&mut self, event: Event) {
            if self.event_len < self.events.len() {
                self.events[self.event_len] = Some(event);
                self.event_len += 1;
            }
        }

        fn events(&self) -> &[Option<Event>] {
            &self.events[..self.event_len]
        }
    }

    impl HalModel for FakeHalModel {
        fn fault_stop(&mut self) -> bool {
            self.fault_stops += 1;
            true
        }
        fn gpio_open(&mut self, pin: u16, mode: GpioMode) -> Result<u32, HalError> {
            let token = self.next_token;
            self.next_token += 1;
            self.gpio_open_count += 1;
            self.push_event(Event::GpioOpen { pin, mode });
            Ok(token)
        }
        fn gpio_write(&mut self, token: u32, level: Level) -> Result<(), HalError> {
            self.push_event(Event::GpioWrite { token, level });
            Ok(())
        }
        fn gpio_close(&mut self, token: u32) -> Result<(), HalError> {
            self.gpio_close_count += 1;
            self.push_event(Event::GpioClose(token));
            if self.gpio_close_failures_remaining > 0 {
                self.gpio_close_failures_remaining -= 1;
                Err(HalError::BoardFault)
            } else {
                self.gpio_close_success_count += 1;
                Ok(())
            }
        }
        fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
            // A board's millisecond clock wraps; so does this one.
            self.now_ms = self.now_ms.wrapping_add(duration_ms as u32);
            self.push_event(Event::SleepMs(duration_ms));
            Ok(())
        }
        fn now_ms(&self) -> u32 {
            self.now_ms
        }
        fn supports_bootloader_reboot(&self) -> bool {
            self.supports_bootloader_reboot
        }
        fn reboot_to_bootloader(&mut self) -> Result<(), HalError> {
            if self.supports_bootloader_reboot {
                self.push_event(Event::BootloaderReboot);
                Ok(())
            } else {
                Err(HalError::UnsupportedMode)
            }
        }
        fn store_program(
            &mut self,
            program_id: u16,
            slot: u8,
            boot_policy: u8,
            module: &[u8],
        ) -> Result<(), HalError> {
            self.push_event(Event::StoreProgram {
                program_id,
                slot,
                boot_policy,
                module_len: module.len(),
                first_byte: module.first().copied().unwrap_or(0),
                last_byte: module.last().copied().unwrap_or(0),
            });
            Ok(())
        }
    }

    type Device = BoardVmDevice<'static, FakeHal, 256, 8, 8>;

    const STORE_CAPABILITIES: [CapabilityDescriptor<'static>; 8] = [
        GPIO_OPEN_DESCRIPTOR,
        GPIO_WRITE_DESCRIPTOR,
        GPIO_READ_DESCRIPTOR,
        GPIO_CLOSE_DESCRIPTOR,
        TIME_SLEEP_MS_DESCRIPTOR,
        TIME_NOW_MS_DESCRIPTOR,
        PROGRAM_RAM_EXEC_DESCRIPTOR,
        PROGRAM_STORE_DESCRIPTOR,
    ];

    const NETWORK_SOCKET_CAPABILITIES: [CapabilityDescriptor<'static>; 30] = [
        GPIO_OPEN_DESCRIPTOR,
        GPIO_WRITE_DESCRIPTOR,
        GPIO_READ_DESCRIPTOR,
        GPIO_CLOSE_DESCRIPTOR,
        TIME_SLEEP_MS_DESCRIPTOR,
        TIME_NOW_MS_DESCRIPTOR,
        NETWORK_TCP_OPEN_DESCRIPTOR,
        NETWORK_TCP_WRITE_DESCRIPTOR,
        NETWORK_TCP_READ_DESCRIPTOR,
        NETWORK_TCP_CLOSE_DESCRIPTOR,
        NETWORK_TCP_CONNECTED_DESCRIPTOR,
        NETWORK_TCP_AVAILABLE_DESCRIPTOR,
        NETWORK_UDP_OPEN_DESCRIPTOR,
        NETWORK_UDP_WRITE_DESCRIPTOR,
        NETWORK_UDP_READ_DESCRIPTOR,
        NETWORK_UDP_WRITE_BYTES_DESCRIPTOR,
        NETWORK_UDP_READ_BYTES_DESCRIPTOR,
        NETWORK_UDP_AVAILABLE_DESCRIPTOR,
        NETWORK_UDP_CLOSE_DESCRIPTOR,
        NETWORK_WIFI_ASSOCIATE_DESCRIPTOR,
        NETWORK_WIFI_DISCONNECT_DESCRIPTOR,
        NETWORK_WIFI_STATUS_DESCRIPTOR,
        NETWORK_DNS_RESOLVE_DESCRIPTOR,
        NETWORK_DNS_SET_SERVER_DESCRIPTOR,
        NETWORK_DNS_QUERY_DESCRIPTOR,
        NETWORK_DNS_RESPONSE_IPV4_DESCRIPTOR,
        NETWORK_DNS_EXCHANGE_UDP_DESCRIPTOR,
        NETWORK_DNS_EXCHANGE_UDP_RETRY_DESCRIPTOR,
        NETWORK_DNS_EXCHANGE_UDP_FALLBACK_DESCRIPTOR,
        PROGRAM_RAM_EXEC_DESCRIPTOR,
    ];

    #[test]
    fn a_stopped_clock_is_reported_as_a_board_fault() {
        let fault = BoardFault::from_runtime(RuntimeError {
            ip: 7,
            kind: board_vm_runtime::RuntimeErrorKind::ClockStuck,
        });
        assert_eq!(fault.code(), ERROR_BOARD_FAULT);
        assert_eq!(fault.message(), "board clock is not advancing");
        assert_eq!(fault.bytecode_offset(), 7);
    }

    #[test]
    fn board_request_admission_matches_bounded_exhaustive_oracle() {
        let mut checked = 0usize;
        for tag in u8::MIN..=u8::MAX {
            for flags in u8::MIN..=u8::MAX {
                for request_id in [0, 1, u16::MAX] {
                    let board_only = matches!(tag, 0x02 | 0x04 | 0x09 | 0x0F | 0x11 | 0x12 | 0x13);
                    let expected = request_id != 0
                        && flags & (FLAG_IS_RESPONSE | FLAG_IS_ERROR_RESPONSE) == 0
                        && !board_only;
                    let frame = Frame {
                        flags,
                        message_type: MessageType(tag),
                        request_id,
                        payload: &[],
                    };
                    assert_eq!(
                        is_board_request(frame),
                        expected,
                        "tag={tag:#04x} flags={flags:#04x} id={request_id}"
                    );
                    checked += 1;
                }
            }
        }
        assert_eq!(checked, 256 * 256 * 3);
    }

    #[test]
    fn rejected_program_begin_envelopes_do_not_mutate_device_or_outputs() {
        let mut device = new_device();
        let mut module = [0u8; board_vm_host::BLINK_MODULE_LEN];
        let module_len = write_blink_module(BlinkProgram::onboard_led(), &mut module).unwrap();
        let mut host_payload = [0u8; 128];
        let mut host_request = [0u8; 192];
        let mut session = HostSession::new();
        let begin = session
            .program_begin_frame(
                DEFAULT_PROGRAM_ID,
                &module[..module_len],
                &mut host_payload,
                &mut host_request,
            )
            .unwrap();
        let decoded = decode_frame(&host_request[..begin.len]).unwrap();

        // Seed non-default state that PROGRAM_BEGIN would clear or overwrite.
        device.program[..3].copy_from_slice(&[7, 8, 9]);
        device.program_len = 3;
        device.program_id = 0x1234;
        device.upload = UploadState {
            program_id: 0x1234,
            expected_len: 3,
            expected_crc32: 0xCAFE_BABE,
            received_len: 2,
            active: true,
        };
        device.background = Some(BackgroundRun {
            program_id: 0x1234,
            cursor: RunCursor::new(),
            started_ms: 0,
            keep: false,
        });
        device.bootloader_reboot_requested = true;
        device.hal_mut().now_ms = 55;
        device.hal_mut().event_len = 1;
        device.hal_mut().events[0] = Some(Event::SleepMs(55));

        let before_program = device.program;
        let before_program_len = device.program_len;
        let before_program_id = device.program_id;
        let before_upload = device.upload;
        let before_background = device.background;
        let before_reboot = device.bootloader_reboot_requested;
        let before_hal_now = device.hal().now_ms;
        let before_hal_events = device.hal().events;
        let before_hal_event_len = device.hal().event_len;
        let mut raw = [0u8; 192];
        let mut payload_out = [0xA5u8; 128];
        let mut frame_out = [0x5Au8; 192];

        for (flags, request_id) in [(FLAG_IS_RESPONSE, 7), (FLAG_IS_ERROR_RESPONSE, 7), (0, 0)] {
            let request = Frame {
                flags,
                message_type: MessageType::PROGRAM_BEGIN,
                request_id,
                payload: decoded.payload,
            };
            let raw_len = encode_frame(&request, &mut raw).unwrap();
            payload_out.fill(0xA5);
            frame_out.fill(0x5A);
            assert_eq!(
                device.handle_raw_frame(&raw[..raw_len], &mut payload_out, &mut frame_out),
                Err(DeviceError::InvalidRequestEnvelope)
            );
            assert!(payload_out.iter().all(|byte| *byte == 0xA5));
            assert!(frame_out.iter().all(|byte| *byte == 0x5A));
            assert_eq!(device.program, before_program);
            assert_eq!(device.program_len, before_program_len);
            assert_eq!(device.program_id, before_program_id);
            assert_eq!(device.upload, before_upload);
            assert_eq!(device.background, before_background);
            assert_eq!(device.bootloader_reboot_requested, before_reboot);
            assert_eq!(device.hal().now_ms, before_hal_now);
            assert_eq!(device.hal().events, before_hal_events);
            assert_eq!(device.hal().event_len, before_hal_event_len);
        }
    }

    #[test]
    fn rejected_run_envelope_does_not_reset_or_run_vm() {
        let mut device = new_device();
        let mut module = [0u8; board_vm_host::BLINK_MODULE_LEN];
        let module_len = write_blink_module(BlinkProgram::onboard_led(), &mut module).unwrap();
        device.program[..module_len].copy_from_slice(&module[..module_len]);
        device.program_len = module_len;
        device.program_id = 0x1234;
        let mut run_payload = [0u8; 32];
        let run_len = encode_run_request(
            &RunRequest {
                program_id: 0x1234,
                flags: RUN_FLAG_RESET_VM_BEFORE_RUN,
                instruction_budget: 1000,
                time_budget_ms: 0,
            },
            &mut run_payload,
        )
        .unwrap();
        let request = Frame {
            flags: FLAG_IS_RESPONSE,
            message_type: MessageType::RUN,
            request_id: 1,
            payload: &run_payload[..run_len],
        };
        let mut raw = [0u8; 64];
        let raw_len = encode_frame(&request, &mut raw).unwrap();
        let before_hal_now = device.hal().now_ms;
        let before_hal_events = device.hal().events;
        let before_background = device.background;
        let mut payload_out = [0xA5u8; 128];
        let mut frame_out = [0x5Au8; 192];
        assert_eq!(
            device.handle_raw_frame(&raw[..raw_len], &mut payload_out, &mut frame_out),
            Err(DeviceError::InvalidRequestEnvelope)
        );
        assert_eq!(device.hal().now_ms, before_hal_now);
        assert_eq!(device.hal().events, before_hal_events);
        assert_eq!(device.background, before_background);
        assert!(payload_out.iter().all(|byte| *byte == 0xA5));
        assert!(frame_out.iter().all(|byte| *byte == 0x5A));
    }

    #[test]
    fn board_only_tags_are_rejected_and_vendor_tags_reach_dispatch() {
        let mut device = new_device();
        let mut raw = [0u8; 32];
        let mut payload_out = [0u8; 128];
        let mut frame_out = [0u8; 192];
        for tag in u8::MIN..=u8::MAX {
            let frame = Frame {
                flags: FLAG_IS_RESPONSE,
                message_type: MessageType(tag),
                request_id: 1,
                payload: &[],
            };
            let raw_len = encode_frame(&frame, &mut raw).unwrap();
            let decoded = decode_frame(&raw[..raw_len]).unwrap();
            assert_eq!(decoded.message_type.0, tag);
            assert_eq!(decoded.flags, FLAG_IS_RESPONSE);
            payload_out.fill(0xA5);
            frame_out.fill(0x5A);
            assert_eq!(
                device.handle_raw_frame(&raw[..raw_len], &mut payload_out, &mut frame_out),
                Err(DeviceError::InvalidRequestEnvelope)
            );
            assert!(payload_out.iter().all(|byte| *byte == 0xA5));
            assert!(frame_out.iter().all(|byte| *byte == 0x5A));
        }
        for tag in [0x02, 0x04, 0x09, 0x0F, 0x11, 0x12, 0x13] {
            let frame = Frame {
                flags: 0,
                message_type: MessageType(tag),
                request_id: 1,
                payload: &[],
            };
            let raw_len = encode_frame(&frame, &mut raw).unwrap();
            assert_eq!(
                device.handle_raw_frame(&raw[..raw_len], &mut payload_out, &mut frame_out),
                Err(DeviceError::InvalidRequestEnvelope)
            );
        }

        let vendor = Frame {
            flags: 0,
            message_type: MessageType(0x80),
            request_id: u16::MAX,
            payload: &[],
        };
        let raw_len = encode_frame(&vendor, &mut raw).unwrap();
        let response_len = device
            .handle_raw_frame(&raw[..raw_len], &mut payload_out, &mut frame_out)
            .unwrap();
        let response = decode_frame(&frame_out[..response_len]).unwrap();
        let error = decode_error_payload(response.payload).unwrap();
        assert_eq!(error.code, ERROR_UNSUPPORTED_MESSAGE);
    }

    #[test]
    fn malformed_crc_precedes_request_admission() {
        let mut device = new_device();
        let mut raw = [0u8; 32];
        let request = Frame {
            flags: FLAG_IS_RESPONSE,
            message_type: MessageType::PROGRAM_BEGIN,
            request_id: 0,
            payload: &[],
        };
        let raw_len = encode_frame(&request, &mut raw).unwrap();
        raw[raw_len - 1] ^= 0x80;
        let mut payload_out = [0u8; 128];
        let mut frame_out = [0u8; 192];
        let response_len = device
            .handle_raw_frame(&raw[..raw_len], &mut payload_out, &mut frame_out)
            .unwrap();
        let response = decode_frame(&frame_out[..response_len]).unwrap();
        let error = decode_error_payload(response.payload).unwrap();
        assert_eq!(error.code, ERROR_BAD_CRC);
    }

    /// The blink program is 3 instructions of setup and a lap of 11: two
    /// halves of 5 (`DUP`, a level, `gpio.write`, a push, `time.sleep_ms`)
    /// and the backward jump. A background slice has a budget of 1, so it
    /// stops at the first check point it reaches (BVM03, "Instruction
    /// Budget"): the return of a sleep, or the jump.
    ///
    /// ```text
    ///   slice:        1          2       3      4       5       6
    ///   runs:    setup + half   half    jump   half    half    jump
    ///   executes:    3 + 5       5       1      5       5       1
    /// ```
    const BLINK_HALF: u32 = 5;
    const BLINK_JUMP: u32 = 1;
    const BLINK_FIRST_SLICE: u32 = 3 + BLINK_HALF;

    fn new_device() -> Device {
        BoardVmDevice::new(
            DeviceDescriptor::blink_mvp("test-board", 0xB04D_1001),
            FakeHal::new(),
        )
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum TestAdmissionRefusal {
        RequestPayloadTooLarge,
        ForegroundFuelExceeded,
    }

    struct BoundedAdmission {
        payload_limit: usize,
        /// The largest foreground budget admitted. Rounded up to a check
        /// point by the runtime: a run admitted with this budget executes
        /// at most `foreground_fuel_limit - 1 + L` instructions, `L` being
        /// its code length in bytes (see `DeviceRequestAdmission`).
        foreground_fuel_limit: u32,
        payload_checks: usize,
        run_checks: usize,
        last_run: Option<RunRequest>,
    }

    impl BoundedAdmission {
        fn tcp_server() -> Self {
            Self {
                payload_limit: 256,
                foreground_fuel_limit: 100_000,
                payload_checks: 0,
                run_checks: 0,
                last_run: None,
            }
        }
    }

    impl DeviceRequestAdmission for BoundedAdmission {
        type Refusal = TestAdmissionRefusal;

        fn admit_payload(&mut self, frame: Frame<'_>) -> Result<(), Self::Refusal> {
            self.payload_checks += 1;
            if frame.payload.len() > self.payload_limit {
                Err(TestAdmissionRefusal::RequestPayloadTooLarge)
            } else {
                Ok(())
            }
        }

        fn admit_run(&mut self, _frame: Frame<'_>, run: RunRequest) -> Result<(), Self::Refusal> {
            self.run_checks += 1;
            self.last_run = Some(run);
            if run.flags & RUN_FLAG_BACKGROUND_RUN == 0
                && run.instruction_budget > self.foreground_fuel_limit
            {
                Err(TestAdmissionRefusal::ForegroundFuelExceeded)
            } else {
                Ok(())
            }
        }
    }

    fn literal_repeated_payload_frame(
        message_type: u8,
        request_id: u16,
        payload_len: usize,
        payload_byte: u8,
        crc: u16,
    ) -> Vec<u8> {
        let mut raw = Vec::with_capacity(9 + payload_len);
        raw.extend_from_slice(&[
            1,
            0,
            message_type,
            request_id as u8,
            (request_id >> 8) as u8,
        ]);
        if payload_len < 0x80 {
            raw.push(payload_len as u8);
        } else {
            raw.push((payload_len as u8 & 0x7f) | 0x80);
            raw.push((payload_len >> 7) as u8);
        }
        raw.extend(core::iter::repeat_n(payload_byte, payload_len));
        raw.extend_from_slice(&crc.to_le_bytes());
        raw
    }

    const RUN_100_000_RAW: [u8; 19] = [
        0x01, 0x00, 0x08, 0x01, 0x11, 0x0b, 0x01, 0x00, 0x00, 0xa0, 0x86, 0x01, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x16, 0xd7,
    ];
    const RUN_100_001_RESET_RAW: [u8; 19] = [
        0x01, 0x00, 0x08, 0x02, 0x11, 0x0b, 0x01, 0x00, 0x01, 0xa1, 0x86, 0x01, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x45, 0xf6,
    ];
    const RUN_100_001_BACKGROUND_RAW: [u8; 19] = [
        0x01, 0x00, 0x08, 0x03, 0x11, 0x0b, 0x01, 0x00, 0x04, 0xa1, 0x86, 0x01, 0x00, 0x00, 0x00,
        0x00, 0x00, 0xe8, 0xfa,
    ];
    const RUN_100_001_RESERVED_FLAGS_RAW: [u8; 19] = [
        0x01, 0x00, 0x08, 0x04, 0x11, 0x0b, 0x01, 0x00, 0x08, 0xa1, 0x86, 0x01, 0x00, 0x00, 0x00,
        0x00, 0x00, 0xfe, 0x3f,
    ];
    const RUN_100_000_UNSUPPORTED_VERSION_RAW: [u8; 19] = [
        0x02, 0x00, 0x08, 0x01, 0x11, 0x0b, 0x01, 0x00, 0x00, 0xa0, 0x86, 0x01, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x30, 0xe6,
    ];
    const RUN_100_000_LENGTH_MISMATCH_RAW: [u8; 19] = [
        0x01, 0x00, 0x08, 0x01, 0x11, 0x0a, 0x01, 0x00, 0x00, 0xa0, 0x86, 0x01, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x63, 0xd4,
    ];
    // Independently fixed protocol bytes: ERROR response flags 0x06, type 0x13,
    // request ID 0, BAD_CRC payload, NO_PROGRAM_ID, no bytecode offset,
    // "invalid frame", and CRC-16/CCITT-FALSE 0xd094 (little endian).
    const BAD_CRC_ZERO_ID_ERROR_RESPONSE_RAW: [u8; 32] = [
        0x01, 0x06, 0x13, 0x00, 0x00, 0x18, 0x05, 0x00, 0x00, 0x00, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0x0d, b'i', b'n', b'v', b'a', b'l', b'i', b'd', b' ', b'f', b'r', b'a', b'm', b'e',
        0x94, 0xd0,
    ];
    // Reserved RUN flags are a malformed in-limit payload. Preserve request ID
    // 0x1104 and return INVALID_FRAME with the same fixed error fields/CRC.
    const MALFORMED_RUN_ID_PRESERVING_ERROR_RESPONSE_RAW: [u8; 32] = [
        0x01, 0x06, 0x13, 0x04, 0x11, 0x18, 0x01, 0x00, 0x04, 0x11, 0x01, 0x00, 0xff, 0xff, 0xff,
        0xff, 0x0d, b'i', b'n', b'v', b'a', b'l', b'i', b'd', b' ', b'f', b'r', b'a', b'm', b'e',
        0x4a, 0xad,
    ];
    const OPT_IN_EMPTY_PING_RAW: [u8; 8] = [0x01, 0x00, 0x14, 0x01, 0x22, 0x00, 0x52, 0xcd];
    const OPT_IN_CAPS_QUERY_RAW: [u8; 8] = [0x01, 0x00, 0x03, 0x03, 0x22, 0x00, 0xb8, 0xe9];
    const OPT_IN_MALFORMED_PING_RAW: [u8; 9] =
        [0x01, 0x00, 0x14, 0x04, 0x22, 0x01, 0x01, 0xb4, 0xc5];

    #[test]
    fn opt_in_frame_decode_errors_keep_existing_zero_id_responses() {
        let mut device = new_device();
        let mut payload = [0u8; 256];
        let mut response = [0u8; 320];
        let mut admission = BoundedAdmission::tcp_server();
        let mut bad_crc = RUN_100_000_RAW;
        bad_crc[17] ^= 0x80;

        for (raw, expected_code) in [
            (&bad_crc[..], ERROR_BAD_CRC),
            (
                &RUN_100_000_UNSUPPORTED_VERSION_RAW[..],
                ERROR_INVALID_FRAME,
            ),
            (&RUN_100_000_LENGTH_MISMATCH_RAW[..], ERROR_INVALID_FRAME),
        ] {
            let response_len = device
                .handle_raw_frame_with_admission(raw, &mut payload, &mut response, &mut admission)
                .unwrap();
            if expected_code == ERROR_BAD_CRC {
                assert_eq!(
                    &response[..response_len],
                    &BAD_CRC_ZERO_ID_ERROR_RESPONSE_RAW
                );
            }
            let frame = decode_frame(&response[..response_len]).unwrap();
            let error = decode_error_payload(frame.payload).unwrap();
            assert_eq!(frame.request_id, 0);
            assert_eq!(error.request_id, 0);
            assert_eq!(error.code, expected_code);
        }
        assert_eq!(admission.payload_checks, 0);
        assert_eq!(admission.run_checks, 0);
    }

    #[test]
    fn opt_in_endpoint_preserves_cobs_error_classification() {
        let mut device = new_device();
        let stream = ScriptedByteStream::<8, 128>::with_read(&[2, 0]);
        let mut endpoint: DeviceStreamEndpoint<_, 1024, 512, 256> =
            DeviceStreamEndpoint::new(stream);
        let mut admission = BoundedAdmission::tcp_server();
        assert!(matches!(
            endpoint.serve_available_with_admission(&mut device, &mut admission),
            Err(DeviceStreamAdmissionError::Stream(
                DeviceStreamError::Protocol(ProtocolError::InvalidCobs)
            ))
        ));
        assert_eq!(admission.payload_checks, 0);
        assert!(endpoint.inner().written().is_empty());
        assert_eq!(endpoint.inner().write_attempts, 0);
        assert_eq!(endpoint.inner().flush_count, 0);
    }

    #[test]
    fn opt_in_endpoint_idle_and_read_error_do_not_call_admission_or_write() {
        let mut device = new_device();
        let mut admission = BoundedAdmission::tcp_server();
        let stream = NonblockingProbeStream::<16, 16>::with_read(&[], 0);
        let mut endpoint = DeviceStreamEndpoint::<_, 16, 64, 64>::new(stream);
        assert_eq!(
            endpoint.serve_available_with_admission(&mut device, &mut admission),
            Ok(DeviceStreamPoll::Idle)
        );
        assert_eq!(admission.payload_checks, 0);
        assert_eq!(admission.run_checks, 0);
        assert_eq!(endpoint.inner().written_len, 0);
        assert_eq!(endpoint.inner().flush_count, 0);

        let mut device = new_device();
        let mut admission = BoundedAdmission::tcp_server();
        let stream = NonblockingProbeStream::<16, 16>::with_read(&[], 0);
        let mut endpoint = DeviceStreamEndpoint::<_, 16, 64, 64>::new(stream);
        endpoint.inner_mut().fail_next_try();
        assert_eq!(
            endpoint.serve_available_with_admission(&mut device, &mut admission),
            Err(DeviceStreamAdmissionError::Stream(
                DeviceStreamError::Stream(TestStreamError::EndOfInput)
            ))
        );
        assert_eq!(admission.payload_checks, 0);
        assert_eq!(admission.run_checks, 0);
        assert_eq!(endpoint.inner().written_len, 0);
        assert_eq!(endpoint.inner().flush_count, 0);
    }

    #[test]
    fn opt_in_endpoint_maps_device_raw_response_capacity_failure() {
        let mut wire = [0u8; 16];
        let wire_len = encode_wire_frame(&OPT_IN_CAPS_QUERY_RAW, &mut wire).unwrap();
        let stream = NonblockingProbeStream::<16, 16>::with_read(&wire[..wire_len], wire_len);
        let mut endpoint = DeviceStreamEndpoint::<_, 16, 8, 256>::new(stream);
        let mut device = new_device();
        let mut admission = BoundedAdmission::tcp_server();

        assert_eq!(
            endpoint.serve_available_with_admission(&mut device, &mut admission),
            Err(DeviceStreamAdmissionError::Stream(
                DeviceStreamError::RawFrameTooLarge
            ))
        );
        assert_eq!(admission.payload_checks, 1);
        assert_eq!(admission.run_checks, 0);
        assert_eq!(endpoint.inner().written_len, 0);
        assert_eq!(endpoint.inner().flush_count, 0);
        assert_eq!(device.loaded_program_id(), None);
        assert!(!device.is_background_running());
        assert!(device.hal().events().is_empty());
    }

    #[test]
    fn opt_in_endpoint_maps_encoded_response_capacity_failure() {
        let mut wire = [0u8; 16];
        let wire_len = encode_wire_frame(&OPT_IN_MALFORMED_PING_RAW, &mut wire).unwrap();
        let stream = NonblockingProbeStream::<16, 16>::with_read(&wire[..wire_len], wire_len);
        let mut endpoint = DeviceStreamEndpoint::<_, 16, 64, 64>::new(stream);
        let mut device = new_device();
        let mut admission = BoundedAdmission::tcp_server();

        assert_eq!(
            endpoint.serve_available_with_admission(&mut device, &mut admission),
            Err(DeviceStreamAdmissionError::Stream(
                DeviceStreamError::ResponseWireFrameTooLarge
            ))
        );
        assert_eq!(admission.payload_checks, 1);
        assert_eq!(admission.run_checks, 0);
        assert_eq!(endpoint.inner().written_len, 0);
        assert_eq!(endpoint.inner().flush_count, 0);
        assert_eq!(device.loaded_program_id(), None);
        assert!(!device.is_background_running());
        assert!(device.hal().events().is_empty());
    }

    #[test]
    fn opt_in_endpoint_propagates_write_and_flush_errors() {
        let mut wire = [0u8; 32];
        let wire_len = encode_wire_frame(&OPT_IN_EMPTY_PING_RAW, &mut wire).unwrap();
        let mut device = new_device();
        let mut admission = BoundedAdmission::tcp_server();
        let stream = NonblockingProbeStream::<32, 0>::with_read(&wire[..wire_len], wire_len);
        let mut endpoint = DeviceStreamEndpoint::<_, 32, 64, 64>::new(stream);

        assert_eq!(
            endpoint.serve_available_with_admission(&mut device, &mut admission),
            Err(DeviceStreamAdmissionError::Stream(
                DeviceStreamError::Stream(TestStreamError::WriteBufferTooSmall)
            ))
        );
        assert_eq!(admission.payload_checks, 1);
        assert_eq!(admission.run_checks, 0);
        assert_eq!(endpoint.inner().written_len, 0);
        assert_eq!(endpoint.inner().flush_count, 0);

        let mut device = new_device();
        let mut admission = BoundedAdmission::tcp_server();
        let mut stream = NonblockingProbeStream::<32, 64>::with_read(&wire[..wire_len], wire_len);
        stream.fail_flush();
        let mut endpoint = DeviceStreamEndpoint::<_, 32, 64, 64>::new(stream);
        assert_eq!(
            endpoint.serve_available_with_admission(&mut device, &mut admission),
            Err(DeviceStreamAdmissionError::Stream(
                DeviceStreamError::Stream(TestStreamError::FlushFailed)
            ))
        );
        assert_eq!(admission.payload_checks, 1);
        assert_eq!(admission.run_checks, 0);
        assert!(endpoint.inner().written_len > 0);
        assert_eq!(endpoint.inner().flush_count, 1);
        assert_eq!(
            endpoint.serve_available_with_admission(&mut device, &mut admission),
            Ok(DeviceStreamPoll::Idle)
        );
        assert_eq!(admission.payload_checks, 1);
        assert_eq!(endpoint.inner().flush_count, 1);
    }

    #[test]
    fn opt_in_payload_admission_uses_decoded_length_and_preserves_order() {
        let mut device = new_device();
        let mut admission = BoundedAdmission::tcp_server();
        let raw_256 = literal_repeated_payload_frame(0x03, 0x0102, 256, 0xa5, 0x1bc4);
        assert_eq!(decode_frame(&raw_256).unwrap().payload, [0xa5; 256]);
        let mut payload = [0u8; 256];
        let mut response = [0u8; 320];
        let response_len = device
            .handle_raw_frame_with_admission(&raw_256, &mut payload, &mut response, &mut admission)
            .unwrap();
        let frame = decode_frame(&response[..response_len]).unwrap();
        assert_eq!(frame.request_id, 0x0102);
        assert_eq!(frame.message_type, MessageType::ERROR);
        assert_eq!(
            decode_error_payload(frame.payload).unwrap().code,
            ERROR_INVALID_FRAME
        );
        assert_eq!(admission.payload_checks, 1);
        assert_eq!(admission.run_checks, 0);

        let raw_257 = literal_repeated_payload_frame(0x03, 0x0103, 257, 0xa5, 0xb0dd);
        assert_eq!(decode_frame(&raw_257).unwrap().payload, [0xa5; 257]);
        let before_loaded = device.loaded_program_id();
        let before_events = device.hal().events().to_vec();
        response.fill(0x5a);
        assert_eq!(
            device.handle_raw_frame_with_admission(
                &raw_257,
                &mut payload,
                &mut response,
                &mut admission,
            ),
            Err(DeviceAdmissionError::Refused(
                TestAdmissionRefusal::RequestPayloadTooLarge
            ))
        );
        assert!(response.iter().all(|byte| *byte == 0x5a));
        assert_eq!(device.loaded_program_id(), before_loaded);
        assert_eq!(device.hal().events(), before_events);

        // The board-request envelope check precedes the size policy.
        let bad_envelope = literal_repeated_payload_frame(0x03, 0, 257, 0xa5, 0x94bc);
        assert_eq!(
            device.handle_raw_frame_with_admission(
                &bad_envelope,
                &mut payload,
                &mut response,
                &mut admission,
            ),
            Err(DeviceAdmissionError::Device(
                DeviceError::InvalidRequestEnvelope
            ))
        );
        assert_eq!(admission.payload_checks, 2);

        // A CRC-valid, envelope-valid but malformed 257-byte RUN is refused
        // for size before the command decoder sees it.
        let malformed_run = literal_repeated_payload_frame(0x08, 0x0104, 257, 0, 0x3961);
        assert_eq!(decode_frame(&malformed_run).unwrap().payload, [0; 257]);
        assert_eq!(
            device.handle_raw_frame_with_admission(
                &malformed_run,
                &mut payload,
                &mut response,
                &mut admission,
            ),
            Err(DeviceAdmissionError::Refused(
                TestAdmissionRefusal::RequestPayloadTooLarge
            ))
        );
        assert_eq!(admission.run_checks, 0);
    }

    #[test]
    fn opt_in_foreground_run_admits_exact_fuel_limit() {
        let mut device = new_device();
        let mut session = HostSession::new();
        let mut host_payload = [0u8; 128];
        let mut request = [0u8; 192];
        let mut payload = [0u8; 256];
        let mut response = [0u8; 320];
        upload_blink_program(
            &mut device,
            &mut session,
            &mut host_payload,
            &mut request,
            &mut payload,
            &mut response,
        );

        let mut admission = BoundedAdmission::tcp_server();
        let response_len = device
            .handle_raw_frame_with_admission(
                &RUN_100_000_RAW,
                &mut payload,
                &mut response,
                &mut admission,
            )
            .unwrap();
        let frame = decode_frame(&response[..response_len]).unwrap();
        assert_eq!(frame.request_id, 0x1101);
        assert_eq!(frame.message_type, MessageType::RUN_REPORT);
        assert_eq!(
            admission.last_run,
            Some(RunRequest {
                program_id: DEFAULT_PROGRAM_ID,
                flags: 0,
                instruction_budget: 100_000,
                time_budget_ms: 0,
            })
        );
        assert_eq!(admission.run_checks, 1);
    }

    #[test]
    fn opt_in_background_run_keeps_exact_request_and_uses_existing_slice() {
        let mut device = new_device();
        let mut session = HostSession::new();
        let mut host_payload = [0u8; 128];
        let mut request = [0u8; 192];
        let mut payload = [0u8; 256];
        let mut response = [0u8; 320];
        upload_blink_program(
            &mut device,
            &mut session,
            &mut host_payload,
            &mut request,
            &mut payload,
            &mut response,
        );

        let mut admission = BoundedAdmission::tcp_server();
        let response_len = device
            .handle_raw_frame_with_admission(
                &RUN_100_001_BACKGROUND_RAW,
                &mut payload,
                &mut response,
                &mut admission,
            )
            .unwrap();
        let frame = decode_frame(&response[..response_len]).unwrap();
        let (report, decoder) = decode_run_report_header(frame.payload).unwrap();
        decoder.finish().unwrap();
        assert_eq!(frame.request_id, 0x1103);
        assert_eq!(report.status, RunStatus::Running);
        assert_eq!(report.instructions_executed, BLINK_FIRST_SLICE);
        assert_eq!(
            admission.last_run,
            Some(RunRequest {
                program_id: DEFAULT_PROGRAM_ID,
                flags: RUN_FLAG_BACKGROUND_RUN,
                instruction_budget: 100_001,
                time_budget_ms: 0,
            })
        );
        assert!(device.is_background_running());

        let checks_before = admission.run_checks;
        let events_before = device.hal().events().to_vec();
        let invalid_flags_response_len = device
            .handle_raw_frame_with_admission(
                &RUN_100_001_RESERVED_FLAGS_RAW,
                &mut payload,
                &mut response,
                &mut admission,
            )
            .unwrap();
        assert_eq!(
            &response[..invalid_flags_response_len],
            &MALFORMED_RUN_ID_PRESERVING_ERROR_RESPONSE_RAW
        );
        let invalid_flags_frame = decode_frame(&response[..invalid_flags_response_len]).unwrap();
        assert_eq!(invalid_flags_frame.request_id, 0x1104);
        assert_eq!(invalid_flags_frame.message_type, MessageType::ERROR);
        assert_eq!(
            decode_error_payload(invalid_flags_frame.payload)
                .unwrap()
                .code,
            ERROR_INVALID_FRAME
        );
        assert_eq!(admission.run_checks, checks_before);
        assert_eq!(device.hal().events(), events_before);
        assert!(device.is_background_running());
    }

    #[test]
    fn opt_in_endpoint_refusal_does_not_write_or_mutate_background_state() {
        let mut device = new_device();
        let mut session = HostSession::new();
        let mut host_payload = [0u8; 128];
        let mut request = [0u8; 192];
        let mut payload = [0u8; 256];
        let mut response = [0u8; 320];
        upload_blink_program(
            &mut device,
            &mut session,
            &mut host_payload,
            &mut request,
            &mut payload,
            &mut response,
        );
        let start_background = session
            .run_background_frame(DEFAULT_PROGRAM_ID, 100, &mut host_payload, &mut request)
            .unwrap();
        let start_response_len = handle(
            &mut device,
            &request[..start_background.len],
            &mut payload,
            &mut response,
        );
        let (start_report, decoder) = decode_run_report_header(
            decode_frame(&response[..start_response_len])
                .unwrap()
                .payload,
        )
        .unwrap();
        decoder.finish().unwrap();
        assert_eq!(start_report.open_handles, 1);
        assert_eq!(start_report.instructions_executed, BLINK_FIRST_SLICE);

        let mut wire = [0u8; 64];
        let wire_len = encode_wire_frame(&RUN_100_001_RESET_RAW, &mut wire).unwrap();
        let stream = ScriptedByteStream::<1024, 512>::with_read(&wire[..wire_len]);
        let mut endpoint: DeviceStreamEndpoint<_, 1024, 512, 256> =
            DeviceStreamEndpoint::new(stream);
        let mut admission = BoundedAdmission::tcp_server();
        let events_before = device.hal().events().to_vec();
        let closes_before = device.hal().gpio_close_count;
        assert!(matches!(
            endpoint.serve_available_with_admission(&mut device, &mut admission),
            Err(DeviceStreamAdmissionError::Refused(
                TestAdmissionRefusal::ForegroundFuelExceeded
            ))
        ));
        assert!(endpoint.inner().written().is_empty());
        assert_eq!(endpoint.inner().write_attempts, 0);
        assert_eq!(endpoint.inner().flush_count, 0);
        assert_eq!(device.loaded_program_id(), Some(DEFAULT_PROGRAM_ID));
        assert!(device.is_background_running());
        assert_eq!(device.hal().gpio_close_count, closes_before);
        assert_eq!(device.hal().events(), events_before);

        let continued = device.poll_background(100).unwrap().unwrap();
        assert!(continued.instructions_executed > start_report.instructions_executed);
        assert!(device.is_background_running());
    }

    #[test]
    fn opt_in_endpoint_writes_for_256_payload_and_refuses_257_without_write() {
        for (payload_len, crc) in [(256, 0x1bc4), (257, 0xb0dd)] {
            let request_id = if payload_len == 256 { 0x0102 } else { 0x0103 };
            let raw = literal_repeated_payload_frame(0x03, request_id, payload_len, 0xa5, crc);
            let mut wire = [0u8; 1024];
            let wire_len = encode_wire_frame(&raw, &mut wire).unwrap();
            let stream = ScriptedByteStream::<1024, 512>::with_read(&wire[..wire_len]);
            let mut endpoint: DeviceStreamEndpoint<_, 1024, 512, 256> =
                DeviceStreamEndpoint::new(stream);
            let mut device = new_device();
            let mut admission = BoundedAdmission::tcp_server();
            let outcome = endpoint.serve_available_with_admission(&mut device, &mut admission);
            if payload_len == 256 {
                assert!(matches!(outcome, Ok(DeviceStreamPoll::Served(_))));
                assert_eq!(endpoint.inner().write_attempts, 1);
                assert_eq!(endpoint.inner().flush_count, 1);
                let mut raw_response = [0u8; 512];
                let response_len =
                    decode_wire_frame(endpoint.inner().written(), &mut raw_response).unwrap();
                assert_eq!(
                    decode_frame(&raw_response[..response_len])
                        .unwrap()
                        .message_type,
                    MessageType::ERROR
                );
            } else {
                assert!(matches!(
                    outcome,
                    Err(DeviceStreamAdmissionError::Refused(
                        TestAdmissionRefusal::RequestPayloadTooLarge
                    ))
                ));
                assert!(endpoint.inner().written().is_empty());
                assert_eq!(endpoint.inner().write_attempts, 0);
                assert_eq!(endpoint.inner().flush_count, 0);
            }
        }
    }

    // --- A response the board cannot fit is the board's fault.

    /// More capabilities than a 256-byte CAPS_REPORT can list (each entry is
    /// at least 25 bytes with these names).
    const TOO_MANY_CAPABILITIES: [CapabilityDescriptor<'static>; 16] = {
        let entry = CapabilityDescriptor {
            id: 0x7000,
            version: 1,
            flags: 0,
            name: "vendor.a-long-capability-name",
        };
        [entry; 16]
    };

    #[test]
    fn a_caps_report_too_large_for_the_payload_buffer_is_a_board_fault() {
        let mut device = BoardVmDevice::new(
            DeviceDescriptor {
                board_id: "test-board",
                runtime_id: DEFAULT_DEVICE_RUNTIME_ID,
                board_nonce: 1,
                max_frame_payload: DEFAULT_MAX_FRAME_PAYLOAD,
                supports_store_program: false,
                capabilities: &TOO_MANY_CAPABILITIES,
            },
            FakeHal::new(),
        );
        let mut session = HostSession::new();
        let mut request = [0u8; 64];
        let caps = session.caps_query_frame(&mut request).unwrap();
        let (mut payload, mut response) = ([0u8; 256], [0u8; 320]);
        let len = handle(
            &mut device,
            &request[..caps.len],
            &mut payload,
            &mut response,
        );
        let frame = decode_frame(&response[..len]).unwrap();
        assert_eq!(frame.message_type, MessageType::ERROR);
        let error = decode_error_payload(frame.payload).unwrap();
        // Not ERROR_INVALID_FRAME: the request was intact.
        assert_eq!(error.code, ERROR_BOARD_FAULT);
        assert_eq!(error.message, "response too large for the board");

        // The board still answers what it can.
        let ping = session.ping_frame(&mut request).unwrap();
        let len = handle(
            &mut device,
            &request[..ping.len],
            &mut payload,
            &mut response,
        );
        assert_eq!(
            decode_frame(&response[..len]).unwrap().message_type,
            MessageType::PONG
        );
    }

    fn new_store_device() -> Device {
        BoardVmDevice::new(
            DeviceDescriptor {
                board_id: "test-board",
                runtime_id: DEFAULT_DEVICE_RUNTIME_ID,
                board_nonce: 0xB04D_1001,
                max_frame_payload: DEFAULT_MAX_FRAME_PAYLOAD,
                supports_store_program: true,
                capabilities: &STORE_CAPABILITIES,
            },
            FakeHal::new(),
        )
    }

    fn advertised_max_handles<const MAX_HANDLES: usize>() -> u8 {
        let mut device: BoardVmDevice<'static, FakeHal, 256, 8, MAX_HANDLES> = BoardVmDevice::new(
            DeviceDescriptor::blink_mvp("test-board", 0xB04D_1001),
            FakeHal::new(),
        );
        let mut session = HostSession::new();
        let mut request = [0u8; 96];
        let mut device_payload = [0u8; 256];
        let mut response = [0u8; 320];
        let caps = session.caps_query_frame(&mut request).unwrap();
        let response_len = device
            .handle_raw_frame(&request[..caps.len], &mut device_payload, &mut response)
            .unwrap();
        let frame = decode_frame(&response[..response_len]).unwrap();
        decode_caps_report_header(frame.payload)
            .unwrap()
            .0
            .max_handles
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum TestStreamError {
        EndOfInput,
        WriteBufferTooSmall,
        FlushFailed,
    }

    struct ScriptedByteStream<const READ_BYTES: usize, const WRITE_BYTES: usize> {
        read: [u8; READ_BYTES],
        read_len: usize,
        available_len: usize,
        read_offset: usize,
        written: [u8; WRITE_BYTES],
        written_len: usize,
        write_attempts: usize,
        flush_count: usize,
    }

    impl<const READ_BYTES: usize, const WRITE_BYTES: usize>
        ScriptedByteStream<READ_BYTES, WRITE_BYTES>
    {
        fn with_read(bytes: &[u8]) -> Self {
            assert!(bytes.len() <= READ_BYTES);
            let mut read = [0; READ_BYTES];
            read[..bytes.len()].copy_from_slice(bytes);
            Self {
                read,
                read_len: bytes.len(),
                available_len: bytes.len(),
                read_offset: 0,
                written: [0; WRITE_BYTES],
                written_len: 0,
                write_attempts: 0,
                flush_count: 0,
            }
        }

        fn written(&self) -> &[u8] {
            &self.written[..self.written_len]
        }
    }

    impl<const READ_BYTES: usize, const WRITE_BYTES: usize> DeviceByteStream
        for ScriptedByteStream<READ_BYTES, WRITE_BYTES>
    {
        type Error = TestStreamError;

        fn read_byte(&mut self) -> Result<u8, Self::Error> {
            if self.read_offset >= self.read_len {
                return Err(TestStreamError::EndOfInput);
            }
            let byte = self.read[self.read_offset];
            self.read_offset += 1;
            Ok(byte)
        }

        fn try_read_byte(&mut self) -> Result<Option<u8>, Self::Error> {
            if self.read_offset >= self.available_len {
                return Ok(None);
            }
            self.read_byte().map(Some)
        }

        fn write_all(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
            self.write_attempts += 1;
            let end = self
                .written_len
                .checked_add(bytes.len())
                .ok_or(TestStreamError::WriteBufferTooSmall)?;
            if end > WRITE_BYTES {
                return Err(TestStreamError::WriteBufferTooSmall);
            }
            self.written[self.written_len..end].copy_from_slice(bytes);
            self.written_len = end;
            Ok(())
        }

        fn flush(&mut self) -> Result<(), Self::Error> {
            self.flush_count += 1;
            Ok(())
        }
    }

    fn handle<H: BoardHal>(
        device: &mut BoardVmDevice<'_, H, 256, 8, 8>,
        request: &[u8],
        payload: &mut [u8],
        response: &mut [u8],
    ) -> usize {
        device
            .handle_raw_frame(request, payload, response)
            .expect("device response")
    }

    fn upload_blink_program(
        device: &mut Device,
        session: &mut HostSession,
        host_payload: &mut [u8; 128],
        request: &mut [u8; 192],
        device_payload: &mut [u8; 256],
        response: &mut [u8; 320],
    ) {
        let mut module = [0u8; board_vm_host::BLINK_MODULE_LEN];
        let module_len = write_blink_module(BlinkProgram::onboard_led(), &mut module).unwrap();
        let module = &module[..module_len];
        let begin = session
            .program_begin_frame(DEFAULT_PROGRAM_ID, module, host_payload, request)
            .unwrap();
        let response_len = handle(device, &request[..begin.len], device_payload, response);
        assert_eq!(
            decode_frame(&response[..response_len])
                .unwrap()
                .message_type,
            MessageType::PROGRAM_BEGIN
        );
        let chunk = session
            .program_chunk_frame(DEFAULT_PROGRAM_ID, 0, module, host_payload, request)
            .unwrap();
        let response_len = handle(device, &request[..chunk.len], device_payload, response);
        assert_eq!(
            decode_frame(&response[..response_len])
                .unwrap()
                .message_type,
            MessageType::PROGRAM_CHUNK
        );
        let end = session
            .program_end_frame(DEFAULT_PROGRAM_ID, host_payload, request)
            .unwrap();
        let response_len = handle(device, &request[..end.len], device_payload, response);
        assert_eq!(
            decode_frame(&response[..response_len])
                .unwrap()
                .message_type,
            MessageType::PROGRAM_END
        );
    }

    // --- Admission happens once per upload and per RUN, not once per slice.

    /// Upload the blink program and start it in the background.
    fn start_background_blink(device: &mut Device, session: &mut HostSession) {
        let mut host_payload = [0u8; 128];
        let mut request = [0u8; 192];
        let mut device_payload = [0u8; 256];
        let mut response = [0u8; 320];
        upload_blink_program(
            device,
            session,
            &mut host_payload,
            &mut request,
            &mut device_payload,
            &mut response,
        );
        let run = session
            .run_background_frame(DEFAULT_PROGRAM_ID, 100, &mut host_payload, &mut request)
            .unwrap();
        handle(
            device,
            &request[..run.len],
            &mut device_payload,
            &mut response,
        );
        assert!(device.is_background_running());
    }

    // --- `elapsed_ms` is how long the run has taken, not the board's uptime.
    //
    // The fake HAL's clock starts at zero, so a device that reported its
    // clock reading would pass any test that leaves it there. These start
    // it far from zero, and one starts it just before the u32 wrap.

    fn run_report(device: &mut Device, request: &[u8]) -> RunReportHeader {
        let mut device_payload = [0u8; 256];
        let mut response = [0u8; 320];
        let len = handle(device, request, &mut device_payload, &mut response);
        let frame = decode_frame(&response[..len]).unwrap();
        assert_eq!(frame.message_type, MessageType::RUN_REPORT);
        decode_run_report_header(frame.payload).unwrap().0
    }

    #[test]
    fn a_foreground_run_reports_its_own_duration() {
        let mut device = new_device();
        let mut session = HostSession::new();
        let (mut host_payload, mut request) = ([0u8; 128], [0u8; 192]);
        let (mut device_payload, mut response) = ([0u8; 256], [0u8; 320]);
        upload_blink_program(
            &mut device,
            &mut session,
            &mut host_payload,
            &mut request,
            &mut device_payload,
            &mut response,
        );
        device.hal_mut().now_ms = 1_000_000;
        let run = session
            .run_frame(
                DEFAULT_PROGRAM_ID,
                RUN_FLAG_RESET_VM_BEFORE_RUN,
                100,
                0,
                &mut host_payload,
                &mut request,
            )
            .unwrap();
        let report = run_report(&mut device, &request[..run.len]);
        let slept = device.hal().now_ms - 1_000_000;
        assert!(slept > 0, "blink sleeps, so the run takes time");
        assert_eq!(report.elapsed_ms, slept);
    }

    #[test]
    fn a_background_run_reports_time_since_its_run_across_the_clock_wrap() {
        let mut device = new_device();
        let mut session = HostSession::new();
        let started = u32::MAX - 10;
        device.hal_mut().now_ms = started;
        start_background_blink(&mut device, &mut session);
        let mut last = 0;
        for _ in 0..20 {
            let report = device.poll_background(100).unwrap().unwrap();
            let expected = device.hal().now_ms.wrapping_sub(started);
            assert_eq!(report.elapsed_ms, expected);
            assert!(report.elapsed_ms >= last, "elapsed never goes backward");
            last = report.elapsed_ms;
        }
        assert!(
            device.hal().now_ms < started,
            "the clock wrapped during the run"
        );

        // STOP reports how long the stopped run had been running.
        let mut request = [0u8; 64];
        let stop = session.stop_frame(&mut request).unwrap();
        let expected = device.hal().now_ms.wrapping_sub(started);
        assert_eq!(
            run_report(&mut device, &request[..stop.len]).elapsed_ms,
            expected
        );

        // With nothing running, STOP reports zero, not the clock.
        let stop = session.stop_frame(&mut request).unwrap();
        assert_eq!(run_report(&mut device, &request[..stop.len]).elapsed_ms, 0);
    }

    /// The check the board crates rely on can fail both ways.
    #[test]
    fn a_table_that_lists_more_or_fewer_calls_is_reported() {
        let blink = FeatureSet::blink_mvp();
        assert!(table_lists_exactly(&BLINK_MVP_CAPABILITIES, blink));
        // Lists a call the set lacks.
        assert!(!table_lists_exactly(
            &BLINK_MVP_WITH_PWM_CAPABILITIES,
            blink
        ));
        // Lacks a call the set has.
        assert!(!table_lists_exactly(
            &BLINK_MVP_CAPABILITIES,
            blink.with(Feature::Pwm)
        ));
        assert!(!table_lists_exactly(&[], blink));
    }

    #[test]
    fn a_program_is_validated_once_per_upload_and_not_at_run() {
        let mut device = new_device();
        assert_eq!(device.validations, 0);
        // An upload and a background RUN of it: PROGRAM_END's validation is
        // the only one, however many slices follow.
        start_background_blink(&mut device, &mut HostSession::new());
        assert_eq!(device.validations, 1);
        for _ in 0..50 {
            device.poll_background(100).unwrap().unwrap();
        }
        assert_eq!(device.validations, 1);
        // Foreground RUNs, background RUNs and stores add none.
        device.descriptor.supports_store_program = true;
        let mut session = HostSession::new();
        let mut request = [0u8; 192];
        let mut host_payload = [0u8; 128];
        for flags in [0, RUN_FLAG_BACKGROUND_RUN, RUN_FLAG_RESET_VM_BEFORE_RUN] {
            let run = session
                .run_frame(
                    DEFAULT_PROGRAM_ID,
                    flags,
                    100,
                    0,
                    &mut host_payload,
                    &mut request,
                )
                .unwrap();
            run_report(&mut device, &request[..run.len]);
        }
        let store = session
            .store_program_frame(DEFAULT_PROGRAM_ID, 0, &mut host_payload, &mut request)
            .unwrap();
        let mut payload = [0u8; 256];
        let mut response = [0u8; 320];
        handle(
            &mut device,
            &request[..store.len],
            &mut payload,
            &mut response,
        );
        assert_eq!(device.validations, 1);
        // A second upload is validated once too.
        start_background_blink(&mut device, &mut HostSession::new());
        assert_eq!(device.validations, 2);
    }

    /// Nothing between PROGRAM_END and the interpreter validates again: bytes
    /// that fail validation (`max_stack: 0`), planted where only validated
    /// bytes can be, run in the foreground and in the background. No request
    /// can put them there.
    #[test]
    fn a_run_does_not_validate() {
        let mut device = new_device();
        let mut module = [0u8; 32];
        let len = write_module(ModuleSpec::new(0, 0, &[0x00]), &mut module).unwrap();
        device.program[..len].copy_from_slice(&module[..len]);
        device.program_len = len;
        let parsed = parse_module(&device.program[..len]).unwrap();
        assert!(
            validate(&parsed, FeatureSet::blink_mvp(), 16).is_err(),
            "premise: these bytes do not validate"
        );

        let mut session = HostSession::new();
        let mut request = [0u8; 192];
        let mut host_payload = [0u8; 128];
        for flags in [0, RUN_FLAG_BACKGROUND_RUN] {
            let run = session
                .run_frame(
                    device.program_id,
                    flags,
                    100,
                    0,
                    &mut host_payload,
                    &mut request,
                )
                .unwrap();
            run_report(&mut device, &request[..run.len]);
        }
        assert_eq!(device.validations, 0);
    }

    /// A paused run dropped for bytes that no longer parse releases what it
    /// holds, then is gone.
    #[test]
    fn a_paused_run_that_cannot_continue_releases_its_pin() {
        let mut device = new_device();
        start_background_blink(&mut device, &mut HostSession::new());
        device.program_len = 1;
        let events = device.hal().event_len;
        assert_eq!(
            device.poll_background(100),
            Err(BackgroundRunError::InvalidBytecode)
        );
        assert_eq!(device.hal().event_len, events + 1);
        assert!(matches!(
            device.hal().events[events],
            Some(Event::GpioClose(_))
        ));
        assert!(!device.is_background_running());
    }

    #[test]
    fn replacing_the_program_mid_run_ends_the_run_and_never_runs_a_refused_one() {
        let mut device = new_device();
        let mut session = HostSession::new();
        start_background_blink(&mut device, &mut session);

        // Replace blink with bytes that admission refuses (unknown opcode).
        let mut module = [0u8; 32];
        let len = write_module(ModuleSpec::new(0, 1, &[0xFF]), &mut module).unwrap();
        let module = &module[..len];
        let mut host_payload = [0u8; 128];
        let mut request = [0u8; 192];
        let mut device_payload = [0u8; 256];
        let mut response = [0u8; 320];

        let begin = session
            .program_begin_frame(DEFAULT_PROGRAM_ID, module, &mut host_payload, &mut request)
            .unwrap();
        handle(
            &mut device,
            &request[..begin.len],
            &mut device_payload,
            &mut response,
        );
        assert!(!device.is_background_running());
        let events = device.hal().event_len;

        let chunk = session
            .program_chunk_frame(
                DEFAULT_PROGRAM_ID,
                0,
                module,
                &mut host_payload,
                &mut request,
            )
            .unwrap();
        handle(
            &mut device,
            &request[..chunk.len],
            &mut device_payload,
            &mut response,
        );
        let end = session
            .program_end_frame(DEFAULT_PROGRAM_ID, &mut host_payload, &mut request)
            .unwrap();
        let response_len = handle(
            &mut device,
            &request[..end.len],
            &mut device_payload,
            &mut response,
        );
        assert_eq!(
            decode_frame(&response[..response_len])
                .unwrap()
                .message_type,
            MessageType::ERROR
        );
        let run = session
            .run_background_frame(DEFAULT_PROGRAM_ID, 100, &mut host_payload, &mut request)
            .unwrap();
        let response_len = handle(
            &mut device,
            &request[..run.len],
            &mut device_payload,
            &mut response,
        );
        assert_eq!(
            decode_frame(&response[..response_len])
                .unwrap()
                .message_type,
            MessageType::ERROR
        );
        assert_eq!(device.poll_background(100), Ok(None));
        assert_eq!(device.hal().event_len, events);
    }

    #[test]
    fn writing_a_chunk_drops_any_run_of_the_bytes_it_overwrites() {
        // BEGIN already stops the run, so this state is built by hand.
        let mut device = new_device();
        let mut session = HostSession::new();
        start_background_blink(&mut device, &mut session);
        device.upload = UploadState {
            program_id: DEFAULT_PROGRAM_ID,
            expected_len: 4,
            expected_crc32: 0,
            received_len: 0,
            active: true,
        };
        let mut host_payload = [0u8; 128];
        let mut request = [0u8; 192];
        let chunk = session
            .program_chunk_frame(
                DEFAULT_PROGRAM_ID,
                0,
                &[0xFF; 4],
                &mut host_payload,
                &mut request,
            )
            .unwrap();
        handle(
            &mut device,
            &request[..chunk.len],
            &mut [0u8; 256],
            &mut [0u8; 320],
        );
        assert_eq!(device.poll_background(100), Ok(None));
    }

    #[test]
    fn stop_run_and_reboot_fail_closed_when_resource_cleanup_needs_retry() {
        let mut device = new_device();
        device.runtime_mut().hal_mut().supports_bootloader_reboot = true;
        let mut session = HostSession::new();
        let mut host_payload = [0u8; 128];
        let mut request = [0u8; 192];
        let mut device_payload = [0u8; 256];
        let mut response = [0u8; 320];
        upload_blink_program(
            &mut device,
            &mut session,
            &mut host_payload,
            &mut request,
            &mut device_payload,
            &mut response,
        );

        let run = session
            .run_background_frame(DEFAULT_PROGRAM_ID, 100, &mut host_payload, &mut request)
            .unwrap();
        let response_len = handle(
            &mut device,
            &request[..run.len],
            &mut device_payload,
            &mut response,
        );
        assert_eq!(
            decode_frame(&response[..response_len])
                .unwrap()
                .message_type,
            MessageType::RUN_REPORT
        );
        assert!(device.is_background_running());

        // STOP and RUN must surface a close failure without restarting work
        // or reporting STOPPED; each failed release also calls the
        // fault-stop hook. BOOTLOADER_REBOOT goes ahead regardless.
        device.runtime_mut().hal_mut().gpio_close_failures_remaining = 3;
        let stop = session.stop_frame(&mut request).unwrap();
        let response_len = handle(
            &mut device,
            &request[..stop.len],
            &mut device_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        assert_eq!(frame.message_type, MessageType::ERROR);
        assert_eq!(frame.flags, FLAG_IS_RESPONSE | FLAG_IS_ERROR_RESPONSE);
        assert_eq!(frame.request_id, stop.request_id);
        let error = decode_error_payload(frame.payload).unwrap();
        assert_eq!(error.code, ERROR_BOARD_FAULT);
        assert_eq!(error.request_id, stop.request_id);
        assert_eq!(error.bytecode_offset, NO_BYTECODE_OFFSET);
        assert!(!device.is_background_running());
        assert_eq!(device.hal().gpio_open_count, 1);
        assert_eq!(device.hal().gpio_close_success_count, 0);

        let run = session
            .run_background_frame(DEFAULT_PROGRAM_ID, 100, &mut host_payload, &mut request)
            .unwrap();
        let response_len = handle(
            &mut device,
            &request[..run.len],
            &mut device_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        assert_eq!(frame.message_type, MessageType::ERROR);
        assert_eq!(
            decode_error_payload(frame.payload).unwrap().code,
            ERROR_BOARD_FAULT
        );
        assert!(!device.is_background_running());
        assert_eq!(device.hal().gpio_open_count, 1);
        assert_eq!(device.hal().gpio_close_success_count, 0);
        assert_eq!(
            device
                .hal()
                .events()
                .iter()
                .filter(|event| matches!(event, Some(Event::GpioOpen { .. })))
                .count(),
            1
        );

        let run = session
            .run_frame(
                DEFAULT_PROGRAM_ID,
                RUN_FLAG_BACKGROUND_RUN,
                100,
                0,
                &mut host_payload,
                &mut request,
            )
            .unwrap();
        let response_len = handle(
            &mut device,
            &request[..run.len],
            &mut device_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        assert_eq!(frame.message_type, MessageType::ERROR);
        assert_eq!(
            decode_error_payload(frame.payload).unwrap().code,
            ERROR_BOARD_FAULT
        );
        assert!(!device.is_background_running());
        assert_eq!(device.poll_background(100).unwrap(), None);
        assert_eq!(
            device
                .hal()
                .events()
                .iter()
                .filter(|event| matches!(event, Some(Event::GpioOpen { .. })))
                .count(),
            1,
            "an unflagged run after failed cleanup must not install a stalled background run"
        );

        let fault_stops_before = device.hal().fault_stops;
        let reboot = session.bootloader_reboot_frame(&mut request).unwrap();
        let response_len = handle(
            &mut device,
            &request[..reboot.len],
            &mut device_payload,
            &mut response,
        );
        // The release fails again, the fault-stop hook runs, and the reboot
        // is accepted: a board that cannot release can still be reflashed.
        let frame = decode_frame(&response[..response_len]).unwrap();
        assert_eq!(frame.message_type, MessageType::BOOTLOADER_REBOOT);
        assert!(device.take_bootloader_reboot_requested());
        assert_eq!(device.hal().gpio_open_count, 1);
        assert_eq!(device.hal().gpio_close_success_count, 0);
        // STOP's failed release stopped the pins once already; the reboot's
        // failed release does so again.
        assert!(fault_stops_before >= 1, "{fault_stops_before}");
        assert_eq!(device.hal().fault_stops, fault_stops_before + 1);

        let reset = session.reset_vm_frame(&mut request).unwrap();
        let response_len = handle(
            &mut device,
            &request[..reset.len],
            &mut device_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        assert_eq!(frame.message_type, MessageType::RESET_VM);
        assert_eq!(frame.flags, FLAG_IS_RESPONSE);
        assert_eq!(frame.request_id, reset.request_id);
        assert!(frame.payload.is_empty());
        assert_eq!(device.hal().gpio_open_count, 1);
        assert_eq!(device.hal().gpio_close_count, 4);
        assert_eq!(device.hal().gpio_close_success_count, 1);
        assert_eq!(
            device
                .hal()
                .events()
                .iter()
                .filter(|event| matches!(event, Some(Event::GpioClose(1))))
                .count(),
            4
        );
    }

    /// A chunk or an end that overwrites the bytes a paused run describes
    /// discards that run, and like every discard releases what it holds.
    /// (PROGRAM_BEGIN stops the run first, so only a state set by hand
    /// reaches these lines; they must still not drop a held pin.)
    #[test]
    fn a_chunk_or_end_over_a_paused_run_releases_it() {
        for end in [false, true] {
            let mut device = new_device();
            let mut session = HostSession::new();
            let mut host_payload = [0u8; 128];
            let mut request = [0u8; 192];
            let mut device_payload = [0u8; 256];
            let mut response = [0u8; 320];
            upload_blink_program(
                &mut device,
                &mut session,
                &mut host_payload,
                &mut request,
                &mut device_payload,
                &mut response,
            );
            let run = session
                .run_background_frame(DEFAULT_PROGRAM_ID, 100, &mut host_payload, &mut request)
                .unwrap();
            handle(
                &mut device,
                &request[..run.len],
                &mut device_payload,
                &mut response,
            );
            assert!(device.is_background_running());
            assert_eq!(device.hal().gpio_close_success_count, 0);

            // An upload of the same bytes, open without the stop that
            // PROGRAM_BEGIN performs.
            let mut module = [0u8; board_vm_host::BLINK_MODULE_LEN];
            let len = write_blink_module(BlinkProgram::onboard_led(), &mut module).unwrap();
            device.upload = UploadState {
                program_id: DEFAULT_PROGRAM_ID,
                expected_len: len,
                expected_crc32: crc32_ieee(&module[..len]),
                received_len: if end { len } else { 0 },
                active: true,
            };
            let frame = if end {
                session
                    .program_end_frame(DEFAULT_PROGRAM_ID, &mut host_payload, &mut request)
                    .unwrap()
            } else {
                session
                    .program_chunk_frame(
                        DEFAULT_PROGRAM_ID,
                        0,
                        &module[..len],
                        &mut host_payload,
                        &mut request,
                    )
                    .unwrap()
            };
            handle(
                &mut device,
                &request[..frame.len],
                &mut device_payload,
                &mut response,
            );
            assert!(!device.is_background_running(), "end {end}");
            assert_eq!(device.hal().gpio_close_success_count, 1, "end {end}");
            assert!(!device.runtime().holds_resources(), "end {end}");
        }
    }

    /// Every combination of abandoned kinds, and a still-driven pin, has its
    /// own words, and they name exactly what was abandoned or left driven.
    #[test]
    fn an_abandoned_report_names_exactly_the_kinds_abandoned() {
        let mut seen = std::vec::Vec::new();
        for pins in [false, true] {
            for tcp in [0u8, 2] {
                for udp in [0u8, 1] {
                    for dns in [false, true] {
                        let abandoned = Abandoned {
                            tcp_sockets: tcp,
                            udp_sockets: udp,
                            dns_socket: dns,
                            pins_still_driven: pins,
                        };
                        let fault = BoardFault::Abandoned(abandoned);
                        assert_eq!(fault.code(), ERROR_BOARD_FAULT);
                        let message = fault.message();
                        assert!(message.starts_with("reset"), "{message}");
                        assert_eq!(message.contains("driven"), pins, "{message}");
                        assert_eq!(message.contains("tcp"), tcp != 0, "{message}");
                        assert_eq!(message.contains("udp"), udp != 0, "{message}");
                        assert_eq!(message.contains("dns"), dns, "{message}");
                        assert!(!seen.contains(&message), "{message} twice");
                        seen.push(message);
                    }
                }
            }
        }
        assert_eq!(seen.len(), 16);
    }

    #[test]
    fn repeated_same_session_runs_and_stops_release_every_gpio_handle_past_capacity() {
        let mut device = new_device();
        let mut session = HostSession::new();
        let mut host_payload = [0u8; 128];
        let mut request = [0u8; 192];
        let mut device_payload = [0u8; 256];
        let mut response = [0u8; 320];
        upload_blink_program(
            &mut device,
            &mut session,
            &mut host_payload,
            &mut request,
            &mut device_payload,
            &mut response,
        );

        for expected_closes in 1..=300 {
            let run = session
                .run_background_frame(DEFAULT_PROGRAM_ID, 100, &mut host_payload, &mut request)
                .unwrap();
            let response_len = handle(
                &mut device,
                &request[..run.len],
                &mut device_payload,
                &mut response,
            );
            let frame = decode_frame(&response[..response_len]).unwrap();
            assert_eq!(frame.message_type, MessageType::RUN_REPORT);
            let (report, decoder) = decode_run_report_header(frame.payload).unwrap();
            decoder.finish().unwrap();
            assert_eq!(report.open_handles, 1);
            assert_eq!(device.hal().gpio_open_count, expected_closes);
            assert_eq!(device.hal().gpio_close_success_count, expected_closes - 1);

            let stop = session.stop_frame(&mut request).unwrap();
            let response_len = handle(
                &mut device,
                &request[..stop.len],
                &mut device_payload,
                &mut response,
            );
            let frame = decode_frame(&response[..response_len]).unwrap();
            assert_eq!(frame.message_type, MessageType::RUN_REPORT);
            let (report, decoder) = decode_run_report_header(frame.payload).unwrap();
            decoder.finish().unwrap();
            assert_eq!(report.status, RunStatus::Stopped);
            assert_eq!(report.open_handles, 0);
            assert_eq!(device.hal().gpio_close_count, expected_closes);
            assert_eq!(device.hal().gpio_close_success_count, expected_closes);
        }
        assert!(!device.is_background_running());
    }

    #[test]
    fn reset_vm_rejects_reflected_zero_id_and_nonempty_requests_without_side_effects() {
        let mut device = new_device();
        let mut session = HostSession::new();
        let mut host_payload = [0u8; 128];
        let mut request = [0u8; 192];
        let mut device_payload = [0u8; 256];
        let mut response = [0u8; 320];
        upload_blink_program(
            &mut device,
            &mut session,
            &mut host_payload,
            &mut request,
            &mut device_payload,
            &mut response,
        );
        let run = session
            .run_background_frame(DEFAULT_PROGRAM_ID, 100, &mut host_payload, &mut request)
            .unwrap();
        let response_len = handle(
            &mut device,
            &request[..run.len],
            &mut device_payload,
            &mut response,
        );
        assert_eq!(
            decode_frame(&response[..response_len])
                .unwrap()
                .message_type,
            MessageType::RUN_REPORT
        );
        assert!(device.is_background_running());

        let malformed = [
            Frame {
                flags: FLAG_IS_RESPONSE,
                message_type: MessageType::RESET_VM,
                request_id: 50,
                payload: &[],
            },
            Frame {
                flags: 0,
                message_type: MessageType::RESET_VM,
                request_id: 0,
                payload: &[],
            },
            Frame {
                flags: 0,
                message_type: MessageType::RESET_VM,
                request_id: 51,
                payload: &[1],
            },
        ];
        let mut malformed_frame = [0u8; 64];
        for request_frame in malformed {
            let request_len = encode_frame(&request_frame, &mut malformed_frame).unwrap();
            response.fill(0x5A);
            let result = device.handle_raw_frame(
                &malformed_frame[..request_len],
                &mut device_payload,
                &mut response,
            );
            if request_frame.flags == 0 && request_frame.request_id != 0 {
                let response_len = result.unwrap();
                let frame = decode_frame(&response[..response_len]).unwrap();
                assert_eq!(frame.message_type, MessageType::ERROR);
                assert_eq!(
                    decode_error_payload(frame.payload).unwrap().code,
                    ERROR_INVALID_FRAME
                );
            } else {
                assert_eq!(result, Err(DeviceError::InvalidRequestEnvelope));
                assert!(response.iter().all(|byte| *byte == 0x5A));
            }
            assert_eq!(device.hal().gpio_close_count, 0);
            assert!(device.is_background_running());
        }

        let stop = session.stop_frame(&mut request).unwrap();
        let response_len = handle(
            &mut device,
            &request[..stop.len],
            &mut device_payload,
            &mut response,
        );
        assert_eq!(
            decode_frame(&response[..response_len])
                .unwrap()
                .message_type,
            MessageType::RUN_REPORT
        );
        assert_eq!(device.hal().gpio_close_count, 1);
    }

    fn check_all_next_bytes_for_prefix<const WIRE_BYTES: usize>(prefix: &[u8]) -> usize {
        let mut checked = 0;
        for byte in u8::MIN..=u8::MAX {
            let stream = NonblockingProbeStream::<1, 1>::with_read(&[], 0);
            let mut endpoint = DeviceStreamEndpoint::<_, WIRE_BYTES, 1, 1>::new(stream);
            for prefix_byte in prefix {
                assert_eq!(endpoint.ingest_wire_byte(*prefix_byte), Ok(None));
            }
            assert_eq!(endpoint.wire_len, prefix.len());
            assert_eq!(&endpoint.wire[..prefix.len()], prefix);

            // Independent transition oracle: the delimiter is one byte,
            // capacity includes it, and overflow enters delimiter-discard.
            let (expected_result, expected_len, expected_discarding) = if prefix.len() == WIRE_BYTES
            {
                (
                    Err(DeviceStreamError::IncomingWireFrameTooLarge),
                    0,
                    byte != 0,
                )
            } else if byte == 0 {
                (Ok(Some(prefix.len() + 1)), 0, false)
            } else {
                (Ok(None), prefix.len() + 1, false)
            };
            assert_eq!(endpoint.ingest_wire_byte(byte), expected_result);
            assert_eq!(endpoint.wire_len, expected_len);
            assert_eq!(endpoint.discarding_oversize, expected_discarding);
            if prefix.len() < WIRE_BYTES && byte != 0 {
                assert_eq!(endpoint.wire[prefix.len()], byte);
            }
            if prefix.len() == WIRE_BYTES && byte != 0 {
                assert_eq!(endpoint.ingest_wire_byte(0xFF), Ok(None));
                assert!(endpoint.discarding_oversize);
                assert_eq!(endpoint.ingest_wire_byte(0), Ok(None));
                assert!(!endpoint.discarding_oversize);
            }
            checked += 1;
        }
        checked
    }

    fn enumerate_retained_prefixes<const WIRE_BYTES: usize>(
        prefix: &mut [u8; WIRE_BYTES],
        length: usize,
    ) -> usize {
        let mut checked = check_all_next_bytes_for_prefix::<WIRE_BYTES>(&prefix[..length]);
        if length == WIRE_BYTES {
            return checked;
        }
        for symbol in [1, u8::MAX] {
            prefix[length] = symbol;
            checked += enumerate_retained_prefixes::<WIRE_BYTES>(prefix, length + 1);
        }
        checked
    }

    fn check_discard_transitions<const WIRE_BYTES: usize>() -> usize {
        let mut checked = 0;
        for byte in u8::MIN..=u8::MAX {
            let stream = NonblockingProbeStream::<1, 1>::with_read(&[], 0);
            let mut endpoint = DeviceStreamEndpoint::<_, WIRE_BYTES, 1, 1>::new(stream);
            // Enter discard by feeding capacity + one nonzero bytes.
            for index in 0..=WIRE_BYTES {
                let result = endpoint.ingest_wire_byte(1);
                if index == WIRE_BYTES {
                    assert_eq!(result, Err(DeviceStreamError::IncomingWireFrameTooLarge));
                } else {
                    assert_eq!(result, Ok(None));
                }
            }
            assert!(endpoint.discarding_oversize);
            assert_eq!(endpoint.ingest_wire_byte(byte), Ok(None));
            assert_eq!(endpoint.wire_len, 0);
            assert_eq!(endpoint.discarding_oversize, byte != 0);
            checked += 1;
        }
        checked
    }

    fn enumerate_short_ingestion_traces<const WIRE_BYTES: usize>(
        prefix: &mut [u8; 6],
        length: usize,
    ) {
        let stream = NonblockingProbeStream::<1, 1>::with_read(&[], 0);
        let mut endpoint = DeviceStreamEndpoint::<_, WIRE_BYTES, 1, 1>::new(stream);
        let (mut expected_wire, mut expected_len, mut expected_discarding) =
            ([0u8; WIRE_BYTES], 0usize, false);
        for byte in &prefix[..length] {
            let expected = if expected_discarding {
                if *byte == 0 {
                    expected_discarding = false;
                }
                Ok(None)
            } else if expected_len == WIRE_BYTES {
                expected_len = 0;
                expected_discarding = *byte != 0;
                Err(DeviceStreamError::IncomingWireFrameTooLarge)
            } else {
                expected_wire[expected_len] = *byte;
                expected_len += 1;
                if *byte == 0 {
                    let completed = expected_len;
                    expected_len = 0;
                    Ok(Some(completed))
                } else {
                    Ok(None)
                }
            };
            assert_eq!(endpoint.ingest_wire_byte(*byte), expected);
            assert_eq!(endpoint.wire_len, expected_len);
            assert_eq!(endpoint.discarding_oversize, expected_discarding);
            if expected_len > 0 {
                assert_eq!(
                    &endpoint.wire[..expected_len],
                    &expected_wire[..expected_len]
                );
            }
        }
        if length == prefix.len() {
            return;
        }
        for symbol in [0, 1, u8::MAX] {
            prefix[length] = symbol;
            enumerate_short_ingestion_traces::<WIRE_BYTES>(prefix, length + 1);
        }
    }

    #[test]
    fn receive_transitions_match_bounded_exhaustive_oracle() {
        let mut checked = 0;
        let mut prefix = [];
        checked += enumerate_retained_prefixes::<0>(&mut prefix, 0);
        let mut prefix = [0u8; 1];
        checked += enumerate_retained_prefixes::<1>(&mut prefix, 0);
        let mut prefix = [0u8; 2];
        checked += enumerate_retained_prefixes::<2>(&mut prefix, 0);
        let mut prefix = [0u8; 3];
        checked += enumerate_retained_prefixes::<3>(&mut prefix, 0);
        let mut prefix = [0u8; 4];
        checked += enumerate_retained_prefixes::<4>(&mut prefix, 0);
        checked += check_discard_transitions::<0>();
        checked += check_discard_transitions::<1>();
        checked += check_discard_transitions::<2>();
        checked += check_discard_transitions::<3>();
        checked += check_discard_transitions::<4>();
        assert_eq!(checked, 62 * 256);

        let mut trace = [0u8; 6];
        enumerate_short_ingestion_traces::<0>(&mut trace, 0);
        enumerate_short_ingestion_traces::<1>(&mut trace, 0);
        enumerate_short_ingestion_traces::<2>(&mut trace, 0);
        enumerate_short_ingestion_traces::<3>(&mut trace, 0);
        enumerate_short_ingestion_traces::<4>(&mut trace, 0);
    }

    struct NonblockingProbeStream<const READ_BYTES: usize, const WRITE_BYTES: usize> {
        read: [u8; READ_BYTES],
        read_len: usize,
        read_offset: usize,
        available_len: usize,
        fail_next_try: bool,
        fail_flush: bool,
        written: [u8; WRITE_BYTES],
        written_len: usize,
        flush_count: usize,
    }

    impl<const READ_BYTES: usize, const WRITE_BYTES: usize>
        NonblockingProbeStream<READ_BYTES, WRITE_BYTES>
    {
        fn with_read(bytes: &[u8], available_len: usize) -> Self {
            assert!(bytes.len() <= READ_BYTES);
            let mut read = [0; READ_BYTES];
            read[..bytes.len()].copy_from_slice(bytes);
            Self {
                read,
                read_len: bytes.len(),
                read_offset: 0,
                available_len,
                fail_next_try: false,
                fail_flush: false,
                written: [0; WRITE_BYTES],
                written_len: 0,
                flush_count: 0,
            }
        }

        fn reveal_all(&mut self) {
            self.available_len = self.read_len;
        }

        fn fail_next_try(&mut self) {
            self.fail_next_try = true;
        }

        fn fail_flush(&mut self) {
            self.fail_flush = true;
        }
    }

    impl<const READ_BYTES: usize, const WRITE_BYTES: usize> DeviceByteStream
        for NonblockingProbeStream<READ_BYTES, WRITE_BYTES>
    {
        type Error = TestStreamError;

        fn read_byte(&mut self) -> Result<u8, Self::Error> {
            panic!("serve_available must not call the blocking read API")
        }

        fn try_read_byte(&mut self) -> Result<Option<u8>, Self::Error> {
            if self.fail_next_try {
                self.fail_next_try = false;
                return Err(TestStreamError::EndOfInput);
            }
            if self.read_offset >= self.available_len {
                return Ok(None);
            }
            let byte = self.read[self.read_offset];
            self.read_offset += 1;
            Ok(Some(byte))
        }

        fn write_all(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
            let end = self.written_len + bytes.len();
            if end > WRITE_BYTES {
                return Err(TestStreamError::WriteBufferTooSmall);
            }
            self.written[self.written_len..end].copy_from_slice(bytes);
            self.written_len = end;
            Ok(())
        }

        fn flush(&mut self) -> Result<(), Self::Error> {
            self.flush_count += 1;
            if self.fail_flush {
                return Err(TestStreamError::FlushFailed);
            }
            Ok(())
        }
    }

    #[test]
    fn serve_available_retains_partial_frames_at_every_boundary_without_blocking() {
        let mut session = HostSession::new();
        let mut host_payload = [0u8; 96];
        let mut request = [0u8; 128];
        let mut request_wire = [0u8; 192];
        let hello = session
            .hello_frame("stream-host", 0xCAFE_BABE, &mut host_payload, &mut request)
            .unwrap();
        let wire_len = encode_wire_frame(&request[..hello.len], &mut request_wire).unwrap();

        for split in 0..wire_len {
            let mut device = new_device();
            let stream =
                NonblockingProbeStream::<192, 192>::with_read(&request_wire[..wire_len], split);
            let mut endpoint = DeviceStreamEndpoint::<_, 192, 128, 128>::new(stream);
            assert_eq!(
                endpoint.serve_available(&mut device),
                Ok(DeviceStreamPoll::Idle)
            );
            endpoint.inner_mut().reveal_all();
            assert!(matches!(
                endpoint.serve_available(&mut device),
                Ok(DeviceStreamPoll::Served(_))
            ));
        }
    }

    #[test]
    fn serve_available_retains_partial_frame_when_try_read_errors() {
        let mut session = HostSession::new();
        let mut host_payload = [0u8; 96];
        let mut request = [0u8; 128];
        let mut request_wire = [0u8; 192];
        let hello = session
            .hello_frame("stream-host", 0xCAFE_BABE, &mut host_payload, &mut request)
            .unwrap();
        let wire_len = encode_wire_frame(&request[..hello.len], &mut request_wire).unwrap();
        let split = wire_len / 2;
        let mut device = new_device();
        let stream =
            NonblockingProbeStream::<192, 192>::with_read(&request_wire[..wire_len], split);
        let mut endpoint = DeviceStreamEndpoint::<_, 192, 128, 128>::new(stream);
        assert_eq!(
            endpoint.serve_available(&mut device),
            Ok(DeviceStreamPoll::Idle)
        );
        assert_eq!(endpoint.wire_len, split);

        endpoint.inner_mut().reveal_all();
        endpoint.inner_mut().fail_next_try();
        assert_eq!(
            endpoint.serve_available(&mut device),
            Err(DeviceStreamError::Stream(TestStreamError::EndOfInput))
        );
        assert_eq!(endpoint.wire_len, split);
        assert!(matches!(
            endpoint.serve_available(&mut device),
            Ok(DeviceStreamPoll::Served(_))
        ));
    }

    #[test]
    fn serve_available_bounds_work_while_discarding_an_unterminated_oversize_frame() {
        let mut device = new_device();
        let bytes = [0xA5; 24];
        let stream = NonblockingProbeStream::<24, 8>::with_read(&bytes, bytes.len());
        let mut endpoint = DeviceStreamEndpoint::<_, 4, 8, 8>::new(stream);
        assert_eq!(
            endpoint.serve_available(&mut device),
            Err(DeviceStreamError::IncomingWireFrameTooLarge)
        );
        let offset = endpoint.inner().read_offset;
        assert_eq!(offset, 5);
        assert_eq!(
            endpoint.serve_available(&mut device),
            Ok(DeviceStreamPoll::Idle)
        );
        assert_eq!(endpoint.inner().read_offset - offset, 5);
        assert!(endpoint.discarding_oversize);
    }

    #[test]
    fn serve_available_processes_only_one_ready_frame_per_call() {
        let mut session = HostSession::new();
        let mut host_payload = [0u8; 96];
        let mut request = [0u8; 128];
        let mut request_wire = [0u8; 192];
        let mut both = [0u8; 384];
        let first = session
            .hello_frame("stream-host", 1, &mut host_payload, &mut request)
            .unwrap();
        let first_len = encode_wire_frame(&request[..first.len], &mut request_wire).unwrap();
        both[..first_len].copy_from_slice(&request_wire[..first_len]);
        let second = session
            .hello_frame("stream-host", 2, &mut host_payload, &mut request)
            .unwrap();
        let second_len = encode_wire_frame(&request[..second.len], &mut request_wire).unwrap();
        both[first_len..first_len + second_len].copy_from_slice(&request_wire[..second_len]);

        let mut device = new_device();
        let stream = NonblockingProbeStream::<384, 384>::with_read(
            &both[..first_len + second_len],
            first_len + second_len,
        );
        let mut endpoint = DeviceStreamEndpoint::<_, 192, 128, 128>::new(stream);
        assert!(matches!(
            endpoint.serve_available(&mut device),
            Ok(DeviceStreamPoll::Served(_))
        ));
        assert!(matches!(
            endpoint.serve_available(&mut device),
            Ok(DeviceStreamPoll::Served(_))
        ));
    }

    #[test]
    fn oversize_input_is_discarded_through_delimiter_before_next_frame() {
        let mut session = HostSession::new();
        let mut host_payload = [0u8; 96];
        let mut request = [0u8; 128];
        let mut request_wire = [0u8; 192];
        let hello = session
            .hello_frame("stream-host", 0xCAFE_BABE, &mut host_payload, &mut request)
            .unwrap();
        let valid_len = encode_wire_frame(&request[..hello.len], &mut request_wire).unwrap();
        let mut input = [0u8; 384];
        input[..193].fill(0xA5);
        input[193] = 0;
        input[194..194 + valid_len].copy_from_slice(&request_wire[..valid_len]);

        let mut device = new_device();
        let stream = NonblockingProbeStream::<384, 512>::with_read(
            &input[..194 + valid_len],
            194 + valid_len,
        );
        let mut endpoint = DeviceStreamEndpoint::<_, 192, 128, 128>::new(stream);
        assert_eq!(
            endpoint.serve_available(&mut device),
            Err(DeviceStreamError::IncomingWireFrameTooLarge)
        );
        assert_eq!(
            endpoint.serve_available(&mut device),
            Ok(DeviceStreamPoll::Idle)
        );
        assert!(matches!(
            endpoint.serve_available(&mut device),
            Ok(DeviceStreamPoll::Served(_))
        ));
    }

    #[test]
    fn serve_available_reports_malformed_empty_frame() {
        let mut device = new_device();
        let stream = NonblockingProbeStream::<8, 32>::with_read(&[0], 1);
        let mut endpoint = DeviceStreamEndpoint::<_, 8, 8, 8>::new(stream);
        assert!(endpoint.serve_available(&mut device).is_err());
    }

    #[test]
    fn response_write_failure_does_not_replay_completed_request() {
        let mut session = HostSession::new();
        let mut host_payload = [0u8; 96];
        let mut request = [0u8; 128];
        let mut request_wire = [0u8; 192];
        let hello = session
            .hello_frame("stream-host", 0xCAFE_BABE, &mut host_payload, &mut request)
            .unwrap();
        let wire_len = encode_wire_frame(&request[..hello.len], &mut request_wire).unwrap();
        let mut device = new_device();
        let stream =
            NonblockingProbeStream::<192, 1>::with_read(&request_wire[..wire_len], wire_len);
        let mut endpoint = DeviceStreamEndpoint::<_, 192, 128, 128>::new(stream);
        assert_eq!(
            endpoint.serve_available(&mut device),
            Err(DeviceStreamError::Stream(
                TestStreamError::WriteBufferTooSmall
            ))
        );
        assert_eq!(endpoint.wire_len, 0);
        assert_eq!(
            endpoint.serve_available(&mut device),
            Ok(DeviceStreamPoll::Idle)
        );
    }

    #[test]
    fn response_flush_failure_does_not_replay_completed_request() {
        let mut session = HostSession::new();
        let mut host_payload = [0u8; 96];
        let mut request = [0u8; 128];
        let mut request_wire = [0u8; 192];
        let hello = session
            .hello_frame("stream-host", 0xCAFE_BABE, &mut host_payload, &mut request)
            .unwrap();
        let wire_len = encode_wire_frame(&request[..hello.len], &mut request_wire).unwrap();
        let mut device = new_device();
        let mut stream =
            NonblockingProbeStream::<192, 192>::with_read(&request_wire[..wire_len], wire_len);
        stream.fail_flush();
        let mut endpoint = DeviceStreamEndpoint::<_, 192, 128, 128>::new(stream);
        assert_eq!(
            endpoint.serve_available(&mut device),
            Err(DeviceStreamError::Stream(TestStreamError::FlushFailed))
        );
        assert_eq!(endpoint.wire_len, 0);
        assert_eq!(
            endpoint.serve_available(&mut device),
            Ok(DeviceStreamPoll::Idle)
        );
    }

    #[test]
    fn stream_endpoint_rejects_zero_capacity_without_indexing() {
        let mut device = new_device();
        let stream = ScriptedByteStream::<1, 8>::with_read(&[1]);
        let mut endpoint = DeviceStreamEndpoint::<_, 0, 8, 8>::new(stream);
        assert_eq!(
            endpoint.serve_available(&mut device),
            Err(DeviceStreamError::IncomingWireFrameTooLarge)
        );
    }

    #[test]
    fn serve_available_preserves_partial_frame_for_serve_one() {
        let mut device = new_device();
        let mut session = HostSession::new();
        let mut host_payload = [0u8; 96];
        let mut request = [0u8; 128];
        let mut request_wire = [0u8; 192];
        let hello = session
            .hello_frame("stream-host", 0xCAFE_BABE, &mut host_payload, &mut request)
            .unwrap();
        let wire_len = encode_wire_frame(&request[..hello.len], &mut request_wire).unwrap();
        let split = wire_len / 2;
        let mut stream = ScriptedByteStream::<192, 192>::with_read(&request_wire[..wire_len]);
        stream.available_len = split;
        let mut endpoint = DeviceStreamEndpoint::<_, 192, 128, 128>::new(stream);
        assert_eq!(
            endpoint.serve_available(&mut device),
            Ok(DeviceStreamPoll::Idle)
        );
        endpoint.inner_mut().available_len = wire_len;
        assert!(endpoint.serve_one(&mut device).is_ok());
    }

    #[test]
    fn stream_endpoint_serves_wire_framed_handshake() {
        let mut device = new_device();
        let mut session = HostSession::new();
        let mut host_payload = [0u8; 96];
        let mut request = [0u8; 128];
        let mut request_wire = [0u8; 192];
        let mut raw_response = [0u8; 128];

        let hello = session
            .hello_frame("stream-host", 0xCAFE_BABE, &mut host_payload, &mut request)
            .unwrap();
        let request_wire_len = encode_wire_frame(&request[..hello.len], &mut request_wire).unwrap();
        let stream = ScriptedByteStream::<192, 192>::with_read(&request_wire[..request_wire_len]);
        let mut endpoint = DeviceStreamEndpoint::<_, 192, 128, 128>::new(stream);

        let written_len = endpoint.serve_one(&mut device).unwrap();
        let stream = endpoint.into_inner();
        assert_eq!(written_len, stream.written().len());
        assert_eq!(stream.flush_count, 1);

        let raw_len = decode_wire_frame(stream.written(), &mut raw_response).unwrap();
        let frame = decode_frame(&raw_response[..raw_len]).unwrap();
        assert_eq!(frame.flags, FLAG_IS_RESPONSE);
        assert_eq!(frame.message_type, MessageType::HELLO_ACK);
        assert_eq!(frame.request_id, hello.request_id);
        let hello_ack = decode_hello_ack(frame.payload).unwrap();
        assert_eq!(hello_ack.board_name, "test-board");
        assert_eq!(hello_ack.runtime_name, DEFAULT_DEVICE_RUNTIME_ID);
        assert_eq!(hello_ack.host_nonce, 0xCAFE_BABE);
        assert_eq!(hello_ack.board_nonce, 0xB04D_1001);
    }

    #[test]
    fn stream_endpoint_serves_available_wire_frame() {
        let mut device = new_device();
        let mut session = HostSession::new();
        let mut host_payload = [0u8; 96];
        let mut request = [0u8; 128];
        let mut request_wire = [0u8; 192];
        let mut raw_response = [0u8; 128];

        let hello = session
            .hello_frame("stream-host", 0xCAFE_BABE, &mut host_payload, &mut request)
            .unwrap();
        let request_wire_len = encode_wire_frame(&request[..hello.len], &mut request_wire).unwrap();
        let stream = ScriptedByteStream::<192, 192>::with_read(&request_wire[..request_wire_len]);
        let mut endpoint = DeviceStreamEndpoint::<_, 192, 128, 128>::new(stream);

        let poll = endpoint.serve_available(&mut device).unwrap();
        let stream = endpoint.into_inner();
        assert_eq!(poll, DeviceStreamPoll::Served(stream.written().len()));

        let raw_len = decode_wire_frame(stream.written(), &mut raw_response).unwrap();
        let frame = decode_frame(&raw_response[..raw_len]).unwrap();
        assert_eq!(frame.message_type, MessageType::HELLO_ACK);
        assert_eq!(frame.request_id, hello.request_id);
    }

    #[test]
    fn stream_endpoint_reports_idle_when_no_byte_is_available() {
        let mut device = new_device();
        let stream = ScriptedByteStream::<8, 8>::with_read(&[]);
        let mut endpoint = DeviceStreamEndpoint::<_, 8, 8, 8>::new(stream);

        assert_eq!(
            endpoint.serve_available(&mut device),
            Ok(DeviceStreamPoll::Idle)
        );
    }

    #[test]
    fn stream_endpoint_rejects_unbounded_wire_frame() {
        let mut device = new_device();
        let stream = ScriptedByteStream::<5, 8>::with_read(&[1, 2, 3, 4, 5]);
        let mut endpoint = DeviceStreamEndpoint::<_, 4, 8, 8>::new(stream);

        assert_eq!(
            endpoint.serve_one(&mut device),
            Err(DeviceStreamError::IncomingWireFrameTooLarge)
        );
    }

    #[test]
    fn handshakes_and_reports_descriptor() {
        let mut device = new_device();
        let mut session = HostSession::new();
        let mut host_payload = [0u8; 96];
        let mut request = [0u8; 128];
        let mut device_payload = [0u8; 256];
        let mut response = [0u8; 320];

        let hello = session
            .hello_frame("test-host", 0xCAFE_BABE, &mut host_payload, &mut request)
            .unwrap();
        let response_len = handle(
            &mut device,
            &request[..hello.len],
            &mut device_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        assert_eq!(frame.flags, FLAG_IS_RESPONSE);
        assert_eq!(frame.message_type, MessageType::HELLO_ACK);
        assert_eq!(frame.request_id, hello.request_id);
        let hello_ack = decode_hello_ack(frame.payload).unwrap();
        assert_eq!(hello_ack.board_name, "test-board");
        assert_eq!(hello_ack.runtime_name, DEFAULT_DEVICE_RUNTIME_ID);
        assert_eq!(hello_ack.host_nonce, 0xCAFE_BABE);
        assert_eq!(hello_ack.board_nonce, 0xB04D_1001);

        let caps = session.caps_query_frame(&mut request).unwrap();
        let response_len = handle(
            &mut device,
            &request[..caps.len],
            &mut device_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        assert_eq!(frame.message_type, MessageType::CAPS_REPORT);
        assert_eq!(frame.request_id, caps.request_id);
        let (header, mut decoder) = decode_caps_report_header(frame.payload).unwrap();
        assert_eq!(header.board_id, "test-board");
        assert_eq!(header.runtime_id, DEFAULT_DEVICE_RUNTIME_ID);
        assert_eq!(header.max_program_bytes, 256);
        assert_eq!(header.max_stack_values, 8);
        assert_eq!(header.max_handles, 8);
        assert!(!header.supports_store_program);
        assert_eq!(header.capability_count, BLINK_MVP_CAPABILITIES.len() as u32);
        let mut found_time_now_ms = false;
        for index in 0..header.capability_count {
            let capability = decoder.read_capability_descriptor().unwrap();
            if index == 0 {
                assert_eq!(capability.id, CAP_GPIO_OPEN);
                assert_eq!(capability.name, "gpio.open");
            }
            if capability.id == CAP_TIME_NOW_MS {
                found_time_now_ms = true;
                assert_eq!(capability.name, "time.now_ms");
                assert_eq!(capability.flags, CAP_FLAG_BYTECODE_CALLABLE);
            }
        }
        decoder.finish().unwrap();
        assert!(found_time_now_ms);
    }

    #[test]
    fn descriptor_reports_store_program_when_supported() {
        let mut device = new_store_device();
        let mut session = HostSession::new();
        let mut request = [0u8; 128];
        let mut device_payload = [0u8; 256];
        let mut response = [0u8; 320];

        let caps = session.caps_query_frame(&mut request).unwrap();
        let response_len = handle(
            &mut device,
            &request[..caps.len],
            &mut device_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        let (header, mut decoder) = decode_caps_report_header(frame.payload).unwrap();

        assert!(header.supports_store_program);
        assert_eq!(header.capability_count, STORE_CAPABILITIES.len() as u32);
        let mut found_store = false;
        for _ in 0..header.capability_count {
            let capability = decoder.read_capability_descriptor().unwrap();
            if capability.id == CAP_PROGRAM_STORE {
                found_store = true;
                assert_eq!(capability.name, "program.store");
                assert_eq!(capability.flags, CAP_FLAG_PROTOCOL_FEATURE);
            }
        }
        decoder.finish().unwrap();
        assert!(found_store);
    }

    #[test]
    fn descriptor_caps_saturate_to_the_handle_index_and_count_width() {
        assert_eq!(advertised_max_handles::<0>(), 0);
        assert_eq!(advertised_max_handles::<1>(), 1);
        assert_eq!(advertised_max_handles::<255>(), 255);
        assert_eq!(advertised_max_handles::<256>(), 255);
        assert_eq!(advertised_max_handles::<257>(), 255);
    }

    const SOCKET_BOARD: u64 = FeatureSet::blink_mvp()
        .with(Feature::Tcp)
        .with(Feature::Udp)
        .with(Feature::Wifi)
        .bits();
    const BARE_BOARD: u64 = FeatureSet::EMPTY.bits();

    #[test]
    fn descriptor_reports_network_socket_bytecode_capabilities() {
        let mut device = BoardVmDevice::new(
            DeviceDescriptor {
                board_id: "test-board",
                runtime_id: DEFAULT_DEVICE_RUNTIME_ID,
                board_nonce: 0xB04D_1001,
                max_frame_payload: DEFAULT_MAX_FRAME_PAYLOAD,
                supports_store_program: false,
                capabilities: &NETWORK_SOCKET_CAPABILITIES,
            },
            SharedFake::<FakeHalModel, SOCKET_BOARD>::of_set(FakeHal::fresh_model()),
        );
        let mut session = HostSession::new();
        let mut request = [0u8; 128];
        let mut device_payload = [0u8; 768];
        let mut response = [0u8; 832];

        let caps = session.caps_query_frame(&mut request).unwrap();
        let response_len = handle(
            &mut device,
            &request[..caps.len],
            &mut device_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        let (header, mut decoder) = decode_caps_report_header(frame.payload).unwrap();

        assert_eq!(
            header.capability_count,
            NETWORK_SOCKET_CAPABILITIES.len() as u32
        );
        let mut found = [false; 23];
        for _ in 0..header.capability_count {
            let capability = decoder.read_capability_descriptor().unwrap();
            match capability.id {
                CAP_NETWORK_TCP_OPEN => {
                    found[0] = true;
                    assert_eq!(capability.name, "network.tcp.open");
                    assert_eq!(capability.flags, CAP_FLAG_BYTECODE_CALLABLE);
                }
                CAP_NETWORK_TCP_WRITE => {
                    found[1] = true;
                    assert_eq!(capability.name, "network.tcp.write");
                    assert_eq!(capability.flags, CAP_FLAG_BYTECODE_CALLABLE);
                }
                CAP_NETWORK_TCP_READ => {
                    found[2] = true;
                    assert_eq!(capability.name, "network.tcp.read");
                    assert_eq!(capability.flags, CAP_FLAG_BYTECODE_CALLABLE);
                }
                CAP_NETWORK_TCP_CLOSE => {
                    found[3] = true;
                    assert_eq!(capability.name, "network.tcp.close");
                    assert_eq!(capability.flags, CAP_FLAG_BYTECODE_CALLABLE);
                }
                CAP_NETWORK_TCP_CONNECTED => {
                    found[4] = true;
                    assert_eq!(capability.name, "network.tcp.connected");
                    assert_eq!(capability.flags, CAP_FLAG_BYTECODE_CALLABLE);
                }
                CAP_NETWORK_TCP_AVAILABLE => {
                    found[5] = true;
                    assert_eq!(capability.name, "network.tcp.available");
                    assert_eq!(capability.flags, CAP_FLAG_BYTECODE_CALLABLE);
                }
                CAP_NETWORK_UDP_OPEN => {
                    found[6] = true;
                    assert_eq!(capability.name, "network.udp.open");
                    assert_eq!(capability.flags, CAP_FLAG_BYTECODE_CALLABLE);
                }
                CAP_NETWORK_UDP_WRITE => {
                    found[7] = true;
                    assert_eq!(capability.name, "network.udp.write");
                    assert_eq!(capability.flags, CAP_FLAG_BYTECODE_CALLABLE);
                }
                CAP_NETWORK_UDP_READ => {
                    found[8] = true;
                    assert_eq!(capability.name, "network.udp.read");
                    assert_eq!(capability.flags, CAP_FLAG_BYTECODE_CALLABLE);
                }
                CAP_NETWORK_UDP_WRITE_BYTES => {
                    found[18] = true;
                    assert_eq!(capability.name, "network.udp.write_bytes");
                    assert_eq!(capability.flags, CAP_FLAG_BYTECODE_CALLABLE);
                }
                CAP_NETWORK_UDP_READ_BYTES => {
                    found[19] = true;
                    assert_eq!(capability.name, "network.udp.read_bytes");
                    assert_eq!(capability.flags, CAP_FLAG_BYTECODE_CALLABLE);
                }
                CAP_NETWORK_UDP_AVAILABLE => {
                    found[9] = true;
                    assert_eq!(capability.name, "network.udp.available");
                    assert_eq!(capability.flags, CAP_FLAG_BYTECODE_CALLABLE);
                }
                CAP_NETWORK_UDP_CLOSE => {
                    found[10] = true;
                    assert_eq!(capability.name, "network.udp.close");
                    assert_eq!(capability.flags, CAP_FLAG_BYTECODE_CALLABLE);
                }
                CAP_NETWORK_WIFI_ASSOCIATE => {
                    found[11] = true;
                    assert_eq!(capability.name, "network.wifi.associate");
                    assert_eq!(capability.flags, CAP_FLAG_BYTECODE_CALLABLE);
                }
                CAP_NETWORK_WIFI_DISCONNECT => {
                    found[12] = true;
                    assert_eq!(capability.name, "network.wifi.disconnect");
                    assert_eq!(capability.flags, CAP_FLAG_BYTECODE_CALLABLE);
                }
                CAP_NETWORK_WIFI_STATUS => {
                    found[13] = true;
                    assert_eq!(capability.name, "network.wifi.status");
                    assert_eq!(capability.flags, CAP_FLAG_BYTECODE_CALLABLE);
                }
                CAP_NETWORK_DNS_RESOLVE => {
                    found[14] = true;
                    assert_eq!(capability.name, "network.dns.resolve");
                    assert_eq!(capability.flags, CAP_FLAG_BYTECODE_CALLABLE);
                }
                CAP_NETWORK_DNS_SET_SERVER => {
                    found[15] = true;
                    assert_eq!(capability.name, "network.dns.set_server");
                    assert_eq!(capability.flags, CAP_FLAG_BYTECODE_CALLABLE);
                }
                CAP_NETWORK_DNS_QUERY => {
                    found[16] = true;
                    assert_eq!(capability.name, "network.dns.query");
                    assert_eq!(capability.flags, CAP_FLAG_BYTECODE_CALLABLE);
                }
                CAP_NETWORK_DNS_RESPONSE_IPV4 => {
                    found[17] = true;
                    assert_eq!(capability.name, "network.dns.response_ipv4");
                    assert_eq!(capability.flags, CAP_FLAG_BYTECODE_CALLABLE);
                }
                CAP_NETWORK_DNS_EXCHANGE_UDP => {
                    found[20] = true;
                    assert_eq!(capability.name, "network.dns.exchange_udp");
                    assert_eq!(capability.flags, CAP_FLAG_BYTECODE_CALLABLE);
                }
                CAP_NETWORK_DNS_EXCHANGE_UDP_RETRY => {
                    found[21] = true;
                    assert_eq!(capability.name, "network.dns.exchange_udp_retry");
                    assert_eq!(capability.flags, CAP_FLAG_BYTECODE_CALLABLE);
                }
                CAP_NETWORK_DNS_EXCHANGE_UDP_FALLBACK => {
                    found[22] = true;
                    assert_eq!(capability.name, "network.dns.exchange_udp_fallback");
                    assert_eq!(capability.flags, CAP_FLAG_BYTECODE_CALLABLE);
                }
                _ => {}
            }
        }
        decoder.finish().unwrap();
        assert_eq!(found, [true; 23]);
    }

    #[test]
    fn bootloader_reboot_request_is_acked_before_runtime_reset() {
        let mut device = BoardVmDevice::new(
            DeviceDescriptor::blink_mvp("test-board", 0xB04D_1001),
            FakeHal::new().with_bootloader_reboot(),
        );
        let mut session = HostSession::new();
        let mut request = [0u8; 64];
        let mut device_payload = [0u8; 64];
        let mut response = [0u8; 96];

        let reboot = session.bootloader_reboot_frame(&mut request).unwrap();
        let response_len = handle(
            &mut device,
            &request[..reboot.len],
            &mut device_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();

        assert_eq!(frame.flags, FLAG_IS_RESPONSE);
        assert_eq!(frame.message_type, MessageType::BOOTLOADER_REBOOT);
        assert_eq!(frame.request_id, reboot.request_id);
        assert!(frame.payload.is_empty());
        assert!(device.take_bootloader_reboot_requested());
        assert!(!device.take_bootloader_reboot_requested());
    }

    #[test]
    fn bootloader_reboot_request_reports_unsupported_when_hal_cannot_reset() {
        let mut device = new_device();
        let mut session = HostSession::new();
        let mut request = [0u8; 64];
        let mut device_payload = [0u8; 64];
        let mut response = [0u8; 96];

        let reboot = session.bootloader_reboot_frame(&mut request).unwrap();
        let response_len = handle(
            &mut device,
            &request[..reboot.len],
            &mut device_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        let error = decode_error_payload(frame.payload).unwrap();

        assert_eq!(frame.message_type, MessageType::ERROR);
        assert_eq!(error.code, ERROR_UNSUPPORTED_MESSAGE);
        assert_eq!(error.message, "unsupported message");
        assert!(!device.take_bootloader_reboot_requested());
    }

    #[test]
    fn uploads_runs_and_stops_program_against_generic_hal() {
        let mut device = new_device();
        let mut session = HostSession::new();
        let mut module = [0u8; board_vm_host::BLINK_MODULE_LEN];
        let module_len = write_blink_module(BlinkProgram::onboard_led(), &mut module).unwrap();
        let module = &module[..module_len];
        let mut host_payload = [0u8; 128];
        let mut request = [0u8; 192];
        let mut device_payload = [0u8; 256];
        let mut response = [0u8; 320];

        let begin = session
            .program_begin_frame(DEFAULT_PROGRAM_ID, module, &mut host_payload, &mut request)
            .unwrap();
        let response_len = handle(
            &mut device,
            &request[..begin.len],
            &mut device_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        assert_eq!(frame.message_type, MessageType::PROGRAM_BEGIN);

        let chunk = session
            .program_chunk_frame(
                DEFAULT_PROGRAM_ID,
                0,
                module,
                &mut host_payload,
                &mut request,
            )
            .unwrap();
        let response_len = handle(
            &mut device,
            &request[..chunk.len],
            &mut device_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        assert_eq!(frame.message_type, MessageType::PROGRAM_CHUNK);

        let end = session
            .program_end_frame(DEFAULT_PROGRAM_ID, &mut host_payload, &mut request)
            .unwrap();
        let response_len = handle(
            &mut device,
            &request[..end.len],
            &mut device_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        assert_eq!(frame.message_type, MessageType::PROGRAM_END);
        assert_eq!(device.loaded_program_id(), Some(DEFAULT_PROGRAM_ID));

        let run = session
            .run_background_frame(DEFAULT_PROGRAM_ID, 100, &mut host_payload, &mut request)
            .unwrap();
        let response_len = handle(
            &mut device,
            &request[..run.len],
            &mut device_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        assert_eq!(frame.message_type, MessageType::RUN_REPORT);
        let (report, decoder) = decode_run_report_header(frame.payload).unwrap();
        decoder.finish().unwrap();
        assert_eq!(report.program_id, DEFAULT_PROGRAM_ID);
        assert_eq!(report.status, RunStatus::Running);
        assert_eq!(report.instructions_executed, BLINK_FIRST_SLICE);
        assert_eq!(report.open_handles, 1);
        assert_eq!(device.background_program_id(), Some(DEFAULT_PROGRAM_ID));
        let high = [
            Some(Event::GpioWrite {
                token: 1,
                level: Level::High,
            }),
            Some(Event::SleepMs(250)),
        ];
        let low = [
            Some(Event::GpioWrite {
                token: 1,
                level: Level::Low,
            }),
            Some(Event::SleepMs(250)),
        ];
        // The RUN's own slice: setup and the first half, to its sleep.
        assert_eq!(
            device.hal().events()[0],
            Some(Event::GpioOpen {
                pin: 13,
                mode: GpioMode::Output
            })
        );
        assert_eq!(&device.hal().events()[1..], &high);

        let poll = device.poll_background(100).unwrap().unwrap();
        assert_eq!(poll.program_id, DEFAULT_PROGRAM_ID);
        assert_eq!(poll.status, RunStatus::Running);
        // The caller asked for 100 instructions; a background slice has a
        // budget of 1 whatever is asked for. The second slice runs the
        // lap's other half and stops when its sleep returns: one sleep per
        // poll, never two.
        assert_eq!(poll.instructions_executed, BLINK_FIRST_SLICE + BLINK_HALF);
        assert_eq!(&device.hal().events()[3..], &low);

        // The third is the backward jump alone, which touches no hardware.
        let poll = device.poll_background(100).unwrap().unwrap();
        assert_eq!(
            poll.instructions_executed,
            BLINK_FIRST_SLICE + BLINK_HALF + BLINK_JUMP
        );
        assert_eq!(device.hal().events().len(), 5);

        // And the fourth is the next lap's first half.
        let poll = device.poll_background(100).unwrap().unwrap();
        assert_eq!(
            poll.instructions_executed,
            BLINK_FIRST_SLICE + BLINK_HALF + BLINK_JUMP + BLINK_HALF
        );
        assert_eq!(&device.hal().events()[5..], &high);

        let ping = session.ping_frame(&mut request).unwrap();
        let response_len = handle(
            &mut device,
            &request[..ping.len],
            &mut device_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        assert_eq!(frame.flags, FLAG_IS_RESPONSE);
        assert_eq!(frame.message_type, MessageType::PONG);
        assert_eq!(frame.request_id, ping.request_id);
        assert!(frame.payload.is_empty());

        let stop = session.stop_frame(&mut request).unwrap();
        let response_len = handle(
            &mut device,
            &request[..stop.len],
            &mut device_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        let (report, decoder) = decode_run_report_header(frame.payload).unwrap();
        decoder.finish().unwrap();
        assert_eq!(report.status, RunStatus::Stopped);
        assert_eq!(report.open_handles, 0);
        assert!(!device.is_background_running());
        assert_eq!(device.poll_background(100).unwrap(), None);
    }

    #[test]
    fn store_program_persists_loaded_module_through_hal() {
        let mut device = new_store_device();
        let mut session = HostSession::new();
        let mut module = [0u8; board_vm_host::BLINK_MODULE_LEN];
        let module_len = write_blink_module(BlinkProgram::onboard_led(), &mut module).unwrap();
        let module = &module[..module_len];
        let mut host_payload = [0u8; 128];
        let mut request = [0u8; 192];
        let mut device_payload = [0u8; 256];
        let mut response = [0u8; 320];

        let begin = session
            .program_begin_frame(DEFAULT_PROGRAM_ID, module, &mut host_payload, &mut request)
            .unwrap();
        handle(
            &mut device,
            &request[..begin.len],
            &mut device_payload,
            &mut response,
        );
        let chunk = session
            .program_chunk_frame(
                DEFAULT_PROGRAM_ID,
                0,
                module,
                &mut host_payload,
                &mut request,
            )
            .unwrap();
        handle(
            &mut device,
            &request[..chunk.len],
            &mut device_payload,
            &mut response,
        );
        let end = session
            .program_end_frame(DEFAULT_PROGRAM_ID, &mut host_payload, &mut request)
            .unwrap();
        handle(
            &mut device,
            &request[..end.len],
            &mut device_payload,
            &mut response,
        );

        let store = session
            .store_program_with_boot_policy_frame(
                DEFAULT_PROGRAM_ID,
                2,
                BOOT_RUN_AT_BOOT,
                &mut host_payload,
                &mut request,
            )
            .unwrap();
        let response_len = handle(
            &mut device,
            &request[..store.len],
            &mut device_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();

        assert_eq!(frame.flags, FLAG_IS_RESPONSE);
        assert_eq!(frame.message_type, MessageType::STORE_PROGRAM);
        assert_eq!(frame.request_id, store.request_id);
        assert!(frame.payload.is_empty());
        assert_eq!(
            device.hal().events().last(),
            Some(&Some(Event::StoreProgram {
                program_id: DEFAULT_PROGRAM_ID,
                slot: 2,
                boot_policy: BOOT_RUN_AT_BOOT,
                module_len,
                first_byte: module[0],
                last_byte: module[module.len() - 1],
            }))
        );
    }

    #[test]
    fn store_program_reports_unsupported_when_descriptor_disables_it() {
        let mut device = new_device();
        let mut session = HostSession::new();
        let mut request = [0u8; 64];
        let mut device_payload = [0u8; 64];
        let mut response = [0u8; 96];

        let store = session
            .store_program_frame(DEFAULT_PROGRAM_ID, 0, &mut device_payload, &mut request)
            .unwrap();
        let response_len = handle(
            &mut device,
            &request[..store.len],
            &mut device_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        let error = decode_error_payload(frame.payload).unwrap();

        assert_eq!(frame.message_type, MessageType::ERROR);
        assert_eq!(error.code, ERROR_UNSUPPORTED_MESSAGE);
        assert_eq!(error.message, "unsupported message");
    }

    #[test]
    fn run_report_encodes_return_value_for_halting_module() {
        let mut device = new_device();
        let mut session = HostSession::new();
        let mut module = [0u8; board_vm_host::TIME_NOW_MODULE_LEN];
        let module_len = write_time_now_module(TimeNowProgram::new(), &mut module).unwrap();
        let module = &module[..module_len];
        let mut host_payload = [0u8; 128];
        let mut request = [0u8; 192];
        let mut device_payload = [0u8; 256];
        let mut response = [0u8; 320];

        let begin = session
            .program_begin_frame(DEFAULT_PROGRAM_ID, module, &mut host_payload, &mut request)
            .unwrap();
        handle(
            &mut device,
            &request[..begin.len],
            &mut device_payload,
            &mut response,
        );
        let chunk = session
            .program_chunk_frame(
                DEFAULT_PROGRAM_ID,
                0,
                module,
                &mut host_payload,
                &mut request,
            )
            .unwrap();
        handle(
            &mut device,
            &request[..chunk.len],
            &mut device_payload,
            &mut response,
        );
        let end = session
            .program_end_frame(DEFAULT_PROGRAM_ID, &mut host_payload, &mut request)
            .unwrap();
        handle(
            &mut device,
            &request[..end.len],
            &mut device_payload,
            &mut response,
        );

        let run = session
            .run_background_frame(DEFAULT_PROGRAM_ID, 10, &mut host_payload, &mut request)
            .unwrap();
        let response_len = handle(
            &mut device,
            &request[..run.len],
            &mut device_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        let (report, mut decoder) = decode_run_report_header(frame.payload).unwrap();
        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.return_count, 1);
        assert_eq!(decoder.read_value().unwrap(), Value::U32(0));
        decoder.finish().unwrap();
    }

    #[test]
    fn run_report_encodes_bytes_return_value() {
        let mut device = new_device();
        let mut session = HostSession::new();
        let code = [0x16, 0x00, 0x00, 0x03, 0x50];
        let const_pool = [0xCA, 0xFE, 0x42];
        let mut module = [0u8; 32];
        let module_len = write_module(
            ModuleSpec::new(0, 1, &code).const_pool(&const_pool),
            &mut module,
        )
        .unwrap();
        let module = &module[..module_len];
        let mut host_payload = [0u8; 128];
        let mut request = [0u8; 192];
        let mut device_payload = [0u8; 256];
        let mut response = [0u8; 320];

        let begin = session
            .program_begin_frame(DEFAULT_PROGRAM_ID, module, &mut host_payload, &mut request)
            .unwrap();
        handle(
            &mut device,
            &request[..begin.len],
            &mut device_payload,
            &mut response,
        );
        let chunk = session
            .program_chunk_frame(
                DEFAULT_PROGRAM_ID,
                0,
                module,
                &mut host_payload,
                &mut request,
            )
            .unwrap();
        handle(
            &mut device,
            &request[..chunk.len],
            &mut device_payload,
            &mut response,
        );
        let end = session
            .program_end_frame(DEFAULT_PROGRAM_ID, &mut host_payload, &mut request)
            .unwrap();
        handle(
            &mut device,
            &request[..end.len],
            &mut device_payload,
            &mut response,
        );

        let run = session
            .run_background_frame(DEFAULT_PROGRAM_ID, 10, &mut host_payload, &mut request)
            .unwrap();
        let response_len = handle(
            &mut device,
            &request[..run.len],
            &mut device_payload,
            &mut response,
        );
        let frame = decode_frame(&response[..response_len]).unwrap();
        let (report, mut decoder) = decode_run_report_header(frame.payload).unwrap();
        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.return_count, 1);
        assert_eq!(
            decoder.read_value().unwrap(),
            Value::Bytes(&[0xCA, 0xFE, 0x42])
        );
        decoder.finish().unwrap();
    }

    #[test]
    fn rejects_programs_not_supported_by_hal_capabilities() {
        let mut device = BoardVmDevice::new(
            DeviceDescriptor::blink_mvp("limited-board", 1),
            SharedFake::<FakeHalModel, BARE_BOARD>::of_set(FakeHal::fresh_model()),
        );
        let mut session = HostSession::new();
        let mut module = [0u8; board_vm_host::BLINK_MODULE_LEN];
        let module_len = write_blink_module(BlinkProgram::onboard_led(), &mut module).unwrap();
        let module = &module[..module_len];
        let mut host_payload = [0u8; 128];
        let mut request = [0u8; 192];
        let mut device_payload = [0u8; 256];
        let mut response = [0u8; 320];

        let begin = session
            .program_begin_frame(DEFAULT_PROGRAM_ID, module, &mut host_payload, &mut request)
            .unwrap();
        handle(
            &mut device,
            &request[..begin.len],
            &mut device_payload,
            &mut response,
        );
        let chunk = session
            .program_chunk_frame(
                DEFAULT_PROGRAM_ID,
                0,
                module,
                &mut host_payload,
                &mut request,
            )
            .unwrap();
        handle(
            &mut device,
            &request[..chunk.len],
            &mut device_payload,
            &mut response,
        );
        let end = session
            .program_end_frame(DEFAULT_PROGRAM_ID, &mut host_payload, &mut request)
            .unwrap();
        let response_len = handle(
            &mut device,
            &request[..end.len],
            &mut device_payload,
            &mut response,
        );

        let frame = decode_frame(&response[..response_len]).unwrap();
        assert_eq!(frame.message_type, MessageType::ERROR);
        let error = decode_error_payload(frame.payload).unwrap();
        assert_eq!(error.code, ERROR_INVALID_BYTECODE);
        assert_eq!(error.message, "capability not callable on this board");
    }

    fn ping_fixture_row(case: &str) -> Vec<&'static str> {
        const TSV: &str =
            include_str!("../../../../fixtures/board-vm/protocol/v1/ping-session.tsv");
        TSV.lines()
            .skip(1)
            .map(|line| line.split('\t').collect::<Vec<_>>())
            .find(|columns| columns[0] == case)
            .expect("fixture case exists")
    }

    fn ping_hex(value: &str) -> Vec<u8> {
        if value == "-" || value.is_empty() {
            return Vec::new();
        }
        let (pairs, remainder) = value.as_bytes().as_chunks::<2>();
        assert!(remainder.is_empty(), "odd-length fixture hex");
        pairs
            .iter()
            .map(|pair| {
                let digit = |b: u8| match b {
                    b'0'..=b'9' => b - b'0',
                    b'a'..=b'f' => b - b'a' + 10,
                    b'A'..=b'F' => b - b'A' + 10,
                    _ => panic!("non-hex fixture byte"),
                };
                digit(pair[0]) << 4 | digit(pair[1])
            })
            .collect()
    }

    fn ping_load_idle_program(device: &mut Device) {
        const HALT: &[u8] = b"BVM1\x01\0\x01\0\x01\0\0";
        device.program[..HALT.len()].copy_from_slice(HALT);
        device.program_len = HALT.len();
        device.program_id = 0x1234;
    }

    fn ping_hal_snapshot(hal: &FakeHal) -> FakeHal {
        hal.clone()
    }

    #[test]
    fn ping_session_fixture_drives_device_wire_endpoint_and_state_controls() {
        for case in [
            "legacy_empty",
            "nonce_nonzero",
            "nonce_zero",
            "invalid_len_1",
            "invalid_len_2",
            "invalid_len_3",
            "invalid_len_5",
            "zero_id_invalid_payload",
            "response_flag_invalid_payload",
        ] {
            let row = ping_fixture_row(case);
            assert_eq!(row.len(), 16, "{case}: fixture column count");
            assert_eq!(row[1], "device+loopback", "{case}: endpoint");
            let request = ping_hex(row[3]);
            let mut device = new_device();
            ping_load_idle_program(&mut device);
            let program_before = device.program;
            let program_len_before = device.program_len;
            let program_id_before = device.program_id;
            let hal_before = ping_hal_snapshot(device.hal());
            let stream = ScriptedByteStream::<1024, 512>::with_read(&request);
            let mut endpoint: DeviceStreamEndpoint<_, 1024, 512, 256> =
                DeviceStreamEndpoint::new(stream);
            let served = endpoint.serve_one(&mut device);
            if row[4].is_empty() {
                assert!(
                    served.is_err(),
                    "{case}: envelope rejection must not respond"
                );
                assert!(
                    endpoint.inner().written().is_empty(),
                    "{case}: no response bytes"
                );
            } else {
                served.expect("admitted PING response");
                assert_eq!(
                    endpoint.inner().written(),
                    ping_hex(row[8]).as_slice(),
                    "{case}: literal response wire"
                );
                let mut raw = [0u8; 512];
                let raw_len = decode_wire_frame(endpoint.inner().written(), &mut raw).unwrap();
                let response = decode_frame(&raw[..raw_len]).unwrap();
                assert_eq!(response.request_id, 0x2140, "{case}: response id");
                if row[4] == "PONG" {
                    assert_eq!(response.flags, 0x02, "{case}: PONG flags");
                    assert_eq!(response.message_type, MessageType::PONG, "{case}: type");
                    assert_eq!(
                        response.payload,
                        ping_hex(row[7]).as_slice(),
                        "{case}: PONG payload"
                    );
                } else {
                    assert_eq!(response.flags, 0x06, "{case}: ERROR flags");
                    assert_eq!(response.message_type, MessageType::ERROR, "{case}: type");
                    let error = decode_error_payload(response.payload).unwrap();
                    assert_eq!(error.request_id, 0x2140, "{case}: inner id");
                    assert_eq!(error.code, ERROR_INVALID_FRAME, "{case}: code");
                    assert_eq!(error.program_id, NO_PROGRAM_ID, "{case}: program sentinel");
                    assert_eq!(
                        error.bytecode_offset, NO_BYTECODE_OFFSET,
                        "{case}: offset sentinel"
                    );
                    assert_eq!(error.message, "invalid frame", "{case}: error text");
                }
            }
            assert_eq!(
                device.program, program_before,
                "{case}: complete program buffer"
            );
            assert_eq!(
                device.program_len, program_len_before,
                "{case}: program length"
            );
            assert_eq!(device.program_id, program_id_before, "{case}: program id");
            assert_eq!(
                ping_hal_snapshot(device.hal()),
                hal_before,
                "{case}: full test HAL state"
            );
        }
    }

    #[test]
    fn device_ping_admitted_lengths_are_exactly_empty_or_four() {
        let mut device = new_device();
        ping_load_idle_program(&mut device);
        let program_before = device.program;
        let program_len_before = device.program_len;
        let hal_before = ping_hal_snapshot(device.hal());
        for len in 0..=256 {
            let payload: Vec<u8> = (0..len).map(|i| 0xA0u8.wrapping_add(i as u8)).collect();
            let mut request = [0u8; 512];
            let request_len = encode_frame(
                &Frame {
                    flags: 0x01,
                    message_type: MessageType::PING,
                    request_id: 0x2140,
                    payload: &payload,
                },
                &mut request,
            )
            .unwrap();
            let mut payload_out = [0u8; 512];
            let mut response = [0u8; 768];
            let response_len = device
                .handle_raw_frame(&request[..request_len], &mut payload_out, &mut response)
                .unwrap();
            let frame = decode_frame(&response[..response_len]).unwrap();
            if len == 0 || len == 4 {
                assert_eq!(
                    frame.message_type,
                    MessageType::PONG,
                    "payload length {len}: expected PONG"
                );
                assert_eq!(frame.flags, 0x02);
                assert_eq!(frame.payload, payload.as_slice());
            } else {
                assert_eq!(
                    frame.message_type,
                    MessageType::ERROR,
                    "payload length {len}: expected ERROR"
                );
                assert_eq!(frame.flags, 0x06);
                let error = decode_error_payload(frame.payload).unwrap();
                assert_eq!(error.code, ERROR_INVALID_FRAME);
                assert_eq!(error.program_id, NO_PROGRAM_ID);
                assert_eq!(error.bytecode_offset, NO_BYTECODE_OFFSET);
                assert_eq!(error.message, "invalid frame");
            }
            assert_eq!(device.program, program_before);
            assert_eq!(device.program_len, program_len_before);
            assert_eq!(device.program_id, 0x1234);
            assert_eq!(ping_hal_snapshot(device.hal()), hal_before);
        }
        let mut nonce = [0x12, 0x34, 0x56, 0x78];
        for position in 0..4 {
            for value in u8::MIN..=u8::MAX {
                nonce[position] = value;
                let mut request = [0u8; 128];
                let request_len = encode_frame(
                    &Frame {
                        flags: 0x01,
                        message_type: MessageType::PING,
                        request_id: 0x2140,
                        payload: &nonce,
                    },
                    &mut request,
                )
                .unwrap();
                let mut payload_out = [0u8; 128];
                let mut response = [0u8; 192];
                let response_len = device
                    .handle_raw_frame(&request[..request_len], &mut payload_out, &mut response)
                    .unwrap();
                let frame = decode_frame(&response[..response_len]).unwrap();
                assert_eq!(frame.message_type, MessageType::PONG);
                assert_eq!(frame.flags, 0x02);
                assert_eq!(frame.payload, nonce.as_slice());
                assert_eq!(device.program, program_before);
                assert_eq!(device.program_len, program_len_before);
                assert_eq!(device.program_id, 0x1234);
                assert_eq!(ping_hal_snapshot(device.hal()), hal_before);
            }
            nonce[position] = [0x12, 0x34, 0x56, 0x78][position];
        }
    }
}
