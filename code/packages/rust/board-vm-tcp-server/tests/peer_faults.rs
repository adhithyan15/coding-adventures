//! # Hostile and unlucky peers against the owned TCP server
//!
//! `owned_lifecycle.rs` pins the exact outcome of each protocol and deadline
//! case. This file asks the broader question: whatever a peer does, does the
//! server (a) report it as a typed event without panicking or hanging, and
//! (b) serve the next peer normally?
//!
//! "Control" names the change that makes a test fail.

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpStream};
use std::thread;
use std::time::{Duration, Instant};

use board_vm_device::DeviceDescriptor;
use board_vm_link_faults::{mutate, SeededRng};
use board_vm_loopback::FakeHal;
use board_vm_tcp_server::{
    CliOwnedBoardVmTcpServer, ConnectionEvent, PeerCloseReason, TcpServerConfig, TcpServerError,
};

/// A liveness bound, never the thing under test.
const PATIENCE: Duration = Duration::from_secs(10);
const SEED: u64 = 0xB0A2_5E7E_0000_0001;
const PING: [u8; 10] = [0x02, 0x01, 0x04, 0x14, 0x01, 0x22, 0x03, 0x52, 0xCD, 0x00];
const PONG: [u8; 10] = [0x06, 0x01, 0x02, 0x15, 0x01, 0x22, 0x03, 0x65, 0xFF, 0x00];

type Server = CliOwnedBoardVmTcpServer<'static, FakeHal, fn() -> FakeHal>;

fn server() -> Server {
    CliOwnedBoardVmTcpServer::bind_owned(
        (Ipv4Addr::LOCALHOST, 0).into(),
        TcpServerConfig::default(),
        DeviceDescriptor::blink_mvp("peer-faults", 1),
        FakeHal::new as fn() -> FakeHal,
    )
    .unwrap()
}

fn next_event(server: &mut Server) -> ConnectionEvent {
    let deadline = Instant::now() + PATIENCE;
    loop {
        let event = server
            .poll()
            .expect("the server itself never fails")
            .connection;
        if event != ConnectionEvent::Idle {
            return event;
        }
        assert!(Instant::now() < deadline, "the server went quiet");
        thread::sleep(Duration::from_millis(1));
    }
}

fn connect(server: &mut Server) -> TcpStream {
    let peer = TcpStream::connect_timeout(&server.local_addr().unwrap(), PATIENCE).unwrap();
    peer.set_read_timeout(Some(PATIENCE)).unwrap();
    peer.set_write_timeout(Some(PATIENCE)).unwrap();
    assert!(matches!(next_event(server), ConnectionEvent::Accepted(_)));
    peer
}

/// Events until the peer is closed; `Served` answers on the way are fine.
fn close_reason(server: &mut Server) -> PeerCloseReason {
    for _ in 0..4_000 {
        match next_event(server) {
            ConnectionEvent::Closed { reason, .. } => return reason,
            ConnectionEvent::Served { .. } => {}
            other => panic!("unexpected {other:?}"),
        }
    }
    panic!("the peer was never closed");
}

/// The recovery step is always the same: a new connection, served normally.
fn assert_serves_a_fresh_peer(server: &mut Server, context: &str) {
    let mut peer = connect(server);
    // One byte per write: a trickle is slow, not wrong.
    for byte in PING {
        peer.write_all(&[byte]).unwrap();
    }
    assert!(
        matches!(next_event(server), ConnectionEvent::Served { .. }),
        "{context}"
    );
    let mut response = [0u8; 10];
    peer.read_exact(&mut response).unwrap();
    assert_eq!(response, PONG, "{context}");
    peer.shutdown(Shutdown::Both).unwrap();
    assert_eq!(close_reason(server), PeerCloseReason::CleanEof, "{context}");
    assert!(!server.has_active_peer());
}

/// A peer that vanishes without reading its reply (the kernel answers with a
/// reset).
///
/// Control: in `finish_peer`, keep `self.peer` set.
#[test]
fn a_reset_peer_is_closed_with_a_typed_reason() {
    let mut server = server();
    for round in 0..20 {
        let mut peer = connect(&mut server);
        peer.write_all(&PING).unwrap();
        assert!(matches!(
            next_event(&mut server),
            ConnectionEvent::Served { .. }
        ));
        // Wait for the reply to be in the peer's buffer, then drop it unread.
        peer.peek(&mut [0u8; 1]).unwrap();
        drop(peer);
        let reason = close_reason(&mut server);
        assert!(
            matches!(
                reason,
                PeerCloseReason::CleanEof | PeerCloseReason::ReadIo(ErrorKind::ConnectionReset)
            ),
            "round {round}: {reason:?}"
        );
        assert_serves_a_fresh_peer(&mut server, "after a reset");
    }
}

/// Control: remove the wire length bound in `DeviceStreamEndpoint`.
#[test]
fn a_flood_without_delimiter_is_cut_off() {
    let mut server = server();
    let mut peer = connect(&mut server);
    peer.write_all(&[0x55; 4096]).unwrap();
    assert_eq!(close_reason(&mut server), PeerCloseReason::OversizedFrame);
    assert_serves_a_fresh_peer(&mut server, "after a flood");
}

/// Seeded garbage and damaged pings: never a panic, never a server error,
/// never a stuck peer.
///
/// Control: make `finish_peer` leave `self.device` and `self.peer` in place for
/// one of the close reasons.
#[test]
fn random_and_damaged_input_never_wedges_the_server() {
    let mut server = server();
    // Each case costs a connection, and a closed connection holds its port in
    // TIME_WAIT for a while, so this count is deliberately modest.
    for case in 0..150u64 {
        let seed = SEED.wrapping_add(case);
        let mut rng = SeededRng::new(seed);
        let at = rng.below(1 << 16);
        let bytes = match rng.below(6) {
            0 => mutate::drop_byte(&PING, at),
            1 => mutate::duplicate_byte(&PING, at),
            2 => mutate::swap_adjacent(&PING, at),
            3 => mutate::flip_bit(&PING, at),
            4 => mutate::truncate(&PING, at),
            _ => {
                let len = rng.below(1500);
                (0..len)
                    .map(|_| if rng.below(20) == 0 { 0 } else { rng.byte() })
                    .collect()
            }
        };
        let mut peer = connect(&mut server);
        // The server may close before the peer has finished writing.
        for chunk in bytes.chunks(1 + rng.below(64)) {
            if peer.write_all(chunk).is_err() {
                break;
            }
        }
        let _ = peer.shutdown(Shutdown::Write);
        let reason = close_reason(&mut server);
        assert!(
            !matches!(reason, PeerCloseReason::Shutdown),
            "seed {seed:#x}"
        );
        if case % 40 == 0 {
            assert_serves_a_fresh_peer(&mut server, &format!("seed {seed:#x}"));
        }
    }
    assert_serves_a_fresh_peer(&mut server, "after every case");
}

/// Wrong state from above.
///
/// Control: keep the listener in `shutdown`.
#[test]
fn use_after_shutdown_is_a_typed_error_and_shutdown_repeats_safely() {
    let mut server = server();
    let address = server.local_addr().unwrap();
    let mut peer = connect(&mut server);
    server.shutdown().unwrap();
    server.shutdown().unwrap();
    server.retry_cleanup().unwrap();
    let not_connected =
        |error: TcpServerError| matches!(error, TcpServerError::Listener(ErrorKind::NotConnected));
    assert!(not_connected(server.poll().unwrap_err()));
    assert!(not_connected(server.local_addr().unwrap_err()));
    let mut end = [0u8; 1];
    assert_eq!(peer.read(&mut end).unwrap(), 0);
    assert!(TcpStream::connect_timeout(&address, PATIENCE).is_err());
}
