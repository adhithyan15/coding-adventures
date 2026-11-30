use super::{
    compare_limbs, multiply_accumulate, reduce_product, reducer_step, schoolbook_product, Bit,
    LimbWidth, P256FieldElement, MODULUS,
};
use coding_adventures_sha256::Sha256Hasher;
use serde_json::Value;

const CASES: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../specs/data/tls-p256-field-mul/cases.json"
));

fn fixture() -> Value {
    serde_json::from_str(CASES).expect("F04e corpus is valid JSON")
}

fn decode_hex(input: &str) -> Vec<u8> {
    assert_eq!(input.len() % 2, 0, "hex string contains whole octets");
    let (pairs, remainder) = input.as_bytes().as_chunks::<2>();
    assert!(remainder.is_empty(), "hex string has no trailing nibble");
    pairs
        .iter()
        .map(|pair| (hex_nibble(pair[0]) << 4) | hex_nibble(pair[1]))
        .collect()
}

fn decode_hex32(input: &str) -> [u8; 32] {
    decode_hex(input)
        .try_into()
        .expect("pinned field value contains 32 octets")
}

fn hex_nibble(byte: u8) -> u8 {
    match byte {
        b'0'..=b'9' => byte - b'0',
        b'a'..=b'f' => byte - b'a' + 10,
        _ => panic!("pinned hexadecimal is lowercase ASCII"),
    }
}

fn encode_hex(input: &[u8; 32]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(64);
    for byte in input {
        output.push(char::from(DIGITS[usize::from(byte >> 4)]));
        output.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    output
}

fn words(input: &[u8; 32]) -> [u64; 4] {
    let mut output = [0u64; 4];
    for (index, word) in output.iter_mut().enumerate() {
        let start = 24 - index * 8;
        *word = u64::from_be_bytes(
            input[start..start + 8]
                .try_into()
                .expect("field limb contains eight octets"),
        );
    }
    output
}

fn bytes(input: &[u64; 4]) -> [u8; 32] {
    let mut output = [0u8; 32];
    for (index, word) in input.iter().enumerate() {
        let start = 24 - index * 8;
        output[start..start + 8].copy_from_slice(&word.to_be_bytes());
    }
    output
}

fn symbolic_bytes(symbol: &str) -> [u8; 32] {
    if let Ok(small) = symbol.parse::<u8>() {
        let mut output = [0u8; 32];
        output[31] = small;
        return output;
    }
    if symbol == "p-1" || symbol == "p-2" {
        let mut output = bytes(&MODULUS);
        decrement(&mut output);
        if symbol == "p-2" {
            decrement(&mut output);
        }
        return output;
    }
    let suffix = symbol.strip_prefix("2^").expect("pinned power notation");
    let (power, minus_one) = suffix
        .strip_suffix("-1")
        .map_or((suffix, false), |power| (power, true));
    let power = power.parse::<usize>().expect("pinned power exponent");
    let mut output = [0u8; 32];
    output[31 - power / 8] |= 1 << (power % 8);
    if minus_one {
        decrement(&mut output);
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

fn family_pairs(fixture: &Value) -> Vec<([u8; 32], [u8; 32], Vec<&'static str>)> {
    let expected = [
        ("E", vec!["0", "1", "2", "p-2", "p-1"]),
        (
            "L",
            vec![
                "0", "1", "2^64-1", "2^64", "2^128-1", "2^128", "2^192-1", "2^192", "2^224-1",
                "2^224", "p-2", "p-1",
            ],
        ),
    ];
    let family_data = &fixture["arithmetic"]["families"];
    let mut pairs: Vec<([u8; 32], [u8; 32], Vec<&'static str>)> = Vec::new();
    let mut memberships = 0;
    for (family, symbols) in expected {
        let actual: Vec<&str> = family_data[family]
            .as_array()
            .expect("pinned boundary family")
            .iter()
            .map(|value| value.as_str().expect("family symbol"))
            .collect();
        assert_eq!(actual, symbols, "{family} family definition");
        let values: Vec<_> = symbols
            .iter()
            .map(|symbol| symbolic_bytes(symbol))
            .collect();
        for left in &values {
            for right in &values {
                memberships += 1;
                if let Some((_, _, labels)) =
                    pairs.iter_mut().find(|(a, b, _)| a == left && b == right)
                {
                    labels.push(family);
                } else {
                    pairs.push((*left, *right, vec![family]));
                }
            }
        }
    }
    assert_eq!(fixture["arithmetic"]["overlap"]["ordered_pairs"], 16);
    assert_eq!(fixture["arithmetic"]["overlap"]["family_memberships"], 169);
    assert_eq!(fixture["arithmetic"]["overlap"]["distinct_pairs"], 153);
    assert_eq!(memberships, 169);
    assert_eq!(pairs.len(), 153);
    pairs
}

fn sample_value(index: u32, operand: u8, domain: &[u8]) -> [u8; 32] {
    let modulus = bytes(&MODULUS);
    for retry in 0..=u32::MAX {
        let mut hasher = Sha256Hasher::new();
        hasher.update(domain);
        hasher.update(&[0]);
        hasher.update(&index.to_be_bytes());
        hasher.update(&[operand]);
        hasher.update(&retry.to_be_bytes());
        let value = hasher.digest();
        if value < modulus {
            return value;
        }
    }
    panic!("F04e SHA-256 retry index exhausted without wrapping");
}

fn public_product(a: &[u8; 32], b: &[u8; 32]) -> [u8; 32] {
    let left = P256FieldElement::from_bytes(a).expect("F04e left input is canonical");
    let right = P256FieldElement::from_bytes(b).expect("F04e right input is canonical");
    let result = left.mul(&right).to_bytes();
    P256FieldElement::from_bytes(&result).expect("candidate result is canonical");
    result
}

/// Rebuild quotient bits in test code for the F04e q/r receipt; production
/// reduction stores only the remainder. Cross-checking the public method below
/// keeps the candidate output path independent from the receipt's quotient.
fn candidate_quotient_remainder(a: &[u64; 4], b: &[u64; 4]) -> ([u64; 4], [u64; 4]) {
    let product = schoolbook_product(a, b);
    let mut quotient = [0u64; 4];
    let mut remainder = [0u64; 4];
    for bit_index in (0..512).rev() {
        let input_bit = (product[bit_index / 64] >> (bit_index % 64)) & 1;
        let (next_remainder, quotient_bit) = reducer_step(&remainder, input_bit);
        if quotient_bit {
            assert!(bit_index < 256, "canonical product quotient fits 256 bits");
            quotient[bit_index / 64] |= 1u64 << (bit_index % 64);
        }
        remainder = next_remainder;
    }
    (quotient, remainder)
}

fn candidate_row(a: &[u8; 32], b: &[u8; 32], labels: &[&str]) -> String {
    let (quotient, remainder) = candidate_quotient_remainder(&words(a), &words(b));
    assert_eq!(public_product(a, b), bytes(&remainder));
    format!(
        "{},{},{},{},{}",
        encode_hex(a),
        encode_hex(b),
        encode_hex(&bytes(&quotient)),
        encode_hex(&bytes(&remainder)),
        labels.join("|")
    )
}

#[test]
fn public_mul_replays_the_pinned_f04e_receipts() {
    let fixture = fixture();
    assert_eq!(fixture["schema"], "tls-p256-field-mul-v1");
    assert_eq!(fixture["modulus_hex"], encode_hex(&bytes(&MODULUS)));

    let pairs = family_pairs(&fixture);
    let mut boundary_inputs = Vec::with_capacity(153);
    let mut boundary_outputs = Vec::with_capacity(153);
    for (a, b, labels) in &pairs {
        boundary_inputs.push(format!("{},{}", encode_hex(a), encode_hex(b)));
        boundary_outputs.push(candidate_row(a, b, labels));
    }
    assert_receipt(
        &boundary_inputs,
        &fixture["receipts"]["boundary_inputs"],
        "boundary inputs",
    );
    assert_receipt(
        &boundary_outputs,
        &fixture["receipts"]["boundary_outputs"],
        "boundary outputs",
    );

    let sample_domain = fixture["arithmetic"]["samples"]["domain_utf8"]
        .as_str()
        .expect("pinned F04e sample domain")
        .as_bytes();
    assert_eq!(fixture["arithmetic"]["samples"]["pair_count"], 4096);
    let mut sample_inputs = Vec::with_capacity(4096);
    let mut sample_outputs = Vec::with_capacity(4096);
    for index in 0..4096u32 {
        let a = sample_value(index, 0, sample_domain);
        let b = sample_value(index, 1, sample_domain);
        let (quotient, remainder) = candidate_quotient_remainder(&words(&a), &words(&b));
        assert_eq!(public_product(&a, &b), bytes(&remainder));
        sample_inputs.push(format!("{index},{},{}", encode_hex(&a), encode_hex(&b)));
        sample_outputs.push(format!(
            "{index},{},{},{},{}",
            encode_hex(&a),
            encode_hex(&b),
            encode_hex(&bytes(&quotient)),
            encode_hex(&bytes(&remainder))
        ));
    }
    assert_receipt(
        &sample_inputs,
        &fixture["receipts"]["sample_inputs"],
        "sample inputs",
    );
    assert_receipt(
        &sample_outputs,
        &fixture["receipts"]["sample_outputs"],
        "sample outputs",
    );

    let anchors = fixture["anchors"]
        .as_array()
        .expect("three pinned algebraic anchors");
    assert_eq!(anchors.len(), 3);
    let mut anchor_rows = Vec::with_capacity(3);
    for anchor in anchors {
        let id = anchor["id"].as_str().expect("anchor ID");
        let a = decode_hex32(anchor["a"].as_str().expect("anchor a"));
        let b = decode_hex32(anchor["b"].as_str().expect("anchor b"));
        let row = candidate_row(&a, &b, &[]);
        let fields: Vec<_> = row.split(',').collect();
        let expected_quotient = anchor["quotient"].as_str().expect("anchor quotient");
        let expected_result = anchor["result"].as_str().expect("anchor result");
        assert_eq!(fields[2], expected_quotient, "{id} quotient");
        assert_eq!(fields[3], expected_result, "{id} result");
        anchor_rows.push(format!(
            "{id},{},{},{expected_quotient},{expected_result}",
            encode_hex(&a),
            encode_hex(&b)
        ));
    }
    assert_receipt(&anchor_rows, &fixture["receipts"]["anchors"], "anchors");
}

fn witness<'a>(fixture: &'a Value, id: &str) -> &'a Value {
    fixture["mutation_controls"]["witnesses"]
        .as_array()
        .expect("pinned mutation witnesses")
        .iter()
        .find(|witness| witness["id"] == id)
        .expect("named mutation witness")
}

fn words_from_witness(witness: &Value, key: &str) -> [u64; 4] {
    words(&decode_hex32(
        witness[key].as_str().expect("witness operand"),
    ))
}

fn prefix_511(product: &[u64; 8]) -> ([u64; 4], u64) {
    let mut remainder = [0u64; 4];
    for bit_index in (1..512).rev() {
        let bit = (product[bit_index / 64] >> (bit_index % 64)) & 1;
        remainder = reducer_step(&remainder, bit).0;
    }
    (remainder, product[0] & 1)
}

fn reducer_step_losing_top_bit(remainder: &[u64; 4], bit: u64) -> [u64; 4] {
    let mut low = [0u64; 4];
    let mut shifted_bit = bit;
    for (index, &limb) in remainder.iter().enumerate() {
        low[index] = (limb << 1) | shifted_bit;
        shifted_bit = limb >> 63;
    }
    if compare_limbs(&low, &MODULUS) == core::cmp::Ordering::Less {
        low
    } else {
        let mut result = [0u64; 4];
        let mut borrow = Bit::Zero;
        for index in 0..4 {
            let difference =
                super::sub_with_borrow(LimbWidth::W64, low[index], MODULUS[index], borrow)
                    .expect("test mutant operands fit width 64");
            result[index] = difference.limb;
            borrow = difference.borrow_out;
        }
        result
    }
}

fn reducer_step_omitting_subtraction(remainder: &[u64; 4], bit: u64) -> [u64; 4] {
    let mut low = [0u64; 4];
    let mut carry = bit;
    for (index, &limb) in remainder.iter().enumerate() {
        low[index] = (limb << 1) | carry;
        carry = limb >> 63;
    }
    assert_eq!(carry, 0, "pinned omitted-subtraction witness fits 256 bits");
    low
}

fn schoolbook_product_truncating_carry(a: &[u64; 4], b: &[u64; 4]) -> [u64; 8] {
    let mut product = [0u64; 8];
    for (i, &a_limb) in a.iter().enumerate() {
        let mut carry = 0;
        for (j, &b_limb) in b.iter().enumerate() {
            let cell = multiply_accumulate(LimbWidth::W64, a_limb, b_limb, product[i + j], carry)
                .expect("test mutant operands fit width 64");
            product[i + j] = cell.lo;
            carry = cell.carry_out & 1;
        }
        product[i + 4] = carry;
    }
    product
}

#[test]
fn public_candidate_mutants_miss_the_pinned_witness_outputs() {
    let fixture = fixture();

    let high = witness(&fixture, "drop-high-product-limb");
    let a = words_from_witness(high, "a");
    let b = words_from_witness(high, "b");
    let expected = P256FieldElement {
        limbs: words(&decode_hex32(
            high["expected_result"]
                .as_str()
                .expect("expected field result"),
        )),
    };
    assert_eq!(
        P256FieldElement { limbs: a }.mul(&P256FieldElement { limbs: b }),
        expected
    );
    let mut product = schoolbook_product(&a, &b);
    product[4..].fill(0);
    let high_mutant = reduce_product(&product);
    assert_eq!(
        bytes(&high_mutant),
        decode_hex32(high["mutant_result"].as_str().unwrap())
    );
    assert_ne!(high_mutant, expected.limbs);

    let top = witness(&fixture, "lose-reducer-257th-bit");
    let a = words_from_witness(top, "a");
    let b = words_from_witness(top, "b");
    let product = schoolbook_product(&a, &b);
    let (reached, bit) = prefix_511(&product);
    assert_eq!(
        bytes(&reached),
        decode_hex32(top["reducer_r"].as_str().unwrap())
    );
    assert_eq!(bit, top["bit"].as_u64().unwrap());
    let top_mutant = reducer_step_losing_top_bit(&reached, bit);
    let top_expected = P256FieldElement { limbs: a }.mul(&P256FieldElement { limbs: b });
    assert_eq!(
        bytes(&top_mutant),
        decode_hex32(top["mutant_step_result"].as_str().unwrap())
    );
    assert_eq!(
        bytes(&top_expected.limbs),
        decode_hex32(top["expected_step_result"].as_str().unwrap())
    );
    assert_ne!(top_mutant, top_expected.limbs);

    let subtract = witness(&fixture, "omit-conditional-subtraction");
    let a = words_from_witness(subtract, "a");
    let b = words_from_witness(subtract, "b");
    let product = schoolbook_product(&a, &b);
    let (reached, bit) = prefix_511(&product);
    assert_eq!(
        bytes(&reached),
        decode_hex32(subtract["reducer_r"].as_str().unwrap())
    );
    assert_eq!(bit, subtract["bit"].as_u64().unwrap());
    let subtract_mutant = reducer_step_omitting_subtraction(&reached, bit);
    let subtract_expected = P256FieldElement { limbs: a }.mul(&P256FieldElement { limbs: b });
    assert_eq!(
        bytes(&subtract_mutant),
        decode_hex32(subtract["mutant_step_result"].as_str().unwrap())
    );
    assert_eq!(
        bytes(&subtract_expected.limbs),
        decode_hex32(subtract["expected_step_result"].as_str().unwrap())
    );
    assert_ne!(subtract_mutant, subtract_expected.limbs);

    let carry = witness(&fixture, "truncate-mac-carry-to-one-bit");
    let a = words_from_witness(carry, "a");
    let b = words_from_witness(carry, "b");
    let expected = P256FieldElement { limbs: a }.mul(&P256FieldElement { limbs: b });
    assert_eq!(
        bytes(&expected.limbs),
        decode_hex32(carry["expected_result"].as_str().unwrap())
    );
    let product = schoolbook_product_truncating_carry(&a, &b);
    let carry_mutant = reduce_product(&product);
    assert_eq!(
        bytes(&carry_mutant),
        decode_hex32(carry["mutant_result"].as_str().unwrap())
    );
    assert_ne!(carry_mutant, expected.limbs);
}

#[test]
fn equality_mutant_is_only_an_internal_reducer_step_control() {
    let fixture = fixture();
    let equality = witness(&fixture, "greater-equal-to-strict-greater");
    let remainder = words(&decode_hex32(
        equality["reducer_r"]
            .as_str()
            .expect("equality witness state"),
    ));
    let bit = equality["bit"].as_u64().expect("equality witness bit");
    let (actual, subtract) = reducer_step(&remainder, bit);
    assert!(subtract);
    assert_eq!(actual, [0; 4]);
    assert_eq!(
        bytes(&actual),
        decode_hex32(equality["expected_step_result"].as_str().unwrap())
    );
    assert_eq!(
        bytes(&MODULUS),
        decode_hex32(equality["mutant_step_result"].as_str().unwrap())
    );
    assert_ne!(actual, MODULUS);
}
