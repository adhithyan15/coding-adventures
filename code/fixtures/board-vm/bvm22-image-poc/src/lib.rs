//! Proof of concept for [BVM22a](../../../../specs/BVM22a-feature-slots-and-images.md):
//! how a board's feature set, its HAL traits and the interpreter's dispatch
//! are tied together so that they cannot disagree.
//!
//! This is a small model, not the runtime. It has four features (`gpio`,
//! `time`, `pwm`, `stored_programs`) and a stack of plain `u32`s, which is
//! enough to compile every shape the design needs and to disassemble the
//! result. The real traits go into `board-vm-runtime` in BVM22a's step 3.2,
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
//! feature's trait; the compiler checks it, through a bound no other crate
//! can satisfy or get round (`sealed::Fits`). The only way to call a
//! feature's HAL method is to hand over a value of the slot type (a
//! *witness*), and an `Absent` slot has no value to hand over. So:
//!
//! ```text
//!   slot is Present  <=>  the HAL implements the trait      (the Fits bound)
//!                    <=>  the bit is set                    (image_features)
//!                    <=>  the arm can reach the HAL         (the witness)
//! ```
//!
//! The guard is the **bound**, not the witness's secrecy. A `Present` value
//! is not a secret (any image with a feature hands one out); what cannot be
//! done is to give an image a `Present` slot for a HAL without the trait.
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

use board_vm_ir::features::{Feature, FeatureSet, PortFacts as RuleFacts};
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

/// What a **port** knows about its hardware that no bit records and some
/// rule among bits needs. The same for every image built on the port.
///
/// There is no `Default`: a port states the fact.
///
/// (Today `board_vm_ir::features::PortFacts` also holds the two facts that
/// are about an image, not a port. BVM22a's step 3.2 splits it as here; see
/// [`ImageFacts`].)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PortFacts {
    /// The port can tell a watchdog reset from any other, and keeps that in
    /// storage that survives every reset.
    pub watchdog_latch: bool,
}

/// What is true of one **image** that no bit records and some rule needs.
/// Two images over one HAL can differ in these: a bench image and a
/// shipping image of one board, for example.
///
/// | fact                                  | the careful answer | why                                    |
/// |---------------------------------------|--------------------|----------------------------------------|
/// | `boot_autorun`                        | `true`             | then stored programs need background runs |
/// | `image_watchdog_shares_program_timer` | `true`             | then the image cannot offer `watchdog`  |
///
/// [`features!`] is written so that saying nothing never gives the
/// permissive answer by accident; see its table of names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageFacts {
    /// The image runs a stored program at boot.
    pub boot_autorun: bool,
    /// The image feeds a watchdog of its own from the timer the program's
    /// watchdog calls would use.
    pub image_watchdog_shares_program_timer: bool,
}

/// What every board has, with or without any feature.
///
/// Everything here is used by the device or the runtime for its own work,
/// not on a program's behalf: the clock times run budgets, and the
/// fault-stop hook is the last resort when a release fails.
pub trait BoardHal {
    /// What the port knows about its hardware that no bit records.
    /// Required, with no default.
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

    /// "This slot type may fill feature `Tag`'s slot in an image whose HAL
    /// is `H`." Every slot trait requires it, and it is implemented exactly
    /// twice per feature, next to the feature's HAL trait:
    ///
    /// | slot type | fits when                           |
    /// |-----------|-------------------------------------|
    /// | `Present` | `H` implements the feature's trait  |
    /// | `Absent`  | always                              |
    ///
    /// This is the seal. [`Slot`] alone stops a *new* slot type, but not a
    /// crate implementing a slot trait for `Present` with a HAL type of its
    /// own: Rust allows `impl PwmSlot<MyHal> for Present` in the crate that
    /// owns `MyHal`. With this bound that impl needs
    /// `Present: Fits<MyHal, Pwm>`, which holds only if `MyHal: PwmHal`,
    /// and then the impl collides with this crate's own. So for every HAL
    /// type there is one slot implementation, this crate's, or none.
    pub trait Fits<H, Tag> {}
}

/// The slot of a feature the image has. Its one value is the witness an arm
/// needs to call the feature's HAL methods.
///
/// The value is not a secret: [`Witnesses`] hands it out for every feature
/// an image has, and it is `Copy`. Holding one gives nothing, because the
/// only thing it can do is call a HAL that implements the feature's trait,
/// which anyone holding that HAL can do anyway. What protects the design is
/// that an image cannot *have* a `Present` slot unless its HAL implements
/// the trait (`sealed::Fits`). The private field only keeps the type from
/// being mistaken for something a caller is meant to construct.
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
            $(
                base fn $base:ident(&self) -> $base_ret:ty;
            )*
        }
    )*) => {
        /// One marker type per feature, naming the feature in
        /// `sealed::Fits`. Private: nothing outside this crate can name one.
        mod tags {
            $(pub struct $feature;)*
        }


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
            /// implements the feature's trait, [`Absent`] otherwise.
            ///
            /// Sealed twice over: `sealed::Slot` admits no other slot type,
            /// and `sealed::Fits` admits no other implementation for those
            /// two types.
            pub trait $slot<H: BoardHal>:
                sealed::Slot + sealed::Fits<H, tags::$feature>
            {
                $(
                    /// Forwards to the HAL. Callable only with a witness.
                    fn $method(self, hal: &mut H $(, $arg: $ty)*) -> $ret;
                )*
                $(
                    /// Forwards to the method of the same name on
                    /// [`BoardHal`]. The HAL has it on every board; a
                    /// *program* reaches it only in an image with this
                    /// feature, so the arm goes through the witness.
                    fn $base(self, hal: &H) -> $base_ret;
                )*
            }

            impl<H: $hal> sealed::Fits<H, tags::$feature> for Present {}
            impl<H: BoardHal> sealed::Fits<H, tags::$feature> for Absent {}

            impl<H: $hal> $slot<H> for Present {
                $(
                    #[inline(always)]
                    fn $method(self, hal: &mut H $(, $arg: $ty)*) -> $ret {
                        hal.$method($($arg),*)
                    }
                )*
                $(
                    #[inline(always)]
                    fn $base(self, hal: &H) -> $base_ret {
                        hal.$base()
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
                $(
                    fn $base(self, _hal: &H) -> $base_ret {
                        match self {}
                    }
                )*
            }
        )*

        /// One firmware image: a HAL type and, per feature, whether the
        /// image has it.
        ///
        /// Written by [`features!`]. Writing it by hand is allowed and
        /// equally safe: a slot is `Present` only if the HAL implements the
        /// trait, and a set that breaks a rule among bits cannot be read by
        /// anything (see [`image_features`]).
        pub trait Image {
            /// The board's HAL.
            type Hal: BoardHal;

            /// Whether the image accepts uploads and runs them. A plain
            /// flag: it needs nothing of the HAL, and stating it is what
            /// puts the upload handlers in the image.
            const LIVE_VM: bool;

            /// What is true of this image that no bit records. Required,
            /// with no default.
            const FACTS: ImageFacts;

            $(
                /// This feature's slot.
                type $feature: $slot<Self::Hal>;
            )*
        }

        /// The slots of image `I` as bits, with no rule checked. Private:
        /// the only reader is `Witnesses::FEATURES`, which checks.
        const fn slots_as_bits<I: Image>() -> FeatureSet {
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

        /// The feature set of image `I`, computed from its slots and
        /// checked against the rules among bits (BVM22, section 1). This is
        /// the only way to a firmware image's set, so the bit in
        /// `HELLO_ACK`, the validator's test and the dispatch all read one
        /// fact, and none of them can read a set that breaks a rule.
        ///
        /// It is a free function, not a constant an image could override.
        /// For an image that breaks a rule it does not return: the program
        /// that mentions it does not build (it reads
        /// [`Witnesses::FEATURES`]).
        pub const fn image_features<I: Image>() -> FeatureSet {
            Witnesses::<I>::FEATURES
        }

        /// Where the dispatch, the device and the fast loop read image
        /// `I`'s set and its witnesses: `Some(witness)` for a feature it
        /// has, `None` otherwise. Each is a constant of the image, so the
        /// test folds away when the code is compiled for that image.
        pub struct Witnesses<I>(PhantomData<I>);

        impl<I: Image> Witnesses<I> {
            /// The image's set, or no build.
            ///
            /// The rules are checked **here, where the set is made**, with
            /// the port's facts and the image's, by the one function that
            /// states them (`FeatureSet::first_broken_rule`). Every other
            /// way to the set or to a witness reads this constant:
            ///
            /// | reader                              | reads this through            |
            /// |-------------------------------------|-------------------------------|
            /// | [`image_features`]                  | directly                      |
            /// | `Runtime::FEATURES`, `Runtime::new` | `image_features`              |
            /// | every witness below                 | its first line                |
            /// | `Device` (`HELLO_ACK`, handlers)    | `image_features`, a witness   |
            /// | `features!`, at the declaration     | [`assert_image_rules`]        |
            ///
            /// So a runtime used with no device (an ejected or embedded
            /// image, the bench) is checked exactly as a device is.
            pub const FEATURES: FeatureSet = {
                let set = slots_as_bits::<I>();
                let facts = RuleFacts {
                    watchdog_latch: <I::Hal as BoardHal>::PORT_FACTS.watchdog_latch,
                    boot_autorun: I::FACTS.boot_autorun,
                    image_watchdog_shares_program_timer: I::FACTS
                        .image_watchdog_shares_program_timer,
                };
                match set.first_broken_rule(facts) {
                    None => set,
                    Some(rule) => panic!("{}", rule.message()),
                }
            };

            $(
                /// This feature's witness, if the image has the feature.
                pub const $witness: Option<I::$feature> = {
                    // No witness of an image whose set breaks a rule.
                    let _checked: FeatureSet = Self::FEATURES;
                    <I::$feature as sealed::Slot>::WITNESS
                };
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
        // The clock is on `BoardHal`; `time.now_ms` reads it through here.
        base fn now_ms(&self) -> u32;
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
/// The names it knows are the constants of [`feature_names`]. Besides
/// features there are two image facts ([`ImageFacts`]), named so that
/// leaving one out is never the permissive answer:
///
/// | name                 | listed                                         | not listed                                   |
/// |----------------------|------------------------------------------------|----------------------------------------------|
/// | `boot_autorun`       | the image runs a stored program at boot        | it does not, and has no code that could: the device's boot path runs one only for an image with the fact |
/// | `own_watchdog_timer` | the program's watchdog has a timer to itself   | the timer is taken to be shared, so the image cannot list `watchdog` |
///
/// ```
/// use board_vm_bvm22_image_poc::*;
/// use board_vm_ir::features::{Feature, FeatureSet};
///
/// struct Hal;
/// impl BoardHal for Hal {
///     const PORT_FACTS: PortFacts = PortFacts { watchdog_latch: false };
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
/// # struct Hal;
/// # impl BoardHal for Hal {
/// #     const PORT_FACTS: PortFacts = PortFacts { watchdog_latch: false };
/// #     fn now_ms(&self) -> u32 { 0 }
/// #     fn fault_stop(&mut self) -> bool { true }
/// # }
/// features!(image Lying for Hal: live_vm, pwm);
/// ```
///
/// A feature with no HAL trait (`pin_interrupts` is reserved), or a
/// misspelt one. The error is "cannot find value `pin_interrupts` in module
/// `feature_names`":
///
/// ```compile_fail,E0425
/// # use board_vm_bvm22_image_poc::*;
/// # struct Hal;
/// # impl BoardHal for Hal {
/// #     const PORT_FACTS: PortFacts = PortFacts { watchdog_latch: false };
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
/// # struct Hal;
/// # impl BoardHal for Hal {
/// #     const PORT_FACTS: PortFacts = PortFacts { watchdog_latch: false };
/// #     fn now_ms(&self) -> u32 { 0 }
/// #     fn fault_stop(&mut self) -> bool { true }
/// # }
/// # impl StoredProgramsHal for Hal {
/// #     fn store_program(&mut self, _: u16) -> Result<(), HalError> { Ok(()) }
/// # }
/// features!(image StoreOnly for Hal: stored_programs);
/// ```
///
/// A slot type of your own (`sealed::Slot` admits two types):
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
/// A slot *implementation* of your own for `Present`, with a HAL type of
/// yours that has no PWM. Rust's rules on who may implement what allow the
/// `impl` (the HAL type is local); the `sealed::Fits` bound refuses it, with
/// "the trait bound `MyHal: PwmHal` is not satisfied". Without that bound
/// this compiled, set the PWM bit and ran the forged body:
///
/// ```compile_fail,E0277
/// # use board_vm_bvm22_image_poc::*;
/// struct MyHal;
/// impl BoardHal for MyHal {
///     const PORT_FACTS: PortFacts = PortFacts { watchdog_latch: false };
///     fn now_ms(&self) -> u32 { 0 }
///     fn fault_stop(&mut self) -> bool { true }
/// }
/// // MyHal does not implement PwmHal.
/// impl PwmSlot<MyHal> for Present {
///     fn pwm_write(self, _: &mut MyHal, _: u16, _: u16) -> Result<(), HalError> { Ok(()) }
///     fn pwm_release(self, _: &mut MyHal, _: u16) -> Result<(), HalError> { Ok(()) }
/// }
/// ```
///
/// The same for a HAL that does have PWM: the bound holds, and so the
/// `impl` collides with this crate's own.
///
/// ```compile_fail,E0119
/// # use board_vm_bvm22_image_poc::*;
/// # struct MyHal;
/// # impl BoardHal for MyHal {
/// #     const PORT_FACTS: PortFacts = PortFacts { watchdog_latch: false };
/// #     fn now_ms(&self) -> u32 { 0 }
/// #     fn fault_stop(&mut self) -> bool { true }
/// # }
/// impl PwmHal for MyHal {
///     fn pwm_write(&mut self, _: u16, _: u16) -> Result<(), HalError> { Ok(()) }
///     fn pwm_release(&mut self, _: u16) -> Result<(), HalError> { Ok(()) }
/// }
/// impl PwmSlot<MyHal> for Present {
///     fn pwm_write(self, _: &mut MyHal, _: u16, _: u16) -> Result<(), HalError> { Err(HalError::BoardFault) }
///     fn pwm_release(self, _: &mut MyHal, _: u16) -> Result<(), HalError> { Ok(()) }
/// }
/// ```
///
/// And for `Absent`, which fits every HAL and so always collides:
///
/// ```compile_fail,E0119
/// # use board_vm_bvm22_image_poc::*;
/// # struct MyHal;
/// # impl BoardHal for MyHal {
/// #     const PORT_FACTS: PortFacts = PortFacts { watchdog_latch: false };
/// #     fn now_ms(&self) -> u32 { 0 }
/// #     fn fault_stop(&mut self) -> bool { true }
/// # }
/// impl PwmSlot<MyHal> for Absent {
///     fn pwm_write(self, _: &mut MyHal, _: u16, _: u16) -> Result<(), HalError> { Ok(()) }
///     fn pwm_release(self, _: &mut MyHal, _: u16) -> Result<(), HalError> { Ok(()) }
/// }
/// ```
///
/// `Present` cannot be constructed (its field is private). This is tidiness,
/// not the guard: a `Present` can be copied out of [`Witnesses`] for any
/// feature an image has, and gives its holder nothing.
///
/// ```compile_fail,E0423
/// # use board_vm_bvm22_image_poc::*;
/// let forged = Present(());
/// ```
///
/// An image that runs a stored program at boot needs background runs, which
/// no image has yet ("stored_programs with boot autorun requires
/// background_runs"):
///
/// ```compile_fail,E0080
/// # use board_vm_bvm22_image_poc::*;
/// # struct Hal;
/// # impl BoardHal for Hal {
/// #     const PORT_FACTS: PortFacts = PortFacts { watchdog_latch: false };
/// #     fn now_ms(&self) -> u32 { 0 }
/// #     fn fault_stop(&mut self) -> bool { true }
/// # }
/// # impl StoredProgramsHal for Hal {
/// #     fn store_program(&mut self, _: u16) -> Result<(), HalError> { Ok(()) }
/// # }
/// features!(image Autorun for Hal: live_vm, stored_programs, boot_autorun);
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
    // until the parameters are chosen; the check then happens wherever the
    // chosen image's set or a witness is first read.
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
            const FACTS: $crate::ImageFacts = $crate::ImageFacts {
                boot_autorun: $crate::__bvm22_listed!(boot_autorun; $($listed)*; true; false),
                // Inverted on purpose: saying nothing means "shared", the
                // answer that forbids `watchdog`.
                image_watchdog_shares_program_timer:
                    $crate::__bvm22_listed!(own_watchdog_timer; $($listed)*; false; true),
            };
            type Gpio = $crate::__bvm22_slot!(gpio; $($listed)*);
            type Time = $crate::__bvm22_slot!(time; $($listed)*);
            type Pwm = $crate::__bvm22_slot!(pwm; $($listed)*);
            type StoredPrograms = $crate::__bvm22_slot!(stored_programs; $($listed)*);
        }

        // Every listed name must be one the macro knows. Without this a
        // misspelt name would silently mean "absent". An unknown name is
        // error E0425, "cannot find value `...` in module `feature_names`".
        const _: () = {
            $(let _: () = $crate::feature_names::$listed;)*
        };
    };
}

/// `$yes` if the wanted name is in the list, else `$no`. One rule per name:
/// a literal name in a pattern matches only itself, which is how a
/// `macro_rules!` macro compares two names.
#[doc(hidden)]
#[macro_export]
macro_rules! __bvm22_listed {
    (live_vm; live_vm $($rest:ident)*; $yes:expr; $no:expr) => { $yes };
    (boot_autorun; boot_autorun $($rest:ident)*; $yes:expr; $no:expr) => { $yes };
    (own_watchdog_timer; own_watchdog_timer $($rest:ident)*; $yes:expr; $no:expr) => { $yes };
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

/// The names [`features!`] accepts, one constant each. The macro looks each
/// listed name up here, so a name that is not here (a reserved feature, a
/// feature with no handlers yet, a misspelling) is an ordinary "cannot find
/// value" error (E0425) pointing at the name.
#[allow(non_upper_case_globals)]
pub mod feature_names {
    /// Bit 0: the image accepts uploads and runs them.
    pub const live_vm: () = ();
    /// Bit 1.
    pub const stored_programs: () = ();
    /// Bit 3.
    pub const gpio: () = ();
    /// Bit 4.
    pub const time: () = ();
    /// Bit 5.
    pub const pwm: () = ();
    /// An image fact, not a bit: the image runs a stored program at boot.
    pub const boot_autorun: () = ();
    /// An image fact, not a bit: the program's watchdog has a timer the
    /// image's own watchdog does not use.
    pub const own_watchdog_timer: () = ();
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
    /// Checked against the rules among bits where it is made
    /// ([`Witnesses::FEATURES`]).
    pub const FEATURES: FeatureSet = image_features::<I>();

    /// A runtime for image `I`. An image whose set breaks a rule has no
    /// runtime: this does not build for it, with or without a device around
    /// it. Hand-written, and used with no device at all:
    ///
    /// ```compile_fail,E0080
    /// # use board_vm_bvm22_image_poc::*;
    /// # struct Hal;
    /// # impl BoardHal for Hal {
    /// #     const PORT_FACTS: PortFacts = PortFacts { watchdog_latch: false };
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
    ///     const FACTS: ImageFacts = ImageFacts {
    ///         boot_autorun: false,
    ///         image_watchdog_shares_program_timer: true,
    ///     };
    ///     type Gpio = Absent;
    ///     type Time = Absent;
    ///     type Pwm = Absent;
    ///     type StoredPrograms = Present;
    /// }
    /// let runtime = Runtime::<StoreOnly, 8>::new(Hal);
    /// ```
    ///
    /// Reading only the set fails the same way:
    ///
    /// ```compile_fail,E0080
    /// # use board_vm_bvm22_image_poc::*;
    /// # struct Hal;
    /// # impl BoardHal for Hal {
    /// #     const PORT_FACTS: PortFacts = PortFacts { watchdog_latch: false };
    /// #     fn now_ms(&self) -> u32 { 0 }
    /// #     fn fault_stop(&mut self) -> bool { true }
    /// # }
    /// # impl StoredProgramsHal for Hal {
    /// #     fn store_program(&mut self, _: u16) -> Result<(), HalError> { Ok(()) }
    /// # }
    /// # struct StoreOnly;
    /// # impl Image for StoreOnly {
    /// #     type Hal = Hal;
    /// #     const LIVE_VM: bool = false;
    /// #     const FACTS: ImageFacts = ImageFacts { boot_autorun: false,
    /// #         image_watchdog_shares_program_timer: true };
    /// #     type Gpio = Absent;
    /// #     type Time = Absent;
    /// #     type Pwm = Absent;
    /// #     type StoredPrograms = Present;
    /// # }
    /// let set = Runtime::<StoreOnly, 8>::FEATURES;
    /// ```
    ///
    /// And so does taking one witness, or the bytes for `HELLO_ACK`:
    ///
    /// ```compile_fail,E0080
    /// # use board_vm_bvm22_image_poc::*;
    /// # struct Hal;
    /// # impl BoardHal for Hal {
    /// #     const PORT_FACTS: PortFacts = PortFacts { watchdog_latch: false };
    /// #     fn now_ms(&self) -> u32 { 0 }
    /// #     fn fault_stop(&mut self) -> bool { true }
    /// # }
    /// # impl StoredProgramsHal for Hal {
    /// #     fn store_program(&mut self, _: u16) -> Result<(), HalError> { Ok(()) }
    /// # }
    /// # struct StoreOnly;
    /// # impl Image for StoreOnly {
    /// #     type Hal = Hal;
    /// #     const LIVE_VM: bool = false;
    /// #     const FACTS: ImageFacts = ImageFacts { boot_autorun: false,
    /// #         image_watchdog_shares_program_timer: true };
    /// #     type Gpio = Absent;
    /// #     type Time = Absent;
    /// #     type Pwm = Absent;
    /// #     type StoredPrograms = Present;
    /// # }
    /// let witness = Witnesses::<StoreOnly>::STORED_PROGRAMS;
    /// ```
    ///
    /// ```compile_fail,E0080
    /// # use board_vm_bvm22_image_poc::*;
    /// # struct Hal;
    /// # impl BoardHal for Hal {
    /// #     const PORT_FACTS: PortFacts = PortFacts { watchdog_latch: false };
    /// #     fn now_ms(&self) -> u32 { 0 }
    /// #     fn fault_stop(&mut self) -> bool { true }
    /// # }
    /// # impl StoredProgramsHal for Hal {
    /// #     fn store_program(&mut self, _: u16) -> Result<(), HalError> { Ok(()) }
    /// # }
    /// # struct StoreOnly;
    /// # impl Image for StoreOnly {
    /// #     type Hal = Hal;
    /// #     const LIVE_VM: bool = false;
    /// #     const FACTS: ImageFacts = ImageFacts { boot_autorun: false,
    /// #         image_watchdog_shares_program_timer: true };
    /// #     type Gpio = Absent;
    /// #     type Time = Absent;
    /// #     type Pwm = Absent;
    /// #     type StoredPrograms = Present;
    /// # }
    /// let bytes = Device::<StoreOnly, 8>::hello_feature_bytes();
    /// ```
    pub const fn new(hal: I::Hal) -> Self {
        // Reads the checked set, so this type does not build for an image
        // that breaks a rule.
        let _checked: FeatureSet = Self::FEATURES;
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
    /// Every arm starts by taking its feature's witness, and reaches the
    /// HAL only by handing the witness `&mut self.hal`. No arm writes
    /// `self.hal.` followed by a method: a test reads this file and says so
    /// (`tests/images.rs`, "no arm reaches the HAL except through a
    /// witness"). That closes the one gap the types leave, the base trait's
    /// own methods (`now_ms`), which every HAL has.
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
                // The clock is on the base trait, because the device times
                // run budgets with it on every board. A program reads it
                // through the time slot all the same, so this arm cannot be
                // written without the witness.
                let Some(time) = Witnesses::<I>::TIME else {
                    return Err(unsupported(ip));
                };
                let now = time.now_ms(&self.hal);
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

/// Stops the build, where it is called from a constant, if image `I`
/// breaks a rule among bits (BVM22, section 1), with the rule as the error.
///
/// It only reads the checked set ([`Witnesses::FEATURES`]); the check is
/// there, not here. [`features!`] calls this at the declaration, so that a
/// broken image fails `cargo check` even when nothing uses it yet:
///
/// | image                                   | fails at                     | under                      |
/// |-----------------------------------------|------------------------------|----------------------------|
/// | `features!`, one concrete HAL           | the declaration              | `cargo check`              |
/// | `features!`, generic, or hand-written   | the first read of its set or a witness, once the image is chosen | `cargo build`, not `check` |
///
/// The second row is why a firmware crate's CI must **build** its image.
pub const fn assert_image_rules<I: Image>() {
    let _checked: FeatureSet = image_features::<I>();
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
    /// A device for image `I`. It needs no rule check of its own: the
    /// runtime it holds does not build for an image that breaks a rule.
    pub const fn new(hal: I::Hal) -> Self {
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
