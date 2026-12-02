use super::{pow_fixed, reducer_step, schoolbook_product, P256FieldElement};
use coding_adventures_sha256::Sha256Hasher;
use serde_json::Value;

const CASES: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../specs/data/tls-p256-field-square-inverse/cases.json"
));
const P_MINUS_THREE: [u64; 4] = [
    0xffff_ffff_ffff_fffc,
    0x0000_0000_ffff_ffff,
    0,
    0xffff_ffff_0000_0001,
];

fn fixture() -> Value {
    serde_json::from_str(CASES).expect("F04h fixture is valid JSON")
}

fn decode_hex(input: &str) -> [u8; 32] {
    assert_eq!(input.len(), 64, "pinned field values contain 32 octets");
    let mut output = [0u8; 32];
    for (index, byte) in output.iter_mut().enumerate() {
        *byte =
            (nibble(input.as_bytes()[index * 2]) << 4) | nibble(input.as_bytes()[index * 2 + 1]);
    }
    output
}

fn nibble(byte: u8) -> u8 {
    match byte {
        b'0'..=b'9' => byte - b'0',
        b'a'..=b'f' => byte - b'a' + 10,
        _ => panic!("pinned hex is lowercase ASCII"),
    }
}

fn hex(input: &[u8; 32]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(64);
    for byte in input {
        output.push(char::from(DIGITS[usize::from(byte >> 4)]));
        output.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    output
}

fn words(input: &[u8; 32]) -> [u64; 4] {
    let mut result = [0; 4];
    for (index, word) in result.iter_mut().enumerate() {
        let start = 24 - index * 8;
        *word = u64::from_be_bytes(input[start..start + 8].try_into().unwrap());
    }
    result
}

fn bytes(input: &[u64; 4]) -> [u8; 32] {
    let mut result = [0; 32];
    for (index, word) in input.iter().enumerate() {
        let start = 24 - index * 8;
        result[start..start + 8].copy_from_slice(&word.to_be_bytes());
    }
    result
}

fn receipt(rows: &[String], expected: &Value, label: &str) {
    let mut hasher = Sha256Hasher::new();
    for row in rows {
        hasher.update(row.as_bytes());
        hasher.update(b"\n");
    }
    assert_eq!(
        expected["count"].as_u64(),
        Some(rows.len() as u64),
        "{label} count"
    );
    assert_eq!(
        expected["sha256"].as_str(),
        Some(hasher.hex_digest().as_str()),
        "{label} digest"
    );
}

fn compare_observed(
    expected: Result<[u8; 32], &'static str>,
    observed: Result<[u8; 32], &'static str>,
) -> Result<(), String> {
    match (expected, observed) {
        (Ok(expected), Ok(observed)) if expected == observed => Ok(()),
        (Err(expected), Err(observed)) if expected == observed => Ok(()),
        (Ok(expected), Ok(observed)) => Err(format!(
            "result mismatch: expected {}, observed {}",
            hex(&expected),
            hex(&observed)
        )),
        (Err(expected), Err(observed)) => Err(format!(
            "error mismatch: expected {expected}, observed {observed}"
        )),
        (Ok(expected), Err(observed)) => Err(format!(
            "expected result {}, observed error {observed}",
            hex(&expected)
        )),
        (Err(expected), Ok(observed)) => Err(format!(
            "expected error {expected}, observed result {}",
            hex(&observed)
        )),
    }
}

fn boundary_values(fixture: &Value, include_zero: bool) -> Vec<([u8; 32], Vec<&'static str>)> {
    let families = [
        ("E", vec!["0", "1", "2", "p-2", "p-1"]),
        (
            "L",
            vec![
                "0", "1", "2^64-1", "2^64", "2^128-1", "2^128", "2^192-1", "2^192", "2^224-1",
                "2^224", "p-2", "p-1",
            ],
        ),
    ];
    let modulus =
        u256_hex_to_bytes("ffffffff00000001000000000000000000000000ffffffffffffffffffffffff");
    let mut values: Vec<([u8; 32], Vec<&'static str>)> = Vec::new();
    for (name, symbols) in families {
        let pinned = fixture["arithmetic"]["families"][name].as_array().unwrap();
        assert_eq!(
            pinned
                .iter()
                .map(|v| v.as_str().unwrap())
                .collect::<Vec<_>>(),
            symbols
        );
        for symbol in symbols {
            let value = match symbol {
                "0" => [0; 32],
                "1" => {
                    let mut v = [0; 32];
                    v[31] = 1;
                    v
                }
                "2" => {
                    let mut v = [0; 32];
                    v[31] = 2;
                    v
                }
                "p-1" => decrement(modulus),
                "p-2" => decrement(decrement(modulus)),
                _ => power_symbol(symbol),
            };
            if let Some((_, labels)) = values.iter_mut().find(|(existing, _)| *existing == value) {
                labels.push(name);
            } else {
                values.push((value, vec![name]));
            }
        }
    }
    if !include_zero {
        values.retain(|(value, _)| *value != [0; 32]);
    }
    values
}

fn u256_hex_to_bytes(value: &str) -> [u8; 32] {
    decode_hex(value)
}

fn power_symbol(symbol: &str) -> [u8; 32] {
    let (power, minus_one) = if let Some(power) = symbol.strip_suffix("-1") {
        (power, true)
    } else {
        (symbol, false)
    };
    let exponent: usize = power.strip_prefix("2^").unwrap().parse().unwrap();
    let mut value = [0; 32];
    value[31 - exponent / 8] = 1 << (exponent % 8);
    if minus_one {
        decrement(value)
    } else {
        value
    }
}

fn decrement(mut value: [u8; 32]) -> [u8; 32] {
    for byte in value.iter_mut().rev() {
        if *byte != 0 {
            *byte -= 1;
            return value;
        }
        *byte = 0xff;
    }
    panic!("decrement does not underflow");
}

fn sample_value(index: u32, domain: &[u8]) -> [u8; 32] {
    let modulus =
        u256_hex_to_bytes("ffffffff00000001000000000000000000000000ffffffffffffffffffffffff");
    for retry in 0..=u32::MAX {
        let mut hasher = Sha256Hasher::new();
        hasher.update(domain);
        hasher.update(&[0]);
        hasher.update(&index.to_be_bytes());
        hasher.update(&[0]);
        hasher.update(&retry.to_be_bytes());
        let candidate = hasher.digest();
        if candidate != [0; 32] && candidate < modulus {
            return candidate;
        }
    }
    panic!("F04h sample retry exhausted without wrapping");
}

fn candidate_quotient_remainder(a: &[u64; 4]) -> ([u64; 4], [u64; 4]) {
    let product = schoolbook_product(a, a);
    let mut quotient = [0u64; 4];
    let mut remainder = [0u64; 4];
    for bit_index in (0..512).rev() {
        let bit = (product[bit_index / 64] >> (bit_index % 64)) & 1;
        let (next, subtract) = reducer_step(&remainder, bit);
        if subtract {
            assert!(bit_index < 256, "canonical square quotient fits 256 bits");
            quotient[bit_index / 64] |= 1 << (bit_index % 64);
        }
        remainder = next;
    }
    (quotient, remainder)
}

fn candidate_square_row(input: &[u8; 32], labels: &[&str]) -> String {
    let element = P256FieldElement::from_bytes(input).unwrap();
    let (quotient, remainder) = candidate_quotient_remainder(&words(input));
    assert_eq!(element.square().to_bytes(), bytes(&remainder));
    format!(
        "{},{},{},{}",
        hex(input),
        hex(&bytes(&quotient)),
        hex(&element.square().to_bytes()),
        labels.join("|")
    )
}

fn inverse_observed(element: &P256FieldElement) -> Result<[u8; 32], &'static str> {
    element
        .inverse()
        .map(|value| value.to_bytes())
        .map_err(|error| match error {
            super::P256InverseError::ZeroFieldElement => "zero_field_element",
        })
}

fn candidate_inverse_row(input: &[u8; 32], labels: &[&str]) -> String {
    let element = P256FieldElement::from_bytes(input).unwrap();
    let observed = inverse_observed(&element);
    if let Ok(inverse) = observed {
        let inverse_element = P256FieldElement::from_bytes(&inverse).expect("inverse is canonical");
        let one = P256FieldElement::from_bytes(&{
            let mut value = [0; 32];
            value[31] = 1;
            value
        })
        .unwrap();
        assert_eq!(
            element.mul(&inverse_element),
            one,
            "inverse reconstructs one"
        );
    }
    match observed {
        Ok(value) => format!("{},{},{}", hex(input), hex(&value), labels.join("|")),
        Err(error) => format!("{},error:{},{}", hex(input), error, labels.join("|")),
    }
}

fn assert_candidate_receipts(full_samples: bool) {
    let fixture = fixture();
    assert_eq!(fixture["schema"], "tls-p256-field-square-inverse-v1");
    let square_values = boundary_values(&fixture, true);
    let inverse_values = boundary_values(&fixture, false);
    let mut square_inputs = Vec::new();
    let mut square_outputs = Vec::new();
    for (value, labels) in &square_values {
        let label_string = labels.join("|");
        square_inputs.push(format!("{},{}", hex(value), label_string));
        square_outputs.push(candidate_square_row(value, labels));
    }
    receipt(
        &square_inputs,
        &fixture["receipts"]["square_boundary_inputs"],
        "square boundary inputs",
    );
    receipt(
        &square_outputs,
        &fixture["receipts"]["square_boundary_outputs"],
        "square boundary outputs",
    );

    let mut inverse_inputs = Vec::new();
    let mut inverse_outputs = Vec::new();
    for (value, labels) in &inverse_values {
        let label_string = labels.join("|");
        inverse_inputs.push(format!("{},{}", hex(value), label_string));
        inverse_outputs.push(candidate_inverse_row(value, labels));
    }
    inverse_inputs.push(format!("{},", hex(&[0; 32])));
    inverse_outputs.push(candidate_inverse_row(&[0; 32], &[]));
    receipt(
        &inverse_inputs,
        &fixture["receipts"]["inverse_boundary_inputs"],
        "inverse boundary inputs",
    );
    receipt(
        &inverse_outputs,
        &fixture["receipts"]["inverse_boundary_outputs"],
        "inverse boundary outputs",
    );

    if full_samples {
        let domain = fixture["arithmetic"]["samples"]["domain_utf8"]
            .as_str()
            .unwrap()
            .as_bytes();
        assert_eq!(fixture["arithmetic"]["samples"]["sample_count"], 4096);
        let mut inputs = Vec::with_capacity(4096);
        let mut squares = Vec::with_capacity(4096);
        let mut inverses = Vec::with_capacity(4096);
        for index in 0..4096u32 {
            let input = sample_value(index, domain);
            inputs.push(format!("{index},{}", hex(&input)));
            let square = candidate_square_row(&input, &[]);
            let fields: Vec<_> = square.split(',').collect();
            squares.push(format!(
                "{index},{},{},{}",
                hex(&input),
                fields[1],
                fields[2]
            ));
            let inverse = candidate_inverse_row(&input, &[]);
            let fields: Vec<_> = inverse.split(',').collect();
            inverses.push(format!("{index},{},{}", hex(&input), fields[1]));
        }
        receipt(
            &inputs,
            &fixture["receipts"]["sample_inputs"],
            "sample inputs",
        );
        receipt(
            &squares,
            &fixture["receipts"]["sample_square_outputs"],
            "sample square outputs",
        );
        receipt(
            &inverses,
            &fixture["receipts"]["sample_inverse_outputs"],
            "sample inverse outputs",
        );
    }
}

#[test]
fn public_square_inverse_replays_boundary_receipts_and_controls() {
    assert_candidate_receipts(false);
    let fixture = fixture();
    let witnesses = fixture["mutation_controls"]["witnesses"]
        .as_array()
        .unwrap();
    assert_eq!(witnesses.len(), 3);

    let square = &witnesses[0];
    assert_eq!(square["id"], "identity-square-path");
    let a = decode_hex(square["a"].as_str().unwrap());
    let expected = decode_hex(square["expected_result"].as_str().unwrap());
    let mutant = decode_hex(square["mutant_result"].as_str().unwrap());
    let observed = P256FieldElement::from_bytes(&a)
        .unwrap()
        .square()
        .to_bytes();
    compare_observed(Ok(expected), Ok(observed)).unwrap();
    assert!(compare_observed(Ok(expected), Ok(mutant)).is_err());

    let zero = &witnesses[1];
    assert_eq!(zero["id"], "accept-zero-inverse");
    let zero_value = decode_hex(zero["a"].as_str().unwrap());
    let zero_element = P256FieldElement::from_bytes(&zero_value).unwrap();
    assert_eq!(zero["expected_error"], "zero_field_element");
    let expected_error = "zero_field_element";
    compare_observed(Err(expected_error), inverse_observed(&zero_element)).unwrap();
    let mutant_zero = decode_hex(zero["mutant_result"].as_str().unwrap());
    assert!(compare_observed(Err(expected_error), Ok(mutant_zero)).is_err());

    let wrong_exponent = &witnesses[2];
    assert_eq!(wrong_exponent["id"], "p-minus-three-exponent");
    let a = decode_hex(wrong_exponent["a"].as_str().unwrap());
    let element = P256FieldElement::from_bytes(&a).unwrap();
    let expected = decode_hex(wrong_exponent["expected_result"].as_str().unwrap());
    let mutant = decode_hex(wrong_exponent["mutant_result"].as_str().unwrap());
    compare_observed(Ok(expected), inverse_observed(&element)).unwrap();
    let mutant_output = bytes(&pow_fixed(&words(&a), &P_MINUS_THREE));
    assert_eq!(mutant_output, mutant);
    assert!(compare_observed(Ok(expected), Ok(mutant_output)).is_err());
}

#[test]
#[ignore = "full F04h sample replay is mandatory in optimized package BUILD"]
fn full_f04h_receipts_replay() {
    assert_candidate_receipts(true);
}
