//! The F03b model oracle is independent Python. This test calls the public Rust
//! candidate and compares canonical stream digests to the F03b's pinned receipt
//! hashes, without storing every generated input/output row.

use coding_adventures_sha256::Sha256Hasher;
use serde_json::Value;
use tls_limb_arithmetic::{add_with_carry, sub_with_borrow, AddResult, Bit, LimbWidth, SubResult};

const CASES: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../specs/data/tls-fixed-width-limb-arithmetic/cases.json"
));

fn cases() -> Value {
    serde_json::from_str(CASES).expect("pinned F03b case file is valid JSON")
}

fn named_u64(value: &Value, field: &str) -> u64 {
    value
        .get(field)
        .and_then(Value::as_u64)
        .unwrap_or_else(|| panic!("{}.{field} is a u64", value["id"]))
}

fn bit(value: u64) -> Bit {
    match value {
        0 => Bit::Zero,
        1 => Bit::One,
        other => panic!("fixture bit must be 0 or 1, got {other}"),
    }
}

fn pinned_output_bit(case: &Value) -> u8 {
    let value = named_u64(case, "output_bit");
    let output = u8::try_from(value).expect("output bit fits u8");
    assert!(output <= 1, "{} output bit is zero or one", case["id"]);
    output
}

fn width(value: u64) -> LimbWidth {
    match value {
        4 => LimbWidth::W4,
        8 => LimbWidth::W8,
        32 => LimbWidth::W32,
        64 => LimbWidth::W64,
        other => panic!("unsupported fixture width {other}"),
    }
}

fn assert_exact_widths(rows: &[Value], expected: &[u64], field: &str) {
    let observed = rows
        .iter()
        .map(|row| named_u64(row, field))
        .collect::<Vec<_>>();
    assert_eq!(observed, expected, "fixture has exact ordered {field} set");
}

fn result_for(
    selected_width: LimbWidth,
    operation: &str,
    a: u64,
    b: u64,
    input_bit: u64,
) -> (u64, u8) {
    match operation {
        "add" => {
            let output: AddResult = add_with_carry(selected_width, a, b, bit(input_bit))
                .expect("generated add operands are in the selected width");
            (output.limb, output.carry_out.value())
        }
        "sub" => {
            let output: SubResult = sub_with_borrow(selected_width, a, b, bit(input_bit))
                .expect("generated subtract operands are in the selected width");
            (output.limb, output.borrow_out.value())
        }
        other => panic!("unknown F03b operation {other}"),
    }
}

fn update_receipt(
    hasher: &mut Sha256Hasher,
    selected_width: LimbWidth,
    operation: &str,
    a: u64,
    b: u64,
    input_bit: u64,
) {
    let (limb, output_bit) = result_for(selected_width, operation, a, b, input_bit);
    // This is the exact decimal row encoding pinned by the F03b Python oracle.
    let row = format!("{a},{b},{input_bit},{limb},{output_bit}\n");
    hasher.update(row.as_bytes());
}

fn exhaustive_digest(selected_width: LimbWidth, operation: &str) -> (u64, String) {
    // Only F03b's 4- and 8-bit sets are exhaustive; avoid a width-based shift
    // on 32/64-bit fixture values and make accidental domain expansion obvious.
    let end = match selected_width {
        LimbWidth::W4 => 1u64 << 4,
        LimbWidth::W8 => 1u64 << 8,
        _ => panic!("F03b exhaustive receipt only supports widths four and eight"),
    };
    let mut hasher = Sha256Hasher::new();
    let mut count = 0u64;
    for a in 0..end {
        for b in 0..end {
            for input_bit in 0..=1 {
                update_receipt(&mut hasher, selected_width, operation, a, b, input_bit);
                count += 1;
            }
        }
    }
    (count, hasher.hex_digest())
}

#[test]
fn public_api_replays_pinned_exhaustive_domains() {
    let fixture = cases();
    let domains = fixture["exhaustive_domains"]
        .as_array()
        .expect("fixture has exhaustive domains");
    assert_exact_widths(domains, &[4, 8], "width");

    for domain in domains {
        let bits = named_u64(domain, "width");
        let selected_width = width(bits);
        let expected_count = (1u64 << bits) * (1u64 << bits) * 2;
        for operation in ["add", "sub"] {
            let (count, digest) = exhaustive_digest(selected_width, operation);
            assert_eq!(count, expected_count, "{bits}-bit {operation} count");
            assert_eq!(
                named_u64(domain, &format!("{operation}_cases")),
                expected_count,
                "pinned {bits}-bit {operation} count"
            );
            assert_eq!(
                digest,
                domain["expected_sha256"][operation]
                    .as_str()
                    .expect("F03b has a pinned digest"),
                "{bits}-bit {operation} candidate rows match independent F03b oracle"
            );
        }
    }
}

fn boundary_digest(selected_width: LimbWidth, operation: &str, values: &[u64]) -> (u64, String) {
    let mut hasher = Sha256Hasher::new();
    let mut count = 0u64;
    for &a in values {
        for &b in values {
            for input_bit in 0..=1 {
                update_receipt(&mut hasher, selected_width, operation, a, b, input_bit);
                count += 1;
            }
        }
    }
    (count, hasher.hex_digest())
}

fn splitmix64_next(state: u64) -> (u64, u64) {
    // Match the documented F03b SplitMix64 generator exactly. Wrapping here is
    // part of this public test-vector generator, not the limb implementation.
    let state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut value = state;
    value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^= value >> 31;
    (state, value)
}

fn random_digest(
    selected_width: LimbWidth,
    operation: &str,
    seed: u64,
    count: u64,
) -> (u64, String) {
    let bits = selected_width.bits();
    let mask = if bits == 64 {
        u64::MAX
    } else {
        (1u64 << bits) - 1
    };
    let mut state = seed;
    let mut hasher = Sha256Hasher::new();
    for _ in 0..count {
        let a;
        let b;
        let bit_word;
        (state, a) = splitmix64_next(state);
        (state, b) = splitmix64_next(state);
        (state, bit_word) = splitmix64_next(state);
        update_receipt(
            &mut hasher,
            selected_width,
            operation,
            a & mask,
            b & mask,
            bit_word & 1,
        );
    }
    (count, hasher.hex_digest())
}

#[test]
fn public_api_replays_pinned_wider_boundary_and_seeded_samples() {
    let fixture = cases();
    let samples = fixture["wider_samples"]
        .as_array()
        .expect("fixture has wider samples");
    assert_exact_widths(samples, &[32, 64], "width");

    for sample in samples {
        let bits = named_u64(sample, "width");
        let selected_width = width(bits);
        let values = sample["boundary_values"]
            .as_array()
            .expect("boundary values are an array")
            .iter()
            .map(|value| value.as_u64().expect("boundary value is an exact u64"))
            .collect::<Vec<_>>();
        assert_eq!(values.len(), 8);
        let max_limb = if bits == 64 {
            u64::MAX
        } else {
            (1u64 << bits) - 1
        };
        assert!(values.iter().all(|value| *value <= max_limb));
        let boundary_count = (values.len() * values.len() * 2) as u64;
        assert_eq!(
            named_u64(sample, "boundary_cases_per_operation"),
            boundary_count
        );
        let random_count = named_u64(sample, "random_pairs_per_operation");
        assert_eq!(random_count, 256);
        let seed_text = sample["random_seed"]
            .as_str()
            .expect("seed is a hex string")
            .strip_prefix("0x")
            .expect("seed has a 0x prefix");
        let seed = u64::from_str_radix(seed_text, 16).expect("seed is a u64");

        for operation in ["add", "sub"] {
            let (count, digest) = boundary_digest(selected_width, operation, &values);
            assert_eq!(count, boundary_count);
            let key = format!("{operation}_boundary");
            assert_eq!(
                digest,
                sample["expected_sha256"][&key]
                    .as_str()
                    .expect("F03b pins each boundary digest"),
                "{bits}-bit {operation} boundary rows"
            );

            let operation_seed = seed ^ if operation == "add" { 0xAADD } else { 0x5B00 };
            let (count, digest) =
                random_digest(selected_width, operation, operation_seed, random_count);
            assert_eq!(count, 256);
            let key = format!("{operation}_random");
            assert_eq!(
                digest,
                sample["expected_sha256"][&key]
                    .as_str()
                    .expect("F03b pins each random digest"),
                "{bits}-bit {operation} seeded rows"
            );
        }
    }
}

fn compare_single(expected: (u64, u8), observed: (u64, u8)) -> Option<&'static str> {
    if expected.0 != observed.0 {
        Some("result")
    } else if expected.1 != observed.1 {
        Some("output_bit")
    } else {
        None
    }
}

fn compare_chain(expected: (&[u64], u8), observed: (&[u64], u8)) -> Option<String> {
    if expected.0.len() != observed.0.len() {
        return Some("result.length".to_owned());
    }
    for (index, (want, got)) in expected.0.iter().zip(observed.0).enumerate() {
        if want != got {
            return Some(format!("result.limb[{index}]"));
        }
    }
    if expected.1 != observed.1 {
        return Some("output_bit".to_owned());
    }
    None
}

fn values(case: &Value, field: &str) -> Vec<u64> {
    case[field]
        .as_array()
        .unwrap_or_else(|| panic!("{}.{field} is an array", case["id"]))
        .iter()
        .map(|value| value.as_u64().expect("limb is an exact u64"))
        .collect()
}

#[test]
fn public_api_matches_pinned_edges_and_chain_reconstruction() {
    let fixture = cases();
    let edges = fixture["edge_cases"].as_array().expect("edge cases array");
    for case in edges {
        let selected_width = width(named_u64(case, "width"));
        let expected = (named_u64(case, "result"), pinned_output_bit(case));
        let observed = result_for(
            selected_width,
            case["operation"].as_str().expect("operation string"),
            named_u64(case, "a"),
            named_u64(case, "b"),
            named_u64(case, "input_bit"),
        );
        assert_eq!(
            compare_single(expected, observed),
            None,
            "{} edge vector",
            case["id"]
        );
    }

    // serde_json::Number's u64 path must preserve the exact 64-bit boundary,
    // including this value above the binary64 exact-integer limit.
    let maximum = edges
        .iter()
        .find(|case| case["id"] == "sub-64-bit-boundary")
        .expect("pinned maximum-u64 edge exists");
    assert_eq!(named_u64(maximum, "b"), u64::MAX);

    let chains = fixture["chains"].as_array().expect("chain cases array");
    for case in chains {
        let selected_width = width(named_u64(case, "width"));
        let operation = case["operation"].as_str().expect("operation string");
        let a = values(case, "a");
        let b = values(case, "b");
        let expected = values(case, "result");
        assert_eq!(a.len(), b.len());
        assert_eq!(a.len(), expected.len());
        // These pinned vectors are two 4-bit limbs. Check the shape before
        // candidate replay or reconstruction.
        assert_eq!(selected_width, LimbWidth::W4);
        assert_eq!(a.len(), 2);
        let mut carry_or_borrow =
            u8::try_from(named_u64(case, "input_bit")).expect("pinned chain input bit fits u8");
        assert!(carry_or_borrow <= 1, "chain input is a bit");
        let mut observed = Vec::new();
        for (&left, &right) in a.iter().zip(&b) {
            let (limb, outgoing) = result_for(
                selected_width,
                operation,
                left,
                right,
                u64::from(carry_or_borrow),
            );
            observed.push(limb);
            carry_or_borrow = outgoing;
        }
        let expected_out = pinned_output_bit(case);
        assert_eq!(
            compare_chain((&expected, expected_out), (&observed, carry_or_borrow)),
            None,
            "{} chain outputs",
            case["id"]
        );

        // Keep the reconstruction bound explicit so fixture growth cannot
        // shift past the integer model's u128/i128 reconstruction domain.
        let base_bits = selected_width.bits() as usize;
        let reconstructed_bits = base_bits
            .checked_mul(a.len())
            .expect("chain bit count fits usize");
        assert!(
            reconstructed_bits < (i128::BITS - 1) as usize,
            "chain reconstruction fits signed i128"
        );
        let limb_value = |limbs: &[u64]| -> u128 {
            limbs
                .iter()
                .enumerate()
                .fold(0u128, |value, (index, limb)| {
                    value | (u128::from(*limb) << (base_bits * index))
                })
        };
        let a_value = limb_value(&a);
        let b_value = limb_value(&b);
        let result_value = limb_value(&observed);
        let final_radix = 1u128 << (base_bits * a.len());
        let input_bit = u128::from(named_u64(case, "input_bit"));
        if operation == "add" {
            assert_eq!(
                a_value + b_value + input_bit,
                result_value + u128::from(carry_or_borrow) * final_radix,
                "{} addition reconstructs full values",
                case["id"]
            );
        } else {
            assert_eq!(
                a_value as i128 - b_value as i128 - input_bit as i128,
                result_value as i128 - i128::from(carry_or_borrow) * final_radix as i128,
                "{} subtraction reconstructs full values",
                case["id"]
            );
        }
    }
}

#[test]
fn observed_mutations_fail_against_unchanged_pinned_outputs() {
    let fixture = cases();
    let edges = fixture["edge_cases"].as_array().expect("edge cases array");
    let add = edges
        .iter()
        .find(|case| case["id"] == "add-max-plus-one")
        .expect("pinned add carry edge exists");
    let add_width = width(named_u64(add, "width"));
    let add_expected = (named_u64(add, "result"), pinned_output_bit(add));
    let add_observed = result_for(
        add_width,
        "add",
        named_u64(add, "a"),
        named_u64(add, "b"),
        named_u64(add, "input_bit"),
    );
    assert_eq!(compare_single(add_expected, add_observed), None);
    assert_eq!(
        compare_single(add_expected, (add_observed.0, add_observed.1 ^ 1)),
        Some("output_bit")
    );
    let add_mask = match add_width {
        LimbWidth::W4 => 0x0F,
        LimbWidth::W8 => 0xFF,
        LimbWidth::W32 => u64::from(u32::MAX),
        LimbWidth::W64 => u64::MAX,
    };
    assert_eq!(
        compare_single(
            add_expected,
            ((add_observed.0 + 1) & add_mask, add_observed.1)
        ),
        Some("result")
    );

    let sub = edges
        .iter()
        .find(|case| case["id"] == "sub-minimum-negative-d")
        .expect("pinned subtract borrow edge exists");
    let sub_width = width(named_u64(sub, "width"));
    let sub_expected = (named_u64(sub, "result"), pinned_output_bit(sub));
    let sub_observed = result_for(
        sub_width,
        "sub",
        named_u64(sub, "a"),
        named_u64(sub, "b"),
        named_u64(sub, "input_bit"),
    );
    assert_eq!(compare_single(sub_expected, sub_observed), None);
    assert_eq!(
        compare_single(sub_expected, (sub_observed.0, sub_observed.1 ^ 1)),
        Some("output_bit")
    );
    let sub_mask = match sub_width {
        LimbWidth::W4 => 0x0F,
        LimbWidth::W8 => 0xFF,
        LimbWidth::W32 => u64::from(u32::MAX),
        LimbWidth::W64 => u64::MAX,
    };
    assert_eq!(
        compare_single(
            sub_expected,
            (sub_observed.0.wrapping_add(1) & sub_mask, sub_observed.1),
        ),
        Some("result")
    );

    let chains = fixture["chains"].as_array().expect("chain cases array");
    let order_case = chains
        .iter()
        .find(|case| case["id"] == "add-two-limb-order-control")
        .expect("pinned chain order control exists");
    let selected_width = width(named_u64(order_case, "width"));
    let a = values(order_case, "a");
    let b = values(order_case, "b");
    let expected = values(order_case, "result");
    let expected_bit = pinned_output_bit(order_case);
    let mut carry =
        u8::try_from(named_u64(order_case, "input_bit")).expect("pinned chain input bit fits u8");
    assert!(carry <= 1);
    let mut observed = Vec::new();
    for (&left, &right) in a.iter().zip(&b) {
        let (limb, next) = result_for(selected_width, "add", left, right, u64::from(carry));
        observed.push(limb);
        carry = next;
    }
    assert_eq!(
        compare_chain((&expected, expected_bit), (&observed, carry)),
        None
    );
    let reversed = observed.iter().copied().rev().collect::<Vec<_>>();
    assert_eq!(
        compare_chain((&expected, expected_bit), (&reversed, carry)),
        Some("result.limb[0]".to_owned())
    );
}
