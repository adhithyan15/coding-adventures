//! The image crate's side of BVM22a, from a crate that owns neither the
//! runtime's traits nor the port's HAL type: exactly where a firmware crate
//! or a test stands.
//!
//! What is shown:
//!
//! 1. one fake HAL, several images over it (the fake pattern);
//! 2. an image over the Uno-shaped generic port type, with a backend
//!    defined here (the orphan rule does not get in the way);
//! 3. P4, exhaustively: for all 65,536 call ids the feature set admits the
//!    call exactly when the dispatch reaches an arm;
//! 4. fault injection: every HAL method fails with every error, the fault
//!    is reported, the release runs, and the next call works;
//! 5. the device: the bytes for `HELLO_ACK`, and the handlers an image
//!    lacks.

use board_vm_bvm22_image_poc::uno_shape::{
    Minima, UnoBackend, UnoBoard, UnoPwmBackend, UnoVariant, Wifi,
};
use board_vm_bvm22_image_poc::{
    features, image_features, BoardHal, Device, DeviceError, GpioHal, HalError, Image, ImageFacts,
    PortFacts, PwmHal, Runtime, RuntimeErrorKind, StoredProgramsHal, TimeHal, Witnesses,
};
use board_vm_ir::features::{Feature, FeatureSet};
use board_vm_ir::{
    CAP_GPIO_CLOSE, CAP_GPIO_OPEN, CAP_GPIO_READ, CAP_GPIO_WRITE, CAP_PWM_WRITE, CAP_TIME_NOW_MS,
    CAP_TIME_SLEEP_MS,
};

// ---------------------------------------------------------------------------
// 1. One fake HAL, several images
// ---------------------------------------------------------------------------

/// Every HAL method the fake has, so a test can name the one to fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Method {
    GpioOpen,
    GpioWrite,
    GpioRead,
    GpioClose,
    SleepMs,
    PwmWrite,
    PwmRelease,
    StoreProgram,
}

const FALLIBLE: [Method; 8] = [
    Method::GpioOpen,
    Method::GpioWrite,
    Method::GpioRead,
    Method::GpioClose,
    Method::SleepMs,
    Method::PwmWrite,
    Method::PwmRelease,
    Method::StoreProgram,
];

const ERRORS: [HalError; 4] = [
    HalError::InvalidPin,
    HalError::UnsupportedMode,
    HalError::ResourceBusy,
    HalError::BoardFault,
];

/// The one fake HAL of this file. It implements **every** feature trait,
/// records every call, and fails where it is told to.
///
/// What a test varies, and where:
///
/// | varies                                   | how                                  |
/// |------------------------------------------|--------------------------------------|
/// | which features the image has             | a `features!` line (compile time)    |
/// | which HAL call fails, with what, and how often | `fail` (run time)              |
///
/// The first is fixed when the image is built, as on a real board. The
/// second is a value, as a fault is.
#[derive(Default)]
struct FakeHal {
    calls: Vec<Method>,
    /// Fail this method with this error this many times.
    fail: Option<(Method, HalError, u32)>,
    now_ms: u32,
}

impl FakeHal {
    fn failing(method: Method, error: HalError, times: u32) -> Self {
        Self {
            fail: Some((method, error, times)),
            ..Self::default()
        }
    }

    fn enter(&mut self, method: Method) -> Result<(), HalError> {
        self.calls.push(method);
        match &mut self.fail {
            Some((failing, error, times)) if *failing == method && *times > 0 => {
                *times -= 1;
                Err(*error)
            }
            _ => Ok(()),
        }
    }

    fn count(&self, method: Method) -> usize {
        self.calls
            .iter()
            .filter(|&&called| called == method)
            .count()
    }
}

impl BoardHal for FakeHal {
    const PORT_FACTS: PortFacts = PortFacts {
        watchdog_latch: false,
    };

    fn now_ms(&self) -> u32 {
        self.now_ms
    }

    fn fault_stop(&mut self) -> bool {
        true
    }
}

impl GpioHal for FakeHal {
    fn gpio_open(&mut self, pin: u16, _mode: u16) -> Result<u32, HalError> {
        self.enter(Method::GpioOpen)?;
        Ok(u32::from(pin))
    }
    fn gpio_write(&mut self, _token: u32, _high: bool) -> Result<(), HalError> {
        self.enter(Method::GpioWrite)
    }
    fn gpio_read(&mut self, _token: u32) -> Result<bool, HalError> {
        self.enter(Method::GpioRead)?;
        Ok(true)
    }
    fn gpio_close(&mut self, _token: u32) -> Result<(), HalError> {
        self.enter(Method::GpioClose)
    }
}

impl TimeHal for FakeHal {
    fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
        self.enter(Method::SleepMs)?;
        self.now_ms += u32::from(duration_ms);
        Ok(())
    }
}

impl PwmHal for FakeHal {
    fn pwm_write(&mut self, _pin: u16, _duty: u16) -> Result<(), HalError> {
        self.enter(Method::PwmWrite)
    }
    fn pwm_release(&mut self, _pin: u16) -> Result<(), HalError> {
        self.enter(Method::PwmRelease)
    }
}

impl StoredProgramsHal for FakeHal {
    fn store_program(&mut self, _program_id: u16) -> Result<(), HalError> {
        self.enter(Method::StoreProgram)
    }
}

// Five images over the one fake. Each is a line; none adds a HAL.
features!(image Ejected for FakeHal: );
features!(image Blink for FakeHal: live_vm, gpio, time);
features!(image ClockOnly for FakeHal: live_vm, time);
features!(image PwmOnly for FakeHal: live_vm, pwm);
features!(
    /// Everything the model has.
    image Full for FakeHal: live_vm, stored_programs, gpio, time, pwm
);

fn set(features: &[Feature]) -> FeatureSet {
    features
        .iter()
        .fold(FeatureSet::EMPTY, |set, &feature| set.with(feature))
}

#[test]
fn an_image_s_set_is_exactly_the_features_it_lists() {
    assert_eq!(image_features::<Ejected>(), FeatureSet::EMPTY);
    assert_eq!(
        image_features::<Blink>(),
        set(&[Feature::LiveVm, Feature::Gpio, Feature::Time])
    );
    assert_eq!(
        image_features::<ClockOnly>(),
        set(&[Feature::LiveVm, Feature::Time])
    );
    assert_eq!(
        image_features::<PwmOnly>(),
        set(&[Feature::LiveVm, Feature::Pwm])
    );
    assert_eq!(
        image_features::<Full>(),
        set(&[
            Feature::LiveVm,
            Feature::StoredPrograms,
            Feature::Gpio,
            Feature::Time,
            Feature::Pwm
        ])
    );
}

#[test]
fn the_runtime_and_the_device_report_the_same_set() {
    assert_eq!(Runtime::<Blink, 8>::FEATURES, image_features::<Blink>());
    // BVM22's example: a live VM, GPIO and time.
    assert_eq!(
        Device::<Blink, 8>::hello_feature_bytes(),
        [0x01, 0x19, 0, 0, 0, 0, 0, 0, 0]
    );
}

// ---------------------------------------------------------------------------
// 2. An image over the port's generic HAL, with a backend defined here
// ---------------------------------------------------------------------------

/// A backend with PWM, defined in this crate as a firmware crate defines its
/// own.
#[derive(Default)]
struct LocalBackend {
    pwm_writes: u32,
    gpio_writes: u32,
}

impl UnoBackend for LocalBackend {
    fn configure_gpio(&mut self, _pin: u8, _mode: u16) -> Result<(), HalError> {
        Ok(())
    }
    fn write_gpio(&mut self, _pin: u8, _high: bool) -> Result<(), HalError> {
        self.gpio_writes += 1;
        Ok(())
    }
    fn read_gpio(&mut self, _pin: u8) -> Result<bool, HalError> {
        Ok(false)
    }
    fn release_gpio(&mut self, _pin: u8) -> Result<(), HalError> {
        Ok(())
    }
    fn sleep_ms(&mut self, _duration_ms: u16) -> Result<(), HalError> {
        Ok(())
    }
    fn now_ms(&self) -> u32 {
        7
    }
}

impl UnoPwmBackend for LocalBackend {
    fn write_pwm(&mut self, _pin: u8, _duty: u16) -> Result<(), HalError> {
        self.pwm_writes += 1;
        Ok(())
    }
    fn release_pwm(&mut self, _pin: u8) -> Result<(), HalError> {
        Ok(())
    }
}

/// A backend without PWM: it does not implement `UnoPwmBackend`, so
/// `UnoBoard<_, GpioOnlyBackend>` is not a `PwmHal`, and an image that
/// listed `pwm` over it would not compile.
#[derive(Default)]
struct GpioOnlyBackend;

impl UnoBackend for GpioOnlyBackend {
    fn configure_gpio(&mut self, _pin: u8, _mode: u16) -> Result<(), HalError> {
        Ok(())
    }
    fn write_gpio(&mut self, _pin: u8, _high: bool) -> Result<(), HalError> {
        Ok(())
    }
    fn read_gpio(&mut self, _pin: u8) -> Result<bool, HalError> {
        Ok(false)
    }
    fn release_gpio(&mut self, _pin: u8) -> Result<(), HalError> {
        Ok(())
    }
    fn sleep_ms(&mut self, _duration_ms: u16) -> Result<(), HalError> {
        Ok(())
    }
    fn now_ms(&self) -> u32 {
        0
    }
}

// The firmware crate's images: a type of this crate for a HAL of the port's.
features!(image WifiLive for UnoBoard<Wifi, LocalBackend>: live_vm, gpio, time, pwm);
features!(image WifiBench for UnoBoard<Wifi, LocalBackend>: live_vm, gpio, time);
features!(image MinimaBlink for UnoBoard<Minima, GpioOnlyBackend>: live_vm, gpio, time);

// One declaration for every backend with PWM, as a port crate could ship
// it: the image is generic, and the bound is the feature's backend trait.
features!(
    image AnyUnoWithPwm<V, B> for UnoBoard<V, B>
    where [V: UnoVariant, B: UnoPwmBackend]: live_vm, gpio, time, pwm
);

#[test]
fn a_firmware_crate_declares_images_over_the_port_s_generic_hal() {
    assert_eq!(
        image_features::<WifiLive>(),
        set(&[Feature::LiveVm, Feature::Gpio, Feature::Time, Feature::Pwm])
    );
    // Two images of one board differ only in their bits (BVM22, "Host
    // tables"): the bench image leaves PWM out though the HAL has it.
    assert_eq!(
        image_features::<WifiBench>(),
        set(&[Feature::LiveVm, Feature::Gpio, Feature::Time])
    );
    assert_eq!(
        image_features::<MinimaBlink>(),
        image_features::<WifiBench>()
    );
    assert_eq!(
        image_features::<AnyUnoWithPwm<Minima, LocalBackend>>(),
        image_features::<WifiLive>()
    );
}

#[test]
fn pwm_reaches_the_backend_only_in_the_image_that_lists_it() {
    let mut live = Runtime::<WifiLive, 8>::new(UnoBoard::new(LocalBackend::default()));
    live.push(9, 0).unwrap(); // pin
    live.push(500, 0).unwrap(); // duty
    assert_eq!(live.call(CAP_PWM_WRITE, 3), Ok(()));
    assert_eq!(live.hal().backend().pwm_writes, 1);

    let mut bench = Runtime::<WifiBench, 8>::new(UnoBoard::new(LocalBackend::default()));
    bench.push(9, 0).unwrap();
    bench.push(500, 0).unwrap();
    let refused = bench.call(CAP_PWM_WRITE, 3).unwrap_err();
    assert_eq!(refused.kind, RuntimeErrorKind::UnsupportedCapability);
    assert_eq!(refused.ip, 3);
    // Refused before anything was popped or recorded, like the default arm.
    assert_eq!(bench.core().stack_depth(), 2);
    assert!(!bench.core().holds_resources());
    assert_eq!(bench.hal().backend().pwm_writes, 0);
}

// ---------------------------------------------------------------------------
// 3. P4, exhaustively
// ---------------------------------------------------------------------------

/// Whether the dispatch of image `I` reaches an arm for `id`: anything but
/// `UnsupportedCapability`. The stack is empty, so a reached arm stops at
/// its first pop with `StackUnderflow`, or succeeds (`time.now_ms` pops
/// nothing); either way the HAL was not asked to do anything harmful.
fn reaches_an_arm<I>(id: u16) -> bool
where
    I: Image<Hal = FakeHal>,
{
    let mut runtime = Runtime::<I, 8>::new(FakeHal::default());
    !matches!(
        runtime.call(id, 0),
        Err(error) if error.kind == RuntimeErrorKind::UnsupportedCapability
    )
}

/// The ids for which the feature set and the dispatch disagree.
fn p4_disagreements<I>(features: FeatureSet) -> Vec<u16>
where
    I: Image<Hal = FakeHal>,
{
    (0..=u16::MAX)
        .filter(|&id| features.supports_call(id) != reaches_an_arm::<I>(id))
        .collect()
}

#[test]
fn p4_the_set_admits_a_call_exactly_when_the_dispatch_has_an_arm() {
    assert_eq!(p4_disagreements::<Ejected>(image_features::<Ejected>()), []);
    assert_eq!(p4_disagreements::<Blink>(image_features::<Blink>()), []);
    assert_eq!(
        p4_disagreements::<ClockOnly>(image_features::<ClockOnly>()),
        []
    );
    assert_eq!(p4_disagreements::<PwmOnly>(image_features::<PwmOnly>()), []);
    assert_eq!(p4_disagreements::<Full>(image_features::<Full>()), []);
}

#[test]
fn p4_negative_control_a_set_that_differs_from_the_image_is_caught() {
    // A bit the image does not have: the validator would admit pwm.write,
    // the dispatch has no arm for it.
    let one_bit_more = image_features::<Blink>().with(Feature::Pwm);
    assert_eq!(p4_disagreements::<Blink>(one_bit_more), [CAP_PWM_WRITE]);

    // A bit cleared in the validator only: the dispatch has arms the
    // validator refuses.
    let one_bit_fewer = set(&[Feature::LiveVm, Feature::Gpio]);
    assert_eq!(
        p4_disagreements::<Blink>(one_bit_fewer),
        [CAP_TIME_SLEEP_MS, CAP_TIME_NOW_MS]
    );
}

// ---------------------------------------------------------------------------
// 4. Fault injection
// ---------------------------------------------------------------------------

/// The call that reaches `method`, with the operands it pops.
fn call_for(method: Method) -> Option<(u16, &'static [u32])> {
    Some(match method {
        Method::GpioOpen => (CAP_GPIO_OPEN, &[13, 1]),
        Method::GpioWrite => (CAP_GPIO_WRITE, &[13, 1]),
        Method::GpioRead => (CAP_GPIO_READ, &[13]),
        Method::GpioClose => (CAP_GPIO_CLOSE, &[13]),
        Method::SleepMs => (CAP_TIME_SLEEP_MS, &[5]),
        Method::PwmWrite => (CAP_PWM_WRITE, &[9, 500]),
        // Reached by the release and by the device, not by a call.
        Method::PwmRelease | Method::StoreProgram => return None,
    })
}

#[test]
fn every_hal_call_failing_with_every_error_is_reported_released_and_recovered() {
    for method in FALLIBLE {
        let Some((id, operands)) = call_for(method) else {
            continue;
        };
        for error in ERRORS {
            let mut runtime = Runtime::<Full, 8>::new(FakeHal::default());
            // Hold a pin and a PWM output first, so the release has work.
            runtime.push(7, 0).unwrap();
            runtime.push(1, 0).unwrap();
            runtime.call(CAP_GPIO_OPEN, 0).unwrap();
            runtime.push(9, 0).unwrap();
            runtime.push(100, 0).unwrap();
            runtime.call(CAP_PWM_WRITE, 0).unwrap();

            // 1. The fault is injected.
            runtime.hal_mut().fail = Some((method, error, 1));
            for &operand in operands {
                runtime.push(operand, 0).unwrap();
            }
            let fault = runtime.call(id, 42).unwrap_err();
            // 2. It is handled: reported with its offset, then released.
            assert_eq!(fault.kind, RuntimeErrorKind::Hal(error), "{method:?}");
            assert_eq!(fault.ip, 42);
            assert_eq!(runtime.release_all(), Ok(()), "{method:?} {error:?}");
            assert!(!runtime.core().holds_resources());
            assert_eq!(runtime.core().stack_depth(), 0);
            assert_eq!(runtime.hal().count(Method::PwmRelease), 1);
            // 3. The runtime recovers: the same call now works.
            for &operand in operands {
                runtime.push(operand, 0).unwrap();
            }
            assert_eq!(runtime.call(id, 0), Ok(()), "{method:?} {error:?}");
        }
    }
}

#[test]
fn a_release_that_fails_stays_recorded_and_a_retry_completes_it() {
    for (method, id, operands) in [
        (Method::GpioClose, CAP_GPIO_OPEN, [7, 1]),
        (Method::PwmRelease, CAP_PWM_WRITE, [9, 100]),
    ] {
        for error in ERRORS {
            let mut runtime = Runtime::<Full, 8>::new(FakeHal::failing(method, error, 1));
            runtime.push(operands[0], 0).unwrap();
            runtime.push(operands[1], 0).unwrap();
            runtime.call(id, 0).unwrap();

            let failed = runtime.release_all().unwrap_err();
            assert_eq!(failed.kind, RuntimeErrorKind::Hal(error));
            assert!(
                runtime.core().holds_resources(),
                "{method:?} stays recorded"
            );

            assert_eq!(runtime.release_all(), Ok(()));
            assert!(!runtime.core().holds_resources());
        }
    }
}

#[test]
fn pwm_is_recorded_before_the_hal_call_so_a_failed_write_is_still_released() {
    let mut runtime =
        Runtime::<Full, 8>::new(FakeHal::failing(Method::PwmWrite, HalError::BoardFault, 1));
    runtime.push(9, 0).unwrap();
    runtime.push(100, 0).unwrap();
    runtime.call(CAP_PWM_WRITE, 0).unwrap_err();
    assert!(runtime.core().holds_resources());
    runtime.release_all().unwrap();
    assert_eq!(runtime.hal().count(Method::PwmRelease), 1);
}

#[test]
fn an_image_without_a_feature_never_calls_that_feature_s_hal_code() {
    // The fake implements PWM; the Blink image does not list it.
    let mut runtime = Runtime::<Blink, 8>::new(FakeHal::default());
    for id in 0..=u16::MAX {
        let _ = runtime.push(1, 0);
        let _ = runtime.push(1, 0);
        let _ = runtime.call(id, 0);
    }
    runtime.release_all().unwrap();
    assert_eq!(runtime.hal().count(Method::PwmWrite), 0);
    assert_eq!(runtime.hal().count(Method::PwmRelease), 0);
    assert!(runtime.hal().count(Method::GpioWrite) > 0);
}

// ---------------------------------------------------------------------------
// 5. The device
// ---------------------------------------------------------------------------

#[test]
fn handlers_exist_only_for_the_features_the_image_has() {
    let mut ejected = Device::<Ejected, 8>::new(FakeHal::default());
    assert_eq!(
        ejected.program_begin(),
        Err(DeviceError::UnsupportedMessage)
    );
    assert_eq!(
        ejected.store_program(1),
        Err(DeviceError::UnsupportedMessage)
    );

    let mut blink = Device::<Blink, 8>::new(FakeHal::default());
    assert_eq!(blink.program_begin(), Ok(()));
    assert_eq!(blink.store_program(1), Err(DeviceError::UnsupportedMessage));
    assert_eq!(blink.runtime_mut().hal().count(Method::StoreProgram), 0);

    let mut full = Device::<Full, 8>::new(FakeHal::default());
    assert_eq!(full.store_program(1), Ok(()));
    assert_eq!(full.runtime_mut().hal().count(Method::StoreProgram), 1);
}

#[test]
fn a_store_that_fails_is_reported_and_the_next_one_works() {
    for error in ERRORS {
        let mut device = Device::<Full, 8>::new(FakeHal::failing(Method::StoreProgram, error, 1));
        assert_eq!(device.store_program(1), Err(DeviceError::Hal(error)));
        assert_eq!(device.store_program(1), Ok(()));
    }
}

#[test]
fn the_device_is_built_in_a_constant() {
    // Firmware lays the device out in a `static`; the rule assertion runs
    // when this constant is evaluated, at build time.
    const DEVICE: Device<WifiBench, 8> = Device::new(UnoBoard::new(LocalBackend {
        pwm_writes: 0,
        gpio_writes: 0,
    }));
    let mut device = DEVICE;
    assert_eq!(device.program_begin(), Ok(()));
    assert_eq!(device.runtime_mut().hal().backend().gpio_writes, 0);
}

// ---------------------------------------------------------------------------
// 7. Image facts, and the arms' only road to the HAL
// ---------------------------------------------------------------------------

features!(image SeparateWatchdog for FakeHal: live_vm, gpio, own_watchdog_timer);

#[test]
fn saying_nothing_about_an_image_fact_gives_the_careful_answer() {
    // Not listed: no autorun (and no code that could), and the watchdog
    // timer is taken to be shared, which forbids `watchdog`.
    assert_eq!(
        <Blink as Image>::FACTS,
        ImageFacts {
            boot_autorun: false,
            image_watchdog_shares_program_timer: true,
        }
    );
    // Listed: the image states that the program's watchdog has its own timer.
    assert_eq!(
        <SeparateWatchdog as Image>::FACTS,
        ImageFacts {
            boot_autorun: false,
            image_watchdog_shares_program_timer: false,
        }
    );
    // A fact is not a feature: it sets no bit.
    assert_eq!(
        image_features::<SeparateWatchdog>(),
        set(&[Feature::LiveVm, Feature::Gpio])
    );
}

#[test]
fn a_witness_is_not_a_secret_and_gives_its_holder_nothing() {
    // Anyone may copy a `Present` out of an image that has the feature...
    let witness = Witnesses::<Full>::PWM.expect("Full lists pwm");
    // ...and all it can do is call a HAL that implements `PwmHal`, which
    // the holder of that HAL could call directly.
    let mut hal = FakeHal::default();
    use board_vm_bvm22_image_poc::PwmSlot;
    assert_eq!(witness.pwm_write(&mut hal, 3, 9), Ok(()));
    assert_eq!(hal.count(Method::PwmWrite), 1);
    // An image without the feature has none to copy.
    assert!(Witnesses::<Blink>::PWM.is_none());
}

/// The text of `fn name` in `source`, from its signature to the closing
/// brace at the signature's own indentation.
fn function_text<'a>(source: &'a str, signature: &str) -> &'a str {
    let start = source
        .find(signature)
        .unwrap_or_else(|| panic!("{signature} not found"));
    let line_start = source[..start].rfind('\n').map_or(0, |at| at + 1);
    let indent = &source[line_start..start];
    assert!(
        indent.chars().all(|c| c == ' '),
        "{signature}: not at a line start"
    );
    let close = format!("\n{indent}}}\n");
    let end = source[start..]
        .find(&close)
        .unwrap_or_else(|| panic!("{signature}: no closing brace"));
    &source[start..start + end]
}

/// Every place `text` uses the HAL field other than lending it to a witness
/// (`&mut self.hal` or `&self.hal` followed by `,` or `)`).
fn direct_hal_uses(text: &str) -> Vec<&str> {
    text.match_indices("self.hal")
        .filter(|&(at, _)| {
            let before = &text[..at];
            let after = &text[at + "self.hal".len()..];
            let lent = before.ends_with("&mut ") || before.ends_with('&');
            let whole = after.starts_with(',') || after.starts_with(')');
            !(lent && whole)
        })
        .map(|(at, _)| {
            let line_start = text[..at].rfind('\n').map_or(0, |n| n + 1);
            let line_end = text[at..].find('\n').map_or(text.len(), |n| at + n);
            text[line_start..line_end].trim()
        })
        .collect()
}

/// The types force a witness for every feature method. They cannot force it
/// for the base trait's own methods (`now_ms`), which every HAL has; this
/// test does. In the real runtime it also covers the fast loop.
#[test]
fn no_arm_reaches_the_hal_except_through_a_witness() {
    let source = include_str!("../src/lib.rs");
    let runtime = &source[source
        .find("impl<I: Image, const MAX_STACK: usize> Runtime<I, MAX_STACK>")
        .expect("the runtime's impl block")..];
    for signature in [
        "pub fn call(&mut self",
        "fn call_extended(&mut self",
        "pub fn release_all(&mut self",
    ] {
        let text = function_text(runtime, signature);
        assert!(
            text.contains("Witnesses::<I>::"),
            "{signature}: found the wrong text"
        );
        assert_eq!(direct_hal_uses(text), Vec::<&str>::new(), "{signature}");
    }
}

#[test]
fn the_source_check_catches_a_direct_hal_call() {
    // Negative control: the hand-written dispatch calls the HAL directly in
    // every arm, and the check must say so.
    let source = include_str!("../src/handwritten.rs");
    let text = function_text(source, "pub fn call(&mut self");
    let found = direct_hal_uses(text);
    assert!(
        found.iter().any(|line| line.contains("self.hal.now_ms()")),
        "{found:?}"
    );
    // And it tells the allowed form from the others.
    assert_eq!(
        direct_hal_uses("gpio.gpio_close(&mut self.hal, token)"),
        Vec::<&str>::new()
    );
    assert_eq!(
        direct_hal_uses("time.now_ms(&self.hal)"),
        Vec::<&str>::new()
    );
    assert_eq!(direct_hal_uses("let hal = &mut self.hal;").len(), 1);
    assert_eq!(direct_hal_uses("self.hal.fault_stop()").len(), 1);
    assert_eq!(direct_hal_uses("f(&mut self.hal.inner)").len(), 1);
}
