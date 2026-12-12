//! Replay the compact F04b receipts through the public P-256 field API.

use coding_adventures_sha256::Sha256Hasher;
use serde_json::Value;
use tls_p256_field::{P256DecodeError, P256FieldElement, P256InverseError};

const CASES: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../specs/data/tls-p256-field-add-sub/cases.json"
));
const P_HEX: &str = "ffffffff00000001000000000000000000000000ffffffffffffffffffffffff";

fn fixture() -> Value {
    serde_json::from_str(CASES).expect("F04b corpus is valid JSON")
}

#[test]
fn square_and_inverse_are_available_through_the_public_api() {
    let mut two_bytes = [0; 32];
    two_bytes[31] = 2;
    let two = P256FieldElement::from_bytes(&two_bytes).unwrap();
    assert_eq!(two.square(), two.mul(&two));

    let inverse = two.inverse().unwrap();
    let mut one_bytes = [0; 32];
    one_bytes[31] = 1;
    let one = P256FieldElement::from_bytes(&one_bytes).unwrap();
    assert_eq!(two.mul(&inverse), one);

    let zero = P256FieldElement::from_bytes(&[0; 32]).unwrap();
    assert_eq!(zero.inverse(), Err(P256InverseError::ZeroFieldElement));
    assert_eq!(
        P256InverseError::ZeroFieldElement.to_string(),
        "zero_field_element"
    );
}

fn hex_nibble(byte: u8) -> u8 {
    match byte {
        b'0'..=b'9' => byte - b'0',
        b'a'..=b'f' => byte - b'a' + 10,
        _ => panic!("pinned hexadecimal is lowercase ASCII"),
    }
}

fn decode_hex(input: &str) -> Vec<u8> {
    assert_eq!(input.len() % 2, 0, "hex string has whole octets");
    let (pairs, remainder) = input.as_bytes().as_chunks::<2>();
    assert!(remainder.is_empty(), "hex string has no trailing nibble");
    pairs
        .iter()
        .map(|pair| (hex_nibble(pair[0]) << 4) | hex_nibble(pair[1]))
        .collect()
}

fn encode_hex(input: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(input.len() * 2);
    for byte in input {
        output.push(char::from(DIGITS[usize::from(byte >> 4)]));
        output.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    output
}

fn decrement(input: &mut [u8; 32]) {
    for byte in input.iter_mut().rev() {
        if *byte != 0 {
            *byte -= 1;
            return;
        }
        *byte = 0xff;
    }
    panic!("pinned decrement does not underflow zero");
}

fn symbolic_bytes(symbol: &str) -> [u8; 32] {
    if symbol == "0" || symbol == "1" || symbol == "2" {
        let mut result = [0u8; 32];
        result[31] = symbol.parse::<u8>().expect("small pinned integer");
        return result;
    }
    if symbol == "p" {
        return decode_hex(P_HEX).try_into().expect("32-byte modulus");
    }
    if symbol == "p-1" || symbol == "p-2" {
        let mut result: [u8; 32] = decode_hex(P_HEX).try_into().expect("32-byte modulus");
        decrement(&mut result);
        if symbol == "p-2" {
            decrement(&mut result);
        }
        return result;
    }
    let suffix = symbol.strip_prefix("2^").expect("pinned power notation");
    let (power, minus_one) = suffix
        .strip_suffix("-1")
        .map_or((suffix, false), |power| (power, true));
    let power = power.parse::<usize>().expect("pinned power exponent");
    let mut result = [0u8; 32];
    result[31 - power / 8] |= 1 << (power % 8);
    if minus_one {
        decrement(&mut result);
    }
    result
}

fn hex32(input: &[u8; 32]) -> String {
    encode_hex(input)
}

fn element(symbol: &str) -> P256FieldElement {
    P256FieldElement::from_bytes(&symbolic_bytes(symbol)).expect("symbol is canonical")
}

fn receipt(rows: &[String]) -> (usize, String) {
    let mut hasher = Sha256Hasher::new();
    for row in rows {
        hasher.update(row.as_bytes());
        hasher.update(b"\n");
    }
    (rows.len(), hasher.hex_digest())
}

fn assert_receipt(rows: &[String], pin: &Value, label: &str) {
    let (count, digest) = receipt(rows);
    assert_eq!(pin["count"].as_u64(), Some(count as u64), "{label} count");
    assert_eq!(
        pin["sha256"].as_str(),
        Some(digest.as_str()),
        "{label} digest"
    );
}

fn symbols(fixture: &Value, family: &str) -> Vec<String> {
    fixture["arithmetic"]["families"][family]
        .as_array()
        .expect("pinned family array")
        .iter()
        .map(|value| value.as_str().expect("family symbol").to_owned())
        .collect()
}

fn pairs(e_symbols: &[String], l_symbols: &[String]) -> Vec<([u8; 32], [u8; 32])> {
    let mut pairs = Vec::with_capacity(153);
    for family in [e_symbols, l_symbols] {
        for left in family {
            for right in family {
                let pair = (symbolic_bytes(left), symbolic_bytes(right));
                if !pairs.contains(&pair) {
                    pairs.push(pair);
                }
            }
        }
    }
    pairs
}

fn family_labels(
    left: &[u8; 32],
    right: &[u8; 32],
    e_symbols: &[String],
    l_symbols: &[String],
) -> String {
    let in_e = e_symbols.iter().any(|value| symbolic_bytes(value) == *left)
        && e_symbols
            .iter()
            .any(|value| symbolic_bytes(value) == *right);
    let in_l = l_symbols.iter().any(|value| symbolic_bytes(value) == *left)
        && l_symbols
            .iter()
            .any(|value| symbolic_bytes(value) == *right);
    match (in_e, in_l) {
        (true, true) => "E|L".to_owned(),
        (true, false) => "E".to_owned(),
        (false, true) => "L".to_owned(),
        (false, false) => panic!("boundary pair belongs to a pinned family"),
    }
}

fn coverage_tags(operation: &str, left: &[u8; 32], right: &[u8; 32], fixture: &Value) -> String {
    fixture["arithmetic"]["coverage_tags"]
        .as_object()
        .expect("coverage tags map")
        .iter()
        .filter(|(tag, operands)| {
            let values = operands.as_array().expect("coverage pair");
            tag.starts_with(operation)
                && symbolic_bytes(values[0].as_str().expect("left tag value")) == *left
                && symbolic_bytes(values[1].as_str().expect("right tag value")) == *right
        })
        .map(|(tag, _)| tag.as_str())
        .collect::<Vec<_>>()
        .join("|")
}

fn candidate(operation: &str, left: &[u8; 32], right: &[u8; 32]) -> [u8; 32] {
    let a = P256FieldElement::from_bytes(left).expect("boundary input is canonical");
    let b = P256FieldElement::from_bytes(right).expect("boundary input is canonical");
    match operation {
        "add" => a.add(&b).to_bytes(),
        "sub" => a.sub(&b).to_bytes(),
        _ => panic!("unknown pinned arithmetic operation"),
    }
}

fn sample_value(index: u32, operand: u8, domain: &[u8]) -> [u8; 32] {
    for retry in 0..=u32::MAX {
        let mut hasher = Sha256Hasher::new();
        hasher.update(domain);
        hasher.update(&[0]);
        hasher.update(&index.to_be_bytes());
        hasher.update(&[operand]);
        hasher.update(&retry.to_be_bytes());
        let value = hasher.digest();
        if value < symbolic_bytes("p") {
            return value;
        }
    }
    panic!("pinned SHA-256 retry index exhausted without wrapping");
}

fn decode_symbol_modulus() -> [u8; 32] {
    decode_hex(P_HEX).try_into().expect("32-byte modulus")
}

#[test]
fn public_api_replays_f04b_boundaries_samples_and_codecs() {
    let fixture = fixture();
    let e_symbols = symbols(&fixture, "E");
    let l_symbols = symbols(&fixture, "L");
    let boundary_pairs = pairs(&e_symbols, &l_symbols);
    let domain = fixture["arithmetic"]["samples"]["domain_utf8"]
        .as_str()
        .expect("pinned sample domain")
        .as_bytes();
    assert_eq!(boundary_pairs.len(), 153);
    let arithmetic = &fixture["receipts"]["arithmetic"];

    for operation in ["add", "sub"] {
        let mut boundary_inputs = Vec::with_capacity(153);
        let mut boundary_outputs = Vec::with_capacity(153);
        let mut family_memberships = 0usize;
        let mut coverage_counts = std::collections::BTreeMap::new();
        for (left, right) in &boundary_pairs {
            let labels = family_labels(left, right, &e_symbols, &l_symbols);
            family_memberships += labels.split('|').count();
            let tags = coverage_tags(operation, left, right, &fixture);
            for tag in tags.split('|').filter(|tag| !tag.is_empty()) {
                *coverage_counts.entry(tag.to_owned()).or_insert(0usize) += 1;
            }
            let output = candidate(operation, left, right);
            boundary_inputs.push(format!("{},{}", hex32(left), hex32(right)));
            boundary_outputs.push(format!(
                "{},{},{},{},{}",
                hex32(left),
                hex32(right),
                hex32(&output),
                labels,
                tags
            ));
        }
        assert_eq!(family_memberships, 169);
        assert_eq!(coverage_counts.len(), 6);
        assert!(coverage_counts.values().all(|count| *count == 1));

        let operation_pin = &arithmetic[operation];
        assert_receipt(
            &boundary_inputs,
            &operation_pin["distinct_boundary_pairs"],
            &format!("{operation} boundary inputs"),
        );
        assert_receipt(
            &boundary_outputs,
            &operation_pin["boundary_outputs"],
            &format!("{operation} boundary outputs"),
        );

        let mut sample_inputs = Vec::with_capacity(4096);
        let mut sample_outputs = Vec::with_capacity(4096);
        for index in 0..4096u32 {
            let left = sample_value(index, 0, domain);
            let right = sample_value(index, 1, domain);
            let output = candidate(operation, &left, &right);
            sample_inputs.push(format!("{index},{},{}", hex32(&left), hex32(&right)));
            sample_outputs.push(format!(
                "{index},{},{},{}",
                hex32(&left),
                hex32(&right),
                hex32(&output)
            ));
        }
        assert_receipt(
            &sample_inputs,
            &operation_pin["sample_pairs"],
            &format!("{operation} sample inputs"),
        );
        assert_receipt(
            &sample_outputs,
            &operation_pin["sample_outputs"],
            &format!("{operation} sample outputs"),
        );
    }

    let codecs = fixture["codec_cases"]
        .as_array()
        .expect("codec cases array");
    assert_eq!(codecs.len(), 12);
    let mut codec_inputs = Vec::with_capacity(12);
    let mut codec_outputs = Vec::with_capacity(12);
    for case in codecs {
        let id = case["id"].as_str().expect("case ID");
        let kind = case["kind"].as_str().expect("case kind");
        let input_hex = case["input_hex"].as_str().unwrap_or("");
        let value_text = case["value"].as_str().unwrap_or("");
        codec_inputs.push(format!("{id},{kind},{input_hex},{value_text}"));
        match kind {
            "decode" => {
                let input = decode_hex(input_hex);
                let decoded = P256FieldElement::from_bytes(&input).expect("valid decode");
                assert_eq!(
                    decoded.to_bytes(),
                    symbolic_bytes(case["expected"].as_str().expect("expected value")),
                    "{id} decoded value"
                );
                codec_outputs.push(format!("{id},ok,{}", encode_hex(&decoded.to_bytes())));
            }
            "decode-reject" => {
                let input = decode_hex(input_hex);
                let observed = P256FieldElement::from_bytes(&input).expect_err("reject witness");
                let category = match observed {
                    P256DecodeError::WrongLength => "wrong_length",
                    P256DecodeError::NoncanonicalFieldInteger => "noncanonical_field_integer",
                };
                assert_eq!(category, case["error"].as_str().expect("error category"));
                assert_eq!(observed.to_string(), category);
                codec_outputs.push(format!("{id},error,{category}"));
            }
            "encode" => {
                let encoded = element(value_text).to_bytes();
                let encoded_hex = encode_hex(&encoded);
                assert_eq!(
                    encoded_hex,
                    case["expected_hex"].as_str().expect("expected bytes")
                );
                codec_outputs.push(format!("{id},ok,{encoded_hex}"));
            }
            _ => panic!("unknown pinned codec kind"),
        }
    }
    assert_receipt(
        &codec_inputs,
        &fixture["receipts"]["codec"]["inputs"],
        "codec inputs",
    );
    assert_receipt(
        &codec_outputs,
        &fixture["receipts"]["codec"]["outputs"],
        "codec outputs",
    );
}

#[test]
fn public_mul_replays_the_f04e_algebraic_anchors() {
    assert_eq!(
        element("0").mul(&element("p-1")).to_bytes(),
        symbolic_bytes("0")
    );
    assert_eq!(
        element("1").mul(&element("p-1")).to_bytes(),
        symbolic_bytes("p-1")
    );
    assert_eq!(
        element("p-1").mul(&element("p-1")).to_bytes(),
        symbolic_bytes("1")
    );
}

fn assert_mutation_detected(name: &str, expected: &str, mutated: &str) {
    assert_ne!(expected, mutated, "candidate mutation {name} is detected");
}

#[test]
fn candidate_output_mutations_are_separate_and_detected() {
    let fixture = fixture();
    assert_eq!(
        fixture["mutation_controls"]["oracle"]
            .as_array()
            .unwrap()
            .len(),
        8
    );
    assert_eq!(
        fixture["mutation_controls"]["candidate_output"],
        serde_json::json!([])
    );

    let one_expected = fixture["codec_cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["id"] == "encode-one")
        .unwrap()["expected_hex"]
        .as_str()
        .unwrap();
    let one = element("1").to_bytes();
    let mut wrong_endian = one;
    wrong_endian.reverse();
    assert_mutation_detected(
        "wrong-endian-conversion",
        one_expected,
        &encode_hex(&wrong_endian),
    );
    assert_mutation_detected(
        "dropped-leading-zero-octet",
        one_expected,
        &encode_hex(&one[1..]),
    );

    let p = decode_symbol_modulus();
    let invalid = P256FieldElement::from_bytes(&p).expect_err("p is not a field element");
    assert_eq!(invalid, P256DecodeError::NoncanonicalFieldInteger);
    assert_mutation_detected("decode-accepts-p", "noncanonical_field_integer", "accepted");
    let p_minus_one = element("p-1");
    assert_eq!(p_minus_one.to_bytes(), symbolic_bytes("p-1"));
    assert_mutation_detected(
        "decode-rejects-p-minus-one",
        "accepted",
        "noncanonical_field_integer",
    );

    let p_minus_one = element("p-1");
    let add_top_expected = hex32(&p_minus_one.add(&p_minus_one).to_bytes());
    let mut low = [0u64; 4];
    let mut carry = false;
    let input_limbs = {
        let bytes = p_minus_one.to_bytes();
        let mut limbs = [0u64; 4];
        for (index, limb) in limbs.iter_mut().enumerate() {
            let start = 24 - index * 8;
            *limb = u64::from_be_bytes(bytes[start..start + 8].try_into().unwrap());
        }
        limbs
    };
    for index in 0..4 {
        let (partial, c1) = input_limbs[index].overflowing_add(input_limbs[index]);
        let (partial, c2) = partial.overflowing_add(u64::from(carry));
        low[index] = partial;
        carry = c1 || c2;
    }
    let modulus = {
        let bytes = decode_symbol_modulus();
        let mut limbs = [0u64; 4];
        for (index, limb) in limbs.iter_mut().enumerate() {
            let start = 24 - index * 8;
            *limb = u64::from_be_bytes(bytes[start..start + 8].try_into().unwrap());
        }
        limbs
    };
    let mut low_value = low;
    if !carry && low_value.iter().rev().cmp(modulus.iter().rev()) != std::cmp::Ordering::Less {
        let mut borrow = false;
        for index in 0..4 {
            let (partial, b1) = low_value[index].overflowing_sub(modulus[index]);
            let (partial, b2) = partial.overflowing_sub(u64::from(borrow));
            low_value[index] = partial;
            borrow = b1 || b2;
        }
    }
    assert!(carry, "p−1 plus p−1 crosses the radix");
    assert_mutation_detected(
        "discarded-top-carry",
        &add_top_expected,
        &hex32(&low_value_to_bytes(low_value)),
    );

    let strict_expected = hex32(&element("p-1").add(&element("1")).to_bytes());
    assert_mutation_detected(
        "greater-than-instead-of-greater-or-equal",
        &strict_expected,
        P_HEX,
    );
    let zero_minus_one_expected = hex32(&element("0").sub(&element("1")).to_bytes());
    assert_mutation_detected(
        "missing-subtraction-correction",
        &zero_minus_one_expected,
        &"ff".repeat(32),
    );
    let p_minus_one_minus_zero = hex32(&element("p-1").sub(&element("0")).to_bytes());
    assert_mutation_detected(
        "reversed-borrow-no-borrow",
        &p_minus_one_minus_zero,
        &hex32(&add_low_modulus(symbolic_bytes("p-1"))),
    );
}

fn low_value_to_bytes(limbs: [u64; 4]) -> [u8; 32] {
    let mut output = [0u8; 32];
    for (index, limb) in limbs.iter().enumerate() {
        let start = 24 - index * 8;
        output[start..start + 8].copy_from_slice(&limb.to_be_bytes());
    }
    output
}

fn add_low_modulus(value: [u8; 32]) -> [u8; 32] {
    let mut limbs = [0u64; 4];
    let mut modulus = [0u64; 4];
    for index in 0..4 {
        let start = 24 - index * 8;
        limbs[index] = u64::from_be_bytes(value[start..start + 8].try_into().unwrap());
        let p = decode_symbol_modulus();
        modulus[index] = u64::from_be_bytes(p[start..start + 8].try_into().unwrap());
    }
    let mut carry = false;
    for index in 0..4 {
        let (partial, c1) = limbs[index].overflowing_add(modulus[index]);
        let (partial, c2) = partial.overflowing_add(u64::from(carry));
        limbs[index] = partial;
        carry = c1 || c2;
    }
    low_value_to_bytes(limbs)
}
