//! Replay the independent F03e2 corpus through the public multiplication API.
use coding_adventures_sha256::Sha256Hasher;
use serde_json::Value;
use tls_limb_arithmetic::{
    multiply_accumulate, wide_mul, LimbWidth, MultiplyAccumulateError, MultiplyAccumulateResult,
    Operand, WideProduct,
};

const CASES: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../specs/data/tls-fixed-width-limb-multiply/cases.json"
));

fn fixture() -> Value {
    serde_json::from_str(CASES).expect("pinned F03e2 fixture is valid JSON")
}

fn width(bits: u64) -> LimbWidth {
    match bits {
        4 => LimbWidth::W4,
        8 => LimbWidth::W8,
        32 => LimbWidth::W32,
        64 => LimbWidth::W64,
        other => panic!("unsupported fixture width {other}"),
    }
}

fn decimal(row: &Value, field: &str) -> u64 {
    row[field]
        .as_str()
        .unwrap_or_else(|| panic!("{}.{field} is a decimal string", row["id"]))
        .parse()
        .unwrap_or_else(|_| panic!("{}.{field} is a u64", row["id"]))
}

fn parse_seed(value: &Value) -> u64 {
    u64::from_str_radix(
        value
            .as_str()
            .expect("seed is a string")
            .strip_prefix("0x")
            .expect("seed has prefix"),
        16,
    )
    .expect("seed fits u64")
}

fn splitmix64_next(state: u64) -> (u64, u64) {
    let state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut value = state;
    value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^= value >> 31;
    (state, value)
}

fn maximum(bits: u64) -> u64 {
    if bits == 64 {
        u64::MAX
    } else {
        (1u64 << bits) - 1
    }
}

fn boundary_values(bits: u64) -> [u64; 16] {
    let base = 1u128 << bits;
    let values = [
        0,
        1,
        2,
        3,
        base / 4 - 1,
        base / 4,
        base / 4 + 1,
        base / 2 - 1,
        base / 2,
        base / 2 + 1,
        3 * base / 4 - 1,
        3 * base / 4,
        3 * base / 4 + 1,
        base - 3,
        base - 2,
        base - 1,
    ];
    values.map(|value| u64::try_from(value).expect("boundary value fits u64"))
}

fn observed(operation: &str, bits: u64, row: [u64; 4]) -> (u64, u64) {
    let selected = width(bits);
    match operation {
        "wide_product" => {
            let out: WideProduct = wide_mul(selected, row[0], row[1]).expect("valid product row");
            (out.lo, out.hi)
        }
        "multiply_accumulate" => {
            let out: MultiplyAccumulateResult =
                multiply_accumulate(selected, row[0], row[1], row[2], row[3])
                    .expect("valid MAC row");
            (out.lo, out.carry_out)
        }
        other => panic!("unknown operation {other}"),
    }
}

fn feed(
    input: &mut Sha256Hasher,
    output: &mut Sha256Hasher,
    operation: &str,
    bits: u64,
    row: [u64; 4],
) {
    let (a, b, addend, carry) = (row[0], row[1], row[2], row[3]);
    let (addend_text, carry_text) = if operation == "wide_product" {
        ("-".to_owned(), "-".to_owned())
    } else {
        (addend.to_string(), carry.to_string())
    };
    input.update(format!("{operation}|{bits}|{a}|{b}|{addend_text}|{carry_text}\n").as_bytes());
    let (lo, hi) = observed(operation, bits, row);
    output.update(format!("{operation}|{bits}|{lo}|{hi}\n").as_bytes());
}

fn verify_receipt(
    operation: &str,
    bits: u64,
    rows: impl IntoIterator<Item = [u64; 4]>,
    expected: &Value,
) {
    let mut input = Sha256Hasher::new();
    let mut output = Sha256Hasher::new();
    let mut count = 0u64;
    for row in rows {
        feed(&mut input, &mut output, operation, bits, row);
        count += 1;
    }
    assert_eq!(
        count,
        expected["count"].as_u64().expect("receipt count"),
        "{operation}/{bits} count"
    );
    assert_eq!(
        input.hex_digest(),
        expected["input_sha256"].as_str().expect("input digest"),
        "{operation}/{bits} inputs"
    );
    assert_eq!(
        output.hex_digest(),
        expected["output_sha256"].as_str().expect("output digest"),
        "{operation}/{bits} outputs"
    );
}

fn product_rows(bits: u64, generator: &Value) -> Vec<[u64; 4]> {
    if bits == 4 || bits == 8 {
        let base = 1u64 << bits;
        return (0..base)
            .flat_map(|a| (0..base).map(move |b| [a, b, 0, 0]))
            .collect();
    }
    let values = boundary_values(bits);
    let mut rows = (0..256)
        .map(|i| [values[i % 16], values[i / 16], 0, 0])
        .collect::<Vec<_>>();
    let seed = parse_seed(&generator["seeds"][bits.to_string()]);
    let mut state = seed;
    for _ in 0..generator["random_count"].as_u64().expect("sample count") {
        let (a, b);
        (state, a) = splitmix64_next(state);
        (state, b) = splitmix64_next(state);
        let mask = maximum(bits);
        rows.push([a & mask, b & mask, 0, 0]);
    }
    rows
}

fn mac_rows(bits: u64, generator: &Value) -> Vec<[u64; 4]> {
    if bits == 4 {
        let base = 16;
        return (0..base)
            .flat_map(|a| {
                (0..base).flat_map(move |b| {
                    (0..base).flat_map(move |c| (0..base).map(move |d| [a, b, c, d]))
                })
            })
            .collect();
    }
    let mut rows = Vec::new();
    if bits == 8 {
        let values = [0, 1, 254, 255];
        for &a in &values {
            for &b in &values {
                for &c in &values {
                    for &d in &values {
                        rows.push([a, b, c, d]);
                    }
                }
            }
        }
    } else {
        let values = boundary_values(bits);
        for i in 0..256usize {
            let b_index = i / 16;
            rows.push([
                values[i % 16],
                values[b_index],
                values[(5 * i + b_index) % 16],
                values[(7 * i + 3 * b_index) % 16],
            ]);
        }
    }
    let seed = parse_seed(&generator["seeds"][bits.to_string()]);
    let mut state = seed;
    let mask = maximum(bits);
    for _ in 0..generator["random_count"].as_u64().expect("sample count") {
        let (a, b, c, d);
        (state, a) = splitmix64_next(state);
        (state, b) = splitmix64_next(state);
        (state, c) = splitmix64_next(state);
        (state, d) = splitmix64_next(state);
        rows.push([a & mask, b & mask, c & mask, d & mask]);
    }
    rows
}

#[test]
fn public_operations_replay_every_pinned_f03e2_receipt() {
    let data = fixture();
    assert_eq!(data["widths"], serde_json::json!(["4", "8", "32", "64"]));
    let receipts = data["receipts"].as_array().expect("receipt list");
    assert_eq!(receipts.len(), 8);
    let expected_keys = [
        ("wide_product", "4"),
        ("wide_product", "8"),
        ("wide_product", "32"),
        ("wide_product", "64"),
        ("multiply_accumulate", "4"),
        ("multiply_accumulate", "8"),
        ("multiply_accumulate", "32"),
        ("multiply_accumulate", "64"),
    ];
    let observed_keys = receipts
        .iter()
        .map(|row| {
            (
                row["operation"].as_str().expect("operation"),
                row["width"].as_str().expect("width"),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        observed_keys, expected_keys,
        "receipt keys and order are exact"
    );
    let wide = &data["generators"]["wide_product"];
    let mac = &data["generators"]["multiply_accumulate"];
    assert_eq!(wide["boundary_count"], 256);
    assert_eq!(wide["random_count"], 4096);
    assert_eq!(mac["boundary_count"], 256);
    assert_eq!(mac["random_count"], 4096);
    assert_eq!(wide["exhaustive_widths"], serde_json::json!(["4", "8"]));
    assert_eq!(wide["sampled_widths"], serde_json::json!(["32", "64"]));
    assert_eq!(mac["exhaustive_widths"], serde_json::json!(["4"]));
    assert_eq!(mac["edge_cartesian_widths"], serde_json::json!(["8"]));
    assert_eq!(mac["sampled_widths"], serde_json::json!(["8", "32", "64"]));
    for receipt in receipts {
        let operation = receipt["operation"].as_str().expect("operation");
        let bits: u64 = receipt["width"]
            .as_str()
            .expect("width")
            .parse()
            .expect("width value");
        let rows = if operation == "wide_product" {
            product_rows(bits, wide)
        } else {
            mac_rows(bits, mac)
        };
        verify_receipt(operation, bits, rows, receipt);
    }
}

fn compare(expected: (u64, u64), observed: (u64, u64)) -> Option<&'static str> {
    if expected.0 != observed.0 {
        Some("lo")
    } else if expected.1 != observed.1 {
        Some("hi_or_carry_out")
    } else {
        None
    }
}

#[test]
fn edge_invalid_and_mutated_outputs_use_pinned_fixture_expectations() {
    let data = fixture();
    let edges = data["edge_vectors"].as_array().expect("edges");
    for edge in edges {
        let id = edge["id"].as_str().expect("edge id");
        let op = edge["operation"].as_str().expect("operation");
        let bits: u64 = edge["width"]
            .as_str()
            .expect("width")
            .parse()
            .expect("width value");
        let row = [
            decimal(edge, "a"),
            decimal(edge, "b"),
            edge.get("addend")
                .map(|_| decimal(edge, "addend"))
                .unwrap_or(0),
            edge.get("carry_in")
                .map(|_| decimal(edge, "carry_in"))
                .unwrap_or(0),
        ];
        let expected = (decimal(edge, "lo"), decimal(edge, "hi_or_carry_out"));
        let actual = observed(op, bits, row);
        assert_eq!(compare(expected, actual), None, "{id}");
    }

    // u64 represents B for widths below 64; no u64 value can be outside W64.
    for bits in [4, 8, 32] {
        let selected = width(bits);
        let invalid = 1u64 << bits;
        assert_eq!(
            wide_mul(selected, invalid, 0).unwrap_err().to_string(),
            format!("operand a is outside the {bits}-bit limb domain")
        );
        assert_eq!(
            wide_mul(selected, 0, invalid).unwrap_err().to_string(),
            format!("operand b is outside the {bits}-bit limb domain")
        );
        let invalid_a = multiply_accumulate(selected, invalid, 0, 0, 0).unwrap_err();
        assert_eq!(
            invalid_a,
            MultiplyAccumulateError::OperandOutOfRange {
                operand: Operand::A,
                width: selected
            }
        );
        assert_eq!(
            invalid_a.to_string(),
            format!("operand a is outside the {bits}-bit limb domain")
        );
        let invalid_b = multiply_accumulate(selected, 0, invalid, 0, 0).unwrap_err();
        assert_eq!(
            invalid_b,
            MultiplyAccumulateError::OperandOutOfRange {
                operand: Operand::B,
                width: selected
            }
        );
        assert_eq!(
            invalid_b.to_string(),
            format!("operand b is outside the {bits}-bit limb domain")
        );
        let invalid_addend = multiply_accumulate(selected, 0, 0, invalid, 0).unwrap_err();
        assert_eq!(
            invalid_addend,
            MultiplyAccumulateError::AddendOutOfRange { width: selected }
        );
        assert_eq!(
            invalid_addend.to_string(),
            format!("addend is outside the {bits}-bit limb domain")
        );
        let invalid_carry = multiply_accumulate(selected, 0, 0, 0, invalid).unwrap_err();
        assert_eq!(
            invalid_carry,
            MultiplyAccumulateError::CarryInOutOfRange { width: selected }
        );
        assert_eq!(
            invalid_carry.to_string(),
            format!("carry_in is outside the {bits}-bit limb domain")
        );
    }
    assert_eq!(
        multiply_accumulate(LimbWidth::W4, 16, 16, 16, 16),
        Err(MultiplyAccumulateError::OperandOutOfRange {
            operand: Operand::A,
            width: LimbWidth::W4,
        }),
        "multiplicands are checked before the MAC-only fields"
    );
    assert_eq!(
        multiply_accumulate(LimbWidth::W4, 0, 0, 16, 16),
        Err(MultiplyAccumulateError::AddendOutOfRange {
            width: LimbWidth::W4,
        }),
        "addend is checked before carry_in"
    );

    let wide_case = edges
        .iter()
        .find(|row| row["id"] == "wide-all-max")
        .expect("wide mutation witness");
    let bits = 4;
    let row = [decimal(wide_case, "a"), decimal(wide_case, "b"), 0, 0];
    let expected = (
        decimal(wide_case, "lo"),
        decimal(wide_case, "hi_or_carry_out"),
    );
    let actual = observed("wide_product", bits, row);
    assert_eq!(compare(expected, (actual.1, actual.0)), Some("lo"));

    let add_case = edges
        .iter()
        .find(|row| row["id"] == "mac-addend-only")
        .expect("addend witness");
    let bits = 4;
    let row = [
        decimal(add_case, "a"),
        decimal(add_case, "b"),
        decimal(add_case, "addend"),
        decimal(add_case, "carry_in"),
    ];
    let expected = (
        decimal(add_case, "lo"),
        decimal(add_case, "hi_or_carry_out"),
    );
    let actual = observed("multiply_accumulate", bits, row);
    let omitted =
        multiply_accumulate(width(bits), row[0], row[1], 0, row[3]).expect("mutant result");
    assert_eq!(
        compare(expected, (omitted.lo, omitted.carry_out)),
        Some("lo")
    );
    assert_eq!(compare(expected, actual), None);

    let carry_case = edges
        .iter()
        .find(|row| row["id"] == "mac-full-carry-only")
        .expect("carry witness");
    let row = [
        decimal(carry_case, "a"),
        decimal(carry_case, "b"),
        decimal(carry_case, "addend"),
        decimal(carry_case, "carry_in"),
    ];
    let expected = (
        decimal(carry_case, "lo"),
        decimal(carry_case, "hi_or_carry_out"),
    );
    let actual = observed("multiply_accumulate", bits, row);
    let truncated = multiply_accumulate(width(bits), row[0], row[1], row[2], row[3] & 1)
        .expect("mutant result");
    assert_eq!(
        compare(expected, (truncated.lo, truncated.carry_out)),
        Some("lo")
    );
    assert_eq!(compare(expected, actual), None);
}
