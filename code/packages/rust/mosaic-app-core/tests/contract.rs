//! The crate against its contract,
//! `code/specs/contracts/mosaic-app-seam/mosaic-app-seam.warrant`.
//!
//! No generator compiles that file's blocks yet, so this test reads it and
//! holds the parts that are plain data: the error list in order, the caps and
//! the name rule.

use mosaic_app_core::{is_name, Limits, SeamError, MAX_NAME_BYTES};
use std::path::PathBuf;

fn contract() -> String {
    let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for _ in 0..3 {
        path.pop();
    }
    for part in [
        "specs",
        "contracts",
        "mosaic-app-seam",
        "mosaic-app-seam.warrant",
    ] {
        path.push(part);
    }
    std::fs::read_to_string(path)
        .expect("the contract is in the repository")
        .replace("\r\n", "\n")
}

#[test]
fn the_error_list_is_the_contracts_in_order() {
    use SeamError::*;
    let crate_errors = [
        TooLarge,
        NotUtf8,
        Truncated,
        Malformed,
        TooDeep,
        TooManyValues,
        TooMuchText,
        DuplicateKey,
        NotAnObject,
        MissingMember,
        UnknownMember,
        WrongType,
        BadName,
        BadNumber,
        UnknownEvent,
        Rejected(""),
        Unsupported,
    ];
    // `TooManyValues` -> `TOO_MANY_VALUES`; `NotUtf8` -> `NOT_UTF8`.
    let spelled: Vec<String> = crate_errors
        .iter()
        .map(|error| {
            let debug = format!("{error:?}");
            let name = debug.split('(').next().unwrap_or_default();
            let mut upper = String::new();
            for (index, c) in name.chars().enumerate() {
                if index > 0 && c.is_ascii_uppercase() {
                    upper.push('_');
                }
                upper.push(c.to_ascii_uppercase());
            }
            upper
        })
        .collect();
    let expected = format!("error SeamError = {}\n", spelled.join(" | "));
    assert!(contract().contains(&expected), "{expected}");
}

#[test]
fn the_caps_are_the_contracts() {
    let text = contract();
    for (model, number) in [
        ("max_name_bytes", MAX_NAME_BYTES),
        ("max_event_bytes", Limits::EVENT.max_bytes),
        ("max_event_depth", Limits::EVENT.max_depth),
        ("max_slots_bytes", Limits::SLOTS.max_bytes),
        ("max_slots_depth", Limits::SLOTS.max_depth),
    ] {
        let line = format!("model {model}() -> Nat = {number}\n");
        assert!(text.contains(&line), "{line}");
    }
    for row in [
        ("values", Limits::EVENT.max_values, Limits::SLOTS.max_values),
        (
            "text bytes",
            Limits::EVENT.max_text_bytes,
            Limits::SLOTS.max_text_bytes,
        ),
    ] {
        let found = text.lines().any(|line| {
            let words: Vec<&str> = line.trim_start_matches('-').split_whitespace().collect();
            let label: Vec<&str> = row.0.split(' ').collect();
            words.len() > label.len() + 1
                && words[..label.len()] == label[..]
                && words[label.len()] == row.1.to_string()
                && words[label.len() + 1] == row.2.to_string()
        });
        assert!(found, "no contract row for {}", row.0);
    }
}

#[test]
fn the_name_rule_matches_the_contract_for_every_byte() {
    for byte in 0..=127_u8 {
        let first = byte.is_ascii_alphabetic();
        let rest = byte.is_ascii_alphanumeric() || byte == 45 || byte == 95;
        let one = (byte as char).to_string();
        assert_eq!(is_name(&one), first, "first byte {byte}");
        assert_eq!(is_name(&format!("a{one}")), rest, "later byte {byte}");
    }
    assert!(!is_name("é"));
    assert!(is_name(&"a".repeat(MAX_NAME_BYTES)));
    assert!(!is_name(&"a".repeat(MAX_NAME_BYTES + 1)));
}
