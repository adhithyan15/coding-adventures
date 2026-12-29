//! The Pico over the shared backend, over recording fakes: the board as the
//! released image builds it, and the policy's PWM, ADC, I2C and USB rules.

use board_vm_line_backend::fake::{Failure, FakeLines, Target};
use board_vm_line_backend::{BoardPolicy, Clock};
use board_vm_pico::{
    pico_device, pico_w_device, PicoBoard, PicoPolicy, PicoReleased, PicoRxRing, PICO_DIGITAL_PINS,
    PICO_I2C_BUS, PICO_RX_BUFFER_BYTES, PICO_W_DIGITAL_PINS,
};
use board_vm_runtime::{BoardHal, GpioMode, HalError, Level};

type Backend = PicoReleased<FakeLines>;

fn backend() -> Backend {
    Backend::new(FakeLines::new())
}

#[test]
fn every_offered_mode_of_every_pin_opens_and_releases() {
    for (mut board, table) in [
        (PicoBoard::pico(backend()), PICO_DIGITAL_PINS),
        (PicoBoard::pico_w(backend()), PICO_W_DIGITAL_PINS),
    ] {
        for pin in table.iter().filter(|pin| pin.has_mode()) {
            let token = board
                .gpio_open(u16::from(pin.gpio), GpioMode::Output)
                .unwrap();
            board.gpio_write(token, Level::High).unwrap();
            assert_eq!(board.gpio_read(token), Ok(Level::High));
            board.gpio_close(token).unwrap();
            assert!(board.backend().lines().driven.is_empty(), "GP{}", pin.gpio);
            for mode in [
                GpioMode::Input,
                GpioMode::InputPullup,
                GpioMode::InputPulldown,
            ] {
                let token = board.gpio_open(u16::from(pin.gpio), mode).unwrap();
                board.gpio_read(token).unwrap();
                board.gpio_close(token).unwrap();
            }
        }
        board.sleep_ms(4).unwrap();
        assert_eq!(board.now_ms(), 4);
    }
}

/// A driven pin whose release fails is reported, the others are released, and
/// a second stop finishes. The Pico W's wireless lines are never touched.
#[test]
fn a_fault_stop_reports_a_failed_release_and_recovers() {
    let mut board = PicoBoard::pico_w(backend());
    let token = board.gpio_open(2, GpioMode::Output).unwrap();
    board.gpio_write(token, Level::High).unwrap();
    board
        .backend_mut()
        .lines_mut()
        .failing
        .insert("disconnect", Failure::Refused);
    assert!(!board.fault_stop());
    assert!(!board.backend().lines().driven.is_empty());
    board.backend_mut().lines_mut().failing.clear();
    board.backend_mut().lines_mut().calls.clear();
    assert!(board.fault_stop());
    let lines = board.backend().lines();
    assert!(lines.driven.is_empty());
    assert!(!lines.calls.iter().any(|call| (23..=25).contains(&call.1)));
}

#[test]
fn both_devices_describe_gpio_and_time() {
    let pico = pico_device(backend(), 1).descriptor();
    let pico_w = pico_w_device(backend(), 2).descriptor();
    assert_eq!(pico.capabilities.len(), pico_w.capabilities.len());
    assert!(board_vm_device::table_lists_exactly(
        pico.capabilities,
        <PicoBoard<Backend> as BoardHal>::FEATURES,
    ));
}

/// GP*n* is slice `(n / 2) % 8`, channel `n % 2`; for every pair of pins, the
/// second is refused exactly when the two share both.
#[test]
fn pins_share_a_pwm_channel_exactly_when_the_slice_wiring_says() {
    let output = |pin: u8| ((pin / 2) % 8, pin % 2);
    let mut shared = 0;
    for first in 0..=28 {
        for second in (0..=28).filter(|&second| second != first) {
            let mut board = backend();
            board.write_pwm(first, 1_000).unwrap();
            let answer = board.write_pwm(second, 2_000);
            if output(first) == output(second) {
                shared += 1;
                assert_eq!(answer, Err(HalError::ResourceBusy), "{first} {second}");
                board.release_pwm(first).unwrap();
                assert_eq!(board.write_pwm(second, 2_000), Ok(()));
            } else {
                assert_eq!(answer, Ok(()), "{first} {second}");
            }
        }
    }
    // Thirteen pairs (0 and 16 up to 12 and 28), each tried both ways.
    assert_eq!(shared, 26);
}

#[test]
fn every_pwm_pin_has_a_channel_and_all_release() {
    let mut board = backend();
    for pin in 0..16 {
        board.write_pwm(pin, u16::MAX).unwrap();
        assert_eq!(PicoPolicy::pwm_channel(pin), Some(pin));
    }
    assert_eq!(board.lines().pwm.len(), 16);
    for pin in 0..16 {
        board.release_pwm(pin).unwrap();
    }
    assert!(board.lines().pwm.is_empty() && board.lines().driven.is_empty());
}

#[test]
fn the_converter_is_twelve_bits_wide() {
    let mut board = backend();
    for (raw, scaled) in [(0, 0), (0x800, 0x8008), (0xfff, u16::MAX)] {
        board.lines_mut().adc_value = Some(raw);
        assert_eq!(board.read_adc(26), Ok(scaled));
    }
    board.lines_mut().adc_value = Some(0x1000);
    assert_eq!(board.read_adc(26), Err(HalError::BoardFault));
}

#[test]
fn i2c_is_bus_zero_on_gp4_and_gp5() {
    let mut board = backend();
    for pin in [PICO_I2C_BUS.sda, PICO_I2C_BUS.scl] {
        assert!(PICO_W_DIGITAL_PINS[usize::from(pin)].has_mode());
    }
    assert_eq!((PICO_I2C_BUS.sda, PICO_I2C_BUS.scl), (4, 5));
    board.open_i2c(0).unwrap();
    assert_eq!(board.lines().calls[0].1, 4);
    assert_eq!(board.lines().calls[0].2, 5);
    assert_eq!(board.open_i2c(1), Err(HalError::InvalidPin));
    board.lines_mut().target = Some(Target::Sending {
        byte: 0b1010_1010,
        bit: 0,
        acked: true,
    });
    assert_eq!(
        board.write_i2c_u8(0, 0x76, 1),
        Err(HalError::UnsupportedMode)
    );
    assert_eq!(board.write_i2c_u8(0, 0x76, 1), Ok(()));
    board.close_i2c(0).unwrap();
    assert!(board.lines().i2c_enabled.is_empty());
}

/// USB needs polling from the program's own waits: no gap longer than 1 ms,
/// even across a long sleep.
#[test]
fn a_sleep_polls_usb_at_least_each_millisecond() {
    let mut board = PicoBoard::pico(backend());
    board.sleep_ms(500).unwrap();
    let lines = board.backend().lines();
    let mut previous = 0;
    for &at in &lines.polls {
        assert!(at - previous <= 1_000, "{previous} to {at}");
        previous = at;
    }
    assert!(lines.now_us() - previous <= 1_000);
}

#[test]
fn the_ring_holds_four_kilobytes() {
    let ring = PicoRxRing::new();
    for _ in 0..PICO_RX_BUFFER_BYTES {
        ring.push(1);
    }
    assert_eq!(ring.losses(), 0);
    ring.push(1);
    assert_eq!(ring.losses(), 1);
}

/// The board offers no bus yet, so no bus holds a line.
#[test]
fn no_bus_holds_a_line() {
    use board_vm_runtime::{BusKind, BusLines};
    let board = PicoBoard::pico(backend());
    for kind in [BusKind::I2c, BusKind::Spi, BusKind::Uart, BusKind::Can] {
        for bus in 0..=u16::from(u8::MAX) {
            assert_eq!(board.bus_lines(kind, bus), BusLines::NONE);
        }
    }
}
