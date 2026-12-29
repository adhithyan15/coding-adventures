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
const BLINK_EFFECTS: &[Effect] = &[
    Effect::Configure(2, GpioMode::Output),
    Effect::Write(2, Level::High),
    Effect::Wait(250),
    Effect::Write(2, Level::Low),
    Effect::Wait(250),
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

/// Run the second half of blink's first lap. The RUN's own background slice
/// ends where the first sleep returns (BVM03, "Instruction Budget"): a
/// background slice stops at its first check point, whatever budget the RUN
/// asks for. This is the board's idle loop taking its next slice.
fn finish_first_lap(board: &Board) {
    let poll = board.borrow_mut().poll_background(13).unwrap().unwrap();
    assert_eq!(poll.status, RunStatus::Running);
}

fn exercise<T: RawFrameTransport>(mut client: Client<T>, board: &Board) {
    discover(&mut client);
    upload(&mut client);
    assert_eq!(
        client.run_background(PROGRAM_ID, 13).unwrap().status,
        RunStatus::Running
    );
    client.ping().unwrap();
    finish_first_lap(board);
    let stop = client.stop().unwrap();
    assert_eq!(stop.status, RunStatus::Stopped);
    assert_eq!(stop.open_handles, 0);
    assert_eq!(board.borrow().hal().backend().effects, BLINK_EFFECTS);
    assert_eq!(board.borrow().hal().backend().released, [2]);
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
    finish_first_lap(&board);
    let mut reconnected = ble(&board, 20);
    discover(&mut reconnected);
    assert_eq!(reconnected.stop().unwrap().open_handles, 0);
    assert_eq!(board.borrow().hal().backend().effects, BLINK_EFFECTS);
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
    // The lost reply does not stop the board: it takes its next slice.
    finish_first_lap(&board);
    assert_eq!(board.borrow().hal().backend().effects, BLINK_EFFECTS);
    let stop = radio.stop().unwrap();
    assert_eq!(stop.status, RunStatus::Stopped);
    assert_eq!(stop.open_handles, 0);
    assert_eq!(board.borrow().hal().backend().effects, BLINK_EFFECTS);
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
