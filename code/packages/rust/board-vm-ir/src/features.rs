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
//!   bit    63 ......... 24   23 ... 6   5    4     3     2 1 0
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
//! codec. The validator takes a [`FeatureSet`] and refuses a call whose bit is
//! clear ([`FeatureSet::supports_call`]); the protocol does not carry the set
//! yet (BVM22a, step 3.4).

use crate::*;
use core::fmt;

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
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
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
    /// Advances a run while no request is in flight (BVM27 2.7). Set from the
    /// port's `PORT_LIMITS.background_runs`.
    21 BackgroundRuns "background_runs";
    /// Holds resources that outlive the program that opened them (BVM26).
    /// Reserved: not specified yet, and no board sets it.
    22 HeldResources "held_resources";
    /// Releases its outputs when the link goes quiet (BVM26). Reserved: not
    /// specified yet, and no board sets it.
    23 LinkLossRelease "link_loss_release";
}

impl Feature {
    /// The feature with bit number `bit`, or `None` if that bit is not
    /// registered.
    pub const fn from_bit(bit: u8) -> Option<Feature> {
        let mut index = 0;
        while index < Feature::ALL.len() {
            if Feature::ALL[index] as u8 == bit {
                return Some(Feature::ALL[index]);
            }
            index += 1;
        }
        None
    }

    /// The feature the registry calls `name`, spelled exactly, or `None`.
    pub fn from_name(name: &str) -> Option<Feature> {
        Self::ALL
            .iter()
            .copied()
            .find(|feature| feature.name() == name)
    }

    /// The 64-bit word with only this feature's bit set.
    pub const fn mask(self) -> u64 {
        1 << self as u8
    }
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

/// One row of [`CALL_FEATURES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CallFeature {
    /// The call id in the bytecode.
    pub id: u16,
    /// The name of the id's constant in this crate, such as `CAP_GPIO_OPEN`.
    pub name: &'static str,
    /// The feature a board needs to run the call.
    pub feature: Feature,
}

/// Builds [`CALL_FEATURES`] and [`call_feature`] from one table, so the list
/// that is exported and the lookup that is run cannot differ.
macro_rules! call_table {
    ($($feature:ident: $($call:ident)+;)*) => {
        /// Every call id that some board may run, with the feature it needs,
        /// in the order of BVM22's call table. This is the table to export to
        /// hosts written in other languages (migration step 4).
        pub const CALL_FEATURES: &[CallFeature] = &[$($(CallFeature {
            id: $call,
            name: stringify!($call),
            feature: Feature::$feature,
        },)+)*];

        /// The feature a call needs, or `None` if no board may ever run it.
        ///
        /// Every `CAP_*` call id has exactly one entry. An id with no entry (a
        /// gap such as `0x05`, or an id the code does not define yet) needs no
        /// bit and is refused on every board, so forgetting a new call here
        /// fails closed: the call is refused, not admitted.
        ///
        /// The three `dns.exchange_udp*` calls send over a UDP socket but need
        /// only `dns`, because a board with `dns` must also have `udp`
        /// ([`FeatureRule::DnsRequiresUdp`]). That rule is asserted where a
        /// board's set is built (migration step 3), not here.
        pub const fn call_feature(capability_id: u16) -> Option<Feature> {
            Some(match capability_id {
                $($($call)|+ => Feature::$feature,)*
                _ => return None,
            })
        }
    };
}

call_table! {
    Gpio: CAP_GPIO_OPEN CAP_GPIO_WRITE CAP_GPIO_READ CAP_GPIO_CLOSE;
    Time: CAP_TIME_SLEEP_MS CAP_TIME_NOW_MS;
    Pwm: CAP_PWM_WRITE;
    Adc: CAP_ADC_READ;
    Dac: CAP_DAC_WRITE_U12;
    I2c: CAP_I2C_OPEN CAP_I2C_WRITE_U8 CAP_I2C_READ_U8 CAP_I2C_WRITE CAP_I2C_READ CAP_I2C_TRANSFER;
    Spi: CAP_SPI_OPEN CAP_SPI_TRANSFER;
    Uart: CAP_UART_OPEN CAP_UART_WRITE CAP_UART_READ;
    Can: CAP_CAN_OPEN CAP_CAN_WRITE CAP_CAN_READ;
    Rtc: CAP_RTC_NOW CAP_RTC_SET;
    Watchdog: CAP_WATCHDOG_CONFIGURE CAP_WATCHDOG_KICK;
    Storage: CAP_STORAGE_WRITE CAP_STORAGE_READ CAP_STORAGE_SIZE;
    LedMatrix: CAP_LED_MATRIX_FRAME;
    Wifi: CAP_NETWORK_WIFI_ASSOCIATE CAP_NETWORK_WIFI_DISCONNECT CAP_NETWORK_WIFI_STATUS;
    Tcp: CAP_NETWORK_TCP_OPEN CAP_NETWORK_TCP_WRITE CAP_NETWORK_TCP_READ CAP_NETWORK_TCP_CLOSE
        CAP_NETWORK_TCP_CONNECTED CAP_NETWORK_TCP_AVAILABLE;
    Udp: CAP_NETWORK_UDP_OPEN CAP_NETWORK_UDP_WRITE CAP_NETWORK_UDP_READ CAP_NETWORK_UDP_CLOSE
        CAP_NETWORK_UDP_AVAILABLE CAP_NETWORK_UDP_WRITE_BYTES CAP_NETWORK_UDP_READ_BYTES;
    Dns: CAP_NETWORK_DNS_RESOLVE CAP_NETWORK_DNS_SET_SERVER CAP_NETWORK_DNS_QUERY
        CAP_NETWORK_DNS_RESPONSE_IPV4 CAP_NETWORK_DNS_EXCHANGE_UDP
        CAP_NETWORK_DNS_EXCHANGE_UDP_RETRY CAP_NETWORK_DNS_EXCHANGE_UDP_FALLBACK;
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
/// | 24 to 63 (first word) | kept in the set | kept |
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
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FeatureSet(u64);

/// What a port knows about itself that no bit records, and that some rule
/// needs.
///
/// There is deliberately no `Default`: for two of these facts `false` is the
/// permissive answer, so a port has to state each one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PortFacts {
    /// The port can tell a watchdog reset from any other, and keeps that in
    /// storage that survives every reset (`WATCHDOG_LATCH`).
    pub watchdog_latch: bool,
    /// The image runs a stored program at boot.
    pub boot_autorun: bool,
    /// The image owns a watchdog for its own halt (`image_watchdog_ms > 0`)
    /// and the program's watchdog calls would use that same timer. One timer
    /// cannot serve both: the firmware loop feeds the first, the program the
    /// second.
    pub image_watchdog_shares_program_timer: bool,
}

/// A rule about which bits a firmware image may set (BVM22, section 1). An
/// image whose set breaks one must not build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeatureRule {
    /// A program reaches a storage slot only through an upload.
    StoredProgramsRequiresLiveVm,
    /// The `dns.exchange_udp*` calls use a UDP socket.
    DnsRequiresUdp,
    /// A stored program that arms a watchdog must not be started again after
    /// the watchdog resets the board, so the port has to be able to latch
    /// that fact across resets.
    WatchdogWithStoredProgramsRequiresLatch,
    /// A program started at boot is a run with no request in flight.
    BootAutorunRequiresBackgroundRuns,
    /// The image's own watchdog and the program's need separate timers.
    WatchdogSharesImageTimer,
    /// The feature has no HAL trait, or is not specified yet, so no board can
    /// offer it.
    ReservedFeature(Feature),
    /// A bit no registry row names (24 to 63 today). Firmware must not set it:
    /// a later registry would give it a meaning this image never had. Carries
    /// the lowest such bit.
    UnregisteredBit(u8),
}

impl FeatureRule {
    /// The rule in words. `const`, so that a compile-time assertion can use
    /// it as its message.
    pub const fn message(self) -> &'static str {
        match self {
            Self::StoredProgramsRequiresLiveVm => "stored_programs requires live_vm",
            Self::DnsRequiresUdp => "dns requires udp",
            Self::WatchdogWithStoredProgramsRequiresLatch => {
                "watchdog with stored_programs requires the port's watchdog latch"
            }
            Self::BootAutorunRequiresBackgroundRuns => {
                "stored_programs with boot autorun requires background_runs"
            }
            Self::WatchdogSharesImageTimer => {
                "watchdog needs a timer the image's own watchdog does not use"
            }
            Self::ReservedFeature(Feature::PinInterrupts) => "pin_interrupts is reserved",
            Self::ReservedFeature(Feature::HeldResources) => "held_resources is reserved",
            Self::ReservedFeature(Feature::LinkLossRelease) => "link_loss_release is reserved",
            Self::ReservedFeature(_) => "a reserved feature is set",
            Self::UnregisteredBit(_) => "an unregistered feature bit is set",
        }
    }
}

impl fmt::Display for FeatureRule {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.message())
    }
}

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

impl fmt::Display for FeatureSetError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::MissingWordCount => {
                formatter.write_str("feature set: the word count byte is missing")
            }
            Self::Truncated { needed, available } => write!(
                formatter,
                "feature set: the word count asks for {needed} bytes and {available} follow"
            ),
            Self::TrailingBytes { extra } => {
                write!(formatter, "feature set: {extra} bytes left over")
            }
        }
    }
}

impl core::error::Error for FeatureSetError {}

impl FeatureSet {
    /// The set with no features, which is also `FeatureSet::default()`.
    pub const EMPTY: Self = Self(0);

    /// GPIO and time: the calls a blink program makes, and what the smallest
    /// ports run.
    pub const fn blink_mvp() -> Self {
        Self::EMPTY.with(Feature::Gpio).with(Feature::Time)
    }

    /// The features no board may set: `pin_interrupts` has no call or HAL
    /// trait, and `held_resources` and `link_loss_release` are not specified.
    /// Specifying one removes it from here.
    pub const RESERVED: Self = Self::EMPTY
        .with(Feature::PinInterrupts)
        .with(Feature::HeldResources)
        .with(Feature::LinkLossRelease);

    /// Every bit the registry names, reserved ones included. Its complement
    /// is what [`FeatureRule::UnregisteredBit`] refuses.
    pub const REGISTERED: Self = {
        let mut bits = 0;
        let mut index = 0;
        while index < Feature::ALL.len() {
            bits |= Feature::ALL[index].mask();
            index += 1;
        }
        Self(bits)
    };

    /// This set plus `feature`. With [`FeatureSet::EMPTY`] this builds a set
    /// at compile time:
    ///
    /// ```
    /// use board_vm_ir::features::{Feature, FeatureSet, PortFacts};
    ///
    /// const SET: FeatureSet = FeatureSet::EMPTY
    ///     .with(Feature::LiveVm)
    ///     .with(Feature::Gpio);
    /// const PORT: PortFacts = PortFacts {
    ///     watchdog_latch: false,
    ///     boot_autorun: false,
    ///     image_watchdog_shares_program_timer: false,
    /// };
    /// const _: () = assert!(SET.first_broken_rule(PORT).is_none());
    /// ```
    pub const fn with(self, feature: Feature) -> Self {
        Self(self.0 | feature.mask())
    }

    /// The bits of this set that `other` lacks, for saying what is missing:
    /// `needed.difference(board)` is what the board would need for the
    /// program. It is empty when this set is a subset of `other`.
    pub const fn difference(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// The registered features in the set, in bit order. Bits with no
    /// registered feature are not listed.
    pub fn features(self) -> impl Iterator<Item = Feature> {
        Feature::ALL
            .iter()
            .copied()
            .filter(move |&feature| self.contains(feature))
    }

    /// The first rule that a firmware image with this set and this port
    /// breaks, or `None` if it keeps them all. This is the only place the
    /// rules are written down in code.
    ///
    /// | set has | and | broken rule |
    /// | --- | --- | --- |
    /// | `stored_programs` | no `live_vm` | [`FeatureRule::StoredProgramsRequiresLiveVm`] |
    /// | `dns` | no `udp` | [`FeatureRule::DnsRequiresUdp`] |
    /// | `watchdog`, `stored_programs` | no watchdog latch | [`FeatureRule::WatchdogWithStoredProgramsRequiresLatch`] |
    /// | `stored_programs` | boot autorun, no `background_runs` | [`FeatureRule::BootAutorunRequiresBackgroundRuns`] |
    /// | `watchdog` | the image owns that timer | [`FeatureRule::WatchdogSharesImageTimer`] |
    /// | a [`FeatureSet::RESERVED`] bit | | [`FeatureRule::ReservedFeature`] |
    /// | a bit outside [`FeatureSet::REGISTERED`] | | [`FeatureRule::UnregisteredBit`] |
    ///
    /// The rows are checked in that order.
    ///
    /// This is a check on a **firmware build**. A host must not apply it to a
    /// board's reply: a newer board may set a bit that was reserved when the
    /// host was built, and a host never refuses a board for that.
    pub const fn first_broken_rule(self, port: PortFacts) -> Option<FeatureRule> {
        let stored = self.contains(Feature::StoredPrograms);
        let watchdog = self.contains(Feature::Watchdog);
        if stored && !self.contains(Feature::LiveVm) {
            Some(FeatureRule::StoredProgramsRequiresLiveVm)
        } else if self.contains(Feature::Dns) && !self.contains(Feature::Udp) {
            Some(FeatureRule::DnsRequiresUdp)
        } else if stored && watchdog && !port.watchdog_latch {
            Some(FeatureRule::WatchdogWithStoredProgramsRequiresLatch)
        } else if stored && port.boot_autorun && !self.contains(Feature::BackgroundRuns) {
            Some(FeatureRule::BootAutorunRequiresBackgroundRuns)
        } else if watchdog && port.image_watchdog_shares_program_timer {
            Some(FeatureRule::WatchdogSharesImageTimer)
        } else {
            // The lowest reserved bit that is set. With none set this is bit
            // 64, which is no feature.
            let lowest = (self.0 & Self::RESERVED.0).trailing_zeros() as u8;
            match Feature::from_bit(lowest) {
                Some(feature) => Some(FeatureRule::ReservedFeature(feature)),
                None => {
                    // The mask test for bits with no registry row. It can only
                    // be reached by a set made from raw bits, which is exactly
                    // the case this rule is the guard for.
                    let unknown = self.0 & !Self::REGISTERED.0;
                    if unknown == 0 {
                        None
                    } else {
                        Some(FeatureRule::UnregisteredBit(unknown.trailing_zeros() as u8))
                    }
                }
            }
        }
    }

    /// The set whose bit `n` is bit `n` of `bits`.
    ///
    /// Hidden from the documentation because only the codec below needs raw
    /// bits. Everything else, generated code included, starts from
    /// [`FeatureSet::EMPTY`] and adds registered features with
    /// [`FeatureSet::with`].
    #[doc(hidden)]
    pub const fn from_bits(bits: u64) -> Self {
        Self(bits)
    }

    /// All 64 bits of the set, unregistered bits 24 to 63 included.
    pub const fn bits(self) -> u64 {
        self.0
    }

    /// Whether the board has `feature`.
    pub const fn contains(self, feature: Feature) -> bool {
        self.0 & feature.mask() != 0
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

    /// Whether [`validate`](crate::validate) admits the call for this set:
    /// [`supports_call`](Self::supports_call), and `udp` too for the
    /// `dns.exchange_udp*` calls, which send over a UDP socket. A set made by
    /// the rules that has `dns` has `udp` anyway
    /// ([`FeatureRule::DnsRequiresUdp`]), but until step 3.2 computes each set
    /// and checks the rules there, a hand-stated one might not.
    pub const fn runs_call(self, capability_id: u16) -> bool {
        let needs_udp = matches!(
            capability_id,
            crate::CAP_NETWORK_DNS_EXCHANGE_UDP
                | crate::CAP_NETWORK_DNS_EXCHANGE_UDP_RETRY
                | crate::CAP_NETWORK_DNS_EXCHANGE_UDP_FALLBACK
        );
        self.supports_call(capability_id) && (!needs_udp || self.contains(Feature::Udp))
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
