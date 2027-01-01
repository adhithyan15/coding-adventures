//! Inputs chosen to break things.

use print_media::{parse_pwg_name, Hmm, MediaError, MediaName};

#[test]
fn hostile_names() {
    use MediaError::*;
    let long = "a".repeat(65);
    assert_eq!(MediaName::new(&long), Err(BadName));
    assert!(MediaName::new(&long[1..]).is_ok());
    for bad in ["", "A4", "a b", "a/b", "é"] {
        assert_eq!(MediaName::new(bad), Err(BadName));
    }
    let cases = [
        ("", BadName),
        ("iso_a4_1e999x1mm", BadPwgName),
        ("iso_a4_210x297", BadPwgName),
        ("iso_a4_210x297cm", BadPwgName),
        ("iso_a4_x297mm", BadPwgName),
        ("iso_a4_210xmm", BadPwgName),
        ("iso_a4_.5x1mm", BadPwgName),
        ("iso_a4_1.x1mm", BadPwgName),
        ("iso_a4_1.0000001x1mm", BadPwgName),
        ("iso_a4_1.2.3x1mm", BadPwgName),
        ("iso_a4_-1x1mm", BadPwgName),
        ("iso_a4_1x1x1mm", BadPwgName),
        ("a4_210x297mm", BadPwgName),
        ("_a4_210x297mm", BadPwgName),
        ("iso__210x297mm", BadPwgName),
        ("210x297mm", BadPwgName),
        ("iso_a4_0x1mm", ZeroSize),
        ("iso_a4_0.000001x1mm", ZeroSize),
        ("iso_a4_100001x1mm", TooLarge),
        ("a_b_99999999999999999999999999x1mm", TooLarge),
        ("a_b_999999999999999999.999999x1in", TooLarge),
    ];
    for (name, error) in cases {
        assert_eq!(parse_pwg_name(name), Err(error), "{name}");
    }
    let (_, w, l) = parse_pwg_name("a_b_100000x0.005mm").unwrap();
    assert_eq!((w, l), (Hmm::MAX, Hmm(1)));
}

#[test]
fn errors_say_what_happened() {
    use MediaError::*;
    let all = [
        ZeroDpi,
        ZeroSize,
        TooLarge,
        MarginsExceedSize,
        BadLengthRange,
        BadRadius,
        BadGap,
        BadSafeArea,
        FormMismatch,
        BadName,
        BadPwgName,
        OutsideMedium,
    ];
    for e in all {
        assert!(!e.to_string().is_empty());
    }
}

/// A name that begins like a hidden file, a parent directory or an option.
#[test]
fn a_name_cannot_begin_with_a_dot_or_a_dash() {
    for bad in [".", "..", "-", "-x", ".hidden", "-rf"] {
        assert_eq!(MediaName::new(bad), Err(MediaError::BadName), "{bad}");
    }
    assert_eq!(
        parse_pwg_name("-a_b_1x1mm").err(),
        Some(MediaError::BadName)
    );
    for good in ["a.", "a-", "_", "a..b"] {
        assert!(MediaName::new(good).is_ok(), "{good}");
    }
}
