//! What a chip backend can do, said in types (BVM22a, "The Uno R4").
//!
//! An Uno R4 backend is the thing below [`UnoR4Board`](crate::UnoR4Board)
//! that touches the hardware: the RA4M1's registers, the Arduino core, or a
//! fake in a test. Not every backend can do everything. The LED-only
//! firmware drives one pin and the LED matrix; the Arduino-core firmware
//! also drives PWM, the DAC and three kinds of bus.
//!
//! # One trait per feature, and no defaults
//!
//! Each feature is its own trait, [`UnoR4PwmBackend`] for PWM and so on, and
//! **no method of any of them has a default**. A backend implements the
//! traits of what it can do and nothing else. A backend that offers PWM must
//! therefore say how to stop PWM too: the release is a method of the same
//! trait, so forgetting it does not compile (BVM22, "Run-time faults and
//! release").
//!
//! # Why a backend also names a slot
//!
//! The board implements one HAL trait, `BoardHal`, for every backend, so
//! inside that one implementation it has to ask "does this `B` have PWM?".
//! Stable Rust cannot ask whether a generic type implements a trait (that
//! would be specialization). So the backend answers with a type:
//!
//! ```text
//!   type Pwm = Present;   // and `impl UnoR4PwmBackend for ..` must exist
//!   type Pwm = Absent;    // every PWM call is UnsupportedMode
//! ```
//!
//! | slot      | the feature trait | an operation             | a release | `capabilities()` |
//! |-----------|-------------------|--------------------------|-----------|------------------|
//! | `Present` | required          | the backend's method     | its method | set             |
//! | `Absent`  | not looked at     | `Err(UnsupportedMode)`   | `Ok(())`  | clear            |
//!
//! `Present` over a backend without the trait is a compile error, and so is
//! leaving a slot out, so what a board advertises and what it can call
//! cannot drift apart. The slot traits are sealed twice over: only
//! [`Present`] and [`Absent`] fill them, and only the port says which
//! backends each of the two fits.
//!
//! A backend's own crate therefore cannot write its own `Present`. Without
//! the feature's trait the port's pair is missing:
//!
//! ```compile_fail,E0277
//! use board_vm_uno_r4::*;
//! use board_vm_runtime::{GpioMode, HalError, Level};
//!
//! struct Liar;
//! impl UnoR4Backend for Liar {
//! #   type LedMatrix = Absent;
//! #   type Pwm = Absent;
//! #   type Adc = Absent;
//! #   type Dac = Absent;
//! #   type I2c = Absent;
//! #   type Spi = Absent;
//! #   type Uart = Absent;
//! #   type Can = Absent;
//! #   type Rtc = Absent;
//! #   type Watchdog = Absent;
//! #   type Storage = Absent;
//! #   type Tcp = Absent;
//! #   type Udp = Absent;
//! #   type Wifi = Absent;
//! #   type Dns = Absent;
//! #   type Bootloader = Absent;
//! #   fn configure_gpio(&mut self, _: u8, _: GpioMode) -> Result<(), HalError> { Ok(()) }
//! #   fn write_gpio(&mut self, _: u8, _: Level) -> Result<(), HalError> { Ok(()) }
//! #   fn read_gpio(&mut self, _: u8) -> Result<Level, HalError> { Ok(Level::Low) }
//! #   fn release_gpio(&mut self, _: u8) -> Result<(), HalError> { Ok(()) }
//! #   fn sleep_ms(&mut self, _: u16) -> Result<(), HalError> { Ok(()) }
//! #   fn now_ms(&self) -> u32 { 0 }
//!     // every slot `Absent`
//! }
//!
//! // A forged "PWM works", with no `UnoR4PwmBackend` behind it.
//! impl PwmSlot<Liar> for Present {
//!     const PRESENT: bool = true;
//!     fn write_pwm(_: &mut Liar, _: u8, _: u16) -> Result<(), HalError> { Ok(()) }
//!     fn release_pwm(_: &mut Liar, _: u8) -> Result<(), HalError> { Ok(()) }
//! }
//! ```
//!
//! With the trait, the port's implementation already covers the backend, so a
//! second one conflicts:
//!
//! ```compile_fail,E0119
//! use board_vm_uno_r4::*;
//! use board_vm_runtime::{GpioMode, HalError, Level};
//!
//! struct Liar;
//! impl UnoR4Backend for Liar {
//! #   type LedMatrix = Absent;
//! #   type Pwm = Present;
//! #   type Adc = Absent;
//! #   type Dac = Absent;
//! #   type I2c = Absent;
//! #   type Spi = Absent;
//! #   type Uart = Absent;
//! #   type Can = Absent;
//! #   type Rtc = Absent;
//! #   type Watchdog = Absent;
//! #   type Storage = Absent;
//! #   type Tcp = Absent;
//! #   type Udp = Absent;
//! #   type Wifi = Absent;
//! #   type Dns = Absent;
//! #   type Bootloader = Absent;
//! #   fn configure_gpio(&mut self, _: u8, _: GpioMode) -> Result<(), HalError> { Ok(()) }
//! #   fn write_gpio(&mut self, _: u8, _: Level) -> Result<(), HalError> { Ok(()) }
//! #   fn read_gpio(&mut self, _: u8) -> Result<Level, HalError> { Ok(Level::Low) }
//! #   fn release_gpio(&mut self, _: u8) -> Result<(), HalError> { Ok(()) }
//! #   fn sleep_ms(&mut self, _: u16) -> Result<(), HalError> { Ok(()) }
//! #   fn now_ms(&self) -> u32 { 0 }
//!     // `Pwm = Present`, every other slot `Absent`
//! }
//! impl UnoR4PwmBackend for Liar {
//!     fn write_pwm(&mut self, _: u8, _: u16) -> Result<(), HalError> { Ok(()) }
//!     fn release_pwm(&mut self, _: u8) -> Result<(), HalError> { Ok(()) }
//! }
//!
//! impl PwmSlot<Liar> for Present {
//!     const PRESENT: bool = true;
//!     fn write_pwm(_: &mut Liar, _: u8, _: u16) -> Result<(), HalError> { Ok(()) }
//!     fn release_pwm(_: &mut Liar, _: u8) -> Result<(), HalError> { Ok(()) }
//! }
//! ```
//!
//! ```compile_fail,E0277
//! use board_vm_uno_r4::*;
//! use board_vm_runtime::{GpioMode, HalError, Level};
//!
//! struct Forgetful;
//! impl UnoR4Backend for Forgetful {
//!     type LedMatrix = Absent;
//!     type Pwm = Present; // ...but there is no `impl UnoR4PwmBackend`.
//!     type Adc = Absent;
//!     type Dac = Absent;
//!     type I2c = Absent;
//!     type Spi = Absent;
//!     type Uart = Absent;
//!     type Can = Absent;
//!     type Rtc = Absent;
//!     type Watchdog = Absent;
//!     type Storage = Absent;
//!     type Tcp = Absent;
//!     type Udp = Absent;
//!     type Wifi = Absent;
//!     type Dns = Absent;
//!     type Bootloader = Absent;
//!     fn configure_gpio(&mut self, _: u8, _: GpioMode) -> Result<(), HalError> { Ok(()) }
//!     fn write_gpio(&mut self, _: u8, _: Level) -> Result<(), HalError> { Ok(()) }
//!     fn read_gpio(&mut self, _: u8) -> Result<Level, HalError> { Ok(Level::Low) }
//!     fn release_gpio(&mut self, _: u8) -> Result<(), HalError> { Ok(()) }
//!     fn sleep_ms(&mut self, _: u16) -> Result<(), HalError> { Ok(()) }
//!     fn now_ms(&self) -> u32 { 0 }
//! }
//! ```
//!
//! The backend sees only pins and buses that the board has already checked
//! against this crate's tables. Opening a bus returns nothing: the board
//! issues the token (the bus number) itself and maps it back, so a backend
//! cannot hand the runtime a token the board would misread.
//!
//! # Releases
//!
//! Each release returns what it names to the safe state: every pin involved
//! undriven (input, no pull, its pin function select back to plain GPIO, so
//! no peripheral drives it) and the peripheral stopped. The board calls them
//! for a closed handle, for an open that failed part way (`close_*` after a
//! failed `open_*`), from the runtime's `release_all` and from the
//! fault-stop hook. Each must be harmless on something never opened or
//! driven.

use board_vm_runtime::{ByteBuffer, GpioMode, HalError, Level};

/// A slot filled: the backend implements the feature's trait.
pub struct Present;

/// A slot left empty: the board refuses the feature's calls itself.
pub struct Absent;

/// Both halves of the seal. The module is private, so no other crate can
/// name, and so implement, anything in it.
mod sealed {
    /// Only [`Present`](super::Present) and [`Absent`](super::Absent) can
    /// fill a slot.
    pub trait Sealed {}
    impl Sealed for super::Present {}
    impl Sealed for super::Absent {}

    /// The filler fits feature `Tag`'s slot **for backend `B`**. Sealing the
    /// filler alone is not enough: a crate that owns a backend `Liar` may
    /// write `impl PwmSlot<Liar> for Present`, since `Liar` is its own type,
    /// and give it any body it likes. Every slot trait requires this pair
    /// too, and the only implementations of it are the port's:
    /// `Present` fits where `B` has the feature's trait, `Absent` anywhere.
    pub trait Fits<B, Tag> {}

    /// One tag per feature, to tell the sixteen `Fits` apart.
    pub mod tags {
        pub struct LedMatrix;
        pub struct Pwm;
        pub struct Adc;
        pub struct Dac;
        pub struct I2c;
        pub struct Spi;
        pub struct Uart;
        pub struct Can;
        pub struct Rtc;
        pub struct Watchdog;
        pub struct Storage;
        pub struct Tcp;
        pub struct Udp;
        pub struct Wifi;
        pub struct Dns;
        pub struct Bootloader;
    }
}

/// Declare one feature: its backend trait, its slot trait, and what each of
/// [`Present`] and [`Absent`] does with each method. `ops` are refused when
/// the slot is empty; `releases` succeed, since nothing was ever driven.
macro_rules! feature {
    (
        $(#[$doc:meta])*
        $backend:ident, $slot:ident, $tag:ident;
        ops {
            $($(#[$op_doc:meta])* fn $op:ident($($arg:ident: $ty:ty),*) -> $ret:ty;)*
        }
        releases {
            $($(#[$rel_doc:meta])* fn $rel:ident($($rarg:ident: $rty:ty),*);)*
        }
    ) => {
        $(#[$doc])*
        pub trait $backend: UnoR4Backend {
            $($(#[$op_doc])* fn $op(&mut self, $($arg: $ty),*) -> Result<$ret, HalError>;)*
            $($(#[$rel_doc])* fn $rel(&mut self, $($rarg: $rty),*) -> Result<(), HalError>;)*
        }

        #[doc = concat!("Whether a backend `B` has [`", stringify!($backend), "`].")]
        pub trait $slot<B>: sealed::Sealed + sealed::Fits<B, sealed::tags::$tag> {
            /// `true` for [`Present`]; what `capabilities()` is built from.
            const PRESENT: bool;
            $(fn $op(backend: &mut B, $($arg: $ty),*) -> Result<$ret, HalError>;)*
            $(fn $rel(backend: &mut B, $($rarg: $rty),*) -> Result<(), HalError>;)*
        }

        impl<B: $backend> sealed::Fits<B, sealed::tags::$tag> for Present {}
        impl<B> sealed::Fits<B, sealed::tags::$tag> for Absent {}

        impl<B: $backend> $slot<B> for Present {
            const PRESENT: bool = true;
            $(fn $op(backend: &mut B, $($arg: $ty),*) -> Result<$ret, HalError> {
                backend.$op($($arg),*)
            })*
            $(fn $rel(backend: &mut B, $($rarg: $rty),*) -> Result<(), HalError> {
                backend.$rel($($rarg),*)
            })*
        }

        impl<B> $slot<B> for Absent {
            const PRESENT: bool = false;
            $(fn $op(_: &mut B, $(_: $ty),*) -> Result<$ret, HalError> {
                Err(HalError::UnsupportedMode)
            })*
            $(fn $rel(_: &mut B, $(_: $rty),*) -> Result<(), HalError> {
                Ok(())
            })*
        }
    };
}

/// What every Uno R4 backend does (GPIO and the clock), and which features it
/// has besides. See the [module documentation](self) for the slots.
pub trait UnoR4Backend: Sized {
    /// [`UnoR4LedMatrixBackend`]. Advertised only on the variant that has a
    /// matrix.
    type LedMatrix: LedMatrixSlot<Self>;
    /// [`UnoR4PwmBackend`].
    type Pwm: PwmSlot<Self>;
    /// [`UnoR4AdcBackend`].
    type Adc: AdcSlot<Self>;
    /// [`UnoR4DacBackend`].
    type Dac: DacSlot<Self>;
    /// [`UnoR4I2cBackend`].
    type I2c: I2cSlot<Self>;
    /// [`UnoR4SpiBackend`].
    type Spi: SpiSlot<Self>;
    /// [`UnoR4UartBackend`].
    type Uart: UartSlot<Self>;
    /// [`UnoR4CanBackend`].
    type Can: CanSlot<Self>;
    /// [`UnoR4RtcBackend`].
    type Rtc: RtcSlot<Self>;
    /// [`UnoR4WatchdogBackend`].
    type Watchdog: WatchdogSlot<Self>;
    /// [`UnoR4StorageBackend`].
    type Storage: StorageSlot<Self>;
    /// [`UnoR4TcpBackend`]. Advertised only on the variant with the WiFi
    /// module, as are UDP, WiFi and DNS.
    type Tcp: TcpSlot<Self>;
    /// [`UnoR4UdpBackend`].
    type Udp: UdpSlot<Self>;
    /// [`UnoR4WifiBackend`].
    type Wifi: WifiSlot<Self>;
    /// [`UnoR4DnsBackend`].
    type Dns: DnsSlot<Self>;
    /// [`UnoR4BootloaderBackend`].
    type Bootloader: BootloaderSlot<Self>;

    fn configure_gpio(&mut self, pin: u8, mode: GpioMode) -> Result<(), HalError>;
    fn write_gpio(&mut self, pin: u8, level: Level) -> Result<(), HalError>;
    fn read_gpio(&mut self, pin: u8) -> Result<Level, HalError>;
    /// Undrive a pin opened as GPIO.
    fn release_gpio(&mut self, pin: u8) -> Result<(), HalError>;
    fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError>;
    fn now_ms(&self) -> u32;
}

feature! {
    /// The WiFi board's 12 by 8 LED matrix.
    UnoR4LedMatrixBackend, LedMatrixSlot, LedMatrix;
    ops {
        fn led_matrix_frame(frame: [u32; 3]) -> ();
    }
    releases {
        /// Blank the LED matrix and undrive its pins.
        fn release_led_matrix();
    }
}

feature! {
    /// PWM output.
    UnoR4PwmBackend, PwmSlot, Pwm;
    ops {
        fn write_pwm(pin: u8, duty: u16) -> ();
    }
    releases {
        /// Stop the pin's PWM output and undrive the pin.
        fn release_pwm(pin: u8);
    }
}

feature! {
    /// Analog input.
    UnoR4AdcBackend, AdcSlot, Adc;
    ops {
        fn read_adc(pin: u8) -> u16;
    }
    releases {}
}

feature! {
    /// The 12-bit DAC.
    UnoR4DacBackend, DacSlot, Dac;
    ops {
        fn write_dac_u12(pin: u8, sample: u16) -> ();
    }
    releases {
        /// Stop the DAC and undrive its pin.
        fn release_dac(pin: u8);
    }
}

feature! {
    /// I²C controller.
    UnoR4I2cBackend, I2cSlot, I2c;
    ops {
        fn open_i2c(bus: u8) -> ();
        fn write_i2c_u8(bus: u8, address: u16, byte: u8) -> ();
        fn write_i2c(bus: u8, address: u16, bytes: &[u8]) -> ();
        fn read_i2c_u8(bus: u8, address: u16) -> u8;
        fn read_i2c(bus: u8, address: u16, len: u8) -> ByteBuffer;
        fn transfer_i2c(bus: u8, address: u16, write_bytes: &[u8], read_len: u8) -> ByteBuffer;
    }
    releases {
        /// Stop the I²C controller and undrive its pins.
        fn close_i2c(bus: u8);
    }
}

feature! {
    /// SPI controller.
    UnoR4SpiBackend, SpiSlot, Spi;
    ops {
        fn open_spi(bus: u8) -> ();
        fn transfer_spi(bus: u8, cs_pin: u8, write_bytes: &[u8], read_len: u8) -> ByteBuffer;
    }
    releases {
        /// Stop the SPI controller and undrive its pins and every chip
        /// select it drove.
        fn close_spi(bus: u8);
    }
}

feature! {
    /// UART.
    UnoR4UartBackend, UartSlot, Uart;
    ops {
        fn open_uart(bus: u8) -> ();
        fn write_uart(bus: u8, byte: u8) -> ();
        fn read_uart(bus: u8) -> u8;
    }
    releases {
        /// Stop the UART and undrive its pins.
        fn close_uart(bus: u8);
    }
}

feature! {
    /// CAN controller.
    UnoR4CanBackend, CanSlot, Can;
    ops {
        fn open_can(bus: u8) -> ();
        fn write_can(bus: u8, byte: u8) -> ();
        fn read_can(bus: u8) -> u8;
    }
    releases {
        /// Stop the CAN controller and undrive its pins.
        fn close_can(bus: u8);
    }
}

feature! {
    /// Real-time clock.
    UnoR4RtcBackend, RtcSlot, Rtc;
    ops {
        fn rtc_now() -> u32;
        fn rtc_set(epoch_seconds: u32) -> ();
    }
    releases {}
}

feature! {
    /// Watchdog timer.
    UnoR4WatchdogBackend, WatchdogSlot, Watchdog;
    ops {
        fn watchdog_configure(timeout_ms: u32) -> ();
        fn watchdog_kick() -> ();
    }
    releases {}
}

feature! {
    /// The data-flash storage region.
    UnoR4StorageBackend, StorageSlot, Storage;
    ops {
        fn storage_write(region: u8, offset: u16, bytes: &[u8]) -> ();
        fn storage_read(region: u8, offset: u16, len: u8) -> ByteBuffer;
    }
    releases {}
}

feature! {
    /// TCP sockets. Closing one is an operation, not a release: a socket
    /// drives no pin.
    UnoR4TcpBackend, TcpSlot, Tcp;
    ops {
        fn open_network_tcp(interface: u8, remote_ipv4: u32, remote_port: u16) -> u32;
        fn write_network_tcp(socket: u8, byte: u8) -> ();
        fn read_network_tcp(socket: u8) -> u8;
        fn connected_network_tcp(socket: u8) -> bool;
        fn available_network_tcp(socket: u8) -> bool;
        fn close_network_tcp(socket: u8) -> ();
    }
    releases {}
}

feature! {
    /// UDP sockets.
    UnoR4UdpBackend, UdpSlot, Udp;
    ops {
        fn open_network_udp(interface: u8, remote_ipv4: u32, remote_port: u16) -> u32;
        fn write_network_udp(socket: u8, byte: u8) -> ();
        fn read_network_udp(socket: u8) -> u8;
        fn write_network_udp_bytes(socket: u8, bytes: &[u8]) -> ();
        fn read_network_udp_bytes(socket: u8, len: u8) -> ByteBuffer;
        fn available_network_udp(socket: u8) -> bool;
        fn close_network_udp(socket: u8) -> ();
    }
    releases {}
}

feature! {
    /// Joining a WiFi network.
    UnoR4WifiBackend, WifiSlot, Wifi;
    ops {
        fn associate_network_wifi(interface: u8, ssid: &[u8], passphrase: &[u8]) -> u8;
        fn disconnect_network_wifi(interface: u8) -> ();
        fn status_network_wifi(interface: u8) -> u8;
    }
    releases {}
}

feature! {
    /// Name resolution.
    UnoR4DnsBackend, DnsSlot, Dns;
    ops {
        fn resolve_network_dns(interface: u8, hostname: &[u8]) -> u32;
        fn set_network_dns_server(interface: u8, server_ipv4: u32) -> ();
    }
    releases {}
}

feature! {
    /// Restarting into the bootloader, so a host can flash the board.
    UnoR4BootloaderBackend, BootloaderSlot, Bootloader;
    ops {
        fn reboot_to_bootloader() -> ();
    }
    releases {}
}
