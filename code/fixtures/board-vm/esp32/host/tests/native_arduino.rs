use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    time::{SystemTime, UNIX_EPOCH},
};

use board_vm_eject::{build_module_eject_artifact, EjectOptions};
use board_vm_host::{write_gpio_write_module, GpioWriteProgram, GPIO_WRITE_MODULE_LEN};
use board_vm_ir::{parse_module, CAP_GPIO_CLOSE, CAP_GPIO_OPEN, CAP_GPIO_WRITE};
use board_vm_loopback::{FakeEvent, FakeHal};
use board_vm_runtime::{GpioMode, Level, RunStatus, Runtime};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "bvm-native-arduino-{}-{timestamp}",
            std::process::id()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn module(program: GpioWriteProgram) -> [u8; GPIO_WRITE_MODULE_LEN] {
    let mut bytes = [0; GPIO_WRITE_MODULE_LEN];
    assert_eq!(
        write_gpio_write_module(program, &mut bytes),
        Ok(bytes.len())
    );
    bytes
}

fn eject(input: &Path, output: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_board-vm-esp32-bench"))
        .arg("native-arduino")
        .arg(input)
        .arg(output)
        .output()
        .unwrap()
}

#[test]
fn renders_one_gpio2_write_for_each_admitted_level() {
    let scratch = Scratch::new();
    let input = scratch.0.join("input.bvm");
    for (program, level, expected_level) in [
        (GpioWriteProgram::high(2), "HIGH", Level::High),
        (GpioWriteProgram::low(2), "LOW", Level::Low),
    ] {
        let bytes = module(program);
        fs::write(&input, bytes).unwrap();
        let output = scratch.0.join(format!("{level}.ino"));
        let result = eject(&input, &output);
        assert!(result.status.success(), "{result:?}");
        assert_eq!(
            fs::read_to_string(&output).unwrap(),
            format!("#include <Arduino.h>\n\nvoid setup() {{\n    pinMode(2, OUTPUT);\n    digitalWrite(2, {level});\n}}\n\nvoid loop() {{\n    delay(1000);\n}}\n")
        );

        let embedded = build_module_eject_artifact(
            &bytes,
            &[CAP_GPIO_OPEN, CAP_GPIO_WRITE, CAP_GPIO_CLOSE],
            EjectOptions::new(7),
        )
        .unwrap();
        assert_eq!(embedded.module, bytes);
        let mut vm = Runtime::<_, 8, 2>::new(FakeHal::new());
        let report = vm
            .run_module(&parse_module(embedded.module).unwrap(), 32)
            .unwrap();
        assert_eq!(report.status, RunStatus::Halted);
        assert_eq!(report.open_handles, 0);
        assert_eq!(
            vm.hal().events(),
            &[
                FakeEvent::GpioOpen {
                    pin: 2,
                    mode: GpioMode::Output,
                    token: 1
                },
                FakeEvent::GpioWrite {
                    token: 1,
                    level: expected_level
                },
                FakeEvent::GpioClose { token: 1 },
            ]
        );
    }
}

#[test]
fn refuses_wrong_pin_and_malformed_input_before_creating_or_replacing_output() {
    let scratch = Scratch::new();
    let input = scratch.0.join("input.bvm");
    let output = scratch.0.join("output.ino");
    fs::write(&input, module(GpioWriteProgram::high(4))).unwrap();
    let result = eject(&input, &output);
    assert_eq!(result.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("only supports onboard GPIO2, got GPIO4")
    );
    assert!(!output.exists());

    fs::write(&output, b"previous sketch").unwrap();
    fs::write(&input, b"BVM1").unwrap();
    let result = eject(&input, &output);
    assert_eq!(result.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&result.stderr).contains("not an admitted native GPIO module"));
    assert_eq!(fs::read(&output).unwrap(), b"previous sketch");

    fs::write(&input, module(GpioWriteProgram::high(2))).unwrap();
    let result = eject(&input, &output);
    assert_eq!(result.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&result.stderr).contains("write new sketch"));
    assert_eq!(fs::read(&output).unwrap(), b"previous sketch");
}
