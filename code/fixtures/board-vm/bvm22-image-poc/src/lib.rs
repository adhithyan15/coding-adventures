//! Proof of concept for [BVM22a](../../../../specs/BVM22a-feature-slots-and-images.md):
//! how a board's feature set, its HAL traits and the interpreter's dispatch
//! are tied together so that they cannot disagree.
//!
//! This is a small model, not the runtime. It has four features (`gpio`,
//! `time`, `pwm`, `stored_programs`) and a stack of plain `u32`s, which is
//! enough to compile every shape the design needs and to disassemble the
//! result. The real traits go into `board-vm-runtime` in BVM22a's step 3a,
//! which deletes this directory.
//!
//! # The problem
//!
//! Three things must say the same about a firmware image:
//!
//! ```text
//!   the bit in HELLO_ACK      "this board has PWM"
//!   the validator's test      "a program may call pwm.write"
//!   the dispatch arm          "pwm.write reaches the HAL's code"
//! ```
//!
//! If they are written down three times, they can drift. Here they are
//! written down **once**, as a type, and the other two are computed from it.
//!
//! # The idea: a slot per feature
//!
//! Think of a tool wall with one outlined hook per tool. A hook either holds
//! its tool or is empty; you can see which at a glance, and you cannot use a
//! tool whose hook is empty.
//!
//! An [`Image`] has one *slot* per feature. A slot is one of two types:
//!
//! | slot type   | has a value?            | means                                  |
//! |-------------|-------------------------|----------------------------------------|
//! | [`Present`] | yes, exactly one        | the image has the feature              |
//! | [`Absent`]  | no (an empty `enum`)    | the image does not have the feature    |
//!
//! `Present` fits a feature's slot only if the image's HAL implements that
//! feature's trait; the compiler checks it. The only way to call a feature's
//! HAL method is to hand over a value of the slot type (a *witness*), and an
//! `Absent` slot has no value to hand over. So:
//!
//! ```text
//!   slot is Present  <=>  the HAL implements the trait      (compiler)
//!                    <=>  the bit is set                    (image_features)
//!                    <=>  the arm can reach the HAL         (the witness)
//! ```
//!
//! There are no method bodies that answer "unsupported": an absent feature's
//! methods have the body `match self {}`, which has no cases because there is
//! no value to match on.
//!
//! # Who writes what
//!
//! ```text
//!   runtime crate    the feature traits, the slots, Image, the dispatch
//!   port crate       a HAL type, and the feature traits it can run
//!   image crate      features!(image Name for Hal: live_vm, gpio, time);
//! ```
//!
//! The image crate is whoever links a firmware image or a test: it names the
//! image with a type of its own, so no rule about implementing another
//! crate's trait for another crate's type applies (see [`uno_shape`]).

#![no_std]
#![forbid(unsafe_code)]

use board_vm_ir::features::{Feature, FeatureSet, PortFacts};
use board_vm_ir::{
    CAP_GPIO_CLOSE, CAP_GPIO_OPEN, CAP_GPIO_READ, CAP_GPIO_WRITE, CAP_PWM_WRITE, CAP_TIME_NOW_MS,
    CAP_TIME_SLEEP_MS,
};
use core::marker::PhantomData;

pub mod handwritten;
pub mod uno_shape;

/// What a HAL call can answer besides success (the runtime's own type, copied).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HalError {
    InvalidPin,
    UnsupportedMode,
    ResourceBusy,
    BoardFault,
}

/// What every board has, with or without any feature.
///
/// Everything here is used by the device or the runtime for its own work,
/// not on a program's behalf: the clock times run budgets, and the
/// fault-stop hook is the last resort when a release fails.
pub trait BoardHal {
    /// What the port knows about itself that no bit records. Required, with
    /// no default: for two of its fields `false` is the permissive answer.
    const PORT_FACTS: PortFacts;

    /// Milliseconds since boot. On the base trait because the device needs
    /// it for run budgets on a board that offers no `time` calls.
    fn now_ms(&self) -> u32;

    /// Undrive every pin a program could drive; `false` if one may still be
    /// driven.
    fn fault_stop(&mut self) -> bool;
}

mod sealed {
    /// Only [`Present`](super::Present) and [`Absent`](super::Absent)
    /// implement this, and no other crate can: the module is private, so the
    /// trait cannot be named from outside. Every slot trait requires it,
    /// which is what makes those two types the only slots there are.
    pub trait Slot: Copy {
        /// The slot's one value, if it has one.
        const WITNESS: Option<Self>;
    }
}

/// The slot of a feature the image has. Its one value is the witness an arm
/// needs to call the feature's HAL methods. The field is private, so only
/// this crate can make one, and it makes exactly one, in `WITNESS`.
#[derive(Debug, Clone, Copy)]
pub struct Present(());

/// The slot of a feature the image does not have. An `enum` with no variants
/// has no values, so code holding one cannot be reached.
#[derive(Debug, Clone, Copy)]
pub enum Absent {}

impl sealed::Slot for Present {
    const WITNESS: Option<Self> = Some(Present(()));
}

impl sealed::Slot for Absent {
    const WITNESS: Option<Self> = None;
}

/// Builds, from one table, everything that must agree about the features a
/// HAL can implement:
///
/// - the feature's HAL trait, with no default bodies;
/// - its slot trait, which forwards each method given a witness;
/// - the two slot implementations ([`Present`] forwards, [`Absent`] cannot
///   be called);
/// - the [`Image`] trait, with one slot per feature;
/// - [`image_features`], which turns the slots into the bit set;
/// - [`Witnesses`], where the dispatch reads each slot's witness.
///
/// A new feature is one new entry here; nothing else lists features.
macro_rules! hal_features {
    ($(
        $(#[$doc:meta])*
        $feature:ident, $witness:ident: trait $hal:ident, slot $slot:ident {
            $(
                $(#[$method_doc:meta])*
                fn $method:ident(&mut self $(, $arg:ident: $ty:ty)*) -> $ret:ty;
            )*
        }
    )*) => {
        $(
            $(#[$doc])*
            ///
            /// A port implements this only for a feature its board can run.
            /// There are no default bodies: every method is the port's own.
            pub trait $hal: BoardHal {
                $(
                    $(#[$method_doc])*
                    fn $method(&mut self $(, $arg: $ty)*) -> $ret;
                )*
            }

            /// The slot for this feature: [`Present`] when the HAL
            /// implements the feature's trait, [`Absent`] otherwise. Sealed:
            /// no other type can be a slot.
            pub trait $slot<H: BoardHal>: sealed::Slot {
                $(
                    /// Forwards to the HAL. Callable only with a witness.
                    fn $method(self, hal: &mut H $(, $arg: $ty)*) -> $ret;
                )*
            }

            impl<H: $hal> $slot<H> for Present {
                $(
                    #[inline(always)]
                    fn $method(self, hal: &mut H $(, $arg: $ty)*) -> $ret {
                        hal.$method($($arg),*)
                    }
                )*
            }

            impl<H: BoardHal> $slot<H> for Absent {
                $(
                    // No value of `Absent` exists, so there is no case to
                    // write and nothing to return.
                    fn $method(self, _hal: &mut H $(, $arg: $ty)*) -> $ret {
                        $(let _ = $arg;)*
                        match self {}
                    }
                )*
            }
        )*

        /// One firmware image: a HAL type and, per feature, whether the
        /// image has it.
        ///
        /// Written by [`features!`]. Writing it by hand is allowed and
        /// equally safe, because nothing here can be stated falsely: a slot
        /// is `Present` only if the HAL implements the trait.
        pub trait Image {
            /// The board's HAL.
            type Hal: BoardHal;

            /// Whether the image accepts uploads and runs them. A plain
            /// flag: it needs nothing of the HAL, and stating it is what
            /// puts the upload handlers in the image.
            const LIVE_VM: bool;

            $(
                /// This feature's slot.
                type $feature: $slot<Self::Hal>;
            )*
        }

        /// The feature set of image `I`, computed from its slots. This is
        /// the only place a set is made for a firmware image, so the bit in
        /// `HELLO_ACK`, the validator's test and the dispatch all read one
        /// fact.
        ///
        /// It is a free function, not a constant an image could override.
        pub const fn image_features<I: Image>() -> FeatureSet {
            let mut set = FeatureSet::EMPTY;
            if I::LIVE_VM {
                set = set.with(Feature::LiveVm);
            }
            $(
                if <I::$feature as sealed::Slot>::WITNESS.is_some() {
                    set = set.with(Feature::$feature);
                }
            )*
            set
        }

        /// Where the dispatch, the device and the fast loop read image
        /// `I`'s witnesses: `Some(witness)` for a feature it has, `None`
        /// otherwise. Each is a constant of the image, so the test folds
        /// away when the code is compiled for that image.
        pub struct Witnesses<I>(PhantomData<I>);

        impl<I: Image> Witnesses<I> {
            $(
                /// This feature's witness, if the image has the feature.
                pub const $witness: Option<I::$feature> =
                    <I::$feature as sealed::Slot>::WITNESS;
            )*
        }
    };
}

hal_features! {
    /// Digital GPIO (bit 3).
    Gpio, GPIO: trait GpioHal, slot GpioSlot {
        fn gpio_open(&mut self, pin: u16, mode: u16) -> Result<u32, HalError>;
        fn gpio_write(&mut self, token: u32, high: bool) -> Result<(), HalError>;
        fn gpio_read(&mut self, token: u32) -> Result<bool, HalError>;
        /// Also the release arm for an open GPIO handle.
        fn gpio_close(&mut self, token: u32) -> Result<(), HalError>;
    }

    /// Sleep and the program's view of the clock (bit 4).
    Time, TIME: trait TimeHal, slot TimeSlot {
        fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError>;
    }

    /// PWM output (bit 5).
    Pwm, PWM: trait PwmHal, slot PwmSlot {
        fn pwm_write(&mut self, pin: u16, duty: u16) -> Result<(), HalError>;
        /// The release arm for a pin `pwm_write` drove.
        fn pwm_release(&mut self, pin: u16) -> Result<(), HalError>;
    }

    /// Stored programs (bit 1). No call needs it; the device's
    /// `STORE_PROGRAM` handler does.
    StoredPrograms, STORED_PROGRAMS: trait StoredProgramsHal, slot StoredProgramsSlot {
        fn store_program(&mut self, program_id: u16) -> Result<(), HalError>;
    }
}

/// Declares a firmware image: `features!(image Name for Hal: live_vm, gpio);`
///
/// | you write                         | you get                                   |
/// |-----------------------------------|-------------------------------------------|
/// | `image Name`                      | a type `Name`, never constructed          |
/// | `for Hal`                         | `type Hal = Hal`                          |
/// | a feature name in the list        | that slot is [`Present`]                  |
/// | a feature name not in the list    | that slot is [`Absent`]                   |
///
/// ```
/// use board_vm_bvm22_image_poc::*;
/// use board_vm_ir::features::{Feature, FeatureSet, PortFacts};
///
/// struct Hal;
/// impl BoardHal for Hal {
///     const PORT_FACTS: PortFacts = PortFacts {
///         watchdog_latch: false,
///         boot_autorun: false,
///         image_watchdog_shares_program_timer: false,
///     };
///     fn now_ms(&self) -> u32 { 0 }
///     fn fault_stop(&mut self) -> bool { true }
/// }
/// impl TimeHal for Hal {
///     fn sleep_ms(&mut self, _: u16) -> Result<(), HalError> { Ok(()) }
/// }
///
/// features!(image Clock for Hal: live_vm, time);
///
/// assert_eq!(
///     image_features::<Clock>(),
///     FeatureSet::EMPTY.with(Feature::LiveVm).with(Feature::Time),
/// );
/// ```
///
/// # What does not compile
///
/// A feature the HAL does not implement (the HAL above has no PWM):
///
/// ```compile_fail,E0277
/// # use board_vm_bvm22_image_poc::*;
/// # use board_vm_ir::features::PortFacts;
/// # struct Hal;
/// # impl BoardHal for Hal {
/// #     const PORT_FACTS: PortFacts = PortFacts { watchdog_latch: false,
/// #         boot_autorun: false, image_watchdog_shares_program_timer: false };
/// #     fn now_ms(&self) -> u32 { 0 }
/// #     fn fault_stop(&mut self) -> bool { true }
/// # }
/// features!(image Lying for Hal: live_vm, pwm);
/// ```
///
/// A feature with no HAL trait (`pin_interrupts` is reserved), or a
/// misspelt one:
///
/// ```compile_fail
/// # use board_vm_bvm22_image_poc::*;
/// # use board_vm_ir::features::PortFacts;
/// # struct Hal;
/// # impl BoardHal for Hal {
/// #     const PORT_FACTS: PortFacts = PortFacts { watchdog_latch: false,
/// #         boot_autorun: false, image_watchdog_shares_program_timer: false };
/// #     fn now_ms(&self) -> u32 { 0 }
/// #     fn fault_stop(&mut self) -> bool { true }
/// # }
/// features!(image Early for Hal: live_vm, pin_interrupts);
/// ```
///
/// A set that breaks a rule among bits. This one fails where the image is
/// declared, with "stored_programs requires live_vm":
///
/// ```compile_fail,E0080
/// # use board_vm_bvm22_image_poc::*;
/// # use board_vm_ir::features::PortFacts;
/// # struct Hal;
/// # impl BoardHal for Hal {
/// #     const PORT_FACTS: PortFacts = PortFacts { watchdog_latch: false,
/// #         boot_autorun: false, image_watchdog_shares_program_timer: false };
/// #     fn now_ms(&self) -> u32 { 0 }
/// #     fn fault_stop(&mut self) -> bool { true }
/// # }
/// # impl StoredProgramsHal for Hal {
/// #     fn store_program(&mut self, _: u16) -> Result<(), HalError> { Ok(()) }
/// # }
/// features!(image StoreOnly for Hal: stored_programs);
/// ```
///
/// A slot type of your own (the slot traits are sealed):
///
/// ```compile_fail,E0277
/// # use board_vm_bvm22_image_poc::*;
/// #[derive(Clone, Copy)]
/// struct Forged;
/// impl<H: BoardHal> PwmSlot<H> for Forged {
///     fn pwm_write(self, _: &mut H, _: u16, _: u16) -> Result<(), HalError> { Ok(()) }
///     fn pwm_release(self, _: &mut H, _: u16) -> Result<(), HalError> { Ok(()) }
/// }
/// ```
///
/// A witness of your own (`Present`'s field is private):
///
/// ```compile_fail,E0423
/// # use board_vm_bvm22_image_poc::*;
/// let forged = Present(());
/// ```
///
/// # Images over a generic HAL
///
/// `features!(image Name<B> for Board<B> where [B: Backend]: ...)` declares
/// one image per backend type; see [`uno_shape`].
#[macro_export]
macro_rules! features {
    // An image over one concrete HAL type. Its rules are checked right here,
    // where it is declared, so a broken image fails `cargo check` with the
    // rule in words, whether or not anything builds a device for it.
    (
        $(#[$meta:meta])*
        $vis:vis image $name:ident for $hal:ty : $($listed:ident),* $(,)?
    ) => {
        $crate::features!(@image [$(#[$meta])*] [$vis] $name [] [] for $hal: $($listed)*);
        const _: () = $crate::assert_image_rules::<$name>();
    };
    // One image per choice of type parameters. Nothing can be evaluated
    // until the parameters are chosen, so the device type's own assertion
    // is what checks these.
    (
        $(#[$meta:meta])*
        $vis:vis image $name:ident <$($generic:ident),+>
        for $hal:ty where [$($bounds:tt)*] : $($listed:ident),* $(,)?
    ) => {
        $crate::features!(
            @image [$(#[$meta])*] [$vis] $name [$($generic),+] [$($bounds)*] for $hal: $($listed)*
        );
    };
    (
        @image [$(#[$meta:meta])*] [$vis:vis] $name:ident
        [$($generic:ident),*] [$($bounds:tt)*] for $hal:ty : $($listed:ident)*
    ) => {
        $(#[$meta])*
        #[allow(dead_code)]
        $vis struct $name<$($generic),*>(::core::marker::PhantomData<fn() -> ($($generic,)*)>);

        impl<$($generic),*> $crate::Image for $name<$($generic),*>
        where
            $($bounds)*
        {
            type Hal = $hal;
            const LIVE_VM: bool = $crate::__bvm22_listed!(live_vm; $($listed)*; true; false);
            type Gpio = $crate::__bvm22_slot!(gpio; $($listed)*);
            type Time = $crate::__bvm22_slot!(time; $($listed)*);
            type Pwm = $crate::__bvm22_slot!(pwm; $($listed)*);
            type StoredPrograms = $crate::__bvm22_slot!(stored_programs; $($listed)*);
        }

        // Every listed name must be one the macro knows. Without this a
        // misspelt name would silently mean "absent".
        $($crate::__bvm22_known_feature!($listed);)*
    };
}

/// `$yes` if the wanted name is in the list, else `$no`. One rule per name:
/// a literal name in a pattern matches only itself, which is how a
/// `macro_rules!` macro compares two names.
#[doc(hidden)]
#[macro_export]
macro_rules! __bvm22_listed {
    (live_vm; live_vm $($rest:ident)*; $yes:expr; $no:expr) => { $yes };
    ($want:ident; $other:ident $($rest:ident)*; $yes:expr; $no:expr) => {
        $crate::__bvm22_listed!($want; $($rest)*; $yes; $no)
    };
    ($want:ident; ; $yes:expr; $no:expr) => { $no };
}

/// [`Present`] if the wanted feature is in the list, else [`Absent`].
#[doc(hidden)]
#[macro_export]
macro_rules! __bvm22_slot {
    (gpio; gpio $($rest:ident)*) => { $crate::Present };
    (time; time $($rest:ident)*) => { $crate::Present };
    (pwm; pwm $($rest:ident)*) => { $crate::Present };
    (stored_programs; stored_programs $($rest:ident)*) => { $crate::Present };
    ($want:ident; $other:ident $($rest:ident)*) => {
        $crate::__bvm22_slot!($want; $($rest)*)
    };
    ($want:ident; ) => { $crate::Absent };
}

/// Accepts exactly the names `features!` has a slot or flag for. There is no
/// catch-all rule, so any other name is a compile error at that name.
#[doc(hidden)]
#[macro_export]
macro_rules! __bvm22_known_feature {
    (live_vm) => {};
    (gpio) => {};
    (time) => {};
    (pwm) => {};
    (stored_programs) => {};
}

/// Why a run stopped (a cut-down copy of the runtime's error kinds).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeErrorKind {
    StackOverflow,
    StackUnderflow,
    UnsupportedCapability,
    Hal(HalError),
}

/// An error and the bytecode offset it happened at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeError {
    pub ip: usize,
    pub kind: RuntimeErrorKind,
}

const fn unsupported(ip: usize) -> RuntimeError {
    RuntimeError {
        ip,
        kind: RuntimeErrorKind::UnsupportedCapability,
    }
}

const fn hal_error(ip: usize, error: HalError) -> RuntimeError {
    RuntimeError {
        ip,
        kind: RuntimeErrorKind::Hal(error),
    }
}

/// The interpreter state that has nothing to do with any HAL: the operand
/// stack and the records `release_all` works from. Shared with the
/// hand-written dispatches in [`handwritten`], so that the two differ only in
/// how an arm reaches the HAL.
pub struct Core<const MAX_STACK: usize> {
    stack: [u32; MAX_STACK],
    stack_len: usize,
    /// One bit per GPIO token (pins 0 to 31) that is open.
    gpio_open: u32,
    /// One bit per pin `pwm.write` drove, set *before* the HAL is called.
    pwm_driven: u32,
}

impl<const MAX_STACK: usize> Core<MAX_STACK> {
    pub const fn new() -> Self {
        Self {
            stack: [0; MAX_STACK],
            stack_len: 0,
            gpio_open: 0,
            pwm_driven: 0,
        }
    }

    pub fn push(&mut self, value: u32, ip: usize) -> Result<(), RuntimeError> {
        let Some(slot) = self.stack.get_mut(self.stack_len) else {
            return Err(RuntimeError {
                ip,
                kind: RuntimeErrorKind::StackOverflow,
            });
        };
        *slot = value;
        self.stack_len += 1;
        Ok(())
    }

    pub fn pop(&mut self, ip: usize) -> Result<u32, RuntimeError> {
        let Some(len) = self.stack_len.checked_sub(1) else {
            return Err(RuntimeError {
                ip,
                kind: RuntimeErrorKind::StackUnderflow,
            });
        };
        self.stack_len = len;
        Ok(self.stack.get(len).copied().unwrap_or(0))
    }

    pub fn stack_depth(&self) -> usize {
        self.stack_len
    }

    pub fn holds_resources(&self) -> bool {
        self.gpio_open != 0 || self.pwm_driven != 0
    }

    pub(crate) fn record_gpio_open(&mut self, token: u32) {
        self.gpio_open |= bit(token);
    }

    pub(crate) fn record_gpio_closed(&mut self, token: u32) {
        self.gpio_open &= !bit(token);
    }

    pub(crate) fn gpio_is_open(&self, token: u32) -> bool {
        self.gpio_open & bit(token) != 0
    }

    pub(crate) fn record_pwm_driven(&mut self, pin: u16) {
        self.pwm_driven |= bit(u32::from(pin));
    }

    pub(crate) fn record_pwm_released(&mut self, pin: u16) {
        self.pwm_driven &= !bit(u32::from(pin));
    }

    pub(crate) fn pwm_is_driven(&self, pin: u16) -> bool {
        self.pwm_driven & bit(u32::from(pin)) != 0
    }
}

impl<const MAX_STACK: usize> Default for Core<MAX_STACK> {
    fn default() -> Self {
        Self::new()
    }
}

/// The record bit for token or pin `n`; tokens and pins above 31 share bit
/// 31 (the model keeps 32 bits where the runtime keeps a handle table).
const fn bit(n: u32) -> u32 {
    1 << if n < 32 { n } else { 31 }
}

/// How many record bits there are.
pub(crate) const RECORD_BITS: u16 = 32;

/// The model interpreter, generic over the **image**, not the HAL.
///
/// It holds the image's HAL and never asks for `I::Hal: GpioHal`: it reaches
/// a feature only through that feature's witness.
pub struct Runtime<I: Image, const MAX_STACK: usize> {
    hal: I::Hal,
    core: Core<MAX_STACK>,
}

impl<I: Image, const MAX_STACK: usize> Runtime<I, MAX_STACK> {
    /// The image's feature set: what `validate` tests and `HELLO_ACK` sends.
    pub const FEATURES: FeatureSet = image_features::<I>();

    pub const fn new(hal: I::Hal) -> Self {
        Self {
            hal,
            core: Core::new(),
        }
    }

    pub fn hal(&self) -> &I::Hal {
        &self.hal
    }

    pub fn hal_mut(&mut self) -> &mut I::Hal {
        &mut self.hal
    }

    pub fn core(&self) -> &Core<MAX_STACK> {
        &self.core
    }

    pub fn push(&mut self, value: u32, ip: usize) -> Result<(), RuntimeError> {
        self.core.push(value, ip)
    }

    /// Dispatch one capability call: GPIO and time here, the rest in
    /// [`Self::call_extended`], as the real runtime splits them.
    ///
    /// Every arm starts by taking its feature's witness.
    ///
    /// | the image         | `let Some(w) = ... else`     | what is compiled            |
    /// |-------------------|------------------------------|-----------------------------|
    /// | has the feature   | always the `Some` side       | the arm, with no test       |
    /// | lacks the feature | always the `else` side       | `UnsupportedCapability`     |
    ///
    /// An arm of a feature the image lacks is then the same code as the
    /// default arm, and the compiler merges them.
    #[inline(never)]
    pub fn call(&mut self, capability_id: u16, ip: usize) -> Result<(), RuntimeError> {
        match capability_id {
            CAP_GPIO_OPEN => {
                let Some(gpio) = Witnesses::<I>::GPIO else {
                    return Err(unsupported(ip));
                };
                let mode = self.core.pop(ip)?;
                let pin = self.core.pop(ip)?;
                let token = gpio
                    .gpio_open(&mut self.hal, pin as u16, mode as u16)
                    .map_err(|error| hal_error(ip, error))?;
                self.core.record_gpio_open(token);
                self.core.push(token, ip)
            }
            CAP_GPIO_WRITE => {
                let Some(gpio) = Witnesses::<I>::GPIO else {
                    return Err(unsupported(ip));
                };
                let high = self.core.pop(ip)? != 0;
                let token = self.core.pop(ip)?;
                gpio.gpio_write(&mut self.hal, token, high)
                    .map_err(|error| hal_error(ip, error))
            }
            CAP_GPIO_READ => {
                let Some(gpio) = Witnesses::<I>::GPIO else {
                    return Err(unsupported(ip));
                };
                let token = self.core.pop(ip)?;
                let high = gpio
                    .gpio_read(&mut self.hal, token)
                    .map_err(|error| hal_error(ip, error))?;
                self.core.push(u32::from(high), ip)
            }
            CAP_GPIO_CLOSE => {
                let Some(gpio) = Witnesses::<I>::GPIO else {
                    return Err(unsupported(ip));
                };
                let token = self.core.pop(ip)?;
                gpio.gpio_close(&mut self.hal, token)
                    .map_err(|error| hal_error(ip, error))?;
                self.core.record_gpio_closed(token);
                Ok(())
            }
            CAP_TIME_SLEEP_MS => {
                let Some(time) = Witnesses::<I>::TIME else {
                    return Err(unsupported(ip));
                };
                let duration_ms = self.core.pop(ip)?;
                time.sleep_ms(&mut self.hal, duration_ms as u16)
                    .map_err(|error| hal_error(ip, error))
            }
            CAP_TIME_NOW_MS => {
                // This arm calls no `TimeHal` method: the clock is on the
                // base trait, because the device times run budgets with it.
                // It still takes the witness, or an image without `time`
                // would answer `time.now_ms`. P4's exhaustive test is what
                // catches an arm that forgets.
                let Some(_time) = Witnesses::<I>::TIME else {
                    return Err(unsupported(ip));
                };
                let now = self.hal.now_ms();
                self.core.push(now, ip)
            }
            _ => self.call_extended(capability_id, ip),
        }
    }

    /// Every capability other than GPIO and time. Never inlined, as in the
    /// real runtime, so its frame exists only while one of its calls runs.
    #[inline(never)]
    fn call_extended(&mut self, capability_id: u16, ip: usize) -> Result<(), RuntimeError> {
        match capability_id {
            CAP_PWM_WRITE => {
                let Some(pwm) = Witnesses::<I>::PWM else {
                    return Err(unsupported(ip));
                };
                let duty = self.core.pop(ip)?;
                let pin = self.core.pop(ip)? as u16;
                // Recorded before the HAL call: an adapter may start driving
                // the pin and then answer an error.
                self.core.record_pwm_driven(pin);
                pwm.pwm_write(&mut self.hal, pin, duty as u16)
                    .map_err(|error| hal_error(ip, error))
            }
            _ => Err(unsupported(ip)),
        }
    }

    /// Release everything the program holds, in one pass, attempting every
    /// resource even after one fails. A resource whose release failed stays
    /// recorded.
    ///
    /// The release arms take the same witnesses as the call arms. A record
    /// for a feature the image lacks cannot exist (only that feature's call
    /// arm sets it), so with no witness there is nothing to release.
    #[inline(never)]
    pub fn release_all(&mut self) -> Result<(), RuntimeError> {
        self.core.stack_len = 0;
        let mut first_error = None;
        if let Some(gpio) = Witnesses::<I>::GPIO {
            for token in 0..u32::from(RECORD_BITS) {
                if !self.core.gpio_is_open(token) {
                    continue;
                }
                match gpio.gpio_close(&mut self.hal, token) {
                    Ok(()) => self.core.record_gpio_closed(token),
                    Err(error) => {
                        first_error.get_or_insert(hal_error(0, error));
                    }
                }
            }
        }
        if let Some(pwm) = Witnesses::<I>::PWM {
            for pin in 0..RECORD_BITS {
                if !self.core.pwm_is_driven(pin) {
                    continue;
                }
                match pwm.pwm_release(&mut self.hal, pin) {
                    Ok(()) => self.core.record_pwm_released(pin),
                    Err(error) => {
                        first_error.get_or_insert(hal_error(0, error));
                    }
                }
            }
        }
        match first_error {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
}

/// Stops the build if image `I` breaks a rule among bits (BVM22, section
/// 1), with the rule as the error message. The rules are checked with the
/// port's own facts (`PORT_FACTS`), by the one function that states them
/// (`FeatureSet::first_broken_rule`).
///
/// Called in two places, because neither covers the other:
///
/// | where                         | catches                         | when                    |
/// |-------------------------------|---------------------------------|-------------------------|
/// | `features!`, at the image     | an image nobody links yet       | `cargo check`           |
/// | [`Device`], when it is built  | a generic or hand-written image | `cargo build`, not check |
///
/// The second is evaluated only once the device type is built for a
/// concrete image, which `cargo check` never does. A firmware crate's CI
/// must therefore **build** its image, not only check it.
pub const fn assert_image_rules<I: Image>() {
    if let Some(rule) = image_features::<I>().first_broken_rule(<I::Hal as BoardHal>::PORT_FACTS) {
        panic!("{}", rule.message());
    }
}

/// What the model device can refuse a message with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceError {
    /// The image has no handler for the message (BVM22, "Features by
    /// construction").
    UnsupportedMessage,
    Hal(HalError),
}

/// The model device endpoint: what answers `HELLO` and owns the runtime.
pub struct Device<I: Image, const MAX_STACK: usize> {
    runtime: Runtime<I, MAX_STACK>,
}

impl<I: Image, const MAX_STACK: usize> Device<I, MAX_STACK> {
    /// [`assert_image_rules`] for this device's image, evaluated when the
    /// device type is built for it. This is the guard that holds however the
    /// image was declared. Here it is written by hand, without `features!`:
    ///
    /// ```compile_fail,E0080
    /// # use board_vm_bvm22_image_poc::*;
    /// # use board_vm_ir::features::PortFacts;
    /// # struct Hal;
    /// # impl BoardHal for Hal {
    /// #     const PORT_FACTS: PortFacts = PortFacts { watchdog_latch: false,
    /// #         boot_autorun: false, image_watchdog_shares_program_timer: false };
    /// #     fn now_ms(&self) -> u32 { 0 }
    /// #     fn fault_stop(&mut self) -> bool { true }
    /// # }
    /// # impl StoredProgramsHal for Hal {
    /// #     fn store_program(&mut self, _: u16) -> Result<(), HalError> { Ok(()) }
    /// # }
    /// struct StoreOnly;
    /// impl Image for StoreOnly {
    ///     type Hal = Hal;
    ///     const LIVE_VM: bool = false; // a stored program needs an upload
    ///     type Gpio = Absent;
    ///     type Time = Absent;
    ///     type Pwm = Absent;
    ///     type StoredPrograms = Present;
    /// }
    /// let device = Device::<StoreOnly, 8>::new(Hal);
    /// ```
    const RULES: () = assert_image_rules::<I>();

    pub const fn new(hal: I::Hal) -> Self {
        // Forces the assertion above when this device type is built.
        #[allow(clippy::let_unit_value)]
        let () = Self::RULES;
        Self {
            runtime: Runtime::new(hal),
        }
    }

    pub fn runtime_mut(&mut self) -> &mut Runtime<I, MAX_STACK> {
        &mut self.runtime
    }

    /// The nine bytes the set takes in `HELLO_ACK`. No instance is needed:
    /// they are a constant of the image.
    pub const fn hello_feature_bytes() -> [u8; 9] {
        image_features::<I>().encode()
    }

    /// `PROGRAM_BEGIN`: refused by an image without a live VM.
    pub fn program_begin(&mut self) -> Result<(), DeviceError> {
        if !I::LIVE_VM {
            return Err(DeviceError::UnsupportedMessage);
        }
        Ok(())
    }

    /// `STORE_PROGRAM`: refused by an image without stored programs, whose
    /// HAL then needs no `store_program` at all.
    pub fn store_program(&mut self, program_id: u16) -> Result<(), DeviceError> {
        let Some(stored) = Witnesses::<I>::STORED_PROGRAMS else {
            return Err(DeviceError::UnsupportedMessage);
        };
        stored
            .store_program(self.runtime.hal_mut(), program_id)
            .map_err(DeviceError::Hal)
    }
}
