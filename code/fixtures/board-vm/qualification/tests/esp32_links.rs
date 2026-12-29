#[path = "support/esp32.rs"]
mod esp32;

use board_vm_bluetooth::{
    BleGattEndpoint, BoardBleGattTransport, BOARD_VM_BLE_NOTIFY_CHARACTERISTIC_UUID,
    BOARD_VM_BLE_SERVICE_UUID, BOARD_VM_BLE_WRITE_CHARACTERISTIC_UUID,
};
use board_vm_client::{BoardVmClient, ClientError, RawFrameTransport, TransportError};
use board_vm_host::{write_blink_module, BlinkProgram, BLINK_MODULE_LEN};
use board_vm_protocol::RunStatus;
use board_vm_runtime::{GpioMode, Level};
use board_vm_serial::BoardSerialTransport;
use esp32::{fake_esp32, Board, Effect, Link};

type Client<T> = BoardVmClient<T, 512, 512, 512>;
const PROGRAM_ID: u16 = 17;
/// What a background `RUN` of blink has done when its report arrives: the
/// setup and the first half of the blink. The slice ends when the first
/// sleep returns (BVM03, "Instruction Budget": a waiting call is a budget
/// check point), and these tests stop the run before anything polls it
/// again.
const BLINK_EFFECTS: &[Effect] = &[
    Effect::Configure(2, GpioMode::Output),
    Effect::Write(2, Level::High),
    Effect::Wait(250),
];
/// The same, after `STOP`: the stop closes the handle and the close returns
/// GPIO2 to the safe state (BVM22).
const STOPPED_EFFECTS: &[Effect] = &[
    Effect::Configure(2, GpioMode::Output),
    Effect::Write(2, Level::High),
    Effect::Wait(250),
    Effect::Release(2),
];

fn serial(board: &Board) -> Client<BoardSerialTransport<Link>> {
    Client::new(BoardSerialTransport::from_stream(Link::new(board, 3)))
}

fn ble(board: &Board, notification_bytes: usize) -> Client<BoardBleGattTransport<Link>> {
    let endpoint = BleGattEndpoint {
        endpoint: "ble://fake-esp32".into(),
        device: "fake-esp32".into(),
        service_uuid: BOARD_VM_BLE_SERVICE_UUID.into(),
        write_characteristic_uuid: BOARD_VM_BLE_WRITE_CHARACTERISTIC_UUID.into(),
        notify_characteristic_uuid: BOARD_VM_BLE_NOTIFY_CHARACTERISTIC_UUID.into(),
    };
    Client::new(BoardBleGattTransport::new(
        endpoint,
        Link::new(board, notification_bytes),
    ))
}

fn discover<T: RawFrameTransport>(client: &mut Client<T>) {
    let hello = client.hello(7).unwrap();
    assert_eq!(hello.board_name, "esp32-devkit-v1");
    let caps = client.query_caps().unwrap();
    assert_eq!(caps.board_id, "esp32-devkit-v1");
    assert_eq!(caps.max_program_bytes, 8192);
    assert_eq!(caps.max_stack_values, 32);
    assert_eq!(caps.max_handles, 16);
    assert!(caps.capabilities.iter().any(|cap| cap.name == "gpio.write"));
}

fn upload<T: RawFrameTransport>(client: &mut Client<T>) {
    let mut module = [0; BLINK_MODULE_LEN];
    let used = write_blink_module(
        BlinkProgram {
            pin: 2,
            ..BlinkProgram::onboard_led()
        },
        &mut module,
    )
    .unwrap();
    let receipt = client.upload_program(PROGRAM_ID, &module[..used]).unwrap();
    assert_eq!(receipt.total_len, 36);
    assert_eq!(receipt.program_crc32, 0x373C_C204);
}

fn exercise<T: RawFrameTransport>(mut client: Client<T>, board: &Board) {
    discover(&mut client);
    upload(&mut client);
    assert_eq!(
        client.run_background(PROGRAM_ID, 13).unwrap().status,
        RunStatus::Running
    );
    client.ping().unwrap();
    let stop = client.stop().unwrap();
    assert_eq!(stop.status, RunStatus::Stopped);
    assert_eq!(stop.open_handles, 0);
    assert_eq!(board.borrow().hal().backend().effects, STOPPED_EFFECTS);
}

#[test]
fn same_gpio2_module_runs_over_usb_uart_and_fragmented_ble() {
    let board = fake_esp32();
    exercise(serial(&board), &board);

    // Sweep notification boundaries instead of assuming a default ATT payload.
    for notification_bytes in 1..=20 {
        let board = fake_esp32();
        exercise(ble(&board, notification_bytes), &board);
    }
}

#[test]
fn partial_ble_run_cannot_dispatch_or_block_serial() {
    let board = fake_esp32();
    let mut usb = serial(&board);
    let mut radio = ble(&board, 20);
    discover(&mut usb);
    discover(&mut radio);
    upload(&mut usb);

    radio.transport_mut().link_mut().disconnect_after_bytes(3);
    assert_eq!(
        radio.run_background(PROGRAM_ID, 13),
        Err(ClientError::Transport(TransportError::Io))
    );
    assert!(board.borrow().hal().backend().effects.is_empty());

    usb.ping().unwrap();
    assert_eq!(
        usb.run_background(PROGRAM_ID, 13).unwrap().status,
        RunStatus::Running
    );
    let mut reconnected = ble(&board, 20);
    discover(&mut reconnected);
    assert_eq!(reconnected.stop().unwrap().open_handles, 0);
    assert_eq!(board.borrow().hal().backend().effects, STOPPED_EFFECTS);
}

#[test]
fn lost_usb_run_reply_can_be_stopped_over_ble_without_replay() {
    let board = fake_esp32();
    let mut usb = serial(&board);
    let mut radio = ble(&board, 20);
    discover(&mut usb);
    discover(&mut radio);
    upload(&mut usb);

    usb.transport_mut()
        .stream_transport_mut()
        .inner_mut()
        .drop_reply = true;
    assert_eq!(
        usb.run_background(PROGRAM_ID, 13),
        Err(ClientError::Transport(TransportError::Io))
    );
    assert_eq!(board.borrow().hal().backend().effects, BLINK_EFFECTS);
    let stop = radio.stop().unwrap();
    assert_eq!(stop.status, RunStatus::Stopped);
    assert_eq!(stop.open_handles, 0);
    assert_eq!(board.borrow().hal().backend().effects, STOPPED_EFFECTS);
}

#[test]
fn ble_rejects_provider_count_outside_the_notification_buffer() {
    let board = fake_esp32();
    let mut radio = ble(&board, 20);
    discover(&mut radio);
    radio.transport_mut().link_mut().overreport_notification = true;
    assert_eq!(
        radio.query_caps(),
        Err(ClientError::Transport(TransportError::ResponseTooLarge))
    );
    assert!(board.borrow().hal().backend().effects.is_empty());
}
