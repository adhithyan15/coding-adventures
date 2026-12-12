use serde_json::Value;
use tls13_hkdf_label::{HkdfLabel, HkdfLabelError};

const CORPUS: &str = include_str!("fixtures/cases.json");
const SENTINEL: u8 = 0xA5;

#[derive(Debug, PartialEq, Eq)]
enum ComparisonFailure {
    Length {
        actual: usize,
        expected: usize,
    },
    Byte {
        offset: usize,
        actual: u8,
        expected: u8,
    },
}

fn compare_output(actual: &[u8], expected: &[u8]) -> Result<(), ComparisonFailure> {
    if actual.len() != expected.len() {
        return Err(ComparisonFailure::Length {
            actual: actual.len(),
            expected: expected.len(),
        });
    }
    for (offset, (&actual, &expected)) in actual.iter().zip(expected).enumerate() {
        if actual != expected {
            return Err(ComparisonFailure::Byte {
                offset,
                actual,
                expected,
            });
        }
    }
    Ok(())
}

fn assert_byte_mutation_detected(name: &str, actual: &[u8], expected: &[u8], offset: usize) {
    let mut mutated = actual.to_vec();
    mutated[offset] ^= 1;
    assert_eq!(
        compare_output(&mutated, expected),
        Err(ComparisonFailure::Byte {
            offset,
            actual: mutated[offset],
            expected: expected[offset],
        }),
        "{name} mutation"
    );
}

fn corpus() -> Value {
    serde_json::from_str(CORPUS).expect("versioned HkdfLabel JSON corpus parses")
}

fn bytes_from_hex(value: &Value, name: &str) -> Vec<u8> {
    let encoded = value
        .as_str()
        .unwrap_or_else(|| panic!("{name} is a hex string"));
    assert_eq!(encoded.len() % 2, 0, "{name} has whole bytes");
    let (pairs, remainder) = encoded.as_bytes().as_chunks::<2>();
    assert!(remainder.is_empty(), "{name} has whole bytes");
    pairs
        .iter()
        .map(|pair| {
            let pair = std::str::from_utf8(pair).expect("hex is ASCII");
            u8::from_str_radix(pair, 16).expect("fixture contains valid lowercase hex")
        })
        .collect()
}

fn u16_field(case: &Value, name: &str) -> u16 {
    u16::try_from(
        case.get(name)
            .and_then(Value::as_u64)
            .unwrap_or_else(|| panic!("{} has {name}", case["id"])),
    )
    .unwrap_or_else(|_| panic!("{} {name} fits u16", case["id"]))
}

fn named_cases<'a>(corpus: &'a Value, name: &str) -> &'a [Value] {
    corpus
        .get(name)
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("corpus has {name} array"))
}

fn case_id(case: &Value) -> &str {
    case.get("id")
        .and_then(Value::as_str)
        .expect("case has an id")
}

fn expected_error(case: &Value) -> HkdfLabelError {
    match case
        .get("expected_error")
        .and_then(Value::as_str)
        .expect("invalid case has a stable error category")
    {
        "EmptyLabel" => HkdfLabelError::EmptyLabel,
        "LabelTooLong" => HkdfLabelError::LabelTooLong,
        "ContextTooLong" => HkdfLabelError::ContextTooLong,
        other => panic!("unknown expected error category: {other}"),
    }
}

fn valid_case_by_id<'a>(corpus: &'a Value, id: &str) -> &'a Value {
    named_cases(corpus, "valid_cases")
        .iter()
        .find(|case| case_id(case) == id)
        .unwrap_or_else(|| panic!("missing valid case {id}"))
}

fn encode_subject(case: &Value, output: &mut [u8]) -> Result<Vec<u8>, HkdfLabelError> {
    let output_length = u16_field(case, "output_length");
    let label = bytes_from_hex(&case["label_hex"], "label_hex");
    let context = bytes_from_hex(&case["context_hex"], "context_hex");
    let framed = HkdfLabel::new(output_length, &label, &context)
        .unwrap_or_else(|error| panic!("{} constructor: {error}", case_id(case)));
    assert_eq!(
        framed.output_length(),
        output_length,
        "{} length accessor",
        case_id(case)
    );
    assert_eq!(framed.label(), label, "{} label accessor", case_id(case));
    assert_eq!(
        framed.context(),
        context,
        "{} context accessor",
        case_id(case)
    );
    let encoded_len = framed.encoded_len();
    let expected_len = case["expected_hex"]
        .as_str()
        .unwrap_or_else(|| panic!("{} expected_hex", case_id(case)))
        .len()
        / 2;
    assert_eq!(encoded_len, expected_len, "{} encoded_len", case_id(case));
    Ok(framed.encode(output)?.to_vec())
}

fn assert_valid_case(case: &Value) {
    let expected = bytes_from_hex(&case["expected_hex"], "expected_hex");
    let mut excess = vec![SENTINEL; expected.len() + 4];
    let encoded = encode_subject(case, &mut excess)
        .unwrap_or_else(|error| panic!("{} encoding: {error}", case_id(case)));
    assert_eq!(
        encoded.len(),
        expected.len(),
        "{} returned length",
        case_id(case)
    );
    assert_eq!(
        compare_output(&encoded, &expected),
        Ok(()),
        "{} expected bytes",
        case_id(case)
    );
    assert_eq!(
        compare_output(&excess[..expected.len()], &expected),
        Ok(()),
        "{} actual buffer prefix",
        case_id(case)
    );
    assert_eq!(
        &excess[expected.len()..],
        &[SENTINEL; 4],
        "{} excess tail",
        case_id(case)
    );

    let mut exact = vec![SENTINEL; expected.len()];
    let exact_result = encode_subject(case, &mut exact)
        .unwrap_or_else(|error| panic!("{} exact-capacity encoding: {error}", case_id(case)));
    assert_eq!(
        compare_output(&exact_result, &expected),
        Ok(()),
        "{} exact capacity",
        case_id(case)
    );
    assert_eq!(
        compare_output(&exact, &expected),
        Ok(()),
        "{} exact output",
        case_id(case)
    );

    let mut short = vec![SENTINEL; expected.len() - 1];
    let before = short.clone();
    assert_eq!(
        encode_subject(case, &mut short),
        Err(HkdfLabelError::OutputTooSmall),
        "{} short-buffer category",
        case_id(case)
    );
    assert_eq!(short, before, "{} short-buffer atomicity", case_id(case));
}

#[test]
fn corpus_metadata_pins_the_normative_source() {
    let corpus = corpus();
    assert_eq!(corpus["schema"], "tls13-hkdf-label-corpus-v1");
    assert_eq!(corpus["normative_baseline"], "RFC 9846 §7.1");
    assert_eq!(corpus["valid_cases"].as_array().unwrap().len(), 6);
    assert_eq!(corpus["invalid_cases"].as_array().unwrap().len(), 5);
    for case in named_cases(&corpus, "valid_cases")
        .iter()
        .chain(named_cases(&corpus, "invalid_cases"))
    {
        assert_eq!(
            case["provenance"]["rfc"],
            "RFC 9846",
            "{} provenance",
            case_id(case)
        );
        assert_eq!(
            case["provenance"]["section"],
            "7.1",
            "{} provenance",
            case_id(case)
        );
    }
}

#[test]
fn public_encoder_matches_every_independently_derived_valid_case() {
    let corpus = corpus();
    for case in named_cases(&corpus, "valid_cases") {
        assert_valid_case(case);
    }
}

#[test]
fn public_constructor_returns_the_expected_stable_error_category() {
    let corpus = corpus();
    for case in named_cases(&corpus, "invalid_cases") {
        let label = bytes_from_hex(&case["label_hex"], "label_hex");
        let context = bytes_from_hex(&case["context_hex"], "context_hex");
        let error = HkdfLabel::new(u16_field(case, "output_length"), &label, &context)
            .expect_err("invalid corpus input must be rejected");
        assert_eq!(error, expected_error(case), "{} category", case_id(case));
    }
}

#[test]
fn observable_corpus_comparator_rejects_field_mutations_at_their_offsets() {
    let corpus = corpus();
    let case = valid_case_by_id(&corpus, "asymmetric-u16-and-two-context-bytes");
    let expected = bytes_from_hex(&case["expected_hex"], "expected_hex");
    let mut actual = vec![SENTINEL; expected.len()];
    encode_subject(case, &mut actual).expect("control case invokes the public encoder");

    let mut wrong_endian = actual.clone();
    wrong_endian.swap(0, 1);
    assert_eq!(
        compare_output(&wrong_endian, &expected),
        Err(ComparisonFailure::Byte {
            offset: 0,
            actual: 0x34,
            expected: 0x12
        }),
        "0x1234 byte-order mutation"
    );

    let label_offset = 9;
    let label = bytes_from_hex(&case["label_hex"], "label_hex");
    let context_length_offset = label_offset + label.len();
    let context_offset = context_length_offset + 1;
    for (name, offset) in [
        ("prefixed-label length", 2),
        ("namespace prefix", 3),
        ("caller label", label_offset),
        ("context length", context_length_offset),
        ("context payload", context_offset),
    ] {
        assert_byte_mutation_detected(name, &actual, &expected, offset);
    }

    let mut truncated = actual.clone();
    truncated.pop();
    assert_eq!(
        compare_output(&truncated, &expected),
        Err(ComparisonFailure::Length {
            actual: expected.len() - 1,
            expected: expected.len()
        }),
        "truncation mutation"
    );

    let mut extended = actual.clone();
    extended.push(0);
    assert_eq!(
        compare_output(&extended, &expected),
        Err(ComparisonFailure::Length {
            actual: expected.len() + 1,
            expected: expected.len()
        }),
        "extension mutation"
    );
}
