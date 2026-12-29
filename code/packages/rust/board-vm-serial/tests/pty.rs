//! The real thing: a pseudo-terminal stands in for the board. The test holds
//! the master end and decides whether "the board" reads, reads slowly, or has
//! hung; the code under test opens the other end by path, exactly as it would
//! open `/dev/ttyACM0`. No hardware is touched.

#![cfg(unix)]

use board_vm_serial::{
    BoardSerialTransport, ClearBuffer, SerialConfig, SerialPort, SerialWriteTimeout,
    DEFAULT_BAUD_RATE,
};
use serialport::TTYPort;
use std::io::ErrorKind;
use std::io::{Read, Write};
use std::time::Duration;

use std::sync::{mpsc, Mutex};
use std::time::Instant;

const TIMEOUT: Duration = Duration::from_millis(200);
/// Far more than any pty buffers, so the write cannot simply be absorbed.
const BIG: usize = 66_000;

/// Run `body` on its own thread and fail, rather than hang, if it never ends.
fn within(limit: Duration, body: impl FnOnce() + Send + 'static) {
    let (done, finished) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        body();
        let _ = done.send(());
    });
    match finished.recv_timeout(limit) {
        Err(mpsc::RecvTimeoutError::Timeout) => panic!("still blocked after {limit:?}"),
        _ => {
            if let Err(panic) = worker.join() {
                std::panic::resume_unwind(panic);
            }
        }
    }
}

/// A fresh pty: the master ("board") end and an opened host port.
fn pty(timeout: Duration) -> (TTYPort, Box<dyn SerialPort>) {
    // `ptsname` returns a shared static buffer on macOS.
    static PAIRING: Mutex<()> = Mutex::new(());
    let _guard = PAIRING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());

    let (master, slave) = TTYPort::pair().expect("open a pty");
    let path = slave.name().expect("pty path");
    drop(slave);
    // macOS refuses to set a speed on a pty, so ask for none there. (On Linux
    // a speed of 0 means "hang up", so keep the ordinary one.)
    let baud_rate = if cfg!(target_os = "macos") {
        0
    } else {
        DEFAULT_BAUD_RATE
    };
    let config = SerialConfig::new(path)
        .baud_rate(baud_rate)
        .timeout(timeout);
    let transport = BoardSerialTransport::<Box<dyn SerialPort>, 1024>::open(&config)
        .expect("open the pty as a serial port");
    (master, transport.into_inner().into_inner())
}

#[test]
fn a_stalled_board_cannot_block_write_all_flush_or_drop() {
    within(Duration::from_secs(20), || {
        for _ in 0..2 {
            let (_board, mut port) = pty(TIMEOUT);
            let started = Instant::now();
            let error = port.write_all(&vec![0x55; BIG]).unwrap_err();
            assert_eq!(error.kind(), ErrorKind::TimedOut);
            assert!(started.elapsed() >= TIMEOUT);
            assert!(started.elapsed() < Duration::from_secs(2));
            let written = error
                .get_ref()
                .and_then(|inner| inner.downcast_ref::<SerialWriteTimeout>())
                .expect("progress")
                .written;
            assert!(written < BIG);

            // With the queue now full, a flush and a drop must also return.
            let started = Instant::now();
            if let Err(error) = port.flush() {
                assert_eq!(error.kind(), ErrorKind::TimedOut);
            }
            // (Linux ptys can report an empty queue, hence the gate.)
            if cfg!(target_os = "macos") {
                let error = port.set_break().expect_err("output is stuck");
                assert_eq!(error.kind(), serialport::ErrorKind::Io(ErrorKind::TimedOut));
            }
            drop(port);
            assert!(started.elapsed() < Duration::from_secs(4));
        }
    });
}

#[test]
fn a_stalled_board_cannot_block_single_writes_or_a_clone() {
    within(Duration::from_secs(20), || {
        let (_board, port) = pty(TIMEOUT);
        let mut clone = port.try_clone().expect("clone");
        assert_eq!(clone.timeout(), TIMEOUT);
        let buffer = vec![0x55; BIG];
        let started = Instant::now();
        let mut accepted = 0;
        let error = loop {
            match clone.write(&buffer) {
                Ok(count) => accepted += count,
                Err(error) => break error,
            }
            assert!(accepted < 4 * 1024 * 1024, "the pty never filled");
        };
        assert_eq!(error.kind(), ErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(5));
    });
}

#[test]
fn the_frame_path_reports_a_stalled_board_as_an_error() {
    within(Duration::from_secs(20), || {
        let (_board, port) = pty(TIMEOUT);
        let mut transport: BoardSerialTransport<_, 70_000> =
            BoardSerialTransport::from_stream(port);
        let started = Instant::now();
        assert!(transport.send_raw_frame(&vec![0x55; BIG]).is_err());
        assert!(started.elapsed() < Duration::from_secs(2));
    });
}

#[test]
fn a_slow_board_receives_every_byte_within_the_deadline() {
    within(Duration::from_secs(60), || {
        let (mut board, mut port) = pty(Duration::from_secs(20));
        board.set_timeout(Duration::from_secs(5)).unwrap();
        let sent: Vec<u8> = (0..BIG).map(|i| (i % 251) as u8).collect();
        let reader = std::thread::spawn(move || {
            let mut received = Vec::with_capacity(BIG);
            let mut piece = [0; 512];
            while received.len() < BIG {
                let count = board.read(&mut piece).expect("board read");
                received.extend_from_slice(&piece[..count]);
                std::thread::sleep(Duration::from_millis(1));
            }
            // Keep the master open until the host has flushed.
            (board, received)
        });
        port.write_all(&sent).expect("slow is not stalled");
        port.flush().expect("the queue drains");
        let (_board, received) = reader.join().unwrap();
        assert!(received == sent, "bytes lost, repeated or reordered");
    });
}

#[test]
fn a_silent_board_makes_reads_time_out_and_a_late_reply_arrives() {
    within(Duration::from_secs(20), || {
        let (mut board, mut port) = pty(TIMEOUT);
        let mut byte = [0];
        for timeout in [TIMEOUT, Duration::ZERO] {
            port.set_timeout(timeout).unwrap();
            let started = Instant::now();
            let error = port.read_exact(&mut byte).unwrap_err();
            assert_eq!(error.kind(), ErrorKind::TimedOut);
            assert!(started.elapsed() >= timeout);
            assert!(started.elapsed() < Duration::from_secs(2));
        }

        port.set_timeout(Duration::from_secs(5)).unwrap();
        let reply = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            board.write_all(b"k").expect("board write");
            board
        });
        port.read_exact(&mut byte).expect("late reply");
        assert_eq!(&byte, b"k");
        let _board = reply.join().unwrap();
    });
}

/// The reviewer's probe: bytes reported written must survive the drop of a
/// clone, even one with a zero timeout.
#[test]
fn dropping_a_clone_keeps_the_primarys_queued_output() {
    within(Duration::from_secs(30), || {
        let (mut board, mut port) = pty(Duration::from_secs(5));
        let sent = [0x5a; 600];
        port.write_all(&sent).expect("600 bytes fit");
        let mut clone = port.try_clone().expect("clone");
        clone.set_timeout(Duration::ZERO).unwrap();
        let queued = port.bytes_to_write().unwrap();
        if cfg!(target_os = "macos") {
            assert!(queued > 0, "nothing queued, so nothing is being tested");
        }
        drop(clone);
        assert_eq!(port.bytes_to_write().unwrap(), queued, "output discarded");

        board.set_timeout(Duration::from_secs(5)).unwrap();
        let mut received = [0; 600];
        board.read_exact(&mut received).expect("all 600 arrive");
        assert_eq!(received, sent);
    });
}

#[test]
fn a_trickling_board_cannot_stretch_read_exact() {
    within(Duration::from_secs(30), || {
        let (mut board, mut port) = pty(Duration::from_millis(300));
        let trickle = std::thread::spawn(move || {
            for _ in 0..30 {
                std::thread::sleep(Duration::from_millis(100));
                board.write_all(b".").expect("board write");
            }
            board
        });
        let started = Instant::now();
        let error = port.read_exact(&mut [0; 30]).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(2));
        let _board = trickle.join().unwrap();
    });
}

/// The board side: read up to and including the next `00`.
fn read_chunk(board: &mut TTYPort) -> Vec<u8> {
    let mut chunk = Vec::new();
    let mut byte = [0];
    while chunk.last() != Some(&0) {
        board.read_exact(&mut byte).expect("board read");
        chunk.push(byte[0]);
    }
    chunk
}

/// The README's recovery recipe after a failed send, against a board that
/// is still holding the front of a frame: a lone `00` ends the half frame,
/// so the frame sent after it arrives whole.
#[test]
fn a_lone_delimiter_ends_a_half_frame_before_the_next_one() {
    within(Duration::from_secs(20), || {
        let (mut board, port) = pty(Duration::from_secs(5));
        board.set_timeout(Duration::from_secs(5)).unwrap();
        let mut transport: BoardSerialTransport<_, 1024> = BoardSerialTransport::from_stream(port);
        let next = [1, 2, 0, 3, 4];
        let mut wire = [0; 16];
        let length = board_vm_protocol::encode_wire_frame(&next, &mut wire).unwrap();

        // A send that stopped part way: a front with no delimiter.
        let port = transport.stream_transport_mut().inner_mut();
        port.write_all(&wire[..3]).unwrap();
        let mut front = [0; 3];
        board.read_exact(&mut front).unwrap();

        // The recipe: drop what is still queued, then end the half frame.
        port.clear(ClearBuffer::Output).unwrap();
        // Sending ends in `flush`, which waits for the board to read, so the
        // board reads on its own thread.
        let reader = std::thread::spawn(move || {
            let chunks = [read_chunk(&mut board), read_chunk(&mut board)];
            (board, chunks)
        });
        port.write_all(&[0]).unwrap();
        transport.send_raw_frame(&next).unwrap();

        let (_board, [ended, whole]) = reader.join().unwrap();
        assert_eq!(ended, [0], "the end of the half frame");
        assert_eq!(whole, wire[..length]);
    });
}
