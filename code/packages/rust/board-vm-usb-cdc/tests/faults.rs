//! # A USB CDC endpoint that goes idle, unplugs and fails mid-packet
//!
//! `FakeCdc` records each packet separately, so the tests can check both what
//! arrived and how it was cut up. The device endpoint and a real
//! `BoardVmDevice` run on top of `UsbCdcByteStream`.
//!
//! "Control" names the change that makes a test fail.

use board_vm_device::{
    BoardVmDevice, DeviceByteStream, DeviceDescriptor, DeviceStreamEndpoint, DeviceStreamError,
    DeviceStreamPoll,
};
use board_vm_link_faults::{SeededRng, PING_WIRE, PONG_WIRE};
use board_vm_loopback::FakeHal;
use board_vm_usb_cdc::{BlockingUsbCdc, UsbCdcByteStream, USB_CDC_FULL_SPEED_MAX_PACKET_BYTES};

const SEED: u64 = 0xB0A2_05BC_0000_0001;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CdcFault {
    Unplugged,
    Stalled,
    Empty,
}

#[derive(Debug, Clone, Copy)]
enum Read {
    Byte(u8),
    Idle,
    Fault(CdcFault),
}

#[derive(Default)]
struct FakeCdc {
    reads: std::collections::VecDeque<Read>,
    packets: Vec<Vec<u8>>,
    /// Fail the packet with this index (counting every attempt).
    fail_packet: Option<usize>,
    attempts: usize,
    flush_fault: Option<CdcFault>,
}

impl FakeCdc {
    fn script(&mut self, bytes: &[u8]) {
        self.reads
            .extend(bytes.iter().map(|byte| Read::Byte(*byte)));
    }

    fn written(&self) -> Vec<u8> {
        self.packets.concat()
    }
}

impl BlockingUsbCdc for FakeCdc {
    type Error = CdcFault;

    fn read_byte(&mut self) -> Result<u8, CdcFault> {
        loop {
            match self.reads.pop_front() {
                Some(Read::Byte(byte)) => return Ok(byte),
                Some(Read::Idle) => {}
                Some(Read::Fault(fault)) => return Err(fault),
                None => return Err(CdcFault::Empty),
            }
        }
    }

    fn try_read_byte(&mut self) -> Result<Option<u8>, CdcFault> {
        match self.reads.pop_front() {
            Some(Read::Byte(byte)) => Ok(Some(byte)),
            Some(Read::Idle) | None => Ok(None),
            Some(Read::Fault(fault)) => Err(fault),
        }
    }

    fn write_packet(&mut self, bytes: &[u8]) -> Result<(), CdcFault> {
        let index = self.attempts;
        self.attempts += 1;
        if self.fail_packet == Some(index) {
            return Err(CdcFault::Stalled);
        }
        self.packets.push(bytes.to_vec());
        Ok(())
    }

    fn flush(&mut self) -> Result<(), CdcFault> {
        match self.flush_fault.take() {
            Some(fault) => Err(fault),
            None => Ok(()),
        }
    }
}

type Endpoint = DeviceStreamEndpoint<UsbCdcByteStream<FakeCdc>, 256, 192, 160>;
type Device = BoardVmDevice<'static, FakeHal, 64, 8, 4>;

fn setup() -> (Endpoint, Device) {
    (
        DeviceStreamEndpoint::new(UsbCdcByteStream::new(FakeCdc::default())),
        BoardVmDevice::new(DeviceDescriptor::blink_mvp("usb-faults", 1), FakeHal::new()),
    )
}

fn cdc(endpoint: &mut Endpoint) -> &mut FakeCdc {
    endpoint.inner_mut().cdc_mut()
}

fn assert_serves_a_ping(endpoint: &mut Endpoint, device: &mut Device) {
    cdc(endpoint).packets.clear();
    cdc(endpoint).script(&PING_WIRE);
    assert_eq!(endpoint.serve_one(device), Ok(PONG_WIRE.len()));
    assert_eq!(cdc(endpoint).written(), PONG_WIRE);
}

/// Control: make `UsbCdcByteStream::try_read_byte` return `read_byte().map(Some)`.
#[test]
fn an_idle_endpoint_keeps_a_partial_frame_for_later() {
    let (mut endpoint, mut device) = setup();
    for byte in PING_WIRE {
        assert_eq!(
            endpoint.serve_available(&mut device),
            Ok(DeviceStreamPoll::Idle)
        );
        cdc(&mut endpoint).script(&[byte]);
        if byte == 0 {
            break;
        }
        cdc(&mut endpoint).reads.push_back(Read::Idle);
        assert_eq!(
            endpoint.serve_available(&mut device),
            Ok(DeviceStreamPoll::Idle)
        );
    }
    assert_eq!(
        endpoint.serve_available(&mut device),
        Ok(DeviceStreamPoll::Served(PONG_WIRE.len()))
    );
}

/// Unplugged at every byte of a request, then plugged back in: the fragment is
/// ended by the next delimiter.
///
/// Control: in `try_read_byte`, map a fault to `Ok(None)`.
#[test]
fn a_disconnect_mid_request_is_reported_and_recovers() {
    for cut in 0..PING_WIRE.len() {
        let (mut endpoint, mut device) = setup();
        cdc(&mut endpoint).script(&PING_WIRE[..cut]);
        cdc(&mut endpoint)
            .reads
            .push_back(Read::Fault(CdcFault::Unplugged));
        assert_eq!(
            endpoint.serve_available(&mut device),
            Err(DeviceStreamError::Stream(CdcFault::Unplugged))
        );
        // The host reconnects and sends a delimiter.
        cdc(&mut endpoint).script(&[0]);
        let _ = endpoint.serve_available(&mut device);
        assert_serves_a_ping(&mut endpoint, &mut device);
    }
}

/// A capability report is longer than one packet; each packet can fail.
///
/// Control: make `write_all` ignore a `write_packet` error; or remove the
/// `chunks` so a packet exceeds 64 bytes.
#[test]
fn a_failed_packet_stops_the_response_and_the_next_request_is_served() {
    // CAPS_QUERY, request id 1.
    let request = caps_query_wire();
    let (mut endpoint, mut device) = setup();
    cdc(&mut endpoint).script(&request);
    let whole = endpoint.serve_one(&mut device).unwrap();
    let packets = cdc(&mut endpoint).packets.len();
    assert!(packets >= 2, "the report must span packets ({whole} bytes)");
    assert!(cdc(&mut endpoint)
        .packets
        .iter()
        .all(|packet| packet.len() <= USB_CDC_FULL_SPEED_MAX_PACKET_BYTES));

    for failing in 0..packets {
        let (mut endpoint, mut device) = setup();
        cdc(&mut endpoint).fail_packet = Some(failing);
        cdc(&mut endpoint).script(&request);
        assert_eq!(
            endpoint.serve_one(&mut device),
            Err(DeviceStreamError::Stream(CdcFault::Stalled))
        );
        assert_eq!(cdc(&mut endpoint).attempts, failing + 1, "kept writing");
        assert_serves_a_ping(&mut endpoint, &mut device);
    }
}

/// A CAPS_QUERY frame, COBS-encoded and delimited.
fn caps_query_wire() -> Vec<u8> {
    use board_vm_protocol::{
        encode_frame, encode_wire_frame, Frame, MessageType, FLAG_RESPONSE_REQUIRED,
    };
    let mut raw = [0; 16];
    let len = encode_frame(
        &Frame {
            flags: FLAG_RESPONSE_REQUIRED,
            message_type: MessageType::CAPS_QUERY,
            request_id: 1,
            payload: &[],
        },
        &mut raw,
    )
    .unwrap();
    let mut wire = [0; 24];
    let len = encode_wire_frame(&raw[..len], &mut wire).unwrap();
    wire[..len].to_vec()
}

/// A frame longer than the endpoint's buffer is one typed error, and its tail
/// is discarded up to the delimiter.
///
/// Control: in `append_wire_byte`, do not reset `wire_len` on overflow.
#[test]
fn an_oversized_frame_is_reported_once_and_recovers() {
    let (mut endpoint, mut device) = setup();
    cdc(&mut endpoint).script(&[0x55; 1000]);
    cdc(&mut endpoint).script(&[0]);
    let mut errors = 0;
    while !cdc(&mut endpoint).reads.is_empty() {
        match endpoint.serve_available(&mut device) {
            Ok(DeviceStreamPoll::Idle) => {}
            Err(DeviceStreamError::IncomingWireFrameTooLarge) => errors += 1,
            other => panic!("{other:?}"),
        }
    }
    assert_eq!(errors, 1);
    assert_serves_a_ping(&mut endpoint, &mut device);
}

/// Control: stop `UsbCdcByteStream` forwarding `flush`'s result.
#[test]
fn a_failed_flush_is_reported() {
    let (mut endpoint, mut device) = setup();
    cdc(&mut endpoint).flush_fault = Some(CdcFault::Unplugged);
    cdc(&mut endpoint).script(&PING_WIRE);
    assert_eq!(
        endpoint.serve_one(&mut device),
        Err(DeviceStreamError::Stream(CdcFault::Unplugged))
    );
    assert_serves_a_ping(&mut endpoint, &mut device);
}

/// Every length is cut into full packets and one remainder, in order.
///
/// Control: change the chunk size in `write_all`.
#[test]
fn any_length_is_packetised_without_loss() {
    for case in 0..2_000u64 {
        let seed = SEED.wrapping_add(case);
        let mut rng = SeededRng::new(seed);
        let len = rng.below(700);
        let bytes = rng.bytes(len);
        let mut stream = UsbCdcByteStream::new(FakeCdc::default());
        stream.write_all(&bytes).unwrap();
        let cdc = stream.cdc();
        assert_eq!(cdc.written(), bytes, "seed {seed:#x}");
        assert_eq!(cdc.packets.len(), len.div_ceil(64), "seed {seed:#x}");
        assert!(cdc.packets.iter().all(|p| !p.is_empty() && p.len() <= 64));
    }
}

/// Arbitrary reads, idles and faults never panic the device.
#[test]
fn random_endpoint_behaviour_never_wedges_the_device() {
    for case in 0..1_000u64 {
        let seed = SEED.wrapping_add(case);
        let mut rng = SeededRng::new(seed);
        let (mut endpoint, mut device) = setup();
        for _ in 0..rng.below(600) {
            let step = match rng.below(20) {
                0 => Read::Idle,
                1 => Read::Fault(CdcFault::Unplugged),
                2 => Read::Byte(0),
                _ => Read::Byte(rng.byte()),
            };
            cdc(&mut endpoint).reads.push_back(step);
        }
        while !cdc(&mut endpoint).reads.is_empty() {
            let _ = endpoint.serve_available(&mut device);
        }
        cdc(&mut endpoint).script(&[0]);
        for _ in 0..3 {
            let _ = endpoint.serve_available(&mut device);
        }
        assert_serves_a_ping(&mut endpoint, &mut device);
    }
}
