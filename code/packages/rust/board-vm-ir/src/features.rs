//! The feature registry: which features a board can have, which one each
//! call needs, and how a board says which it has
//! ([BVM22](../../../../specs/BVM22-static-capability-tables.md), section 1).
//!
//! # The idea
//!
//! Whether a board has I²C is decided when its firmware is built and never
//! changes while it runs. So a board does not need to describe itself with
//! names and tables: one bit per feature is enough, and bit `n` means the
//! same feature on every board.
//!
//! ```text
//!   bit    63 ......... 21   20 ... 6   5    4     3     2 1 0
//!   means  free              ...        pwm  time  gpio  ...
//! ```
//!
//! Admitting a program is then a subset test. Think of a recipe and a
//! kitchen: the recipe lists the appliances it needs, the kitchen lists the
//! ones it has, and you may cook only if nothing on the first list is missing
//! from the second.
//!
//! ```text
//!   program calls gpio.write, i2c.open   needs  {gpio, i2c}
//!   board's set                          has    {live_vm, gpio, time}
//!   i2c is missing                       =>     refused before upload
//! ```
//!
//! ```
//! use board_vm_ir::features::{call_feature, Feature, FeatureSet};
//! use board_vm_ir::{CAP_GPIO_WRITE, CAP_I2C_OPEN};
//!
//! // A live VM, GPIO and time, as it arrives from a board.
//! let set = FeatureSet::decode(&[0x01, 0x19, 0, 0, 0, 0, 0, 0, 0])?;
//! assert!(set.contains(Feature::Gpio));
//! assert!(set.supports_call(CAP_GPIO_WRITE));
//! assert_eq!(call_feature(CAP_I2C_OPEN), Some(Feature::I2c));
//! assert!(!set.supports_call(CAP_I2C_OPEN)); // this board has no I2C
//! # Ok::<(), board_vm_ir::features::FeatureSetError>(())
//! ```
//!
//! This module holds the three parts of that: the [`Feature`] registry,
//! [`call_feature`] (the call-to-bit map), and [`FeatureSet`] with its wire
//! codec. Nothing here is used by the validator or the protocol yet; that is
//! the next migration step (BVM22, section 6).

use crate::*;

/// Builds [`Feature`], [`Feature::ALL`] and [`Feature::name`] from one table,
/// so the three cannot disagree. Two rows with one bit number do not compile
/// (an enum cannot repeat a discriminant), so a bit cannot be used twice.
macro_rules! feature_registry {
    ($($(#[$doc:meta])* $bit:literal $variant:ident $name:literal;)*) => {
        /// One feature a board has or does not have. The discriminant is the
        /// bit number.
        ///
        /// The registry is **append-only**: a bit is never reused and never
        /// renamed, because a host built today must still understand a board
        /// built years ago. A feature that goes away keeps its row, marked
        /// retired, and no board sets it. (No feature is retired yet.) A new
        /// feature takes the next free bit, and adds its line to the
        /// checked-in snapshot `tests/feature_registry.snapshot` and its row
        /// to BVM22's table; tests compare all three.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        #[repr(u8)]
        pub enum Feature {
            $($(#[$doc])* $variant = $bit,)*
        }

        impl Feature {
            /// Every registered feature, in bit order.
            pub const ALL: &'static [Feature] = &[$(Feature::$variant),*];

            /// The registry's name for the feature, for diagnostics. Names are
            /// for people: they never go on the wire.
            pub const fn name(self) -> &'static str {
                match self {
                    $(Feature::$variant => $name,)*
                }
            }
        }
    };
}

feature_registry! {
    /// Accepts uploads and runs them. Clear means an ejected-only board.
    0 LiveVm "live_vm";
    /// Stores programs and runs them, including boot autorun.
    1 StoredPrograms "stored_programs";
    /// Accepts more than one request in flight.
    2 Pipelining "pipelining";
    /// Runs digital GPIO.
    3 Gpio "gpio";
    /// Runs sleep and the millisecond clock.
    4 Time "time";
    /// Runs PWM output.
    5 Pwm "pwm";
    /// Runs analog input.
    6 Adc "adc";
    /// Runs analog output.
    7 Dac "dac";
    /// Runs I²C.
    8 I2c "i2c";
    /// Runs SPI.
    9 Spi "spi";
    /// Runs a program-owned UART.
    10 Uart "uart";
    /// Runs CAN.
    11 Can "can";
    /// Runs the real-time clock.
    12 Rtc "rtc";
    /// Runs the watchdog.
    13 Watchdog "watchdog";
    /// Runs nonvolatile data storage.
    14 Storage "storage";
    /// Runs the LED matrix.
    15 LedMatrix "led_matrix";
    /// Runs Wi-Fi association.
    16 Wifi "wifi";
    /// Runs TCP sockets.
    17 Tcp "tcp";
    /// Runs UDP sockets.
    18 Udp "udp";
    /// Runs DNS resolution.
    19 Dns "dns";
    /// Runs pin interrupts. No call or HAL trait exists yet, so no board can
    /// set it.
    20 PinInterrupts "pin_interrupts";
}

// A set is 64 bits, so a bit number of 64 or more would not fit. Checked when
// the crate is compiled, not when it runs.
const _: () = {
    let mut index = 0;
    while index < Feature::ALL.len() {
        assert!((Feature::ALL[index] as u8) < 64);
        index += 1;
    }
};

/// The feature a call needs, or `None` if no board may ever run it.
///
/// Every `CAP_*` call id has exactly one arm. An id with no arm (a gap such
/// as `0x05`, or an id the code does not define yet) needs no bit and is
/// refused on every board, so forgetting a new call here fails closed: the
/// call is refused, not admitted.
///
/// The three `dns.exchange_udp*` calls send over a UDP socket but need only
/// `dns`, because a board with `dns` must also have `udp`. That rule among
/// bits is asserted where a board's set is built (migration step 3), not
/// here.
pub const fn call_feature(capability_id: u16) -> Option<Feature> {
    Some(match capability_id {
        CAP_GPIO_OPEN | CAP_GPIO_WRITE | CAP_GPIO_READ | CAP_GPIO_CLOSE => Feature::Gpio,
        CAP_TIME_SLEEP_MS | CAP_TIME_NOW_MS => Feature::Time,
        CAP_PWM_WRITE => Feature::Pwm,
        CAP_ADC_READ => Feature::Adc,
        CAP_DAC_WRITE_U12 => Feature::Dac,
        CAP_I2C_OPEN | CAP_I2C_WRITE_U8 | CAP_I2C_READ_U8 | CAP_I2C_WRITE | CAP_I2C_READ
        | CAP_I2C_TRANSFER => Feature::I2c,
        CAP_SPI_OPEN | CAP_SPI_TRANSFER => Feature::Spi,
        CAP_UART_OPEN | CAP_UART_WRITE | CAP_UART_READ => Feature::Uart,
        CAP_CAN_OPEN | CAP_CAN_WRITE | CAP_CAN_READ => Feature::Can,
        CAP_RTC_NOW | CAP_RTC_SET => Feature::Rtc,
        CAP_WATCHDOG_CONFIGURE | CAP_WATCHDOG_KICK => Feature::Watchdog,
        CAP_STORAGE_WRITE | CAP_STORAGE_READ | CAP_STORAGE_SIZE => Feature::Storage,
        CAP_LED_MATRIX_FRAME => Feature::LedMatrix,
        CAP_NETWORK_WIFI_ASSOCIATE | CAP_NETWORK_WIFI_DISCONNECT | CAP_NETWORK_WIFI_STATUS => {
            Feature::Wifi
        }
        CAP_NETWORK_TCP_OPEN
        | CAP_NETWORK_TCP_WRITE
        | CAP_NETWORK_TCP_READ
        | CAP_NETWORK_TCP_CLOSE
        | CAP_NETWORK_TCP_CONNECTED
        | CAP_NETWORK_TCP_AVAILABLE => Feature::Tcp,
        CAP_NETWORK_UDP_OPEN
        | CAP_NETWORK_UDP_WRITE
        | CAP_NETWORK_UDP_READ
        | CAP_NETWORK_UDP_CLOSE
        | CAP_NETWORK_UDP_AVAILABLE
        | CAP_NETWORK_UDP_WRITE_BYTES
        | CAP_NETWORK_UDP_READ_BYTES => Feature::Udp,
        CAP_NETWORK_DNS_RESOLVE
        | CAP_NETWORK_DNS_SET_SERVER
        | CAP_NETWORK_DNS_QUERY
        | CAP_NETWORK_DNS_RESPONSE_IPV4
        | CAP_NETWORK_DNS_EXCHANGE_UDP
        | CAP_NETWORK_DNS_EXCHANGE_UDP_RETRY
        | CAP_NETWORK_DNS_EXCHANGE_UDP_FALLBACK => Feature::Dns,
        _ => return None,
    })
}

/// The number of 64-bit words this code sends. Every V1 board sends one.
const WORDS_SENT: u8 = 1;

/// Bytes in one word of the set.
const WORD_BYTES: usize = 8;

/// The length of an encoded set as this code writes it: the word count and
/// one word.
pub const ENCODED_FEATURE_SET_LEN: usize = 1 + WORDS_SENT as usize * WORD_BYTES;

/// The set of features one board has: 64 bits, bit `n` being the [`Feature`]
/// with discriminant `n`.
///
/// # Bits this code does not know
///
/// A newer board may set a bit that was registered after this host was
/// built. Such a bit never has an effect: every question is asked about a
/// registered [`Feature`], so it can neither admit a call nor get a board
/// refused. Whether it *survives* depends on where it is:
///
/// | bit | decoding | decoding, then encoding |
/// | --- | --- | --- |
/// | 21 to 63 (first word) | kept in the set | kept |
/// | 64 and up (later words, `n > 1`) | dropped | lost, and `n` becomes 1 |
///
/// So anything that relays a `HELLO_ACK` (a bridge, a proxy, a recorder)
/// must pass the bytes it received on, and never decode and re-encode them.
///
/// # On the wire
///
/// ```text
///   feature_words: u8            n, the number of 64-bit words
///   feature_bytes: u8[8 * n]     bit k is bit (k mod 8) of byte (k div 8)
/// ```
///
/// which is the same as `n` little-endian `u64` words. A board with a live
/// VM, GPIO and time sets bits 0, 3 and 4 (`0b1_1001 = 0x19`) and sends:
///
/// ```text
///   01 19 00 00 00 00 00 00 00
/// ```
///
/// | `n` | meaning |
/// | --- | --- |
/// | 0 | no features |
/// | 1 | what every V1 board sends |
/// | 2..=255 | a later board; words after the first are dropped |
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FeatureSet(u64);

/// Why bytes are not an encoded feature set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeatureSetError {
    /// There is not even the word-count byte.
    MissingWordCount,
    /// The word count asks for more bytes than follow it.
    Truncated {
        /// Set bytes the word count asks for.
        needed: usize,
        /// Bytes that actually follow the word count.
        available: usize,
    },
    /// Bytes are left over after the set. Only [`FeatureSet::decode`] reports
    /// this; [`FeatureSet::decode_prefix`] hands them back.
    TrailingBytes {
        /// How many bytes are left over.
        extra: usize,
    },
}

impl FeatureSet {
    /// The set whose bit `n` is bit `n` of `bits`.
    ///
    /// Hidden from the documentation because it is not for application code:
    /// it exists for the `features!` macro (migration step 3) and the codec
    /// below. A board's set must describe what its firmware was built with,
    /// not what some caller would like it to have.
    #[doc(hidden)]
    pub const fn from_bits(bits: u64) -> Self {
        Self(bits)
    }

    /// All 64 bits of the set, unregistered bits 21 to 63 included.
    pub const fn bits(self) -> u64 {
        self.0
    }

    /// Whether the board has `feature`.
    pub const fn contains(self, feature: Feature) -> bool {
        self.0 & (1 << feature as u8) != 0
    }

    /// Whether a board with this set may run the call: the call has a feature
    /// ([`call_feature`]) *and* that feature's bit is set. A call with no
    /// feature is refused whatever the set says.
    pub const fn supports_call(self, capability_id: u16) -> bool {
        match call_feature(capability_id) {
            Some(feature) => self.contains(feature),
            None => false,
        }
    }

    /// The wire form: a word count of 1, then the word, least significant
    /// byte first.
    pub const fn encode(self) -> [u8; ENCODED_FEATURE_SET_LEN] {
        let word = self.0.to_le_bytes();
        let mut out = [0; ENCODED_FEATURE_SET_LEN];
        out[0] = WORDS_SENT;
        let mut index = 0;
        while index < WORD_BYTES {
            out[1 + index] = word[index];
            index += 1;
        }
        out
    }

    /// Reads a set from the front of `bytes`, returning it and what follows
    /// it. This is the form for a set inside a larger message, such as
    /// `HELLO_ACK`, where more fields come after.
    ///
    /// The word count is taken at its word: all `8 * n` bytes must be there,
    /// even the ones this code does not use, or the set is refused.
    pub fn decode_prefix(bytes: &[u8]) -> Result<(Self, &[u8]), FeatureSetError> {
        let Some((&words, rest)) = bytes.split_first() else {
            return Err(FeatureSetError::MissingWordCount);
        };
        // At most 255 * 8 = 2040, so this cannot overflow even a 16-bit usize.
        let needed = words as usize * WORD_BYTES;
        if rest.len() < needed {
            return Err(FeatureSetError::Truncated {
                needed,
                available: rest.len(),
            });
        }
        let (set, tail) = rest.split_at(needed);
        // With n = 0 there is no first word, and every bit stays clear.
        let mut first = [0; WORD_BYTES];
        if let Some(word) = set.get(..WORD_BYTES) {
            first.copy_from_slice(word);
        }
        Ok((Self::from_bits(u64::from_le_bytes(first)), tail))
    }

    /// Reads a set that must be the whole of `bytes`.
    pub fn decode(bytes: &[u8]) -> Result<Self, FeatureSetError> {
        let (set, tail) = Self::decode_prefix(bytes)?;
        if tail.is_empty() {
            Ok(set)
        } else {
            Err(FeatureSetError::TrailingBytes { extra: tail.len() })
        }
    }
}
