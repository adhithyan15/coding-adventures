//! How large a module each port can actually receive (issue #24181).
//!
//! **These tests assert today's defective behaviour on purpose.**  They are not
//! `#[ignore]`d: an ignored test never runs, so it can drift out of date and
//! nobody notices when the defect is fixed.  Asserting the present limit means
//! `cargo test` passes now and *fails the day the limit moves*, and whoever
//! fixes #24181 updates the numbers here in the same change.
//!
//! ## Why there is a limit at all
//!
//! Every board advertises a program store of thousands of bytes, but
//! `BoardVmClient::upload_program` sends the whole module as ONE
//! `PROGRAM_CHUNK`, and the board answers a chunk by echoing it back into a
//! 256-byte payload buffer:
//!
//! ```text
//!   PROGRAM_CHUNK payload = program_id | offset | length (ULEB128) | bytes
//!                               2          4            2              n
//!
//!   n = 248  ->  256 bytes: fits
//!   n = 249  ->  257 bytes: the echo does not fit
//! ```

mod support;

use board_vm_client::{BoardVmClient, ClientError, TransportError};
use board_vm_device::DeviceStreamEndpoint;
use board_vm_host::HostError;
use board_vm_loopback::LoopbackBoard;
use board_vm_protocol::ProtocolError;
use board_vm_tcp_server::{OwnedBoardVmTcpServer, TcpServerConfig};
use support::{Chip, Link, Shared, Wire};

/// A valid module of exactly `size` bytes: `NOP`s ending in `HALT`.
///
/// ```text
///   "BVM1" ver flags max_stack 0 | code_len | NOP .. NOP HALT | const_len | const
///           8 bytes                 ULEB128       code_len        1 byte
/// ```
///
/// A ULEB128 length grows from one byte to two at 128, which skips exactly one
/// total size (138); a single unused constant byte fills that hole.
fn module_of(size: usize) -> Vec<u8> {
    assert!(size >= 11);
    let (code_len, const_len) = match size {
        s if s - 10 < 128 => (s - 10, 0),
        138 => (127, 1),
        s => (s - 11, 0),
    };
    let mut module = b"BVM1".to_vec();
    module.extend([1, 0, 1, 0]);
    let mut rest = code_len;
    while rest >= 0x80 {
        module.push((rest & 0x7f) as u8 | 0x80);
        rest >>= 7;
    }
    module.push(rest as u8);
    module.extend(std::iter::repeat_n(0x01, code_len - 1));
    module.push(0x00);
    module.push(const_len as u8);
    module.extend(std::iter::repeat_n(0x00, const_len));
    assert_eq!(module.len(), size);
    module
}

/// What one upload attempt ends in.
#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Uploaded,
    /// The board answered with an `ERROR` frame.
    Board(u16, String),
    /// The board wrote nothing; the string is why.
    Silent(String),
    /// The host failed without a usable reply.
    Host(ClientError),
}

fn board_error(code: u16, message: &str) -> Outcome {
    Outcome::Board(code, message.into())
}

fn outcome(result: Result<(), ClientError>, device_error: Option<String>) -> Outcome {
    match (result, device_error) {
        (Ok(()), _) => Outcome::Uploaded,
        (Err(ClientError::Board(e)), _) => Outcome::Board(e.code, e.message),
        (Err(ClientError::Transport(TransportError::Io)), Some(why)) => Outcome::Silent(why),
        (Err(other), _) => Outcome::Host(other),
    }
}

/// Try every size from 11 to `up_to` and collapse equal neighbours into
/// `(first_size_with_this_outcome, outcome)`.
fn sweep(up_to: usize, mut attempt: impl FnMut(&[u8]) -> Outcome) -> Vec<(usize, Outcome)> {
    let mut steps: Vec<(usize, Outcome)> = Vec::new();
    for size in 11..=up_to {
        let now = attempt(&module_of(size));
        if steps.last().map(|(_, last)| last) != Some(&now) {
            steps.push((size, now));
        }
    }
    steps
}

/// The client the CLI uses (`board-vm-cli/src/lib.rs`): 512-byte payload,
/// 768-byte request and response.
type CliClient<T> = BoardVmClient<T, 512, 768, 768>;

/// One upload over a serial-style stream endpoint, to a fresh board.
fn over_wire(
    module: &[u8],
    build: impl FnOnce(Shared) -> Box<dyn FnMut() -> Result<(), String>>,
) -> Outcome {
    let world = Shared::default();
    let link = Link::new(world.clone(), build(world));
    let why = link.device_error.clone();
    let mut client = CliClient::new(link);
    let result = client.upload_program(1, module).map(|_| ());
    let why = why.borrow().clone();
    outcome(result, why)
}

/// What every port with the 1024/512/256 endpoint does today.
///
/// | module bytes | what happens |
/// |---|---|
/// | 11..=248 | uploads |
/// | 249..=495 | `BoardFault` "response too large for the board" |
/// | 496..=504 | the request frame itself no longer fits 512 bytes: silence |
/// | 505.. | the client cannot even build the chunk (512-byte payload) |
fn expected_stream_port_steps() -> Vec<(usize, Outcome)> {
    vec![
        (11, Outcome::Uploaded),
        (249, board_error(0x0400, "response too large for the board")),
        (496, Outcome::Silent("RawFrameTooLarge".into())),
        (
            505,
            Outcome::Host(ClientError::Host(HostError::Protocol(
                ProtocolError::OutputTooSmall,
            ))),
        ),
    ]
}

#[test]
fn defect_24181_esp32_takes_at_most_248_bytes_of_its_8192() {
    let steps = sweep(600, |module| {
        over_wire(module, |world| {
            let mut device = board_vm_esp32::devkit_v1_device(Chip(world.clone()), 1);
            let mut endpoint = board_vm_esp32_firmware::esp32_endpoint(Wire(world));
            Box::new(move || {
                board_vm_esp32_firmware::serve_esp32_available(&mut endpoint, &mut device)
                    .map(|_| ())
                    .map_err(|e| format!("{e:?}"))
            })
        })
    });
    assert_eq!(steps, expected_stream_port_steps());
    assert_eq!(board_vm_esp32::ESP32_VM_MAX_PROGRAM_BYTES, 8192);
}

#[test]
fn defect_24181_pico_takes_at_most_248_bytes_of_its_8192() {
    let steps = sweep(600, |module| {
        over_wire(module, |world| {
            let mut device = board_vm_pico::pico_device(Chip(world.clone()), 1);
            let mut endpoint = board_vm_pico_firmware::pico_endpoint(Wire(world));
            Box::new(move || {
                board_vm_pico_firmware::serve_pico_available(&mut endpoint, &mut device)
                    .map(|_| ())
                    .map_err(|e| format!("{e:?}"))
            })
        })
    });
    assert_eq!(steps, expected_stream_port_steps());
    assert_eq!(board_vm_pico::PICO_VM_MAX_PROGRAM_BYTES, 8192);
}

#[test]
fn defect_24181_uno_r4_serial_usb_takes_at_most_248_bytes_of_its_4096() {
    let steps = sweep(600, |module| {
        over_wire(module, |world| {
            let mut device = board_vm_uno_r4::wifi_device(Chip(world.clone()), 1);
            let mut endpoint =
                board_vm_uno_r4_firmware::serial_usb_server::serial_usb_endpoint(Wire(world));
            Box::new(move || {
                board_vm_uno_r4_firmware::serial_usb_server::serve_serial_usb_available(
                    &mut endpoint,
                    &mut device,
                )
                .map(|_| ())
                .map_err(|e| format!("{e:?}"))
            })
        })
    });
    assert_eq!(steps, expected_stream_port_steps());
    assert_eq!(board_vm_uno_r4::UNO_R4_VM_MAX_PROGRAM_BYTES, 4096);
}

/// The UART server (`uno_r4_wifi_uart_server.rs`) builds its endpoint with
/// `<_, 1024, 512, 256>` and calls the blocking `serve_one`.
#[test]
fn defect_24181_uno_r4_uart_takes_at_most_248_bytes_of_its_4096() {
    let steps = sweep(600, |module| {
        over_wire(module, |world| {
            let mut device = board_vm_uno_r4::wifi_device(Chip(world.clone()), 1);
            let mut endpoint: DeviceStreamEndpoint<Wire, 1024, 512, 256> =
                DeviceStreamEndpoint::new(Wire(world));
            Box::new(move || {
                endpoint
                    .serve_one(&mut device)
                    .map(|_| ())
                    .map_err(|e| format!("{e:?}"))
            })
        })
    });
    assert_eq!(steps, expected_stream_port_steps());
}

/// The loopback board has no payload buffer of its own: whoever calls it lends
/// one.  `board-vm-cli`'s `sim://` transport lends 512 bytes and stores 512;
/// the client's own test transport and the browser demo lend 256.
fn loopback<const PROGRAM: usize>(up_to: usize, payload: usize) -> Vec<(usize, Outcome)> {
    sweep(up_to, |module| {
        let mut board = LoopbackBoard::<PROGRAM, 8, 8>::new();
        let mut scratch = vec![0; payload];
        let transport = move |request: &[u8], out: &mut [u8]| {
            board
                .handle_raw_frame(request, &mut scratch, out)
                .map_err(|_| TransportError::Io)
        };
        let mut client = CliClient::new(Closure(transport));
        outcome(client.upload_program(1, module).map(|_| ()), None)
    })
}

struct Closure<F>(F);
impl<F> board_vm_client::RawFrameTransport for Closure<F>
where
    F: FnMut(&[u8], &mut [u8]) -> Result<usize, TransportError>,
{
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        out: &mut [u8],
    ) -> Result<usize, TransportError> {
        (self.0)(request, out)
    }
}

/// `sim://` (`board-vm-cli/src/sim.rs`): the simulator accepts everything up to
/// what the client can encode, so **it does not reproduce the hardware limit**.
#[test]
fn defect_24181_sim_accepts_modules_that_no_board_will() {
    assert_eq!(
        loopback::<512>(600, 512),
        vec![
            (11, Outcome::Uploaded),
            (
                505,
                Outcome::Host(ClientError::Host(HostError::Protocol(
                    ProtocolError::OutputTooSmall,
                )))
            ),
            (513, board_error(0x0004, "payload too large")),
        ]
    );
}

/// With a 256-byte buffer the loopback board stops at the same size, but names
/// the failure differently: "invalid frame", not "response too large".
#[test]
fn defect_24181_loopback_with_256_byte_buffer_says_invalid_frame() {
    assert_eq!(
        loopback::<512>(300, 256),
        vec![
            (11, Outcome::Uploaded),
            (249, board_error(0x0001, "invalid frame")),
        ]
    );
}

/// The TCP server, over a real localhost socket.  Its admission policy refuses a
/// request whose payload is over 256 bytes *before* the device sees it, and
/// closes the connection: the host gets no reply at all.
#[test]
fn defect_24181_tcp_server_drops_the_connection_at_249_bytes() {
    let upload = |size: usize| -> Outcome {
        let server: OwnedBoardVmTcpServer<'_, _, _> = OwnedBoardVmTcpServer::bind_owned(
            "127.0.0.1:0".parse().unwrap(),
            TcpServerConfig::new(),
            board_vm_device::DeviceDescriptor::blink_mvp("tcp-board", 1),
            || board_vm_esp32::Esp32Board::devkit_v1(Chip(Shared::default())),
        )
        .expect("bind");
        let why = std::rc::Rc::new(std::cell::RefCell::new(None));
        let transport = support::tcp_transport(server, why.clone());
        let mut client = CliClient::new(transport);
        let result = client.upload_program(1, &module_of(size)).map(|_| ());
        let why = why.borrow().clone();
        outcome(result, why)
    };

    assert_eq!(upload(248), Outcome::Uploaded);
    assert_eq!(
        upload(249),
        Outcome::Silent("PayloadTooLarge { actual: 257, maximum: 256 }".into())
    );
}

/// The limit is the client's single chunk, not the board: the same ESP32
/// endpoint takes a much larger module when a host splits it.  This is the
/// behaviour a fix can rely on.
#[test]
fn a_host_that_splits_the_module_can_fill_the_esp32_store() {
    use board_vm_host::HostSession;
    use board_vm_protocol::{decode_frame, MessageType};

    let world = Shared::default();
    let mut device = board_vm_esp32::devkit_v1_device(Chip(world.clone()), 1);
    let mut endpoint = board_vm_esp32_firmware::esp32_endpoint(Wire(world.clone()));
    let mut link = Link::new(world, move || {
        board_vm_esp32_firmware::serve_esp32_available(&mut endpoint, &mut device)
            .map(|_| ())
            .map_err(|e| format!("{e:?}"))
    });
    let module = module_of(8192);
    let mut session = HostSession::new();
    let (mut payload, mut raw, mut reply) = ([0; 512], [0; 768], [0; 768]);
    let mut exchange = |raw: &[u8]| {
        let n = board_vm_client::RawFrameTransport::exchange_raw_frame(&mut link, raw, &mut reply)
            .expect("reply");
        assert_ne!(
            decode_frame(&reply[..n]).unwrap().message_type,
            MessageType::ERROR
        );
    };
    let frame = session
        .program_begin_frame(1, &module, &mut payload, &mut raw)
        .unwrap();
    exchange(&raw[..frame.len]);
    for (index, chunk) in module.chunks(248).enumerate() {
        let frame = session
            .program_chunk_frame(1, (index * 248) as u32, chunk, &mut payload, &mut raw)
            .unwrap();
        exchange(&raw[..frame.len]);
    }
    let frame = session
        .program_end_frame(1, &mut payload, &mut raw)
        .unwrap();
    exchange(&raw[..frame.len]);
}
