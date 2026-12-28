//! The hardware path (`board-vm-cli`'s transport opening) over real TCP, and
//! the command line.

use std::io::{BufReader, Cursor, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};

use board_vm_loopback::LoopbackBoard;
use board_vm_stream::StreamTransport;

/// Serve the loopback board on a localhost port. The first connection answers
/// HELLO and then goes silent, so the session's read times out; later
/// connections answer everything.
fn flaky_board() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let endpoint = format!("tcp://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let mut held = Vec::new();
        for (index, stream) in listener.incoming().enumerate() {
            let mut wire: StreamTransport<_, 1024> = StreamTransport::new(stream.unwrap());
            let mut board = LoopbackBoard::<512, 8, 8>::new();
            let (mut raw, mut payload, mut out) = ([0; 768], [0; 512], [0; 768]);
            let mut answered = 0;
            while let Ok(len) = wire.receive_raw_frame(&mut raw) {
                let reply = board
                    .handle_raw_frame(&raw[..len], &mut payload, &mut out)
                    .unwrap();
                if wire.send_raw_frame(&out[..reply]).is_err() {
                    break;
                }
                answered += 1;
                if index == 0 && answered == 1 {
                    // Stay connected, say nothing more.
                    held.push(wire);
                    break;
                }
            }
        }
    });
    endpoint
}

fn session(args: &[&str], input: &str) -> (u8, Vec<String>, String) {
    let mut reader = BufReader::new(Cursor::new(input.as_bytes().to_vec()));
    let (mut output, mut log) = (Vec::new(), Vec::new());
    let status = board_vm_session::start::run(
        args.iter().map(|arg| (*arg).to_owned()),
        &mut reader,
        &mut output,
        &mut log,
    );
    let lines = String::from_utf8(output).unwrap();
    (
        status,
        lines.lines().map(str::to_owned).collect(),
        String::from_utf8(log).unwrap(),
    )
}

#[test]
fn a_silent_tcp_board_times_out_and_a_reconnection_recovers() {
    let endpoint = flaky_board();
    let (status, lines, _) = session(
        &["--endpoint", &endpoint, "--timeout-ms", "300"],
        "ping\nping\ncaps\n",
    );
    assert_eq!(status, 0, "{lines:?}");
    assert!(
        lines[0].starts_with("ok session version=1 connection=endpoint%3Dtcp%3A"),
        "{}",
        lines[0]
    );
    assert!(
        lines[1].starts_with("err ping kind=transport "),
        "{}",
        lines[1]
    );
    assert_eq!(lines[2], "ok ping");
    // A real board reports no pin events.
    assert!(lines[3].starts_with("ok caps ") && !lines[3].contains("events="));
}

#[test]
fn a_missing_device_and_bad_arguments_fail_with_one_line() {
    for args in [
        &["--port", "/nonexistent/board-vm-port"][..],
        &[
            "--port",
            "/nonexistent/x",
            "--board",
            "esp32",
            "--baud",
            "9600",
        ][..],
        &["--endpoint", "gopher://x"][..],
    ] {
        let (status, lines, _) = session(args, "ping\n");
        assert_eq!(status, 1, "{args:?}");
        assert_eq!(lines.len(), 1);
        assert!(
            lines[0].starts_with("err session kind=connect "),
            "{}",
            lines[0]
        );
    }
    for args in [
        &["--nope", "1"][..],
        &["--endpoint"][..],
        &["--baud", "0"][..],
        &["--baud", "fast"][..],
        &["--timeout-ms", "0"][..],
        &["--timeout-ms", "600001"][..],
        &["--endpoint", "sim://", "--port", "x"][..],
    ] {
        let (status, lines, log) = session(args, "ping\n");
        assert_eq!(status, 2, "{args:?}");
        assert_eq!(lines.len(), 1);
        assert!(
            lines[0].starts_with("err session kind=usage "),
            "{}",
            lines[0]
        );
        assert!(log.starts_with("usage: board-vm-session"));
    }
}

#[test]
fn the_shared_transport_opener_refuses_the_simulator() {
    let options = board_vm_cli::ReplOptions {
        port: None,
        endpoint: Some("sim://".to_owned()),
        board: "auto".to_owned(),
        baud_rate: 115_200,
        timeout_ms: 100,
        program_id: 1,
        instruction_budget: 1,
        host_nonce: 0,
    };
    let refused = board_vm_cli::open_hardware_transport(&options)
        .err()
        .unwrap();
    assert!(refused.to_string().contains("sim://"), "{refused}");
    // The stream opener the session itself uses refuses it too.
    let refused = board_vm_cli::open_hardware_stream(&options).err().unwrap();
    assert!(refused.to_string().contains("sim://"), "{refused}");
}

/// A writer that accepts `room` flushes and then breaks, like a closed pipe.
struct Closing {
    room: usize,
}

impl Write for Closing {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self.room == 0 {
            return Err(std::io::ErrorKind::BrokenPipe.into());
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.room = self.room.saturating_sub(1);
        Ok(())
    }
}

#[test]
fn a_closed_output_pipe_ends_the_session_without_a_panic() {
    for room in [0, 1] {
        let mut input = BufReader::new(Cursor::new(b"ping\nping\n".to_vec()));
        let mut log = Vec::new();
        let status = board_vm_session::start::run(
            ["--endpoint".to_owned(), "sim://".to_owned()].into_iter(),
            &mut input,
            &mut Closing { room },
            &mut log,
        );
        assert_eq!(status, 1);
        assert!(String::from_utf8(log)
            .unwrap()
            .starts_with("board-vm-session: "));
    }
}

#[test]
fn the_built_program_speaks_the_protocol_on_its_real_pipes() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_board-vm-session"))
        .args(["--endpoint", "sim://"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"ping\nupload 1 asm halt\nrun 1 5\n")
        .unwrap();
    // Dropping stdin is end of input, which ends the session.
    let done = child.wait_with_output().unwrap();
    assert!(done.status.success());
    assert!(done.stderr.is_empty());
    let text = String::from_utf8(done.stdout).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 4, "{text}");
    assert!(lines[0].starts_with("ok session "));
    assert_eq!(lines[1], "ok ping");
    assert!(lines[3].contains(" status=halted "));
}

#[test]
fn the_console_prefix_is_checked_and_needs_a_serial_port() {
    for args in [
        &["--console-prefix", "#BVM"][..],
        &["--endpoint", "sim://", "--console-prefix", "#BVM"],
        &["--port", "/nowhere", "--console-prefix", ""],
        &["--port", "/nowhere", "--console-prefix", "a\nb"],
    ] {
        let (status, lines, _) = session(args, "");
        assert_eq!(status, 2, "{args:?}");
        assert!(lines[0].starts_with("err session kind=usage "), "{lines:?}");
    }
    // A port that does not exist is a connect failure, not a usage one.
    let (status, lines, _) = session(
        &["--port", "/nonexistent-port", "--console-prefix", "#BVM"],
        "",
    );
    assert_eq!(status, 1);
    assert!(
        lines[0].starts_with("err session kind=connect "),
        "{lines:?}"
    );
}
