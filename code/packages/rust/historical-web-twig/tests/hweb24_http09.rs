//! In-process assurance for the HWEB24 HTTP/0.9 Twig source profile.
//!
//! The Rust oracle below describes the byte contract independently. Every
//! observed result comes from executing the checked-in `.tw` module through
//! `TwigVM::run`; this test file supplies decimal list inputs and independently
//! generated expected lists. Twig's structural `equal?` compares each result
//! list in the source program, which returns only a safe scalar sentinel to
//! Rust. The longer 65,793-case domains are explicitly ignored so ordinary
//! Cargo and Miri runs stay bounded.

use serde_json::Value;
use twig_vm::{LispyValue, TwigVM};

const TWIG_MODULE: &str = include_str!("../../../../packages/twig/historical-web/http09.tw");
const HWEB00_VECTORS: &str =
    include_str!("../../../../specs/fixtures/historical-web-v1/vectors.json");
const BATCH_SIZE: usize = 64;

const TEST_WRAPPERS: &str = r#"
(define (hweb24-test-request-many rows index)
  (if (null? rows)
      1
      (let ((row (car rows)))
        (if (and
              (equal? (http09-encode-request (car row)) (car (cdr row)))
              (equal? (http09-parse-request (car (cdr (cdr row))))
                      (car (cdr (cdr (cdr row)))))
              (equal? (http09-parse-request
                        (car (cdr (cdr (cdr (cdr row))))))
                      (car (cdr (cdr (cdr (cdr (cdr row))))))))
            (hweb24-test-request-many (cdr rows) (+ index 1))
            (- 0 (+ index 1))))))

(define (hweb24-test-response-many rows index)
  (if (null? rows)
      1
      (let ((row (car rows)))
        (if (equal? (http09-decode-response (car row)) (car (cdr row)))
            (hweb24-test-response-many (cdr rows) (+ index 1))
            (- 0 (+ index 1))))))
"#;

#[derive(Clone, Debug)]
struct RequestCase {
    address: Vec<i64>,
    lf_wire: Vec<i64>,
    crlf_wire: Vec<i64>,
}

fn twig_list(items: &[i64]) -> String {
    let contents = items
        .iter()
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join(" ");
    format!("(list {contents})")
}

fn twig_request_checks(rows: &[RequestCase]) -> String {
    let contents = rows
        .iter()
        .map(|row| {
            let encode_result = model_encode_request(&row.address);
            let lf_parse_result = model_parse_request(&row.lf_wire);
            let crlf_parse_result = model_parse_request(&row.crlf_wire);
            format!(
                "(list {} {} {} {} {} {})",
                twig_list(&row.address),
                twig_list(&encode_result),
                twig_list(&row.lf_wire),
                twig_list(&lf_parse_result),
                twig_list(&row.crlf_wire),
                twig_list(&crlf_parse_result)
            )
        })
        .collect::<Vec<_>>()
        .join(" ");
    format!("(list {contents})")
}

fn assert_success_sentinel(value: LispyValue, kind: &str, batch_start: usize) {
    let sentinel = value
        .as_int()
        .expect("Twig verifier returns an immediate integer sentinel");
    assert_eq!(
        sentinel,
        1,
        "{kind} batch starting at {batch_start} failed at local row {}",
        if sentinel < 0 { -sentinel - 1 } else { 0 }
    );
}

fn run_request_batch(rows: &[RequestCase], batch_start: usize) {
    if rows.is_empty() {
        return;
    }
    let call = twig_request_checks(rows);
    let source = format!("{TWIG_MODULE}\n{TEST_WRAPPERS}\n(hweb24-test-request-many {call} 0)");
    let result = TwigVM::new()
        .run(&source)
        .expect("HWEB24 request batch runs");
    assert_success_sentinel(result, "request", batch_start);
}

fn twig_response_checks(rows: &[Vec<i64>]) -> String {
    let contents = rows
        .iter()
        .map(|row| {
            format!(
                "(list {} {})",
                twig_list(row),
                twig_list(&model_decode_response(row))
            )
        })
        .collect::<Vec<_>>()
        .join(" ");
    format!("(list {contents})")
}

fn run_response_batch(rows: &[Vec<i64>], batch_start: usize) {
    if rows.is_empty() {
        return;
    }
    let call = twig_response_checks(rows);
    let source = format!("{TWIG_MODULE}\n{TEST_WRAPPERS}\n(hweb24-test-response-many {call} 0)");
    let result = TwigVM::new()
        .run(&source)
        .expect("HWEB24 response batch runs");
    assert_success_sentinel(result, "response", batch_start);
}

fn chunks<T>(values: &[T]) -> impl Iterator<Item = &[T]> {
    values.chunks(BATCH_SIZE)
}

fn result_success(payload: &[i64]) -> Vec<i64> {
    let mut result = Vec::with_capacity(payload.len() + 1);
    result.push(1);
    result.extend_from_slice(payload);
    result
}

fn model_encode_request(address: &[i64]) -> Vec<i64> {
    if address.is_empty()
        || address.len() > 256
        || address.iter().any(|byte| !(33..=126).contains(byte))
    {
        return vec![0];
    }
    let mut payload = b"GET "
        .iter()
        .map(|byte| i64::from(*byte))
        .collect::<Vec<_>>();
    payload.extend_from_slice(address);
    payload.extend([13, 10]);
    result_success(&payload)
}

/// Oracle for a completed request line: fixed byte comparisons, one optional
/// CR preceding LF, and an independent printable-address check.
fn model_parse_request(wire: &[i64]) -> Vec<i64> {
    if wire.len() > 262 || wire.iter().any(|byte| !(0..=127).contains(byte)) {
        return vec![0];
    }
    if wire.len() < 6 || wire[..4] != [71, 69, 84, 32] || wire.last() != Some(&10) {
        return vec![0];
    }
    let mut address_end = wire.len() - 1;
    if address_end > 0 && wire[address_end - 1] == 13 {
        address_end -= 1;
    }
    let address = &wire[4..address_end];
    if address.is_empty()
        || address.len() > 256
        || address.iter().any(|byte| !(33..=126).contains(byte))
    {
        return vec![0];
    }
    result_success(address)
}

fn model_decode_response(body: &[i64]) -> Vec<i64> {
    if body.len() > 256 || body.iter().any(|byte| !(0..=127).contains(byte)) {
        return vec![0];
    }
    result_success(body)
}

fn int_octets(bytes: &[u8]) -> Vec<i64> {
    bytes.iter().map(|byte| i64::from(*byte)).collect()
}

fn hex_bytes(hex: &str) -> Vec<u8> {
    assert_eq!(hex.len() % 2, 0, "fixture hex must be whole octets");
    let (pairs, remainder) = hex.as_bytes().as_chunks::<2>();
    assert!(
        remainder.is_empty(),
        "fixture hex must have no trailing nibble"
    );
    pairs
        .iter()
        .map(|pair| {
            let high = (pair[0] as char).to_digit(16).expect("hex digit");
            let low = (pair[1] as char).to_digit(16).expect("hex digit");
            ((high << 4) | low) as u8
        })
        .collect()
}

fn fixture() -> Value {
    serde_json::from_str(HWEB00_VECTORS).expect("canonical HWEB00 JSON fixture")
}

fn request_case(address: &[i64], lf_wire: &[i64], crlf_wire: &[i64]) -> RequestCase {
    RequestCase {
        address: address.to_vec(),
        lf_wire: lf_wire.to_vec(),
        crlf_wire: crlf_wire.to_vec(),
    }
}

fn framed(address: &[i64], crlf: bool) -> Vec<i64> {
    let mut wire = vec![71, 69, 84, 32];
    wire.extend_from_slice(address);
    if crlf {
        wire.extend([13, 10]);
    } else {
        wire.push(10);
    }
    wire
}

fn assert_request_cases(rows: &[RequestCase]) {
    for (batch_index, batch) in chunks(rows).enumerate() {
        run_request_batch(batch, batch_index * BATCH_SIZE);
    }
}

fn assert_response_cases(rows: &[Vec<i64>]) {
    for (batch_index, batch) in chunks(rows).enumerate() {
        run_response_batch(batch, batch_index * BATCH_SIZE);
    }
}

#[test]
fn shared_hweb00_http_vectors_replay_through_twigvm() {
    let vectors = fixture();
    let http = &vectors["http-0.9"];
    let mut requests = Vec::new();
    for item in http["requests"].as_array().expect("request vectors") {
        let address = item["address"].as_str().expect("address").as_bytes();
        let wire = hex_bytes(item["wire_hex"].as_str().expect("wire hex"));
        let address = int_octets(address);
        let wire = int_octets(&wire);
        requests.push(request_case(&address, &wire, &wire));
    }
    assert_request_cases(&requests);

    let invalid_addresses = http["invalid_addresses"]
        .as_array()
        .expect("invalid addresses")
        .iter()
        .map(|item| int_octets(item.as_str().expect("address string").as_bytes()))
        .collect::<Vec<_>>();
    let invalid_address_rows = invalid_addresses
        .iter()
        .map(|address| request_case(address, &framed(address, false), &framed(address, true)))
        .collect::<Vec<_>>();
    assert_request_cases(&invalid_address_rows);

    let invalid_wires = http["invalid_request_hex"]
        .as_array()
        .expect("invalid request vectors")
        .iter()
        .map(|item| int_octets(&hex_bytes(item.as_str().expect("wire hex"))))
        .collect::<Vec<_>>();
    let invalid_wire_rows = invalid_wires
        .iter()
        .map(|wire| request_case(&[], wire, wire))
        .collect::<Vec<_>>();
    assert_request_cases(&invalid_wire_rows);

    let response_rows = http["responses"]
        .as_array()
        .expect("response vectors")
        .iter()
        .map(|item| int_octets(&hex_bytes(item["wire_hex"].as_str().expect("wire hex"))))
        .collect::<Vec<_>>();
    assert_response_cases(&response_rows);
    for bad_hex in http["invalid_response_hex"]
        .as_array()
        .expect("invalid responses")
    {
        let bad = int_octets(&hex_bytes(bad_hex.as_str().expect("response hex")));
        assert_response_cases(std::slice::from_ref(&bad));
    }
}

#[test]
fn exhaustive_single_octet_addresses_and_responses_and_profile_edges() {
    let one_octet = (0..=255).map(|value| vec![value]).collect::<Vec<_>>();
    let request_rows = one_octet
        .iter()
        .map(|address| request_case(address, &framed(address, false), &framed(address, true)))
        .collect::<Vec<_>>();
    assert_request_cases(&request_rows);
    assert_response_cases(&one_octet);

    let empty = Vec::new();
    assert_response_cases(std::slice::from_ref(&empty));

    let bad_cells = vec![vec![-1], vec![256], vec![65, -1], vec![65, 256]];
    for row in &bad_cells {
        assert_eq!(model_encode_request(row), [0]);
        assert_eq!(model_parse_request(&framed(row, false)), [0]);
        assert_eq!(model_parse_request(&framed(row, true)), [0]);
        assert_eq!(model_decode_response(row), [0]);
        let request = request_case(row, &framed(row, false), &framed(row, true));
        assert_request_cases(std::slice::from_ref(&request));
        assert_response_cases(std::slice::from_ref(row));
    }

    let max_address = vec![65; 256];
    let over_address = vec![65; 257];
    let cap_rows = [
        request_case(
            &max_address,
            &framed(&max_address, false),
            &framed(&max_address, true),
        ),
        request_case(
            &over_address,
            &framed(&over_address, false),
            &framed(&over_address, true),
        ),
    ];
    assert_request_cases(&cap_rows);
    assert_response_cases(&[vec![127; 256], vec![65; 257]]);

    let malformed = [
        b"".as_slice(),
        b"get /x\n",
        b"GET /x",
        b"GET /x\r",
        b"GET /x\r\r\n",
        b"GET /x\nextra",
        b"GET  /x\n",
        b"GET /x y\n",
        b"GET /x\x00\n",
        b"GET /x\x7f\n",
    ]
    .iter()
    .map(|wire| int_octets(wire))
    .collect::<Vec<_>>();
    let rows = malformed
        .iter()
        .map(|wire| request_case(&[], wire, wire))
        .collect::<Vec<_>>();
    assert_request_cases(&rows);
}

#[derive(Clone, Copy)]
struct SplitMix64(u64);

impl SplitMix64 {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn bytes(&mut self, max_len: usize) -> Vec<i64> {
        let len = (self.next() as usize) % (max_len + 1);
        (0..len).map(|_| (self.next() & 0xff) as i64).collect()
    }
}

#[test]
fn seeded_valid_invalid_properties_and_bounded_mutation_fuzz_match_oracle() {
    let mut rng = SplitMix64(0x4857_4542_3234_1991);
    let mut property_rows = Vec::new();
    for _ in 0..192 {
        let address = if rng.next() & 1 == 0 {
            let len = (rng.next() as usize % 64) + 1;
            (0..len).map(|_| 33 + (rng.next() % 94) as i64).collect()
        } else {
            rng.bytes(80)
        };
        let wire = rng.bytes(96);
        property_rows.push(request_case(&address, &wire, &wire));
    }
    assert_request_cases(&property_rows);

    let response_rows = (0..192).map(|_| rng.bytes(280)).collect::<Vec<_>>();
    assert_response_cases(&response_rows);

    // A small deterministic byte mutator starts from valid and invalid HWEB00
    // examples. Each resulting request/body is checked against the independent
    // oracle; byte lengths and total case count are fixed above this loop.
    let seeds = [
        b"GET /\r\n".to_vec(),
        b"GET /a?b+c\n".to_vec(),
        b"GET  /x\n".to_vec(),
        b"GET /x\r\r\n".to_vec(),
        Vec::new(),
        b"HTTP/1.0 500\r\n".to_vec(),
    ];
    let mut mutated_requests = Vec::new();
    let mut mutated_bodies = Vec::new();
    for iteration in 0..256 {
        let seed = &seeds[(rng.next() as usize) % seeds.len()];
        let mut wire = seed.iter().map(|byte| i64::from(*byte)).collect::<Vec<_>>();
        match iteration % 4 {
            0 if !wire.is_empty() => {
                let index = (rng.next() as usize) % wire.len();
                wire[index] ^= (1 << (rng.next() % 8)) as i64;
            }
            1 if !wire.is_empty() => {
                wire.truncate((rng.next() as usize) % (wire.len() + 1));
            }
            2 => wire.push((rng.next() & 0xff) as i64),
            _ => wire.insert(
                (rng.next() as usize) % (wire.len() + 1),
                (rng.next() & 0xff) as i64,
            ),
        }
        mutated_requests.push(request_case(&[], &wire, &wire));
        let body_len = (rng.next() as usize) % 280;
        mutated_bodies.push((0..body_len).map(|_| (rng.next() & 0xff) as i64).collect());
    }
    assert_request_cases(&mutated_requests);
    assert_response_cases(&mutated_bodies);
}

/// The opt-in full short-domain sweep keeps ordinary Cargo/Miri runs quick.
/// It covers 1 + 256 + 65,536 addresses, both accepted request line endings,
/// and the matching 65,793 response bodies through actual TwigVM executions.
#[test]
#[ignore = "large HWEB24 exhaustive short-domain VM sweep; run explicitly when desired"]
fn exhaustive_short_domains() {
    let mut request_rows = Vec::with_capacity(65_793);
    for length in 0..=2 {
        match length {
            0 => {
                let address = Vec::new();
                request_rows.push(request_case(
                    &address,
                    &framed(&address, false),
                    &framed(&address, true),
                ));
            }
            1 => {
                for first in 0..=255 {
                    let address = vec![first];
                    request_rows.push(request_case(
                        &address,
                        &framed(&address, false),
                        &framed(&address, true),
                    ));
                }
            }
            _ => {
                for first in 0..=255 {
                    for second in 0..=255 {
                        let address = vec![first, second];
                        request_rows.push(request_case(
                            &address,
                            &framed(&address, false),
                            &framed(&address, true),
                        ));
                    }
                }
            }
        }
    }
    assert_eq!(request_rows.len(), 65_793);
    for batch in chunks(&request_rows) {
        assert_request_cases(batch);
    }

    let mut response_rows = Vec::with_capacity(65_793);
    response_rows.push(Vec::new());
    response_rows.extend((0..=255).map(|byte| vec![byte]));
    for first in 0..=255 {
        for second in 0..=255 {
            response_rows.push(vec![first, second]);
        }
    }
    assert_eq!(response_rows.len(), 65_793);
    for batch in chunks(&response_rows) {
        assert_response_cases(batch);
    }
}
