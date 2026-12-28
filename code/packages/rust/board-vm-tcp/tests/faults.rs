//! # The TCP transport against real loopback sockets and a fake one
//!
//! Two kinds of fake peer are used here:
//!
//! * a **real socket** on `127.0.0.1` with a scripted server thread, for the
//!   things only the kernel can do (refuse, time out, reset, close);
//! * a **`FaultyStream`** handed to `BoardTcpTransport::from_stream`, for
//!   byte-level damage, with a real `LoopbackBoard` answering behind it.
//!
//! Byte-level framing faults are covered in depth by
//! `board-vm-stream/tests/faults.rs`; this file checks what TCP adds.
//!
//! "Control" names the change that makes a test fail.

use std::cell::Cell;
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::rc::Rc;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use board_vm_client::{BoardVmClient, RawFrameTransport, TransportError};
use board_vm_link_faults::{mutate, FaultyStream, SeededRng, Step, WriteStep};
use board_vm_loopback::LoopbackBoard;
use board_vm_protocol::{
    decode_frame, decode_wire_frame, encode_frame, encode_wire_frame, Frame, MessageType,
    FLAG_IS_RESPONSE, FLAG_RESPONSE_REQUIRED,
};
use board_vm_stream::StreamTransportError;
use board_vm_tcp::{BoardTcpTransport, TcpConfig, TcpTransportError};

const SEED: u64 = 0xB0A2_07C9_0000_0001;
/// Generous bound for a peer thread; never the thing being tested.
const PEER_PATIENCE: Duration = Duration::from_secs(20);

fn raw(flags: u8, id: u16) -> Vec<u8> {
    let mut out = [0; 32];
    let len = encode_frame(
        &Frame {
            flags,
            message_type: MessageType::PING,
            request_id: id,
            payload: &[],
        },
        &mut out,
    )
    .unwrap();
    out[..len].to_vec()
}

fn wire(raw: &[u8]) -> Vec<u8> {
    let mut out = [0; 64];
    let len = encode_wire_frame(raw, &mut out).unwrap();
    out[..len].to_vec()
}

fn reply(id: u16) -> Vec<u8> {
    wire(&raw(FLAG_IS_RESPONSE, id))
}

/// Read one zero-terminated frame on the server side.
fn read_request(stream: &mut TcpStream) {
    let mut byte = [0u8; 1];
    loop {
        stream.read_exact(&mut byte).unwrap();
        if byte[0] == 0 {
            return;
        }
    }
}

/// A server that runs `script` once per accepted connection, in order.
fn server(scripts: Vec<Box<dyn FnOnce(TcpStream) + Send>>) -> (String, thread::JoinHandle<()>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let endpoint = format!("tcp://{}", listener.local_addr().unwrap());
    let handle = thread::spawn(move || {
        for script in scripts {
            let (stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(PEER_PATIENCE)).unwrap();
            stream.set_nodelay(true).unwrap();
            script(stream);
        }
    });
    (endpoint, handle)
}

fn connect(endpoint: &str, io_timeout: Duration) -> BoardTcpTransport<TcpStream, 96> {
    BoardTcpTransport::connect(&TcpConfig::new(endpoint).io_timeout(io_timeout)).unwrap()
}

fn exchange<S: Read + Write>(
    transport: &mut BoardTcpTransport<S, 96>,
    id: u16,
) -> Result<Vec<u8>, TransportError> {
    let mut out = [0; 64];
    let len = transport.exchange_raw_frame(&raw(FLAG_RESPONSE_REQUIRED, id), &mut out)?;
    Ok(out[..len].to_vec())
}

fn healthy(id: u16) -> Box<dyn FnOnce(TcpStream) + Send> {
    Box::new(move |mut stream| {
        read_request(&mut stream);
        stream.write_all(&reply(id)).unwrap();
    })
}

/// Control: map `Resolve`/`Connect`/`Configure` onto one another, or drop a
/// `map_err` in `connect`.
#[test]
fn connection_failures_are_typed() {
    // No port at all: refused by the parser, no name lookup.
    assert!(matches!(
        BoardTcpTransport::<_, 96>::connect(&TcpConfig::new("127.0.0.1")),
        Err(TcpTransportError::Resolve(_))
    ));
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let endpoint = listener.local_addr().unwrap().to_string();
    assert!(matches!(
        BoardTcpTransport::<_, 96>::connect(
            &TcpConfig::new(&endpoint).connect_timeout(Duration::ZERO)
        ),
        Err(TcpTransportError::Connect(_))
    ));
    assert!(matches!(
        BoardTcpTransport::<_, 96>::connect(&TcpConfig::new(&endpoint).io_timeout(Duration::ZERO)),
        Err(TcpTransportError::Configure(_))
    ));
    drop(listener);
    match BoardTcpTransport::<_, 96>::connect(&TcpConfig::new(&endpoint)) {
        Err(TcpTransportError::Connect(error)) => {
            assert_eq!(error.kind(), ErrorKind::ConnectionRefused)
        }
        _ => panic!("a closed port must be refused"),
    }
}

/// Control: remove `set_read_timeout` in `connect` (the test then fails on
/// elapsed time when the server gives up).
#[test]
fn a_silent_peer_times_out_and_reconnecting_recovers() {
    let (done, wait) = mpsc::channel::<()>();
    let (endpoint, peer) = server(vec![
        Box::new(move |_stream| {
            let _ = wait.recv_timeout(PEER_PATIENCE);
        }),
        healthy(1),
    ]);
    let mut silent = connect(&endpoint, Duration::from_millis(50));
    let started = Instant::now();
    assert_eq!(exchange(&mut silent, 1), Err(TransportError::Io));
    assert!(started.elapsed() < Duration::from_secs(10));
    done.send(()).unwrap();
    let mut fresh = connect(&endpoint, PEER_PATIENCE);
    assert_eq!(exchange(&mut fresh, 1), Ok(raw(FLAG_IS_RESPONSE, 1)));
    peer.join().unwrap();
}

/// The reply arrives after the deadline, on the same connection.
///
/// Control: remove the stale-reply skipping in `board-vm-stream`.
#[test]
fn a_reply_later_than_the_timeout_does_not_desynchronise_the_socket() {
    let (endpoint, peer) = server(vec![Box::new(|mut stream| {
        read_request(&mut stream);
        read_request(&mut stream);
        // Only now, after the client has given up on request 1.
        stream.write_all(&reply(1)).unwrap();
        stream.write_all(&reply(2)).unwrap();
        read_request(&mut stream);
        stream.write_all(&reply(3)).unwrap();
    })]);
    let mut transport = connect(&endpoint, Duration::from_millis(100));
    assert_eq!(exchange(&mut transport, 1), Err(TransportError::Io));
    assert_eq!(exchange(&mut transport, 2), Ok(raw(FLAG_IS_RESPONSE, 2)));
    assert_eq!(exchange(&mut transport, 3), Ok(raw(FLAG_IS_RESPONSE, 3)));
    peer.join().unwrap();
}

/// Close mid-frame, close before any byte, and a reset (closing with the
/// request still unread makes the kernel send RST).
///
/// Control: treat `Ok(0)` as end of frame in `StreamTransport::read_byte`.
#[test]
fn a_disconnect_or_reset_is_an_error_and_reconnecting_recovers() {
    let half = reply(1)[..3].to_vec();
    let (endpoint, peer) = server(vec![
        Box::new(move |mut stream| {
            read_request(&mut stream);
            stream.write_all(&half).unwrap();
        }),
        Box::new(|mut stream| read_request(&mut stream)),
        Box::new(|stream| {
            stream.peek(&mut [0u8; 1]).unwrap();
        }),
        healthy(1),
    ]);
    for case in ["mid-frame", "before any byte", "reset"] {
        let mut transport = connect(&endpoint, PEER_PATIENCE);
        // The checked form keeps `Io` apart from a protocol error, which the
        // client-facing `TransportError` folds together.
        for id in [1, 2] {
            let mut out = [0; 64];
            let result =
                transport.exchange_raw_frame_checked(&raw(FLAG_RESPONSE_REQUIRED, id), &mut out);
            assert!(
                matches!(
                    result,
                    Err(TcpTransportError::Stream(StreamTransportError::Io))
                ),
                "{case}, exchange {id}: {result:?}"
            );
        }
    }
    let mut transport = connect(&endpoint, PEER_PATIENCE);
    assert_eq!(exchange(&mut transport, 1), Ok(raw(FLAG_IS_RESPONSE, 1)));
    peer.join().unwrap();
}

/// Control: remove `if len >= self.wire.len()` in `read_wire_frame`.
#[test]
fn a_trickle_is_reassembled_and_a_flood_without_delimiter_is_bounded() {
    let (endpoint, peer) = server(vec![
        Box::new(|mut stream| {
            read_request(&mut stream);
            for byte in reply(1) {
                stream.write_all(&[byte]).unwrap();
                thread::yield_now();
            }
        }),
        Box::new(|mut stream| {
            read_request(&mut stream);
            // Write until the client hangs up.
            while stream.write_all(&[0x55; 512]).is_ok() {}
        }),
    ]);
    let mut transport = connect(&endpoint, PEER_PATIENCE);
    assert_eq!(exchange(&mut transport, 1), Ok(raw(FLAG_IS_RESPONSE, 1)));
    let mut flooded = connect(&endpoint, PEER_PATIENCE);
    assert_eq!(
        exchange(&mut flooded, 1),
        Err(TransportError::ResponseTooLarge)
    );
    drop(flooded);
    peer.join().unwrap();
}

/// Wrong state and bad input from above.
///
/// Control: ignore the write result in `send_raw_frame`.
#[test]
fn use_after_close_and_oversized_requests_are_typed_errors() {
    let (endpoint, peer) = server(vec![Box::new(|mut stream| {
        let _ = stream.read(&mut [0u8; 1]);
    })]);
    let mut transport = connect(&endpoint, PEER_PATIENCE);
    assert_eq!(
        transport
            .send_raw_frame(&[1; 200])
            .map_err(|error| match error {
                TcpTransportError::Stream(error) => error,
                other => panic!("{other:?}"),
            }),
        Err(StreamTransportError::FrameTooLarge)
    );
    let socket = transport.stream_transport_mut().inner_mut();
    socket.shutdown(Shutdown::Both).unwrap();
    // A second close is the kernel's to refuse or ignore; it must not panic.
    let _ = socket.shutdown(Shutdown::Both);
    assert_eq!(exchange(&mut transport, 1), Err(TransportError::Io));
    assert!(matches!(
        transport.send_raw_frame(&raw(0, 2)),
        Err(TcpTransportError::Stream(StreamTransportError::Io))
    ));
    peer.join().unwrap();
}

/// What the board behind the fake socket sends for one request, possibly
/// damaged.
/// Damage stops as soon as `calm` is set; what is already in flight stays there.
fn board_peer(mut rng: SeededRng, calm: Rc<Cell<bool>>) -> impl FnMut(&[u8]) -> Vec<Step> {
    let mut board = LoopbackBoard::<256, 8, 8>::new();
    move |request_wire| {
        let (mut request, mut payload, mut response) = ([0; 512], [0; 256], [0; 512]);
        let Ok(len) = decode_wire_frame(request_wire, &mut request) else {
            return Vec::new();
        };
        let Ok(len) = board.handle_raw_frame(&request[..len], &mut payload, &mut response) else {
            return Vec::new();
        };
        let mut out = [0; 768];
        let len = encode_wire_frame(&response[..len], &mut out).unwrap();
        let clean = out[..len].to_vec();
        if calm.get() {
            return vec![Step::Data(clean)];
        }
        let at = rng.below(1 << 16);
        match rng.below(12) {
            0 => vec![Step::Error(ErrorKind::TimedOut), Step::Data(clean)],
            1 => vec![Step::Data(mutate::drop_byte(&clean, at))],
            2 => vec![Step::Data(mutate::duplicate_byte(&clean, at))],
            3 => vec![Step::Data(mutate::swap_adjacent(&clean, at))],
            4 => vec![Step::Data(mutate::flip_bit(&clean, at))],
            5 => vec![Step::Data(mutate::truncate(&clean, at))],
            6 => vec![Step::Data(clean.clone()), Step::Data(clean)],
            7 => vec![
                Step::Data(mutate::truncate(&clean, at)),
                Step::Error(ErrorKind::ConnectionReset),
            ],
            8 => Vec::new(),
            _ => vec![Step::Data(clean)],
        }
    }
}

/// The whole stack (client, TCP transport, framing, board) under a seeded
/// schedule of faults. Every call returns a value or a typed error; once the
/// faults stop, at most two calls fail before the session is whole again.
///
/// Control: remove the stale-reply skipping in `board-vm-stream`.
#[test]
fn a_client_session_survives_a_seeded_fault_schedule() {
    for case in 0..1_500u64 {
        let seed = SEED.wrapping_add(case);
        let mut rng = SeededRng::new(seed);
        let calm = Rc::new(Cell::new(false));
        let stream = FaultyStream::new()
            .max_read(1 + rng.below(16))
            .with_peer(board_peer(SeededRng::new(rng.next_u64()), calm.clone()));
        let mut client: BoardVmClient<_, 256, 512, 512> =
            BoardVmClient::new(BoardTcpTransport::<_, 768>::from_stream(stream));
        for _ in 0..8 {
            if rng.below(6) == 0 {
                let fault = [
                    WriteStep::Error(ErrorKind::BrokenPipe),
                    WriteStep::Accept(0),
                ];
                let socket = client.transport_mut().stream_transport_mut().inner_mut();
                socket.push_write(WriteStep::Accept(rng.below(6)));
                socket.push_write(fault[rng.below(2)]);
            }
            let nonce = rng.next_u64() as u32;
            if let Ok(ack) = client.hello(nonce) {
                // Never somebody else's answer.
                assert_eq!(ack.host_nonce, nonce, "seed {seed:#x}");
            }
        }
        // The faults stop. Nothing is flushed or reconnected.
        calm.set(true);
        let failures = (0..3).take_while(|&n| client.hello(n).is_err()).count();
        assert!(failures <= 2, "seed {seed:#x}");
        for n in 10..13 {
            let ack = client.hello(n);
            assert_eq!(ack.map(|ack| ack.host_nonce), Ok(n), "seed {seed:#x}");
        }
    }
}

/// A reply the codec accepts is the board's reply to this request, never a
/// frame assembled from damaged bytes.
#[test]
fn accepted_replies_always_match_the_request() {
    for case in 0..2_000u64 {
        let seed = SEED.wrapping_add(case);
        let stream = FaultyStream::new()
            .with_peer(board_peer(SeededRng::new(seed), Rc::new(Cell::new(false))));
        let mut transport = BoardTcpTransport::<_, 768>::from_stream(stream);
        let mut out = [0; 512];
        for id in 1..=6 {
            let request = raw(FLAG_RESPONSE_REQUIRED, id);
            if let Ok(len) = transport.exchange_raw_frame(&request, &mut out) {
                if let Ok(frame) = decode_frame(&out[..len]) {
                    assert!(
                        frame.request_id == id || frame.request_id == 0,
                        "seed {seed:#x}: got {} for {id}",
                        frame.request_id
                    );
                }
            }
        }
    }
}
