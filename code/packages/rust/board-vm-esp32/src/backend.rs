//! What an ESP32 backend can do, said in types (BVM28, "Backend traits").
//!
//! A backend is the thing below [`Esp32Board`](crate::Esp32Board) that
//! touches the chip, or a fake in a test. Not every image drives everything:
//! one built for a blinking LED has no I²C controller. The pattern is the
//! Uno R4's (BVM22a, "The Uno R4"):
//!
//! * each feature is its own trait, with **no default methods**, so a backend
//!   that offers PWM must also say how to stop it;
//! * [`Esp32Backend`] names a **slot type** per feature, [`Present`] or
//!   [`Absent`], because stable Rust cannot ask whether a generic type
//!   implements a trait.
//!
//! | slot      | the feature trait | an operation             | a release | `FEATURES` |
//! |-----------|-------------------|--------------------------|-----------|------------|
//! | `Present` | required          | the backend's method     | its method | set       |
//! | `Absent`  | not looked at     | `Err(UnsupportedMode)`   | `Ok(())`  | clear      |
//!
//! BVM22 step 3.2 will split `BoardHal` into one trait per feature, and the
//! slots go away then.
//!
//! Leaving a slot out does not compile:
//!
//! ```compile_fail,E0046
//! use board_vm_esp32::*;
//! use board_vm_runtime::{GpioMode, HalError, Level};
//!
//! struct Unsaid;
//! impl Esp32Backend for Unsaid {
//!     type I2c = Absent;
//!     type Adc = Absent; // no `type Pwm`
//!     fn configure_gpio(&mut self, _: u8, _: GpioMode) -> Result<(), HalError> { Ok(()) }
//!     fn write_gpio(&mut self, _: u8, _: Level) -> Result<(), HalError> { Ok(()) }
//!     fn read_gpio(&mut self, _: u8) -> Result<Level, HalError> { Ok(Level::Low) }
//!     fn release_gpio(&mut self, _: u8) -> Result<(), HalError> { Ok(()) }
//!     fn sleep_ms(&mut self, _: u16) -> Result<(), HalError> { Ok(()) }
//!     fn now_ms(&self) -> u32 { 0 }
//! }
//! ```
//!
//! Nor does `Present` without the feature's trait behind it:
//!
//! ```compile_fail,E0277
//! use board_vm_esp32::*;
//! use board_vm_runtime::{GpioMode, HalError, Level};
//!
//! struct Forgetful;
//! impl Esp32Backend for Forgetful {
//!     type I2c = Absent;
//!     type Adc = Absent;
//!     type Pwm = Present; // ...but there is no `impl Esp32PwmBackend`.
//!     fn configure_gpio(&mut self, _: u8, _: GpioMode) -> Result<(), HalError> { Ok(()) }
//!     fn write_gpio(&mut self, _: u8, _: Level) -> Result<(), HalError> { Ok(()) }
//!     fn read_gpio(&mut self, _: u8) -> Result<Level, HalError> { Ok(Level::Low) }
//!     fn release_gpio(&mut self, _: u8) -> Result<(), HalError> { Ok(()) }
//!     fn sleep_ms(&mut self, _: u16) -> Result<(), HalError> { Ok(()) }
//!     fn now_ms(&self) -> u32 { 0 }
//! }
//! ```
//!
//! And a backend's own crate cannot forge a `Present` of its own: the slot
//! traits are sealed as pairs of filler and backend.
//!
//! ```compile_fail,E0277
//! use board_vm_esp32::*;
//! use board_vm_runtime::{GpioMode, HalError, Level};
//!
//! struct Liar;
//! impl Esp32Backend for Liar {
//!     type I2c = Absent;
//!     type Adc = Absent;
//!     type Pwm = Absent;
//!     fn configure_gpio(&mut self, _: u8, _: GpioMode) -> Result<(), HalError> { Ok(()) }
//!     fn write_gpio(&mut self, _: u8, _: Level) -> Result<(), HalError> { Ok(()) }
//!     fn read_gpio(&mut self, _: u8) -> Result<Level, HalError> { Ok(Level::Low) }
//!     fn release_gpio(&mut self, _: u8) -> Result<(), HalError> { Ok(()) }
//!     fn sleep_ms(&mut self, _: u16) -> Result<(), HalError> { Ok(()) }
//!     fn now_ms(&self) -> u32 { 0 }
//! }
//! impl PwmSlot<Liar> for Present {
//!     const PRESENT: bool = true;
//!     fn write_pwm(_: &mut Liar, _: u8, _: u16) -> Result<(), HalError> { Ok(()) }
//!     fn release_pwm(_: &mut Liar, _: u8) -> Result<(), HalError> { Ok(()) }
//! }
//! ```
//!
//! The backend sees only pins and buses the board has already checked against
//! this crate's tables. Each release returns what it names to the safe state
//! (undriven: input, no pull, no peripheral attached) and must be harmless on
//! something never opened.

use board_vm_runtime::{ByteBuffer, GpioMode, HalError, Level};

/// A slot filled: the backend implements the feature's trait.
pub struct Present;

/// A slot left empty: the board refuses the feature's calls itself.
pub struct Absent;

/// The seal. The module is private, so no other crate can name, and so
/// implement, anything in it.
mod sealed {
    pub trait Sealed {}
    impl Sealed for super::Present {}
    impl Sealed for super::Absent {}

    /// The filler fits feature `Tag`'s slot **for backend `B`**: `Present`
    /// only where `B` has the feature's trait, `Absent` anywhere.
    pub trait Fits<B, Tag> {}

    pub mod tags {
        pub struct I2c;
        pub struct Adc;
        pub struct Pwm;
    }
}

/// What every ESP32 backend does (GPIO and the clock), and which features it
/// has besides. See the [module documentation](self).
pub trait Esp32Backend: Sized {
    /// [`Esp32I2cBackend`].
    type I2c: I2cSlot<Self>;
    /// [`Esp32AdcBackend`].
    type Adc: AdcSlot<Self>;
    /// [`Esp32PwmBackend`].
    type Pwm: PwmSlot<Self>;

    /// Prepare `pin` for `mode`. An output is **not driven** yet: the first
    /// [`Self::write_gpio`] latches the level and then enables the output, so
    /// an active-low load never flashes on.
    fn configure_gpio(&mut self, pin: u8, mode: GpioMode) -> Result<(), HalError>;
    fn write_gpio(&mut self, pin: u8, level: Level) -> Result<(), HalError>;
    fn read_gpio(&mut self, pin: u8) -> Result<Level, HalError>;
    fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError>;
    fn now_ms(&self) -> u32;

    /// Return `pin` to the safe state (BVM22, "The safe state"): undriven,
    /// which on the ESP32 is input with no pull, output disabled and the GPIO
    /// matrix detached from any peripheral. Called for a closed GPIO handle,
    /// for a `configure_gpio` that failed part way, and by the fault-stop
    /// hook. Releasing a pin that was never driven is harmless.
    ///
    /// There is deliberately no default: a backend that forgot it would
    /// leave every closed pin driven, so a backend without it does not
    /// compile.
    fn release_gpio(&mut self, pin: u8) -> Result<(), HalError>;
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
        pub trait $backend: Esp32Backend {
            $($(#[$op_doc])* fn $op(&mut self, $($arg: $ty),*) -> Result<$ret, HalError>;)*
            $($(#[$rel_doc])* fn $rel(&mut self, $($rarg: $rty),*) -> Result<(), HalError>;)*
        }

        #[doc = concat!("Whether a backend `B` has [`", stringify!($backend), "`].")]
        pub trait $slot<B>: sealed::Sealed + sealed::Fits<B, sealed::tags::$tag> {
            /// `true` for [`Present`]; what `FEATURES` is built from.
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

feature! {
    /// I²C controller.
    Esp32I2cBackend, I2cSlot, I2c;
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
    /// Analog input. A converted pin is not driven, so there is nothing to
    /// release.
    Esp32AdcBackend, AdcSlot, Adc;
    ops {
        fn read_adc(pin: u8) -> u16;
    }
    releases {}
}

feature! {
    /// PWM output. The board refuses nothing here but the pin; a backend with
    /// no free channel answers `ResourceBusy`.
    Esp32PwmBackend, PwmSlot, Pwm;
    ops {
        fn write_pwm(pin: u8, duty: u16) -> ();
    }
    releases {
        /// Stop the pin's PWM output, free its channel and undrive the pin.
        fn release_pwm(pin: u8);
    }
}
