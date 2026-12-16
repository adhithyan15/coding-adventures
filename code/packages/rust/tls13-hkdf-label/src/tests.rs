use super::*;
use coding_adventures_hkdf::{hkdf_extract_fixed, FixedHkdfHash};

fn decode_hex(value: &str) -> Vec<u8> {
    (0..value.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&value[index..index + 2], 16).unwrap())
        .collect()
}

#[test]
fn encodes_traffic_key_and_iv_labels_exactly() {
    let key = HkdfLabel::new(16, b"key", b"").unwrap();
    let iv = HkdfLabel::new(12, b"iv", b"").unwrap();
    let mut key_output = [0u8; 13];
    let mut iv_output = [0u8; 12];

    assert_eq!(
        key.encode(&mut key_output).unwrap(),
        b"\x00\x10\x09tls13 key\x00"
    );
    assert_eq!(
        iv.encode(&mut iv_output).unwrap(),
        b"\x00\x0c\x08tls13 iv\x00"
    );
}

#[test]
fn retains_public_inputs_and_all_uint16_output_lengths() {
    let context = [0xAA, 0x55];
    let zero = HkdfLabel::new(0, b"derived", &context).unwrap();
    let maximum = HkdfLabel::new(u16::MAX, b"derived", &context).unwrap();

    assert_eq!(zero.output_length(), 0);
    assert_eq!(maximum.output_length(), u16::MAX);
    assert_eq!(zero.label(), b"derived");
    assert_eq!(zero.context(), context);
}

#[test]
fn accepts_maximum_label_and_context_bounds() {
    let label = [b'l'; MAX_LABEL_LENGTH];
    let context = [b'c'; MAX_CONTEXT_LENGTH];
    let framed = HkdfLabel::new(u16::MAX, &label, &context).unwrap();
    let mut output = [0u8; MAX_ENCODED_LENGTH];
    let encoded = framed.encode(&mut output).unwrap();

    assert_eq!(framed.encoded_len(), MAX_ENCODED_LENGTH);
    assert_eq!(encoded.len(), MAX_ENCODED_LENGTH);
    assert_eq!(&encoded[..3], b"\xff\xff\xff");
    assert_eq!(&encoded[3..9], TLS13_LABEL_PREFIX);
    assert_eq!(encoded[9 + MAX_LABEL_LENGTH], u8::MAX);
    assert_eq!(&encoded[10 + MAX_LABEL_LENGTH..], &context);
}

#[test]
fn rejects_empty_and_oversized_inputs() {
    let long_label = [0u8; MAX_LABEL_LENGTH + 1];
    let long_context = [0u8; MAX_CONTEXT_LENGTH + 1];

    assert_eq!(
        HkdfLabel::new(16, b"", b"").unwrap_err(),
        HkdfLabelError::EmptyLabel
    );
    assert_eq!(
        HkdfLabel::new(16, &long_label, b"").unwrap_err(),
        HkdfLabelError::LabelTooLong
    );
    assert_eq!(
        HkdfLabel::new(16, b"key", &long_context).unwrap_err(),
        HkdfLabelError::ContextTooLong
    );
}

#[test]
fn short_output_fails_before_mutation() {
    let framed = HkdfLabel::new(16, b"key", b"").unwrap();
    let mut output = [0xA5; 12];

    assert_eq!(
        framed.encode(&mut output).unwrap_err(),
        HkdfLabelError::OutputTooSmall
    );
    assert_eq!(output, [0xA5; 12]);
}

#[test]
fn excess_output_is_untouched_after_returned_encoding() {
    let framed = HkdfLabel::new(12, b"iv", b"").unwrap();
    let mut output = [0xA5; 16];
    let encoded_len = {
        let encoded = framed.encode(&mut output).unwrap();
        assert_eq!(encoded, b"\x00\x0c\x08tls13 iv\x00");
        encoded.len()
    };

    assert_eq!(&output[encoded_len..], &[0xA5; 4]);
}

#[test]
fn errors_are_stable_and_redacted() {
    assert_eq!(
        HkdfLabelError::EmptyLabel.to_string(),
        "TLS 1.3 HKDF label is empty"
    );
    assert_eq!(
        HkdfLabelError::LabelTooLong.to_string(),
        "TLS 1.3 HKDF label exceeds its bound"
    );
    assert_eq!(
        HkdfLabelError::ContextTooLong.to_string(),
        "TLS 1.3 HKDF context exceeds its bound"
    );
    assert_eq!(
        HkdfLabelError::OutputTooSmall.to_string(),
        "TLS 1.3 HKDF label output is too small"
    );
}

#[test]
fn expands_rfc8448_sha256_derived_secret() {
    // RFC 8448 section 3 derives this value from the all-zero early
    // secret with the SHA-256 empty-string hash as context.
    let context =
        decode_hex("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    let expected =
        decode_hex("6f2615a108c702c5678f54fc9dbab69716c076189c48250cebeac3576c3611ba");
    let zero_ikm = [0u8; 32];
    let prk = hkdf_extract_fixed(&[], &zero_ikm, FixedHkdfHash::Sha256).unwrap();
    let mut output = [0u8; 32];

    hkdf_expand_label_fixed(&prk, b"derived", &context, &mut output).unwrap();

    assert_eq!(output.as_slice(), expected);
}

#[test]
fn derives_rfc8448_sha256_secret() {
    // RFC 8448 section 3 derives this value from the all-zero early
    // secret with the SHA-256 empty-string transcript hash as context.
    let transcript_hash =
        decode_hex("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    let expected =
        decode_hex("6f2615a108c702c5678f54fc9dbab69716c076189c48250cebeac3576c3611ba");
    let zero_ikm = [0u8; 32];
    let prk = hkdf_extract_fixed(&[], &zero_ikm, FixedHkdfHash::Sha256).unwrap();
    let mut output = [0u8; 32];

    derive_secret_from_transcript_hash_fixed(&prk, b"derived", &transcript_hash, &mut output)
        .unwrap();

    assert_eq!(output.as_slice(), expected);
}

#[test]
fn derives_independent_sha384_secret() {
    // Independently generated from RFC 8446 section 7.1 with Python's
    // standard-library SHA-384 and HMAC implementations.
    let transcript_hash = decode_hex(
        "37a8d6d4980e12984ba0607a9e84548acd518c5aa7c94890eae3854dd734ab2e\
         80e8643cf6cb10ae7b467fa9fa3c9034",
    );
    let expected = decode_hex(
        "78e3bfd2b19036f0ea2ec81b0c35ca3c66bf04dd54dbcb2ae37d642f8ac723e6\
         50e68bcdf6aa2a01fd0d43298efdaeb3",
    );
    let prk = hkdf_extract_fixed(
        b"derive-secret-salt",
        b"derive-secret-input",
        FixedHkdfHash::Sha384,
    )
    .unwrap();
    let mut output = [0u8; 48];

    derive_secret_from_transcript_hash_fixed(
        &prk,
        b"c hs traffic",
        &transcript_hash,
        &mut output,
    )
    .unwrap();

    assert_eq!(output.as_slice(), expected);
}

#[test]
fn derive_secret_public_failures_leave_output_unchanged() {
    let prk = hkdf_extract_fixed(b"salt", b"ikm", FixedHkdfHash::Sha256).unwrap();
    let transcript_hash = [0x42; 32];
    let short_transcript_hash = [0x42; 31];
    let oversized_label = [b'l'; MAX_LABEL_LENGTH + 1];
    let mut output = [0xA5; 32];
    let mut short_output = [0xA5; 31];

    assert_eq!(
        derive_secret_from_transcript_hash_fixed(
            &prk,
            b"derived",
            &short_transcript_hash,
            &mut output,
        ),
        Err(DeriveSecretError::TranscriptHashLengthMismatch {
            expected: 32,
            actual: 31,
        })
    );
    assert_eq!(output, [0xA5; 32]);

    assert_eq!(
        derive_secret_from_transcript_hash_fixed(
            &prk,
            b"derived",
            &transcript_hash,
            &mut short_output,
        ),
        Err(DeriveSecretError::OutputLengthMismatch {
            expected: 32,
            actual: 31,
        })
    );
    assert_eq!(short_output, [0xA5; 31]);

    assert_eq!(
        derive_secret_from_transcript_hash_fixed(
            &prk,
            &oversized_label,
            &transcript_hash,
            &mut output,
        ),
        Err(DeriveSecretError::Expand(HkdfExpandLabelError::Framing(
            HkdfLabelError::LabelTooLong
        )))
    );
    assert_eq!(output, [0xA5; 32]);
}

#[test]
fn derive_secret_errors_are_stable_and_payload_free() {
    assert_eq!(
        DeriveSecretError::TranscriptHashLengthMismatch {
            expected: 48,
            actual: 32,
        }
        .to_string(),
        "TLS 1.3 transcript hash length 32 does not match selected hash length 48"
    );
    assert_eq!(
        DeriveSecretError::OutputLengthMismatch {
            expected: 32,
            actual: 31,
        }
        .to_string(),
        "TLS 1.3 derived secret length 31 does not match selected hash length 32"
    );
    assert_eq!(
        DeriveSecretError::Expand(HkdfExpandLabelError::Framing(
            HkdfLabelError::EmptyLabel,
        ))
        .to_string(),
        "TLS 1.3 secret derivation failed: TLS 1.3 HKDF framing failed: TLS 1.3 HKDF label is empty"
    );
}

#[test]
fn expands_sha384_across_three_hmac_blocks() {
    // Independently generated from RFC 8446 section 7.1 with the Python
    // standard library's SHA-384 HMAC implementation.
    let expected = decode_hex(
        "29e2f37a0cf31153c6b9760f5518eb5159d0db25f774e360927894d5bb9d3d5e\
         83c4aa7756ecdd8db31c9b4dc79b128d1fa620f7748b7cc0eb984058e4619511\
         f264c7b6d50638431e7d63b245058b5f819a32416ac84269e4a448c5ccc56c1f1f",
    );
    let prk = hkdf_extract_fixed(b"salt", b"ikm", FixedHkdfHash::Sha384).unwrap();
    let mut output = [0u8; 97];

    hkdf_expand_label_fixed(&prk, b"key", b"sha384 context", &mut output).unwrap();

    assert_eq!(output.as_slice(), expected);
}

#[test]
fn public_failures_leave_output_unchanged() {
    let prk = hkdf_extract_fixed(b"salt", b"ikm", FixedHkdfHash::Sha256).unwrap();
    let mut output = [0xA5; 16];
    let oversized_label = [b'l'; MAX_LABEL_LENGTH + 1];
    let oversized_context = [b'c'; MAX_CONTEXT_LENGTH + 1];

    assert_eq!(
        hkdf_expand_label_fixed(&prk, b"", b"", &mut output),
        Err(HkdfExpandLabelError::Framing(HkdfLabelError::EmptyLabel))
    );
    assert_eq!(output, [0xA5; 16]);
    assert_eq!(
        hkdf_expand_label_fixed(&prk, &oversized_label, b"", &mut output),
        Err(HkdfExpandLabelError::Framing(HkdfLabelError::LabelTooLong))
    );
    assert_eq!(output, [0xA5; 16]);
    assert_eq!(
        hkdf_expand_label_fixed(&prk, b"key", &oversized_context, &mut output),
        Err(HkdfExpandLabelError::Framing(
            HkdfLabelError::ContextTooLong
        ))
    );
    assert_eq!(output, [0xA5; 16]);
}

#[test]
fn hkdf_length_failures_leave_output_unchanged() {
    let prk = hkdf_extract_fixed(b"salt", b"ikm", FixedHkdfHash::Sha256).unwrap();
    let mut empty = [];
    assert_eq!(
        hkdf_expand_label_fixed(&prk, b"key", b"", &mut empty),
        Err(HkdfExpandLabelError::Expand(HkdfError::OutputTooShort))
    );

    let maximum = 255 * FixedHkdfHash::Sha256.hash_len();
    let mut oversized = vec![0xA5; maximum + 1];
    assert_eq!(
        hkdf_expand_label_fixed(&prk, b"key", b"", &mut oversized),
        Err(HkdfExpandLabelError::Expand(HkdfError::OutputTooLong {
            requested: maximum + 1,
            maximum,
        }))
    );
    assert!(oversized.iter().all(|byte| *byte == 0xA5));

    let mut unrepresentable = vec![0xA5; u16::MAX as usize + 1];
    assert_eq!(
        hkdf_expand_label_fixed(&prk, b"key", b"", &mut unrepresentable),
        Err(HkdfExpandLabelError::OutputLengthTooLarge)
    );
    assert!(unrepresentable.iter().all(|byte| *byte == 0xA5));
}

#[test]
fn composition_errors_are_stable_and_redacted() {
    assert_eq!(
        HkdfExpandLabelError::OutputLengthTooLarge.to_string(),
        "TLS 1.3 HKDF output exceeds its framing bound"
    );
    assert_eq!(
        HkdfExpandLabelError::Framing(HkdfLabelError::EmptyLabel).to_string(),
        "TLS 1.3 HKDF framing failed: TLS 1.3 HKDF label is empty"
    );
    assert_eq!(
        HkdfExpandLabelError::Expand(HkdfError::OutputTooShort).to_string(),
        "TLS 1.3 HKDF expansion failed: HKDF output length must be positive"
    );
}
