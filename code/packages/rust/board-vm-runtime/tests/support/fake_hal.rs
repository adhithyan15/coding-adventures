//! # The one fake HAL (BVM22a, step 3.1a)
//!
//! Every test that needs a board uses [`FakeHal`], so there is one place to
//! change when the shape of `BoardHal` changes: step 3.1c gives it a constant
//! feature set, and step 3.2 splits its one `impl` into one per feature
//! trait.
//!
//! ```text
//!   runtime --> FakeHal<M>                 (the only fake `impl BoardHal`)
//!                 | 1. record the call in the journal
//!                 | 2. fail here, if a fault was planned for this method
//!                 v
//!               M: HalModel                (what this board *does*)
//!                 | a method the model does not write answers exactly as
//!                 v
//!               BareHal                    (`BoardHal`'s own defaults)
//! ```
//!
//! A *model* is a test's idea of a board: which pins are driven, which tokens
//! are live, what a program did. It holds state and behaviour only. A model
//! is not a HAL: the runtime cannot be given one.
//!
//! `FakeHal<M>` dereferences to `M`, so a test reads `vm.hal().events` or
//! `device.hal().open` as if the model's fields were the fake's own.
//!
//! ## Why this is a source file and not a crate
//!
//! `board-vm-runtime`'s own unit tests are compiled *as* that crate. A fake
//! crate depending on `board-vm-runtime` would implement the `BoardHal` of a
//! second copy of it, and the unit tests could not use it. So each
//! test-support module includes this file with `#[path]` and names the
//! runtime it means:
//!
//! ```text
//!   use board_vm_runtime as hal_runtime;   // from outside the crate
//!   use crate as hal_runtime;              // the runtime's own unit tests
//! ```
//!
//! No production crate depends on it, and no manifest changes.

// Each test binary uses a different slice of this module.
#![allow(dead_code)]

use super::hal_runtime::{BoardHal, BusKind, BusLines, ByteBuffer, GpioMode, HalError, Level};
use board_vm_ir::FeatureSet;
use std::cell::RefCell;
use std::vec::Vec;

/// One argument of a recorded call, as a number. A byte slice is recorded as
/// its length, an LED frame as its first word.
trait Argument {
    fn number(&self) -> u32;
}
macro_rules! argument {
    ($($ty:ty => |$value:ident| $number:expr;)*) => {$(
        impl Argument for $ty {
            fn number(&self) -> u32 {
                let $value = self;
                $number
            }
        }
    )*};
}
argument! {
    u8 => |v| u32::from(*v);
    u16 => |v| u32::from(*v);
    u32 => |v| *v;
    &[u8] => |v| v.len() as u32;
    [u32; 3] => |v| v[0];
    Level => |v| u32::from(*v == Level::High);
    GpioMode => |v| *v as u32;
    BusKind => |v| *v as u32;
}

/// One call the runtime (or a test) made on the board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub method: &'static str,
    pub args: Vec<u32>,
}

/// "Fail `method`, this many times", independent of what the model does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fault {
    pub method: &'static str,
    pub error: HalError,
    pub times: u32,
    /// Let the model act first (a pin that is driven and *then* reports an
    /// error), instead of failing before the board is touched.
    pub after_driving: bool,
}

/// The `BITS` of a fake whose feature set is its model's
/// ([`HalModel::FEATURES`]). No real set is this: its bits 24 to 63 are set.
pub const FROM_MODEL: u64 = u64::MAX;

/// The fake board: a model, a journal and a fault plan.
///
/// Its feature set is a constant of the type, as a real HAL's is: the model's
/// own, or `BITS` for a test that gives one model several sets, as in
/// `FakeHal<Model, { FeatureSet::EMPTY.bits() }>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FakeHal<M, const BITS: u64 = FROM_MODEL> {
    pub model: M,
    pub faults: Vec<Fault>,
    journal: RefCell<Vec<Call>>,
}

impl<M> FakeHal<M> {
    /// A fake with its model's set. Usable in a `const`, as firmware builds
    /// its devices.
    pub const fn new_with(model: M) -> Self {
        Self::of_set(model)
    }
}

impl<M, const BITS: u64> FakeHal<M, BITS> {
    /// As [`FakeHal::new_with`], for a type that names its own `BITS`.
    pub const fn of_set(model: M) -> Self {
        Self {
            model,
            faults: Vec::new(),
            journal: RefCell::new(Vec::new()),
        }
    }

    /// Every call so far, in order.
    pub fn journal(&self) -> Vec<Call> {
        self.journal.borrow().clone()
    }

    /// Plan a failure of the next `times` calls of `method`.
    ///
    /// Panics if `method` is not one that can fail ([`FALLIBLE`]): a
    /// misspelt name would otherwise never fire, and the test would pass
    /// having injected nothing. For the same reason, dropping a fake with a
    /// planned failure still unused panics.
    pub fn fail(&mut self, fault: Fault) {
        assert!(
            FALLIBLE.contains(&fault.method),
            "no method `{}` can be made to fail",
            fault.method
        );
        self.faults.push(fault);
    }

    fn record(&self, method: &'static str, args: &[u32]) {
        self.journal.borrow_mut().push(Call {
            method,
            args: args.to_vec(),
        });
    }

    fn take_fault(&mut self, method: &'static str) -> Option<Fault> {
        let fault = self
            .faults
            .iter_mut()
            .find(|fault| fault.method == method && fault.times > 0)?;
        fault.times -= 1;
        Some(*fault)
    }
}

/// Every planned fault must have fired. Not checked while already panicking,
/// which would abort and hide the first failure.
impl<M, const BITS: u64> Drop for FakeHal<M, BITS> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            return;
        }
        let unused: Vec<&Fault> = self.faults.iter().filter(|f| f.times > 0).collect();
        assert!(unused.is_empty(), "planned faults never fired: {unused:?}");
    }
}

impl<M: HalModel> FakeHal<M> {
    /// The fake of a model, with the model's set.
    pub fn from_model(model: M) -> Self {
        Self::of_set(model)
    }
}

impl<M: HalModel + Default, const BITS: u64> Default for FakeHal<M, BITS> {
    fn default() -> Self {
        Self::of_set(M::default())
    }
}

impl<M, const BITS: u64> core::ops::Deref for FakeHal<M, BITS> {
    type Target = M;
    fn deref(&self) -> &M {
        &self.model
    }
}

impl<M, const BITS: u64> core::ops::DerefMut for FakeHal<M, BITS> {
    fn deref_mut(&mut self) -> &mut M {
        &mut self.model
    }
}

/// Writes [`HalModel`] and `impl BoardHal for FakeHal` from one list of the
/// methods that answer a `Result`, so the two cannot drift apart.
macro_rules! board_methods {
    ($(fn $name:ident($($arg:ident: $ty:ty),*) -> $ret:ty;)*) => {
        /// The methods a [`Fault`] can name: those that answer a `Result`.
        pub const FALLIBLE: &[&str] = &[$(stringify!($name)),*];

        /// What a test's board does. Write only what the test cares about:
        /// every method not written answers as [`BareHal`] does.
        pub trait HalModel {
            /// `BoardHal::PIN_COUNT`.
            const PIN_COUNT: u16 = 256;

            /// `BoardHal::FEATURES`, unless the fake's type names its own.
            const FEATURES: FeatureSet = FeatureSet::blink_mvp();
            fn bus_lines(&self, kind: BusKind, bus: u16) -> BusLines {
                BareHal.bus_lines(kind, bus)
            }
            fn fault_stop(&mut self) -> bool {
                BareHal.fault_stop()
            }
            fn now_ms(&self) -> u32 {
                BareHal.now_ms()
            }
            fn supports_bootloader_reboot(&self) -> bool {
                BareHal.supports_bootloader_reboot()
            }
            $(
                fn $name(&mut self, $($arg: $ty),*) -> Result<$ret, HalError> {
                    BareHal.$name($($arg),*)
                }
            )*
        }

        impl<M: HalModel, const BITS: u64> BoardHal for FakeHal<M, BITS> {
            const PIN_COUNT: u16 = M::PIN_COUNT;
            const FEATURES: FeatureSet = if BITS == FROM_MODEL {
                M::FEATURES
            } else {
                FeatureSet::from_bits(BITS)
            };

            fn bus_lines(&self, kind: BusKind, bus: u16) -> BusLines {
                self.record("bus_lines", &[kind.number(), bus.number()]);
                self.model.bus_lines(kind, bus)
            }
            fn fault_stop(&mut self) -> bool {
                self.record("fault_stop", &[]);
                self.model.fault_stop()
            }
            fn now_ms(&self) -> u32 {
                self.record("now_ms", &[]);
                self.model.now_ms()
            }
            fn supports_bootloader_reboot(&self) -> bool {
                self.record("supports_bootloader_reboot", &[]);
                self.model.supports_bootloader_reboot()
            }
            $(
                fn $name(&mut self, $($arg: $ty),*) -> Result<$ret, HalError> {
                    self.record(stringify!($name), &[$($arg.number()),*]);
                    match self.take_fault(stringify!($name)) {
                        None => self.model.$name($($arg),*),
                        Some(fault) => {
                            if fault.after_driving {
                                // The pin is on; the answer is still the fault.
                                let _ = self.model.$name($($arg),*);
                            }
                            Err(fault.error)
                        }
                    }
                }
            )*
        }
    };
}

board_methods! {
    fn gpio_open(pin: u16, mode: GpioMode) -> u32;
    fn gpio_write(token: u32, level: Level) -> ();
    fn gpio_read(token: u32) -> Level;
    fn gpio_close(token: u32) -> ();
    fn pwm_release(pin: u16) -> ();
    fn dac_release(pin: u16) -> ();
    fn led_matrix_release() -> ();
    fn i2c_close(token: u32) -> ();
    fn spi_close(token: u32) -> ();
    fn uart_close(token: u32) -> ();
    fn can_close(token: u32) -> ();
    fn sleep_ms(duration_ms: u16) -> ();
    fn pwm_write(pin: u16, duty: u16) -> ();
    fn adc_read(pin: u16) -> u16;
    fn dac_write_u12(pin: u16, sample: u16) -> ();
    fn i2c_open(bus: u16) -> u32;
    fn i2c_write_u8(token: u32, address: u16, byte: u8) -> ();
    fn i2c_write(token: u32, address: u16, bytes: &[u8]) -> ();
    fn i2c_read_u8(token: u32, address: u16) -> u8;
    fn i2c_read(token: u32, address: u16, len: u8) -> ByteBuffer;
    fn i2c_transfer(token: u32, address: u16, write_bytes: &[u8], read_len: u8) -> ByteBuffer;
    fn spi_open(bus: u16) -> u32;
    fn spi_transfer(token: u32, cs_pin: u16, write_bytes: &[u8], read_len: u8) -> ByteBuffer;
    fn uart_open(bus: u16) -> u32;
    fn uart_write(token: u32, byte: u8) -> ();
    fn uart_read(token: u32) -> u8;
    fn can_open(bus: u16) -> u32;
    fn can_write(token: u32, byte: u8) -> ();
    fn can_read(token: u32) -> u8;
    fn rtc_now() -> u32;
    fn rtc_set(epoch_seconds: u32) -> ();
    fn watchdog_configure(timeout_ms: u32) -> ();
    fn watchdog_kick() -> ();
    fn storage_write(region: u16, offset: u16, bytes: &[u8]) -> ();
    fn storage_read(region: u16, offset: u16, len: u8) -> ByteBuffer;
    fn storage_size(region: u16) -> u32;
    fn network_tcp_open(interface: u16, remote_ipv4: u32, remote_port: u16) -> u32;
    fn network_tcp_write(token: u32, byte: u8) -> ();
    fn network_tcp_read(token: u32) -> u8;
    fn network_tcp_connected(token: u32) -> bool;
    fn network_tcp_available(token: u32) -> bool;
    fn network_tcp_close(token: u32) -> ();
    fn network_udp_open(interface: u16, remote_ipv4: u32, remote_port: u16) -> u32;
    fn network_udp_write(token: u32, byte: u8) -> ();
    fn network_udp_read(token: u32) -> u8;
    fn network_udp_write_bytes(token: u32, bytes: &[u8]) -> ();
    fn network_udp_read_bytes(token: u32, len: u8) -> ByteBuffer;
    fn network_udp_available(token: u32) -> bool;
    fn network_udp_close(token: u32) -> ();
    fn network_wifi_associate(interface: u16, ssid: &[u8], passphrase: &[u8]) -> u8;
    fn network_wifi_disconnect(interface: u16) -> ();
    fn network_wifi_status(interface: u16) -> u8;
    fn network_dns_resolve(interface: u16, hostname: &[u8]) -> u32;
    fn network_dns_set_server(interface: u16, server_ipv4: u32) -> ();
    fn store_program(program_id: u16, slot: u8, boot_policy: u8, module: &[u8]) -> ();
    fn led_matrix_frame(frame: [u32; 3]) -> ();
    fn reboot_to_bootloader() -> ();
}

/// A board that implements only what `BoardHal` requires, and inherits every
/// default. It is the second and last fake `impl`, and it exists for two
/// reasons: a test of the defaults themselves needs a type that does not
/// override them (`FakeHal` overrides all), and [`HalModel`]'s defaults
/// delegate here so that "not written" means the same for a model as for a
/// port. Step 3.2 deletes the defaults, and this with them.
pub struct BareHal;

impl BoardHal for BareHal {
    const PIN_COUNT: u16 = 256;
    const FEATURES: FeatureSet = FeatureSet::blink_mvp();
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
    fn bus_lines(&self, _kind: BusKind, _bus: u16) -> BusLines {
        BusLines::NONE
    }
    fn sleep_ms(&mut self, _duration_ms: u16) -> Result<(), HalError> {
        Ok(())
    }
    fn now_ms(&self) -> u32 {
        0
    }
}
