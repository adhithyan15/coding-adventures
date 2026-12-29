//! Scenario text: what it wires, what it refuses, and that no text panics.

mod support;

use board_vm_drivers::bme280::{compensate, Calibration};
use board_vm_drivers::emit::{module, pin_module, PinProgram, UploadCap};
use board_vm_drivers::plan::Pull;
use board_vm_drivers::session::{LinkFailure, Value};
use board_vm_drivers::transaction::{BusTransaction, Bytes};
use board_vm_fake_peripherals::{noise, PeripheralBus, PinDrive, Pull as BusPull, Timebase};
use board_vm_virtual::{
    ClockLoss, ClockLossBeforeBoot, Options, Profile, ScenarioError, SharedClock, VirtualBoard,
    MAX_LINE_BYTES, MAX_SCENARIO_BYTES, MAX_SCENARIO_LINES,
};
use support::*;

const EXAMPLE: &str = "
# The example of BVM26 section 6, on bus 0.
board uno-r4-wifi
i2c 0 0x76 bme280   seed=7 temperature_centi_c=2900..3100
i2c 0 0x6a lsm6dsox seed=11 accel_x_mg=-5..5 gyro_z_mdps=100
i2c 0 0x18 script   reg.0x07=0400 reg.0x05=c191
adc A0 ramp 0..65535 step=256
adc 15 noise 100..200 seed=3
adc A2 constant 0x1234
fault i2c 0 0x76 nack register=0xF7 at=5 count=1
";

fn scripted(text: &str) -> Client {
    let mut client = client(Profile::UnoR4Wifi);
    client.board =
        VirtualBoard::from_scenario(text, client.clock.clone(), Options::default()).unwrap();
    client
}

fn read(client: &mut Client, address: u8, register: u8, n: u8) -> Result<Value, LinkFailure> {
    let transaction = BusTransaction::new().read(&[register], n).unwrap();
    let bytes = module(&transaction, 0, address, UploadCap::from_board(248, 256))
        .unwrap()
        .bytes;
    client.play(&bytes, false).map(|reply| reply.value)
}

fn pin(client: &mut Client, program: PinProgram, pin: u8) -> Value {
    let bytes = pin_module(program, pin, UploadCap::from_board(248, 256))
        .unwrap()
        .bytes;
    client.play(&bytes, false).unwrap().value
}

fn bytes(of: &[u8]) -> Value {
    Value::Bytes(Bytes::new(of).unwrap())
}

#[test]
fn the_example_wires_the_board() {
    let mut board = scripted(EXAMPLE);
    assert_eq!(read(&mut board, 0x76, 0xD0, 1), Ok(bytes(&[0x60])));
    assert_eq!(read(&mut board, 0x6A, 0x0F, 1), Ok(bytes(&[0x6C])));
    assert_eq!(
        read(&mut board, 0x18, 0x05, 4),
        Ok(bytes(&[0xC1, 0x91, 0x04, 0x00]))
    );
    assert_eq!(pin(&mut board, PinProgram::AdcRead, 14), Value::U16(0));
    assert_eq!(pin(&mut board, PinProgram::AdcRead, 14), Value::U16(256));
    let Value::U16(noisy) = pin(&mut board, PinProgram::AdcRead, 15) else {
        panic!("not a sample");
    };
    assert!((100..=200).contains(&noisy), "{noisy}");
    assert_eq!(pin(&mut board, PinProgram::AdcRead, 16), Value::U16(0x1234));
}

/// The same text and seeds give the same bytes.
#[test]
fn the_same_scenario_gives_the_same_bytes() {
    let run = || {
        let mut board = scripted(EXAMPLE);
        let mut seen = Vec::new();
        for _ in 0..4 {
            // Ask for a forced measurement, then read it.
            let measure = BusTransaction::new()
                .write(&[0xF4, 0x25])
                .unwrap()
                .sleep_ms(20)
                .unwrap()
                .read(&[0xF7], 6)
                .unwrap();
            let module = module(&measure, 0, 0x76, UploadCap::from_board(248, 256)).unwrap();
            seen.push(board.play(&module.bytes, false));
            seen.push(Ok(board_vm_drivers::session::RunReply {
                status: board_vm_drivers::session::RunStatus::Halted,
                value: pin(&mut board, PinProgram::AdcRead, 15),
            }));
        }
        seen
    };
    assert_eq!(run(), run());
}

#[test]
fn the_uno_r4_wifi_takes_buttons_and_a_part_on_the_qwiic_bus() {
    let text = "board uno-r4-wifi\ngpio 4 button press_at_ms=100 held_ms=20\ngpio 13 button\ni2c 1 0x76 bme280 seed=1";
    let mut board = scripted(text);
    let up = |c: &mut Client| pin(c, PinProgram::GpioRead(Pull::Up), 4);
    assert_eq!(up(&mut board), Value::Bool(true));
    board.clock.elapse_us(110_000);
    assert_eq!(up(&mut board), Value::Bool(false));
    let transaction = BusTransaction::new().read(&[0xD0], 1).unwrap();
    let id = module(&transaction, 1, 0x76, UploadCap::from_board(248, 256))
        .unwrap()
        .bytes;
    assert_eq!(board.play(&id, false).unwrap().value, bytes(&[0x60]));
}

#[test]
fn a_button_is_pressed_when_the_scenario_says() {
    let text = "board esp32\ngpio 4 button press_at_ms=100 held_ms=20\ngpio 5 button press_at_ms=100 to=supply";
    let mut client = client(Profile::Esp32);
    // Times count from when the scenario is loaded.
    client.clock.elapse_us(7_000_000);
    client.board =
        VirtualBoard::from_scenario(text, client.clock.clone(), Options::default()).unwrap();
    let up = |c: &mut Client| pin(c, PinProgram::GpioRead(Pull::Up), 4);
    let down = |c: &mut Client| pin(c, PinProgram::GpioRead(Pull::Down), 5);
    assert_eq!(
        (up(&mut client), down(&mut client)),
        (Value::Bool(true), Value::Bool(false))
    );
    client.clock.elapse_us(110_000);
    assert_eq!(
        (up(&mut client), down(&mut client)),
        (Value::Bool(false), Value::Bool(true))
    );
    client.clock.elapse_us(100_000);
    assert_eq!(up(&mut client), Value::Bool(true));
}

#[test]
fn scenario_faults_happen() {
    let base = "board uno-r4-wifi\ni2c 0 0x18 script reg.0=aa\n";
    let text = format!("{base}fault i2c 0 0x18 nack at=1");
    let mut board = scripted(&text);
    assert_eq!(read(&mut board, 0x18, 0, 1), Ok(bytes(&[0xAA])));
    assert!(matches!(
        read(&mut board, 0x18, 0, 1),
        Err(LinkFailure::Board { code: 0x0200, .. })
    ));
    assert_eq!(read(&mut board, 0x18, 0, 1), Ok(bytes(&[0xAA])));

    let mut board = scripted(&format!("{base}fault i2c 0 0x18 nack count=forever"));
    for _ in 0..3 {
        assert!(read(&mut board, 0x18, 0, 1).is_err());
    }

    let mut board = scripted(&format!("{base}fault i2c 0 0x18 stuck count=forever"));
    assert_eq!(read(&mut board, 0x18, 0, 1), Err(LinkFailure::Transport));
    assert!(board.board.is_hung());

    let mut board = scripted(&format!(
        "{base}fault i2c 0 0x18 unplug from_ms=10 until_ms=20"
    ));
    board.clock.elapse_us(15_000);
    assert!(read(&mut board, 0x18, 0, 1).is_err());
    board.clock.elapse_us(10_000);
    assert_eq!(read(&mut board, 0x18, 0, 1), Ok(bytes(&[0xAA])));

    let mut board =
        scripted("board uno-r4-wifi\nfault board reset at_ms=5\nfault gpio 13 board_reset at=9");
    let light = PinProgram::GpioDrive(true);
    let module = pin_module(light, 13, UploadCap::from_board(248, 256)).unwrap();
    board.play(&module.bytes, true).unwrap();
    assert_eq!(board.board.bus().drive(13), PinDrive::High);
    board.clock.elapse_us(6_000);
    assert_eq!(board.board.exchange(&[]).unwrap().reply, Vec::<u8>::new());
    assert_eq!(board.board.bus().drive(13), PinDrive::Undriven);
}

#[test]
fn every_statement_and_key_loads() {
    let text = "board uno-r4-wifi
i2c 0 0x76 bme280 pressure_pa=90000 humidity_milli_pct=0..1
i2c 0 0x6a lsm6dsox accel_y_mg=1 accel_z_mg=2 gyro_x_mdps=3 gyro_y_mdps=4 temperature_centi_c=-100
i2c 0 0x19 script reg.0xfe=0102
fault i2c 0 0x76 data_nack after=1
fault i2c 0 0x76 arbitration_lost at=2 count=3
fault i2c 0 0x76 stretch us=10
fault i2c 0 0x76 wrong_id id=0x58
fault i2c 0 0x76 out_of_range value=none
fault i2c 0 0x76 blank_calibration value=0xff
fault i2c 0 0x76 never_ready
fault i2c 0 0x76 power_cycle
fault i2c 0 0x76 power_blink at_ms=1
fault i2c 0 0x6a out_of_range value=low
fault i2c 0 0x6a out_of_range value=high
fault i2c 0 0x6a stuck pulses=9
fault i2c 0 0x6a board_reset at=100
fault adc A5 out_of_range value=high
adc A5 constant 1";
    VirtualBoard::from_scenario(text, SharedClock::default(), Options::default()).unwrap();
    let pins = "board pico\ngpio 2 button seed=4\nfault gpio 2 stuck\nfault gpio 3 nack";
    VirtualBoard::from_scenario(pins, SharedClock::default(), Options::default()).unwrap();
}

fn refuse(text: &str) -> ScenarioError {
    match VirtualBoard::from_scenario(text, SharedClock::default(), Options::default()) {
        Err(error) => error,
        Ok(_) => panic!("accepted: {text}"),
    }
}

#[test]
fn what_is_not_listed_is_refused_with_its_line() {
    let eight = "fault gpio 13 nack\n".repeat(9);
    let presses = format!("gpio 2 button press_at_ms={}", ["1"; 17].join(","));
    let cases: &[&str] = &[
        "bord x",
        "board uno",
        "board esp32 extra",
        "board esp32",
        "serial 1",
        "i2c 0 0x76 bmp280",
        "i2c 4 0x76 bme280",
        "i2c 0 0x80 bme280",
        "i2c 0 0x100 bme280",
        "i2c 0 +9 bme280",
        "i2c 0 2_0 bme280",
        "i2c 0 0x bme280",
        "i2c 0 0x20 bme280 colour=red",
        "i2c 0 0x20 bme280 seed=1 seed=2",
        "i2c 0 0x20 bme280 seed",
        "i2c 0 0x20 bme280 temperature_centi_c=99999",
        "i2c 0 0x20 bme280 temperature_centi_c=2..1",
        "i2c 0 0x20 bme280 temperature_centi_c=--1",
        "i2c 0 0x20 script reg.0=0",
        "i2c 0 0x20 script reg.0=zz",
        "i2c 0 0x20 script reg.0=",
        "i2c 0 0x20 script reg.0xff=0102",
        "i2c 0 0x20 script reg.1=0102 reg.2=03",
        "i2c 0 0x20 script seed=1",
        "gpio 48 button",
        "gpio A6 button",
        "adc A0 sine 1",
        "adc A0 constant 65536",
        "adc A0 ramp 5",
        "adc A0 ramp 5..1",
        "adc A0 ramp 1..5 step=0",
        "adc A0 constant 1 step=2",
        "fault i2c 0 0x20 nack",
        "fault board reset",
        "fault board reset at_ms=1 extra=2",
        "fault gpio 13 nack register=1",
        "fault gpio 13 gremlin",
        "fault gpio 13 nack count=0",
        "fault gpio 13 never_ready",
        "fault gpio 13 out_of_range value=low",
        "fault gpio 13 out_of_range value=mid",
        "fault gpio 13 power_blink at_ms=1",
        "fault gpio 13 stretch",
        "fault gpio 13 unplug from_ms=2 until_ms=2",
        &eight,
    ];
    for case in cases {
        let error = refuse(&format!("board uno-r4-wifi\n{case}"));
        if *case != "bord x" {
            assert!(error.line >= 2, "{case}: {error}");
        }
    }
    // Buttons go where a pin can be read.
    for case in [
        "gpio 2 switch",
        "gpio 2 button to=moon",
        "gpio 2 button press_at_ms=1,,2",
        "gpio 2 button press_at_ms=86400001",
        &presses,
    ] {
        assert_eq!(refuse(&format!("board esp32\n{case}")).line, 2, "{case}");
    }
    for case in [
        "i2c 0 0x20 bme280\ni2c 0 0x20 lsm6dsox",
        "adc A0 constant 1\nadc 14 constant 1",
        "fault board reset at_ms=1\nfault board reset at_ms=2",
        "i2c 0 0x20 bme280\nfault i2c 0 0x20 unplug from_ms=1\nfault i2c 0 0x20 unplug from_ms=2",
        "i2c 0 0x20 bme280\nfault i2c 0 0x20 power_blink at_ms=1\nfault i2c 0 0x20 power_blink at_ms=2",
        "i2c 0 0x20 script reg.0=00\nfault i2c 0 0x20 wrong_id id=1",
    ] {
        refuse(&format!("board uno-r4-wifi\n{case}"));
    }
    assert_eq!(refuse("board esp32\nadc A0 constant 1").line, 2);
    for (text, line) in [
        ("", 0),
        ("# nothing", 0),
        ("i2c 0 1 bme280", 1),
        ("board mega", 1),
    ] {
        assert_eq!(refuse(text).line, line, "{text:?}");
    }
    let twice = refuse("board uno-r4-wifi\ni2c 0 0x20 bme280 seed=1 seed=2");
    assert_eq!(twice.reason, "\"seed\" is given twice");
    let shown = refuse("board esp32\nnonsense").to_string();
    assert_eq!(shown, "scenario line 2: unknown statement \"nonsense\"");
}

#[test]
fn the_text_is_bounded() {
    let long = "#".repeat(MAX_SCENARIO_BYTES + 1);
    assert_eq!(refuse(&long).line, 0);
    let many = format!("board esp32\n{}", "\n".repeat(MAX_SCENARIO_LINES));
    assert_eq!(refuse(&many).line, 0);
    let wide = format!("board esp32\n#{}", "x".repeat(MAX_LINE_BYTES));
    assert_eq!(refuse(&wide).line, 2);
    // A message never carries much of the input.
    let word = "é".repeat(200);
    assert!(refuse(&format!("board esp32\n{word}")).reason.len() < 100);
}

/// Seeded random texts: each loads or is refused, and none panics.
#[test]
fn no_text_panics() {
    const WORDS: &[&str] = &[
        "board",
        "uno-r4-wifi",
        "esp32",
        "i2c",
        "gpio",
        "adc",
        "fault",
        "button",
        "bme280",
        "lsm6dsox",
        "script",
        "constant",
        "ramp",
        "noise",
        "reset",
        "nack",
        "stuck",
        "unplug",
        "power_blink",
        "out_of_range",
        "data_nack",
        "wrong_id",
        "stretch",
        "0",
        "1",
        "2",
        "0x76",
        "0xff",
        "A0",
        "A9",
        "..",
        "0..1",
        "1..0",
        "=",
        "seed=",
        "at=",
        "count=",
        "forever",
        "register=",
        "value=",
        "low",
        "from_ms=",
        "until_ms=",
        "at_ms=",
        "press_at_ms=",
        "us=",
        "id=",
        "after=",
        "reg.0x07=",
        "reg.",
        "0400",
        "18446744073709551615",
        "-1",
        "#",
        "é",
        "\n",
        "\n",
        "\n",
        " ",
        " ",
        " ",
        " ",
        " ",
        " ",
    ];
    let (mut loaded, mut refused) = (0, 0);
    for seed in 0..20_000u64 {
        let pick = |stream, index, bound: usize| noise(seed, stream, index) as usize % bound;
        let mut text = String::from(if seed % 2 == 0 {
            "board uno-r4-wifi\ni2c 0 0x20 bme280\n"
        } else {
            ""
        });
        for index in 0..pick(0, 0, 60) as u64 {
            if seed % 5 == 4 {
                text.push(char::from_u32(pick(1, index, 0x300) as u32).unwrap_or(' '));
            } else {
                text.push_str(WORDS[pick(2, index, WORDS.len())]);
                // Glue some words together, so that keys get values.
                if pick(3, index, 3) != 0 {
                    text.push(' ');
                }
            }
        }
        match load(&text) {
            Some(mut board) => {
                use_it(&mut board);
                loaded += 1;
            }
            None => refused += 1,
        }
    }
    assert!(loaded > 100 && refused > 1000, "{loaded} {refused}");
}

fn load(text: &str) -> Option<VirtualBoard> {
    VirtualBoard::from_scenario(text, SharedClock::default(), Options::default()).ok()
}

/// Touch every part and pin a scenario may have wired.
fn use_it(board: &mut VirtualBoard) {
    let bus = board.bus();
    let mut into = [0; 6];
    for address in [0x20, 0x18, 0x6A, 0x76] {
        for _ in 0..3 {
            let _ = bus.i2c_write(0, address, &[0xF4, 0x25]);
            let _ = bus.i2c_write_read(0, address, &[0xF7], &mut into);
        }
    }
    for pin in [2, 4, 14, 19] {
        let _ = bus.gpio_read(pin, BusPull::Up);
        let _ = bus.adc_sample(pin);
    }
}

/// A valid scenario with one character damaged, at every place, and its
/// values pushed to their limits.
#[test]
fn no_damaged_or_extreme_scenario_panics() {
    let extreme = "board uno-r4-wifi
i2c 0 0x76 bme280 seed=18446744073709551615 temperature_centi_c=-4000..8500 pressure_pa=30000..110000 humidity_milli_pct=0..100000
i2c 0 0x6a lsm6dsox accel_x_mg=-16000..16000 gyro_x_mdps=-2000000..2000000
i2c 0 0x20 bme280
adc 14 ramp 0..65535 step=65535
adc 19 noise 0..65535
fault i2c 0 0x20 stretch us=4294967295 at=4294967295 count=4294967295
fault i2c 0 0x6a out_of_range value=low count=forever
fault board reset at_ms=86400000";
    let all = VirtualBoard::from_scenario(extreme, SharedClock::default(), Options::default());
    use_it(&mut all.unwrap());
    let pressed = "board esp32
gpio 2 button press_at_ms=86400000 held_ms=86400000 bounce_us=1000000";
    for base in [EXAMPLE, extreme, pressed] {
        for (index, _) in base.char_indices() {
            for (nth, damage) in ["", " ", "9", "=", ".", "-", "é", "\n"].iter().enumerate() {
                if (index + nth) % 3 != 0 {
                    continue;
                }
                let mut text = base.to_owned();
                let end = index + text[index..].chars().next().map_or(0, char::len_utf8);
                text.replace_range(index..end, damage);
                if let Some(mut board) = load(&text) {
                    use_it(&mut board);
                }
            }
        }
    }
}

#[test]
fn what_no_program_can_reach_is_refused_with_its_line() {
    for (text, what) in [
        ("board esp32\ni2c 0 0x20 bme280", "I2C bus 0"),
        ("board pico\ni2c 0 0x20 bme280", "I2C bus 0"),
        ("board uno-r4-wifi\ni2c 2 0x20 bme280", "I2C bus 2"),
        ("board uno-r4-wifi\ngpio 20 button", "pin 20 as an input"),
        ("board uno-r4-wifi\nfault gpio 27 nack", "pin 27 as GPIO"),
        ("board uno-r4-wifi\nadc 13 constant 1", "pin 13 as ADC"),
        ("board esp32\nadc 4 constant 1", "pin 4 as ADC"),
        ("board esp32\nfault adc 4 nack", "pin 4 as ADC"),
    ] {
        let error = refuse(text);
        assert_eq!(error.line, 2, "{text}: {error}");
        assert!(error.reason.ends_with(what), "{text}: {error}");
    }
}

#[test]
fn a_reserved_i2c_address_is_refused() {
    for address in ["0", "7", "0x78", "0x7f"] {
        let error = refuse(&format!("board uno-r4-wifi\ni2c 0 {address} bme280"));
        assert_eq!(error.reason, "an I2C address is 0x08 to 0x77", "{address}");
    }
    for address in ["8", "0x77"] {
        load(&format!("board uno-r4-wifi\ni2c 0 {address} bme280")).unwrap();
    }
}

#[test]
fn a_fault_that_cannot_be_acted_out_names_its_own_line() {
    for (text, line) in [
        (
            "i2c 0 0x20 script reg.0=00\n\nfault i2c 0 0x20 nack\nfault i2c 0 0x20 wrong_id id=1",
            5,
        ),
        ("fault gpio 13 nack\nfault gpio 13 never_ready", 3),
        // The fault comes before the wiring that makes it impossible.
        ("fault gpio 14 out_of_range value=low", 2),
        ("adc A0 constant 1\nfault adc A0 nack count=0", 3),
    ] {
        let error = refuse(&format!("board uno-r4-wifi\n{text}"));
        assert_eq!(error.line, line, "{text}: {error}");
    }
}

/// Scheduled faults count from the load, not from the clock's zero.
#[test]
fn scheduled_faults_count_from_the_load() {
    let loaded_late = |text: &str| {
        let mut client = client(Profile::UnoR4Wifi);
        client.clock.elapse_us(7_000_000);
        client.board =
            VirtualBoard::from_scenario(text, client.clock.clone(), Options::default()).unwrap();
        client
    };
    let base = "board uno-r4-wifi\ni2c 0 0x18 script reg.0=aa\n";

    let mut board = loaded_late(&format!(
        "{base}fault i2c 0 0x18 unplug from_ms=10 until_ms=20"
    ));
    assert_eq!(read(&mut board, 0x18, 0, 1), Ok(bytes(&[0xAA])));
    board.clock.elapse_us(15_000);
    assert!(read(&mut board, 0x18, 0, 1).is_err());
    board.clock.elapse_us(10_000);
    assert_eq!(read(&mut board, 0x18, 0, 1), Ok(bytes(&[0xAA])));

    // A power blink puts a written register back to its reset value.
    let mut board = loaded_late(&format!("{base}fault i2c 0 0x18 power_blink at_ms=10"));
    board.board.bus().i2c_write(0, 0x18, &[0, 0x55]).unwrap();
    assert_eq!(read(&mut board, 0x18, 0, 1), Ok(bytes(&[0x55])));
    board.clock.elapse_us(15_000);
    assert_eq!(read(&mut board, 0x18, 0, 1), Ok(bytes(&[0xAA])));

    let mut board = loaded_late("board uno-r4-wifi\nfault board reset at_ms=5");
    let module = pin_module(
        PinProgram::GpioDrive(true),
        13,
        UploadCap::from_board(248, 256),
    )
    .unwrap();
    board.play(&module.bytes, true).unwrap();
    assert_eq!(board.board.exchange(&[]).unwrap().reply, Vec::<u8>::new());
    assert_eq!(board.board.bus().drive(13), PinDrive::High);
    board.clock.elapse_us(6_000);
    board.board.exchange(&[]).unwrap();
    assert_eq!(board.board.bus().drive(13), PinDrive::Undriven);
}

#[test]
fn seeds_differ_noise_stays_in_range_and_a_press_lasts_fifty_ms() {
    // Two parts that differ only in their seed.
    let measured = |seed: u8| {
        let mut board = scripted(&format!(
            "board uno-r4-wifi\ni2c 0 0x76 bme280 seed={seed} temperature_centi_c=2000..3000"
        ));
        let measure = BusTransaction::new()
            .write(&[0xF4, 0x25])
            .unwrap()
            .sleep_ms(20)
            .unwrap()
            .read(&[0xF7], 6)
            .unwrap();
        let module = module(&measure, 0, 0x76, UploadCap::from_board(248, 256)).unwrap();
        (0..4)
            .map(|_| board.play(&module.bytes, false).unwrap().value)
            .collect::<Vec<_>>()
    };
    assert_ne!(measured(1), measured(2));

    let mut board = scripted("board uno-r4-wifi\nadc A0 noise 100..200 seed=3");
    let samples: Vec<u16> = (0..200)
        .map(|_| board.board.bus().adc_sample(14).unwrap())
        .collect();
    assert!(
        samples.iter().all(|s| (100..=200).contains(s)),
        "{samples:?}"
    );
    // Noise, using most of its range.
    assert!(samples.iter().max().unwrap() - samples.iter().min().unwrap() > 60);

    let clock = SharedClock::default();
    let mut timed = VirtualBoard::from_scenario(
        "board esp32\ngpio 4 button press_at_ms=10",
        clock.clone(),
        Options::default(),
    )
    .unwrap();
    let level = |board: &mut VirtualBoard| board.bus().gpio_read(4, BusPull::Up).unwrap();
    let released = level(&mut timed);
    clock.elapse_us(59_000);
    assert_ne!(level(&mut timed), released, "still held at 59 ms");
    clock.elapse_us(2_000);
    assert_eq!(level(&mut timed), released, "let go at 61 ms");
}

/// `a..b` is a range the reading stays inside: here the temperature the
/// driver's own compensation gives, over many measurements.
#[test]
fn a_physical_range_is_kept() {
    let mut board =
        scripted("board uno-r4-wifi\ni2c 0 0x76 bme280 seed=5 temperature_centi_c=2000..2200");
    let clock = board.clock.clone();
    let bus = board.board.bus();
    let (mut a, mut b) = ([0; 26], [0; 7]);
    bus.i2c_write_read(0, 0x76, &[0x88], &mut a).unwrap();
    bus.i2c_write_read(0, 0x76, &[0xE1], &mut b).unwrap();
    let calibration = Calibration::parse(&a, &b);
    let mut seen = Vec::new();
    for _ in 0..200 {
        bus.i2c_write(0, 0x76, &[0xF2, 1]).unwrap();
        bus.i2c_write(0, 0x76, &[0xF4, 0x25]).unwrap();
        clock.elapse_us(20_000);
        let mut raw = [0; 8];
        bus.i2c_write_read(0, 0x76, &[0xF7], &mut raw).unwrap();
        let wide = |at: usize| {
            i32::from(raw[at]) << 12 | i32::from(raw[at + 1]) << 4 | i32::from(raw[at + 2]) >> 4
        };
        let humidity = i32::from(raw[6]) << 8 | i32::from(raw[7]);
        let reading = compensate(&calibration, wide(3), wide(0), humidity).unwrap();
        seen.push(reading.temperature);
    }
    // A hundredth of slack for the two integer roundings.
    let (low, high) = (*seen.iter().min().unwrap(), *seen.iter().max().unwrap());
    assert!(low >= 1999 && high <= 2201, "{low}..{high}");
    assert!(
        high - low > 120,
        "noise, across most of the range: {low}..{high}"
    );
}

/// One pin or bus each profile has or lacks that another does not, so no
/// profile can stand in for another.
#[test]
fn each_profile_refuses_what_only_it_lacks() {
    let loads = |text: String| load(&text).is_some();
    for (profile, board, has, lacks) in [
        (
            "uno-r4-wifi",
            "arduino-uno-r4-wifi",
            "i2c 1 0x20 bme280",
            "gpio 20 button",
        ),
        (
            "esp32",
            "esp32-devkit-v1",
            "gpio 39 button",
            "gpio 1 button",
        ),
        (
            "pico",
            "raspberry-pi-pico",
            "gpio 23 button",
            "gpio 32 button",
        ),
        (
            "pico-w",
            "raspberry-pi-pico-w",
            "gpio 1 button",
            "gpio 23 button",
        ),
    ] {
        assert!(loads(format!("board {profile}\n{has}")), "{profile} {has}");
        assert!(
            !loads(format!("board {profile}\n{lacks}")),
            "{profile} {lacks}"
        );
        // And the device that answers is that profile's.
        let mut client = client(Profile::from_name(profile).unwrap());
        assert_eq!(client.board_name(), board, "{profile}");
    }
}

#[test]
fn different_seeds_give_different_readings() {
    // The LSM6DSOX: raw accelerometer X, sampled at 104 Hz.
    let lsm = |seed: u8| {
        let mut board = scripted(&format!(
            "board uno-r4-wifi\ni2c 0 0x6a lsm6dsox seed={seed} accel_x_mg=-500..500"
        ));
        let clock = board.clock.clone();
        let bus = board.board.bus();
        bus.i2c_write(0, 0x6A, &[0x10, 0x40]).unwrap();
        (0..16)
            .map(|_| {
                clock.elapse_us(20_000);
                let mut raw = [0; 2];
                bus.i2c_write_read(0, 0x6A, &[0x28], &mut raw).unwrap();
                i16::from_le_bytes(raw)
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(lsm(1), lsm(1));
    assert_ne!(lsm(1), lsm(2));

    // A bouncing button: the levels through the bounce after a press.
    let button = |seed: u8| {
        let clock = SharedClock::default();
        let text = format!("board esp32\ngpio 4 button seed={seed} press_at_ms=1 bounce_us=5000");
        let mut board =
            VirtualBoard::from_scenario(&text, clock.clone(), Options::default()).unwrap();
        clock.elapse_us(1_000);
        (0..100)
            .map(|_| {
                clock.elapse_us(50);
                board.bus().gpio_read(4, BusPull::Up).unwrap()
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(button(1), button(1));
    assert_ne!(button(1), button(2));

    let noise = |seed: u8| {
        let mut board = scripted(&format!(
            "board uno-r4-wifi\nadc A0 noise 0..1000 seed={seed}"
        ));
        (0..16)
            .map(|_| board.board.bus().adc_sample(14).unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(noise(1), noise(1));
    assert_ne!(noise(1), noise(2));
}

#[test]
fn one_clock_loss_is_scheduled_with_its_time() {
    let base = "board uno-r4-wifi\nfault clock lost at_ms=10 until_reset\n";
    assert!(load(base).is_some());
    assert!(load("board uno-r4-wifi\nfault clock lost at_ms=10 permanent").is_some());
    let twice = format!("{base}fault clock lost at_ms=20 permanent");
    assert_eq!(refuse(&twice).line, 3);
    // There is no default: a line without the word is refused, and says why.
    let bare = refuse("board esp32\nfault clock lost at_ms=10");
    assert_eq!(bare.line, 2);
    assert!(
        bare.reason.contains("until_reset or permanent"),
        "{}",
        bare.reason
    );
    for bad in [
        "fault clock lost",
        "fault clock lost until_reset",
        "fault clock lost at_ms=86400001 permanent",
        "fault clock lost at_ms=1 count=2 permanent",
        "fault clock stopped at_ms=1 permanent",
        "fault clock lost permanent",
        "fault clock lost permanent at_ms=1",
        "fault clock lost at_ms=1 permanent=yes",
        "fault clock lost at_ms=1 forever",
        "fault clock lost at_ms=1 until_reset permanent",
    ] {
        assert_eq!(refuse(&format!("board esp32\n{bad}")).line, 2, "{bad}");
    }
}

/// Over frames: a client that restarts the board and tries again succeeds
/// against a clock lost once, and goes on failing against a permanent one.
#[test]
fn a_restart_and_retry_meets_the_same_fault_only_when_permanent() {
    for (word, retry_faults) in [("until_reset", false), ("permanent", true)] {
        let mut client = client(Profile::UnoR4Wifi);
        client.board = VirtualBoard::from_scenario(
            &format!("board uno-r4-wifi\nfault clock lost at_ms=10 {word}"),
            client.clock.clone(),
            Options::default(),
        )
        .unwrap();
        // A BVM1 module: push_u16 20, call time.sleep_ms, halt.
        let sleep = [
            b'B', b'V', b'M', b'1', 1, 0, 4, 0, 6, 0x13, 20, 0, 0x40, 0x10, 0x00, 0,
        ];
        // The board fault, by its code: not a module the board refuses.
        let faults = |client: &mut support::Client| match client.play(&sleep, false) {
            Ok(_) => false,
            Err(LinkFailure::Board { code: 0x0400, .. }) => true,
            Err(other) => panic!("{other:?}"),
        };
        assert!(faults(&mut client), "{word:?}");
        client.board.restart();
        assert_eq!(faults(&mut client), retry_faults, "{word:?}");
    }
}

/// A loss before the running board started is refused, not dropped.
#[test]
fn a_clock_loss_before_the_boot_is_refused() {
    let clock = SharedClock::default();
    let mut board = VirtualBoard::new(Profile::UnoR4Wifi, clock.clone(), Options::default());
    clock.elapse_us(100);
    board.restart();
    for kind in [ClockLoss::UntilReset, ClockLoss::Permanent] {
        assert_eq!(
            board.schedule_clock_loss(99, kind),
            Err(ClockLossBeforeBoot { booted_us: 100 })
        );
        assert_eq!(board.schedule_clock_loss(100, kind), Ok(()));
    }
    // A scheduled reset that has come due is the current boot too.
    board.bus().schedule_board_reset(200);
    clock.elapse_us(500);
    assert_eq!(
        board.schedule_clock_loss(150, ClockLoss::UntilReset),
        Err(ClockLossBeforeBoot { booted_us: 200 })
    );
}
