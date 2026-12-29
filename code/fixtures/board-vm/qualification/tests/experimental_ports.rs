//! Exercise production adapters under one client and protocol sequence. The
//! board profile supplies only the Blink pin binding. The finite timer module
//! is identical across all boards, including the reference ESP32.

use board_vm_client::BoardVmClient;
use board_vm_device::BoardVmDevice;
use board_vm_esp32::{devkit_v1_device, Esp32Backend, ESP32_DEVKIT_V1};
use board_vm_host::{
    write_blink_module, write_time_sleep_ms_module, BlinkProgram, TimeSleepMsProgram,
    BLINK_MODULE_LEN, TIME_SLEEP_MS_MODULE_LEN,
};
use board_vm_ir::{CAP_GPIO_WRITE, CAP_TIME_SLEEP_MS};
use board_vm_pico::{pico_device, OnboardLed, PicoBackend, PICO};
use board_vm_protocol::{RunStatus, CAP_FLAG_BYTECODE_CALLABLE};
use board_vm_qualification_lab::FakeBoard;
use board_vm_runtime::{BoardHal, GpioMode, HalError, Level};
use board_vm_uno_r4::{UnoR4Backend, UnoR4Board, UNO_R4_WIFI};

#[derive(Debug, PartialEq, Eq)]
enum Effect {
    Configure(u8, GpioMode),
    Write(u8, Level),
    Wait(u16),
    /// The pin returned to the safe state (BVM22).
    Release(u8),
}

#[derive(Default)]
struct RecordedIo {
    effects: Vec<Effect>,
    elapsed_ms: u32,
}

// The three narrow platform GPIO/time traits have the same operations. One
// recorder gives them the same injected behavior and observations.
//
// Each also returns a closed pin to the safe state (BVM22, "The safe
// state"); the Uno R4's trait adds the PWM, DAC, matrix and bus releases,
// passed in as extra items. None of those is reached here: the programs
// use GPIO and time only.
macro_rules! impl_recorded_io {
    ($backend:ident) => {
        impl_recorded_io!($backend {});
    };
    ($backend:ident { $($extra:tt)* }) => {
        impl $backend for RecordedIo {
            fn release_gpio(&mut self, pin: u8) -> Result<(), HalError> {
                self.effects.push(Effect::Release(pin));
                Ok(())
            }
            $($extra)*

            fn configure_gpio(&mut self, pin: u8, mode: GpioMode) -> Result<(), HalError> {
                self.effects.push(Effect::Configure(pin, mode));
                Ok(())
            }

            fn write_gpio(&mut self, pin: u8, level: Level) -> Result<(), HalError> {
                self.effects.push(Effect::Write(pin, level));
                Ok(())
            }

            fn read_gpio(&mut self, _: u8) -> Result<Level, HalError> {
                Ok(Level::Low)
            }

            fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
                self.effects.push(Effect::Wait(duration_ms));
                self.elapsed_ms += u32::from(duration_ms);
                Ok(())
            }

            fn now_ms(&self) -> u32 {
                self.elapsed_ms
            }

            fn read_clock_ms(&self) -> Result<u32, HalError> {
                Ok(self.elapsed_ms)
            }
        }
    };
}

impl_recorded_io!(Esp32Backend);
impl_recorded_io!(PicoBackend);
impl_recorded_io!(UnoR4Backend {
    fn release_pwm(&mut self, _: u8) -> Result<(), HalError> {
        unreachable!("no PWM is driven")
    }
    fn release_dac(&mut self, _: u8) -> Result<(), HalError> {
        unreachable!("no DAC is driven")
    }
    fn release_led_matrix(&mut self) -> Result<(), HalError> {
        unreachable!("the matrix is not driven")
    }
    fn close_i2c(&mut self, _: u8) -> Result<(), HalError> {
        unreachable!("no bus is open")
    }
    fn close_spi(&mut self, _: u8) -> Result<(), HalError> {
        unreachable!("no bus is open")
    }
    fn close_uart(&mut self, _: u8) -> Result<(), HalError> {
        unreachable!("no bus is open")
    }
    fn close_can(&mut self, _: u8) -> Result<(), HalError> {
        unreachable!("no bus is open")
    }
});

fn exercise<H: BoardHal, const PROGRAM: usize, const STACK: usize, const HANDLES: usize>(
    device: BoardVmDevice<'static, H, PROGRAM, STACK, HANDLES>,
    expected_board: &str,
    timer_module: &[u8],
    blink_pin: u8,
) -> BoardVmDevice<'static, H, PROGRAM, STACK, HANDLES> {
    let mut client = BoardVmClient::<_, 512, 512, 512>::new(FakeBoard::from_device(device, 7));
    assert_eq!(client.hello(7).unwrap().board_name, expected_board);
    let caps = client.query_caps().unwrap();
    assert_eq!(caps.board_id, expected_board);

    for id in [CAP_TIME_SLEEP_MS, CAP_GPIO_WRITE] {
        assert!(caps.capabilities.iter().any(|entry| {
            entry.id == id && entry.version == 1 && entry.flags & CAP_FLAG_BYTECODE_CALLABLE != 0
        }));
    }

    client.upload_program(1, timer_module).unwrap();
    let timer = client.run(1, 0, 16, 0).unwrap();
    assert_eq!(timer.status, RunStatus::Halted);
    assert_eq!(timer.open_handles, 0);
    assert_eq!(timer.elapsed_ms, 17);

    let mut blink = [0; BLINK_MODULE_LEN];
    let used = write_blink_module(
        BlinkProgram {
            pin: blink_pin,
            ..BlinkProgram::onboard_led()
        },
        &mut blink,
    )
    .unwrap();
    client.upload_program(2, &blink[..used]).unwrap();
    let run = client.run_background(2, 13).unwrap();
    assert_eq!(run.status, RunStatus::Running);
    assert_eq!(run.open_handles, 1);
    client.ping().unwrap();
    let stop = client.stop().unwrap();
    assert_eq!(stop.status, RunStatus::Stopped);
    assert_eq!(stop.open_handles, 0);

    client.into_transport().device
}

fn assert_effects(io: &RecordedIo, expected_pin: u8) {
    assert_eq!(
        io.effects,
        [
            Effect::Wait(17),
            Effect::Configure(expected_pin, GpioMode::Output),
            Effect::Write(expected_pin, Level::High),
            // The background RUN's own slice ends when its first sleep
            // returns (BVM03, "Instruction Budget"); the run is stopped
            // before anything polls it again.
            Effect::Wait(250),
            // STOP closes the handle, and the close undrives the pin.
            Effect::Release(expected_pin),
        ]
    );
    assert_eq!(io.elapsed_ms, 17 + 250);
}

#[test]
fn reference_and_experimental_adapters_share_the_same_host_sequence() {
    let mut timer = [0; TIME_SLEEP_MS_MODULE_LEN];
    let used = write_time_sleep_ms_module(TimeSleepMsProgram::new(17), &mut timer).unwrap();
    let timer = &timer[..used];

    let esp32 = exercise(
        devkit_v1_device(RecordedIo::default(), 1),
        "esp32-devkit-v1",
        timer,
        ESP32_DEVKIT_V1.onboard_led_pin.unwrap(),
    );
    assert_effects(esp32.hal().backend(), 2);

    let uno = exercise(
        UnoR4Board::wifi(RecordedIo::default()).into_device(2),
        "arduino-uno-r4-wifi",
        timer,
        UNO_R4_WIFI.onboard_led_pin,
    );
    assert_effects(uno.hal().backend(), 13);

    let OnboardLed::Gpio(pico_pin) = PICO.onboard_led.unwrap() else {
        panic!("original Pico's onboard LED must use a native GPIO");
    };
    let pico = exercise(
        pico_device(RecordedIo::default(), 3),
        "raspberry-pi-pico",
        timer,
        pico_pin,
    );
    assert_effects(pico.hal().backend(), 25);
}
