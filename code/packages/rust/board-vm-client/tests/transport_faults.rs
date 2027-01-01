//! # The client over a transport that fails or returns damaged replies
//!
//! `FaultyTransport` implements `RawFrameTransport` directly, with a real
//! `LoopbackBoard` behind it. It can fail an exchange, lie about the length,
//! damage the reply, or replay the previous one. Every client call must come
//! back with `Ok` or a typed `ClientError`, and the call after the fault must
//! work: the client keeps no state that a bad reply can poison.
//!
//! "Control" names the change that makes a test fail.

use board_vm_client::{
    BoardVmClient, ClientError, RawFrameTransport, RunReportInfo, TransportError,
};
use board_vm_link_faults::{mutate, SeededRng};
use board_vm_loopback::LoopbackBoard;

type IsExpected = fn(&ClientError) -> bool;

const SEED: u64 = 0xB0A2_C11E_0000_0001;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fault {
    None,
    Io,
    ResponseTooLarge,
    /// Report more bytes than the buffer holds.
    LengthLie,
    /// Report no bytes.
    Empty,
    Drop(usize),
    Duplicate(usize),
    Swap(usize),
    Flip(usize),
    Truncate(usize),
    /// The previous exchange's reply again.
    Replay,
    Noise(usize),
}

struct FaultyTransport {
    board: LoopbackBoard<256, 8, 8>,
    fault: Fault,
    previous: Vec<u8>,
    rng: SeededRng,
}

impl FaultyTransport {
    fn new(seed: u64) -> Self {
        Self {
            board: LoopbackBoard::new(),
            fault: Fault::None,
            previous: Vec::new(),
            rng: SeededRng::new(seed),
        }
    }
}

impl RawFrameTransport for FaultyTransport {
    fn exchange_raw_frame(
        &mut self,
        request: &[u8],
        response_out: &mut [u8],
    ) -> Result<usize, TransportError> {
        let fault = std::mem::replace(&mut self.fault, Fault::None);
        match fault {
            Fault::Io => return Err(TransportError::Io),
            Fault::ResponseTooLarge => return Err(TransportError::ResponseTooLarge),
            Fault::LengthLie => return Ok(response_out.len() + 1),
            Fault::Empty => return Ok(0),
            _ => {}
        }
        let (mut payload, mut response) = ([0; 512], [0; 768]);
        let len = self
            .board
            .handle_raw_frame(request, &mut payload, &mut response)
            .map_err(|_| TransportError::Io)?;
        let clean = response[..len].to_vec();
        let previous = std::mem::replace(&mut self.previous, clean.clone());
        let reply = match fault {
            Fault::Drop(at) => mutate::drop_byte(&clean, at),
            Fault::Duplicate(at) => mutate::duplicate_byte(&clean, at),
            Fault::Swap(at) => mutate::swap_adjacent(&clean, at),
            Fault::Flip(at) => mutate::flip_bit(&clean, at),
            Fault::Truncate(at) => mutate::truncate(&clean, at),
            Fault::Replay => previous,
            Fault::Noise(len) => self.rng.bytes(len.min(response_out.len())),
            _ => clean,
        };
        let out = response_out
            .get_mut(..reply.len())
            .ok_or(TransportError::ResponseTooLarge)?;
        out.copy_from_slice(&reply);
        Ok(reply.len())
    }
}

type Client = BoardVmClient<FaultyTransport, 256, 512, 512>;

fn client(seed: u64) -> Client {
    BoardVmClient::new(FaultyTransport::new(seed))
}

/// A valid module: blink pin 13.
const BLINK_MODULE: [u8; 36] = [
    0x42, 0x56, 0x4D, 0x31, 0x01, 0x01, 0x04, 0x00, 0x1A, 0x12, 0x0D, 0x12, 0x01, 0x40, 0x01, 0x20,
    0x11, 0x40, 0x02, 0x13, 0xFA, 0x00, 0x40, 0x10, 0x20, 0x10, 0x40, 0x02, 0x13, 0xFA, 0x00, 0x40,
    0x10, 0x30, 0xEC, 0x00,
];

const CALLS: usize = 8;

/// Every public call, reduced to whether it succeeded.
fn call(client: &mut Client, which: usize) -> Result<(), ClientError> {
    fn done(report: Result<RunReportInfo, ClientError>) -> Result<(), ClientError> {
        report.map(|_| ())
    }
    match which {
        0 => client.hello(7).map(|_| ()),
        1 => client.query_caps().map(|_| ()),
        2 => client.ping(),
        3 => client.reset_vm(),
        4 => done(client.stop()),
        5 => done(client.blink_onboard_led(1, 4)),
        6 => client.upload_program(1, &BLINK_MODULE).map(|_| ()),
        _ => done(client.run(1, 0, 10, 0)),
    }
}

/// Control: remove the `response.get(..response_len)` bound in
/// `exchange_checked`.
#[test]
fn transport_failures_keep_their_type() {
    let mut client = client(SEED);
    let cases: [(Fault, IsExpected); 3] = [
        (Fault::Io, |e| {
            *e == ClientError::Transport(TransportError::Io)
        }),
        (Fault::ResponseTooLarge, |e| {
            *e == ClientError::Transport(TransportError::ResponseTooLarge)
        }),
        (Fault::LengthLie, |e| {
            matches!(e, ClientError::ResponseLengthOutOfBounds { .. })
        }),
    ];
    for (fault, expected) in cases {
        client.transport_mut().fault = fault;
        let error = client.hello(1).unwrap_err();
        assert!(expected(&error), "{fault:?}: {error:?}");
        assert!(client.hello(2).is_ok(), "after {fault:?}");
    }
    client.transport_mut().fault = Fault::Empty;
    assert!(matches!(client.ping(), Err(ClientError::Protocol(_))));
}

/// Control: remove the request-id comparison in `exchange_checked`.
#[test]
fn a_replayed_reply_is_a_request_id_mismatch() {
    let mut client = client(SEED);
    client.hello(1).unwrap();
    client.transport_mut().fault = Fault::Replay;
    assert!(matches!(
        client.hello(2),
        Err(ClientError::RequestIdMismatch { .. })
    ));
    assert!(client.hello(3).is_ok());
}

/// Oversized input from above is a typed error: a module too big for the board
/// is the board's refusal at `PROGRAM_BEGIN`, a name too long for a `HELLO`
/// never leaves the host. Either way the next call works.
///
/// Control: truncate an oversized name instead of refusing it.
#[test]
fn oversized_requests_are_typed_errors() {
    let mut client = client(SEED);
    let error = client.upload_program(1, &[0; 4_000]).unwrap_err();
    assert!(matches!(error, ClientError::Board(_)), "{error:?}");
    client
        .upload_program(1, &BLINK_MODULE)
        .expect("a fresh upload replaces the refused one");
    // A fault that is still armed afterwards shows nothing was exchanged.
    client.transport_mut().fault = Fault::Io;
    let long_name = "n".repeat(4_000);
    assert!(matches!(
        client.hello_with_name(&long_name, 1),
        Err(ClientError::Host(_))
    ));
    assert_eq!(client.transport().fault, Fault::Io);
}

/// Seeded faults on every call: typed results, no panic, and the next clean
/// call of the same kind gets a real answer from the board: success, or the
/// board's own refusal (which depends on what has been uploaded).
#[test]
fn every_call_survives_every_fault() {
    for case in 0..6_000u64 {
        let seed = SEED.wrapping_add(case);
        let mut rng = SeededRng::new(seed);
        let mut client = client(rng.next_u64());
        client.hello(1).unwrap();
        for _ in 0..4 {
            let at = rng.below(1 << 16);
            let fault = match rng.below(11) {
                0 => Fault::Io,
                1 => Fault::ResponseTooLarge,
                2 => Fault::LengthLie,
                3 => Fault::Empty,
                4 => Fault::Drop(at),
                5 => Fault::Duplicate(at),
                6 => Fault::Swap(at),
                7 => Fault::Flip(at),
                8 => Fault::Truncate(at),
                9 => Fault::Replay,
                _ => Fault::Noise(rng.below(600)),
            };
            let which = rng.below(CALLS);
            client.transport_mut().fault = fault;
            let result = call(&mut client, which);
            // Swapping two equal bytes changes nothing, so a success is allowed
            // there; the other faults always break the reply.
            if !matches!(fault, Fault::Swap(_) | Fault::Replay) {
                assert!(result.is_err(), "seed {seed:#x} {fault:?}: {result:?}");
            }
            client.reset_vm().expect("the link is clean again");
            let again = call(&mut client, which);
            assert!(
                matches!(again, Ok(()) | Err(ClientError::Board(_))),
                "seed {seed:#x}: call {which} after {fault:?}: {again:?}"
            );
        }
    }
}
