use std::{
    fs,
    io::{self, BufRead, Write},
    path::Path,
    thread,
    time::Duration,
};

use board_vm_bluetooth::{
    board_vm_ble_endpoint_for_device, BoardBleGattTransport, MacosCoreBluetoothBleConnector,
    MacosCoreBluetoothBleOpenRequest, MacosCoreBluetoothRuntimeBleConnector,
};
use board_vm_client::{BoardVmClient, RawFrameTransport};
use board_vm_esp32::ESP32_DEVKIT_V1;
use board_vm_host::{crc32_ieee, write_blink_module, BlinkProgram, BLINK_MODULE_LEN};
use board_vm_protocol::RunStatus;
use board_vm_runtime::GpioMode;
use board_vm_serial::{BoardSerialTransport, ClearBuffer, SerialConfig};

mod native_arduino;

fn prepare(path: &Path) {
    let pin = ESP32_DEVKIT_V1.onboard_led_pin.expect("profile LED");
    let descriptor = board_vm_esp32::digital_pin(&ESP32_DEVKIT_V1, pin.into()).expect("LED pin");
    assert!(descriptor.supports_mode(GpioMode::Output));
    let mut module = [0; BLINK_MODULE_LEN];
    let len = write_blink_module(
        BlinkProgram {
            pin,
            ..BlinkProgram::onboard_led()
        },
        &mut module,
    )
    .expect("Blink bytecode");
    fs::write(path, &module[..len]).expect("save Blink");
    println!(
        "ARTIFACT pin={pin} bytes={len} crc32={:08x}",
        crc32_ieee(&module[..len])
    );
}

fn session<T: RawFrameTransport>(transport: T) {
    let mut client = BoardVmClient::<_, 512, 512, 512>::new(transport);
    let hello = client.hello(0x4256_4d31).expect("HELLO");
    let caps = client.query_caps().expect("CAPS");
    assert_eq!(caps.board_id, hello.board_name);
    assert_eq!(caps.runtime_id, hello.runtime_name);
    let mut pending = None;
    println!(
        "READY {} {} {:08x} {}",
        hello.runtime_name,
        hello.board_name,
        hello.board_nonce,
        caps.capabilities.len()
    );
    io::stdout().flush().unwrap();

    for input in io::stdin().lock().lines() {
        let input = input.expect("read host command");
        let words: Vec<_> = input.split_ascii_whitespace().collect();
        match words.as_slice() {
            ["LOAD", program_id, hex] => {
                let program_id = program_id.parse().expect("program ID");
                assert!(hex.is_ascii() && hex.len() % 2 == 0 && hex.len() <= 960);
                let module: Vec<_> = (0..hex.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("module hex"))
                    .collect();
                let report = client.upload_program(program_id, &module).expect("upload");
                pending = Some(report.program_id);
                println!(
                    "RECEIPT {} {} {:08x}",
                    report.program_id, report.total_len, report.program_crc32
                );
            }
            ["BLINK", seconds] => {
                let seconds = seconds.parse::<u64>().expect("timed demo");
                assert!((1..=30).contains(&seconds));
                let report = client
                    .run_background(pending.expect("loaded program"), 64)
                    .expect("RUN");
                assert_eq!(report.status, RunStatus::Running);
                println!(
                    "RUN {} {:?} {}",
                    report.program_id, report.status, report.open_handles
                );
                io::stdout().flush().unwrap();
                let ping = client.ping();
                thread::sleep(Duration::from_secs(seconds));
                let stop = client.stop().expect("STOP");
                assert_eq!(stop.status, RunStatus::Stopped);
                assert_eq!(stop.open_handles, 0);
                println!(
                    "STOP {:?} handles={} ping={}",
                    stop.status,
                    stop.open_handles,
                    ping.is_ok()
                );
                assert!(ping.is_ok(), "PING failed");
            }
            _ => panic!("unexpected host command"),
        }
        io::stdout().flush().unwrap();
    }
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    match args.as_slice() {
        [_, op, path] if op == "prepare" => prepare(Path::new(path)),
        [_, op, module, output] if op == "native-arduino" => {
            if let Err(error) = native_arduino::write_sketch(Path::new(module), Path::new(output)) {
                eprintln!("native-arduino: {error}");
                std::process::exit(1);
            }
        }
        [_, route, address] if route == "usb" => {
            let config = SerialConfig::new(address)
                .baud_rate(115200)
                .timeout(Duration::from_secs(3))
                .dtr_on_open(false);
            let mut transport =
                BoardSerialTransport::<_, 1024>::open(&config).expect("open USB UART");
            let serial = transport.stream_transport_mut().inner_mut();
            serial
                .write_request_to_send(false)
                .expect("release ESP32 reset line");
            thread::sleep(Duration::from_millis(1200));
            serial
                .clear(ClearBuffer::Input)
                .expect("discard boot console output");
            session(transport);
        }
        [_, route, address] if route == "ble" => {
            let endpoint = board_vm_ble_endpoint_for_device(address).expect("BLE endpoint");
            let mut connector = MacosCoreBluetoothRuntimeBleConnector::new();
            let link = connector
                .open_ble_gatt(&MacosCoreBluetoothBleOpenRequest::from_endpoint(&endpoint))
                .expect("open BLE GATT");
            session(BoardBleGattTransport::<_, 1024>::new(endpoint, link));
        }
        _ => {
            eprintln!(
                "usage: board-vm-esp32-bench <prepare|usb|ble> <path or address>\n\
                 \x20      board-vm-esp32-bench native-arduino <module.bvm> <output.ino>"
            );
            std::process::exit(2);
        }
    }
}
