//! # Property and fuzz tests for the Board VM wire protocol
//!
//! The protocol crate is the first code that hostile bytes meet, so this file
//! asks two questions of it:
//!
//! 1. **Property** — does every frame we can build survive the round trip
//!    `encode_frame -> encode_wire_frame -> decode_wire_frame -> decode_frame`?
//! 2. **Fuzz** — whatever bytes arrive instead, do the decoders return `Ok` or
//!    `Err` (never panic), stay inside the buffer they were given, and accept a
//!    frame only when its CRC really matches?
//!
//! `proptest` is not available offline, so the randomness is a tiny seeded
//! xorshift64 generator.  Every assertion message carries the seed and case
//! number: rerunning the test replays the failure exactly.

use board_vm_protocol::*;

/// Marsaglia's xorshift64: three shifts and three XORs.  Not cryptographic, but
/// deterministic, dependency-free and plenty for shaking a parser.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        // Zero is the one state xorshift can never leave.
        Rng(seed.max(1))
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound.max(1) as u64) as usize
    }

    fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| self.next() as u8).collect()
    }
}

const SEED: u64 = 0xB0A2_D001_5EED_0001;
/// Largest payload exercised.  Well beyond any board's advertised frame.
const MAX_PAYLOAD: usize = 4096;
const CANARY: u8 = 0xA5;

/// The four payload shapes that stress COBS differently.
fn payload(rng: &mut Rng, len: usize, shape: usize) -> Vec<u8> {
    match shape % 4 {
        0 => vec![0; len],
        1 => (0..len).map(|_| (rng.next() % 255) as u8 + 1).collect(),
        2 => (0..len)
            .map(|_| if rng.below(16) == 0 { 0 } else { 0x5A })
            .collect(),
        _ => rng.bytes(len),
    }
}

/// Lengths around COBS's 254-byte block size, plus small and large ones.
fn interesting_lengths(rng: &mut Rng) -> Vec<usize> {
    let mut lengths: Vec<usize> = (0..=16).collect();
    lengths.extend(120..=136); // ULEB128 goes from one byte to two at 128
    lengths.extend(240..=264); // first COBS block boundary
    lengths.extend(500..=516); // second COBS block boundary
    lengths.extend([1023, 1024, 2048, MAX_PAYLOAD - 1, MAX_PAYLOAD]);
    lengths.extend((0..100).map(|_| rng.below(MAX_PAYLOAD + 1)));
    lengths
}

fn build_wire(flags: u8, message_type: u8, request_id: u16, body: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let frame = Frame {
        flags,
        message_type: MessageType(message_type),
        request_id,
        payload: body,
    };
    let mut raw = vec![0; body.len() + 32];
    let raw_len = encode_frame(&frame, &mut raw).expect("encode_frame");
    raw.truncate(raw_len);
    let mut wire = vec![0; raw_len + raw_len / 254 + 3];
    let wire_len = encode_wire_frame(&raw, &mut wire).expect("encode_wire_frame");
    wire.truncate(wire_len);
    (raw, wire)
}

#[test]
fn property_frames_round_trip_for_every_payload_shape_and_boundary() {
    let mut rng = Rng::new(SEED);
    let lengths = interesting_lengths(&mut rng);
    for (case, &len) in lengths.iter().enumerate() {
        for shape in 0..4 {
            let body = payload(&mut rng, len, shape);
            let flags = (rng.next() as u8) & ALLOWED_V1_FLAGS;
            let message_type = rng.next() as u8;
            let request_id = rng.next() as u16;
            let ctx = format!("seed {SEED:#x} case {case} len {len} shape {shape}");

            let (raw, wire) = build_wire(flags, message_type, request_id, &body);
            assert_eq!(wire.last(), Some(&0), "{ctx}");
            assert!(!wire[..wire.len() - 1].contains(&0), "interior zero: {ctx}");

            let mut out = vec![0; raw.len()];
            let out_len =
                decode_wire_frame(&wire, &mut out).unwrap_or_else(|e| panic!("{ctx}: {e:?}"));
            assert_eq!(&out[..out_len], &raw[..], "{ctx}");
            let frame = decode_frame(&out[..out_len]).unwrap_or_else(|e| panic!("{ctx}: {e:?}"));
            assert_eq!(frame.flags, flags, "{ctx}");
            assert_eq!(frame.message_type.0, message_type, "{ctx}");
            assert_eq!(frame.request_id, request_id, "{ctx}");
            assert_eq!(frame.payload, &body[..], "{ctx}");
        }
    }
}

#[test]
fn property_cobs_round_trips_every_length_to_600() {
    let mut rng = Rng::new(SEED ^ 2);
    for len in 0..=600 {
        for shape in 0..4 {
            let input = payload(&mut rng, len, shape);
            let mut encoded = vec![0; len + len / 254 + 2];
            let n = cobs_encode(&input, &mut encoded)
                .unwrap_or_else(|e| panic!("len {len} shape {shape}: {e:?}"));
            assert!(!encoded[..n].contains(&0), "len {len} shape {shape}");
            let mut decoded = vec![0; len];
            let m = cobs_decode(&encoded[..n], &mut decoded)
                .unwrap_or_else(|e| panic!("len {len} shape {shape}: {e:?}"));
            assert_eq!(&decoded[..m], &input[..], "len {len} shape {shape}");
        }
    }
}

/// Every output buffer smaller than needed is refused with `OutputTooSmall`;
/// the exactly-sized buffer works; bytes past the buffer are never touched.
#[test]
fn undersized_output_buffers_are_errors_and_canaries_survive() {
    let mut rng = Rng::new(SEED ^ 3);
    for len in [0, 1, 5, 127, 128, 253, 254, 255, 509] {
        for shape in 0..4 {
            let body = payload(&mut rng, len, shape);
            let (raw, wire) = build_wire(0, 0x14, 7, &body);
            let frame = Frame {
                flags: 0,
                message_type: MessageType::PING,
                request_id: 7,
                payload: &body,
            };

            type Encode<'a> = Box<dyn Fn(&mut [u8]) -> Result<usize, ProtocolError> + 'a>;
            let cases: [(&str, usize, Encode<'_>); 3] = [
                (
                    "encode_frame",
                    raw.len(),
                    Box::new(|o| encode_frame(&frame, o)),
                ),
                (
                    "encode_wire",
                    wire.len(),
                    Box::new(|o| encode_wire_frame(&raw, o)),
                ),
                (
                    "decode_wire",
                    raw.len(),
                    Box::new(|o| decode_wire_frame(&wire, o)),
                ),
            ];
            for (name, needed, run) in &cases {
                for size in 0..=*needed {
                    let mut buffer = vec![CANARY; needed + 8];
                    let result = run(&mut buffer[..size]);
                    let ctx = format!("{name} len {len} shape {shape} size {size}/{needed}");
                    if size < *needed {
                        assert_eq!(result, Err(ProtocolError::OutputTooSmall), "{ctx}");
                    } else {
                        assert_eq!(result, Ok(*needed), "{ctx}");
                    }
                    assert!(buffer[size..].iter().all(|&b| b == CANARY), "{ctx}");
                }
            }
        }
    }
}

/// Damage a byte string in one of five ways, the things a noisy serial link or
/// a buggy host actually does.
fn mutate(rng: &mut Rng, data: &mut Vec<u8>) {
    let at = rng.below(data.len().max(1));
    match rng.below(5) {
        0 if !data.is_empty() => data[at] ^= 1 << rng.below(8),
        1 => {
            let byte = rng.next() as u8;
            data.insert(at.min(data.len()), byte);
        }
        2 if !data.is_empty() => {
            data.remove(at);
        }
        3 => data.truncate(at),
        _ => {
            let end = (at + 1 + rng.below(32)).min(data.len());
            let copy = data[at.min(end)..end].to_vec();
            data.splice(end..end, copy);
        }
    }
}

/// The acceptance invariant: an accepted frame's trailing CRC is the CRC of
/// everything before it, and its payload sits just in front of that CRC.
fn check_accepted(raw: &[u8], ctx: &str) {
    if let Ok(frame) = decode_frame(raw) {
        let split = raw.len() - FRAME_CRC_BYTES;
        let stored = u16::from_le_bytes([raw[split], raw[split + 1]]);
        assert_eq!(
            stored,
            crc16_ccitt_false(&raw[..split]),
            "{ctx}: bad CRC accepted"
        );
        assert_eq!(
            &raw[split - frame.payload.len()..split],
            frame.payload,
            "{ctx}"
        );
        assert_eq!(
            frame.flags & !ALLOWED_V1_FLAGS,
            0,
            "{ctx}: reserved flag accepted"
        );
    }
}

/// Feed one hostile byte string to every decoder the crate exports.
fn run_all_decoders(input: &[u8], rng: &mut Rng, ctx: &str) {
    let size = rng.below(input.len() + 8);
    let mut buffer = vec![CANARY; size + 8];
    if let Ok(n) = decode_wire_frame(input, &mut buffer[..size]) {
        assert!(n <= size, "{ctx}: decoded length exceeds buffer");
        check_accepted(&buffer[..n], ctx);
    }
    assert!(
        buffer[size..].iter().all(|&b| b == CANARY),
        "{ctx}: overrun"
    );
    let _ = decode_stream_frame(input, &mut vec![0; size]);
    let _ = cobs_decode(input, &mut vec![0; size]);
    let mut out = vec![CANARY; size + 8];
    let _ = cobs_encode(input, &mut out[..size]);
    assert!(out[size..].iter().all(|&b| b == CANARY), "{ctx}: overrun");
    check_accepted(input, ctx);

    let _ = decode_hello(input);
    let _ = decode_hello_ack(input);
    let _ = decode_capability_descriptor(input);
    if let Ok((header, mut decoder)) = decode_caps_report_header(input) {
        // A forged count of four billion must end at the first short read, not
        // loop or allocate.
        for _ in 0..header.capability_count {
            if decoder.read_capability_descriptor().is_err() {
                break;
            }
        }
    }
    let _ = decode_program_begin(input);
    let _ = decode_program_chunk(input);
    let _ = decode_program_end(input);
    let _ = decode_run_request(input);
    let _ = decode_run_report_header(input);
    let _ = decode_store_program(input);
    let _ = decode_error_payload(input);
    let _ = decode_ping(input);
    let _ = decode_pong(input);
    let _ = decode_value(input);
}

#[test]
fn fuzz_random_bytes_never_panic_any_decoder() {
    let mut rng = Rng::new(SEED ^ 4);
    for case in 0..20_000 {
        let len = rng.below(if case % 16 == 0 { 1200 } else { 48 });
        let mut input = rng.bytes(len);
        if rng.below(2) == 0 {
            input.push(0); // give the wire decoder a terminator to get past
        }
        run_all_decoders(
            &input,
            &mut rng,
            &format!("seed {SEED:#x} random case {case}"),
        );
    }
}

#[test]
fn fuzz_mutated_frames_are_rejected_or_crc_valid() {
    let mut rng = Rng::new(SEED ^ 5);
    for case in 0..20_000 {
        let len = rng.below(if case % 32 == 0 { 600 } else { 24 });
        let body = payload(&mut rng, len, case);
        let (mut raw, mut wire) = build_wire(
            FLAG_RESPONSE_REQUIRED,
            (case % 0x17) as u8,
            rng.next() as u16,
            &body,
        );
        for _ in 0..=rng.below(3) {
            mutate(&mut rng, &mut raw);
            mutate(&mut rng, &mut wire);
        }
        let ctx = format!("seed {SEED:#x} mutation case {case}");
        run_all_decoders(&raw, &mut rng, &ctx);
        run_all_decoders(&wire, &mut rng, &ctx);

        // Re-seal the damaged body with a correct CRC so the fuzzer also gets
        // past the checksum into the header and length parsing.
        raw.truncate(raw.len().saturating_sub(2));
        let crc = crc16_ccitt_false(&raw);
        raw.extend_from_slice(&crc.to_le_bytes());
        run_all_decoders(&raw, &mut rng, &ctx);
    }
}

#[test]
fn property_message_payloads_round_trip() {
    let mut rng = Rng::new(SEED ^ 6);
    let mut out = [0u8; 1024];
    for case in 0..500 {
        let ctx = format!("seed {SEED:#x} case {case}");
        let len = rng.below(300);
        let blob = rng.bytes(len);
        let name = "n".repeat(rng.below(200));

        let chunk = ProgramChunk {
            program_id: rng.next() as u16,
            offset: rng.next() as u32,
            bytes: &blob,
        };
        let n = encode_program_chunk(&chunk, &mut out).unwrap();
        assert_eq!(decode_program_chunk(&out[..n]), Ok(chunk), "{ctx}");

        let begin = ProgramBegin {
            program_id: rng.next() as u16,
            format: ProgramFormat::BvmModule,
            total_len: rng.next() as u32,
            program_crc32: rng.next() as u32,
        };
        let n = encode_program_begin(&begin, &mut out).unwrap();
        assert_eq!(decode_program_begin(&out[..n]), Ok(begin), "{ctx}");

        let run = RunRequest {
            program_id: rng.next() as u16,
            flags: rng.next() as u8 & ALLOWED_RUN_FLAGS,
            instruction_budget: rng.next() as u32,
            time_budget_ms: rng.next() as u32,
        };
        let n = encode_run_request(&run, &mut out).unwrap();
        assert_eq!(decode_run_request(&out[..n]), Ok(run), "{ctx}");

        let error = ErrorPayload {
            code: rng.next() as u16,
            request_id: rng.next() as u16,
            program_id: rng.next() as u16,
            bytecode_offset: rng.next() as u32,
            message: &name,
        };
        let n = encode_error_payload(&error, &mut out).unwrap();
        assert_eq!(decode_error_payload(&out[..n]), Ok(error), "{ctx}");

        let value = match rng.below(9) {
            0 => Value::Unit,
            1 => Value::Bool(rng.below(2) == 0),
            2 => Value::U8(rng.next() as u8),
            3 => Value::U16(rng.next() as u16),
            4 => Value::U32(rng.next() as u32),
            5 => Value::I16(rng.next() as i16),
            6 => Value::Handle(rng.next() as u16),
            7 => Value::Bytes(&blob),
            _ => Value::String(&name),
        };
        let n = encode_value(&value, &mut out).unwrap();
        assert_eq!(decode_value(&out[..n]), Ok(value), "{ctx}");
        // Every strict prefix of a value is incomplete, hence an error.
        for cut in 0..n {
            assert!(decode_value(&out[..cut]).is_err(), "{ctx} cut {cut}");
        }
    }
}
