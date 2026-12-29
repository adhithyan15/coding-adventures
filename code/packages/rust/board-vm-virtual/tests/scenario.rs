//! Scenario text: what it wires, what it refuses, and that no text panics.

mod support;

use board_vm_drivers::emit::{module, pin_module, PinProgram, UploadCap};
use board_vm_drivers::plan::Pull;
use board_vm_drivers::session::{LinkFailure, Value};
use board_vm_drivers::transaction::{BusTransaction, Bytes};
use board_vm_fake_peripherals::{noise, PeripheralBus, PinDrive, Pull as BusPull, Timebase};
use board_vm_virtual::{
    Options, Profile, ScenarioError, SharedClock, VirtualBoard, MAX_LINE_BYTES, MAX_SCENARIO_BYTES,
    MAX_SCENARIO_LINES,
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
i2c 1 0x18 script reg.0xfe=0102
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
adc A5 constant 1
gpio 2 button seed=4";
    VirtualBoard::from_scenario(text, SharedClock::default(), Options::default()).unwrap();
}

fn refuse(text: &str) -> ScenarioError {
    match VirtualBoard::from_scenario(text, SharedClock::default(), Options::default()) {
        Err(error) => error,
        Ok(_) => panic!("accepted: {text}"),
    }
}

#[test]
fn what_is_not_listed_is_refused_with_its_line() {
    let eight = "fault gpio 2 nack\n".repeat(9);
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
        "i2c 0 +1 bme280",
        "i2c 0 1_0 bme280",
        "i2c 0 0x bme280",
        "i2c 0 1 bme280 colour=red",
        "i2c 0 1 bme280 seed=1 seed=2",
        "i2c 0 1 bme280 seed",
        "i2c 0 1 bme280 temperature_centi_c=99999",
        "i2c 0 1 bme280 temperature_centi_c=2..1",
        "i2c 0 1 bme280 temperature_centi_c=--1",
        "i2c 0 1 script reg.0=0",
        "i2c 0 1 script reg.0=zz",
        "i2c 0 1 script reg.0=",
        "i2c 0 1 script reg.0xff=0102",
        "i2c 0 1 script reg.1=0102 reg.2=03",
        "i2c 0 1 script seed=1",
        "gpio 48 button",
        "gpio A6 button",
        "gpio 2 switch",
        "gpio 2 button to=moon",
        "gpio 2 button press_at_ms=1,,2",
        "gpio 2 button press_at_ms=86400001",
        &presses,
        "adc A0 sine 1",
        "adc A0 constant 65536",
        "adc A0 ramp 5",
        "adc A0 ramp 5..1",
        "adc A0 ramp 1..5 step=0",
        "adc A0 constant 1 step=2",
        "fault i2c 0 1 nack",
        "fault board reset",
        "fault board reset at_ms=1 extra=2",
        "fault gpio 2 nack register=1",
        "fault gpio 2 gremlin",
        "fault gpio 2 nack count=0",
        "fault gpio 2 never_ready",
        "fault gpio 2 out_of_range value=low",
        "fault gpio 2 out_of_range value=mid",
        "fault gpio 2 power_blink at_ms=1",
        "fault gpio 2 stretch",
        "fault gpio 2 unplug from_ms=2 until_ms=2",
        &eight,
    ];
    for case in cases {
        let error = refuse(&format!("board uno-r4-wifi\n{case}"));
        if *case != "bord x" {
            assert!(error.line >= 2, "{case}: {error}");
        }
    }
    for case in [
        "i2c 0 1 bme280\ni2c 0 1 lsm6dsox",
        "gpio 2 button\nadc 2 constant 1",
        "fault board reset at_ms=1\nfault board reset at_ms=2",
        "i2c 0 1 bme280\nfault i2c 0 1 unplug from_ms=1\nfault i2c 0 1 unplug from_ms=2",
        "i2c 0 1 bme280\nfault i2c 0 1 power_blink at_ms=1\nfault i2c 0 1 power_blink at_ms=2",
        "i2c 0 1 script reg.0=00\nfault i2c 0 1 wrong_id id=1",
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
    let twice = refuse("board uno-r4-wifi\ni2c 0 1 bme280 seed=1 seed=2");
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
            "board uno-r4-wifi\ni2c 0 1 bme280\n"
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
    for address in [0x01, 0x18, 0x6A, 0x76] {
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
i2c 0 1 bme280
gpio 2 button press_at_ms=86400000 held_ms=86400000 bounce_us=1000000
adc 14 ramp 0..65535 step=65535
adc 19 noise 0..65535
fault i2c 0 1 stretch us=4294967295 at=4294967295 count=4294967295
fault i2c 0 0x6a out_of_range value=low count=forever
fault board reset at_ms=86400000";
    let all = VirtualBoard::from_scenario(extreme, SharedClock::default(), Options::default());
    use_it(&mut all.unwrap());
    for base in [EXAMPLE, extreme] {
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
