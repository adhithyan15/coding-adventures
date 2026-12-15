// Test fixtures build key/plaintext/message byte arrays with index loops that
// mirror the RFC 8439 test-vector layout; indexed form keeps them readable.
#![allow(clippy::needless_range_loop)]
use super::*;

// ---- ChaCha20 Tests ----

#[test]
fn test_chacha20_rfc8439_section_2_4_2() {
    // RFC 8439 Section 2.4.2 — the canonical "sunscreen" test vector.
    let key: [u8; 32] = [
        0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a,
        0x0b, 0x0c, 0x0d, 0x0e, 0x0f, 0x10, 0x11, 0x12, 0x13, 0x14, 0x15,
        0x16, 0x17, 0x18, 0x19, 0x1a, 0x1b, 0x1c, 0x1d, 0x1e, 0x1f,
    ];
    let nonce: [u8; 12] = [
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x4a, 0x00, 0x00, 0x00,
        0x00,
    ];
    let plaintext = b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.";

    let expected_ct = hex::decode(
        "6e2e359a2568f98041ba0728dd0d6981\
         e97e7aec1d4360c20a27afccfd9fae0b\
         f91b65c5524733ab8f593dabcd62b357\
         1639d624e65152ab8f530c359f0861d8\
         07ca0dbf500d6a6156a38e088a22b65e\
         52bc514d16ccf806818ce91ab7793736\
         5af90bbf74a35be6b40b8eedf2785e42\
         874d",
    )
    .unwrap();

    let ciphertext = chacha20_encrypt(plaintext, &key, &nonce, 1);
    assert_eq!(ciphertext, expected_ct);

    let mut fixed_ciphertext = vec![0u8; plaintext.len()];
    chacha20_xor_fixed(plaintext, &key, &nonce, 1, &mut fixed_ciphertext).unwrap();
    assert_eq!(fixed_ciphertext, expected_ct);

    // Verify round-trip (XOR is its own inverse)
    let decrypted = chacha20_encrypt(&ciphertext, &key, &nonce, 1);
    assert_eq!(decrypted, plaintext);
}

#[test]
fn test_chacha20_empty() {
    let key = [0u8; 32];
    let nonce = [0u8; 12];
    let result = chacha20_encrypt(&[], &key, &nonce, 0);
    assert!(result.is_empty());
}

#[test]
fn test_chacha20_single_byte() {
    let mut key = [0u8; 32];
    key[0] = 1;
    let nonce = [0u8; 12];
    let ct = chacha20_encrypt(&[0x42], &key, &nonce, 0);
    assert_eq!(ct.len(), 1);
    let pt = chacha20_encrypt(&ct, &key, &nonce, 0);
    assert_eq!(pt, vec![0x42]);
}

#[test]
fn test_chacha20_multiblock() {
    let mut key = [0u8; 32];
    for i in 0..32 {
        key[i] = i as u8;
    }
    let mut nonce = [0u8; 12];
    nonce[0] = 0x09;
    let mut plaintext = vec![0u8; 200];
    for i in 0..200 {
        plaintext[i] = (i % 256) as u8;
    }

    let ct = chacha20_encrypt(&plaintext, &key, &nonce, 0);
    assert_eq!(ct.len(), 200);
    let pt = chacha20_encrypt(&ct, &key, &nonce, 0);
    assert_eq!(pt, plaintext);
}

#[test]
fn test_chacha20_different_keys() {
    let mut key1 = [0u8; 32];
    key1[0] = 1;
    let mut key2 = [0u8; 32];
    key2[0] = 2;
    let nonce = [0u8; 12];
    let plaintext = b"Hello, World!";
    let ct1 = chacha20_encrypt(plaintext, &key1, &nonce, 0);
    let ct2 = chacha20_encrypt(plaintext, &key2, &nonce, 0);
    assert_ne!(ct1, ct2);
}

#[test]
fn fixed_boundary_matches_legacy_across_block_edges() {
    let key = core::array::from_fn::<_, 32, _>(|index| index as u8);
    let nonce = core::array::from_fn::<_, 12, _>(|index| (index as u8).wrapping_mul(7));

    for length in [0, 1, 63, 64, 65, 127, 128, 129] {
        let input: Vec<u8> = (0..length).map(|index| index as u8).collect();
        let expected = chacha20_encrypt(&input, &key, &nonce, 7);
        let mut output = vec![0xa5; length];

        chacha20_xor_fixed(&input, &key, &nonce, 7, &mut output).unwrap();

        assert_eq!(output, expected, "length {length}");
    }
}

#[test]
fn fixed_boundary_rejects_length_mismatch_without_writing() {
    let mut output = [0xa5; 7];
    assert_eq!(
        chacha20_xor_fixed(&[0u8; 8], &[0x11; 32], &[0x22; 12], 0, &mut output),
        Err(FixedChaCha20Error::OutputLengthMismatch)
    );
    assert_eq!(output, [0xa5; 7]);
}

#[test]
fn fixed_boundary_rejects_counter_wrap_without_writing() {
    let mut output = [0xa5; 65];
    assert_eq!(
        chacha20_xor_fixed(&[0u8; 65], &[0x11; 32], &[0x22; 12], u32::MAX, &mut output,),
        Err(FixedChaCha20Error::CounterExhausted)
    );
    assert_eq!(output, [0xa5; 65]);
}

#[test]
fn fixed_boundary_allows_last_counter_for_one_block() {
    let input = [0x42; 64];
    let mut output = [0u8; 64];
    chacha20_xor_fixed(&input, &[0x11; 32], &[0x22; 12], u32::MAX, &mut output).unwrap();
    assert_ne!(output, input);
}

#[test]
fn fixed_boundary_errors_disclose_no_values() {
    assert_eq!(
        FixedChaCha20Error::OutputLengthMismatch.to_string(),
        "ChaCha20 output length must equal input length"
    );
    assert_eq!(
        FixedChaCha20Error::CounterExhausted.to_string(),
        "ChaCha20 request exceeds the 32-bit block counter"
    );
}

// ---- Poly1305 Tests ----

#[test]
fn test_poly1305_rfc8439_section_2_5_2() {
    let key: [u8; 32] = hex::decode(
        "85d6be7857556d337f4452fe42d506a80103808afb0db2fd4abff6af4149f51b",
    )
    .unwrap()
    .try_into()
    .unwrap();
    let message = b"Cryptographic Forum Research Group";
    let expected_tag: [u8; 16] =
        hex::decode("a8061dc1305136c6c22b8baf0c0127a9")
            .unwrap()
            .try_into()
            .unwrap();

    let tag = poly1305_mac(message, &key);
    assert_eq!(tag, expected_tag);
}

#[test]
fn fixed_poly1305_matches_rfc8439_section_2_5_2() {
    let key: [u8; 32] =
        hex::decode("85d6be7857556d337f4452fe42d506a80103808afb0db2fd4abff6af4149f51b")
            .unwrap()
            .try_into()
            .unwrap();
    let expected_tag: [u8; 16] = hex::decode("a8061dc1305136c6c22b8baf0c0127a9")
        .unwrap()
        .try_into()
        .unwrap();
    let mut tag = [0xa5; 16];

    poly1305_mac_fixed(b"Cryptographic Forum Research Group", &key, &mut tag);

    assert_eq!(tag, expected_tag);
}

#[test]
fn fixed_poly1305_matches_legacy_across_block_edges() {
    let mut key = [0u8; 32];
    for (index, byte) in key.iter_mut().enumerate() {
        *byte = (index as u8).wrapping_mul(29).wrapping_add(7);
    }
    let mut message = [0u8; 257];
    for (index, byte) in message.iter_mut().enumerate() {
        *byte = (index as u8).wrapping_mul(113).wrapping_add(19);
    }

    for length in [0, 1, 15, 16, 17, 31, 32, 33, 63, 64, 65, 255, 256, 257] {
        let expected = poly1305_mac(&message[..length], &key);
        let mut actual = [0x5a; 16];
        poly1305_mac_fixed(&message[..length], &key, &mut actual);
        assert_eq!(actual, expected, "fixed tag differs at length {length}");
    }
}

#[test]
fn fixed_poly1305_matches_independent_long_vector() {
    let mut key = [0u8; 32];
    for (index, byte) in key.iter_mut().enumerate() {
        *byte = (index as u8).wrapping_mul(29).wrapping_add(7);
    }
    let mut message = [0u8; 257];
    for (index, byte) in message.iter_mut().enumerate() {
        *byte = (index as u8).wrapping_mul(113).wrapping_add(19);
    }
    // Independently cross-checked with OpenSSL's POLY1305 EVP_MAC.
    let expected: [u8; 16] = hex::decode("4860feab5f510294db900e656daee7b3")
        .unwrap()
        .try_into()
        .unwrap();
    let mut actual = [0; 16];

    poly1305_mac_fixed(&message, &key, &mut actual);

    assert_eq!(actual, expected);
}

#[test]
fn fixed_poly1305_changes_with_the_one_time_key() {
    let message = b"one admitted message";
    let first_key = [0x3c; 32];
    let mut second_key = first_key;
    second_key[31] ^= 0x80;
    let mut first_tag = [0; 16];
    let mut second_tag = [0; 16];

    poly1305_mac_fixed(message, &first_key, &mut first_tag);
    poly1305_mac_fixed(message, &second_key, &mut second_tag);

    assert_ne!(first_tag, second_tag);
}

#[test]
fn test_poly1305_empty() {
    let mut key = [0u8; 32];
    for i in 0..32 {
        key[i] = i as u8;
    }
    let tag = poly1305_mac(&[], &key);
    assert_eq!(tag.len(), 16);
}

#[test]
fn test_poly1305_single_byte() {
    let mut key = [0u8; 32];
    for i in 0..32 {
        key[i] = i as u8;
    }
    let tag = poly1305_mac(&[0x42], &key);
    assert_eq!(tag.len(), 16);
}

#[test]
fn test_poly1305_different_messages() {
    let key: [u8; 32] = hex::decode(
        "85d6be7857556d337f4452fe42d506a80103808afb0db2fd4abff6af4149f51b",
    )
    .unwrap()
    .try_into()
    .unwrap();
    let tag1 = poly1305_mac(b"Message A", &key);
    let tag2 = poly1305_mac(b"Message B", &key);
    assert_ne!(tag1, tag2);
}

#[test]
fn test_poly1305_exactly_16_bytes() {
    let mut key = [0u8; 32];
    for i in 0..32 {
        key[i] = i as u8;
    }
    let mut msg = [0u8; 16];
    for i in 0..16 {
        msg[i] = i as u8;
    }
    let tag = poly1305_mac(&msg, &key);
    assert_eq!(tag.len(), 16);
}

// ---- AEAD Tests ----

#[test]
fn test_aead_rfc8439_section_2_8_2() {
    let key: [u8; 32] = hex::decode(
        "808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9f",
    )
    .unwrap()
    .try_into()
    .unwrap();
    let nonce: [u8; 12] = hex::decode("070000004041424344454647")
        .unwrap()
        .try_into()
        .unwrap();
    let aad = hex::decode("50515253c0c1c2c3c4c5c6c7").unwrap();
    let plaintext = b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.";

    let expected_ct = hex::decode(
        "d31a8d34648e60db7b86afbc53ef7ec2\
         a4aded51296e08fea9e2b5a736ee62d6\
         3dbea45e8ca9671282fafb69da92728b\
         1a71de0a9e060b2905d6a5b67ecd3b36\
         92ddbd7f2d778b8c9803aee328091b58\
         fab324e4fad675945585808b4831d7bc\
         3ff4def08e4b7a9de576d26586cec64b\
         6116",
    )
    .unwrap();
    let expected_tag: [u8; 16] =
        hex::decode("1ae10b594f09e26a7e902ecbd0600691")
            .unwrap()
            .try_into()
            .unwrap();

    let (ciphertext, tag) = aead_encrypt(plaintext, &key, &nonce, &aad);
    assert_eq!(ciphertext, expected_ct);
    assert_eq!(tag, expected_tag);
}

#[test]
fn test_aead_round_trip() {
    let key: [u8; 32] = hex::decode(
        "808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9f",
    )
    .unwrap()
    .try_into()
    .unwrap();
    let nonce: [u8; 12] = hex::decode("070000004041424344454647")
        .unwrap()
        .try_into()
        .unwrap();
    let aad = hex::decode("50515253c0c1c2c3c4c5c6c7").unwrap();
    let plaintext = b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.";

    let (ciphertext, tag) = aead_encrypt(plaintext, &key, &nonce, &aad);
    let decrypted = aead_decrypt(&ciphertext, &key, &nonce, &aad, &tag);
    assert_eq!(decrypted, Some(plaintext.to_vec()));
}

#[test]
fn test_aead_tampered_ciphertext() {
    let key: [u8; 32] = hex::decode(
        "808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9f",
    )
    .unwrap()
    .try_into()
    .unwrap();
    let nonce: [u8; 12] = hex::decode("070000004041424344454647")
        .unwrap()
        .try_into()
        .unwrap();
    let aad = hex::decode("50515253c0c1c2c3c4c5c6c7").unwrap();
    let plaintext = b"Secret message";

    let (mut ciphertext, tag) = aead_encrypt(plaintext, &key, &nonce, &aad);
    ciphertext[0] ^= 0x01;
    assert_eq!(aead_decrypt(&ciphertext, &key, &nonce, &aad, &tag), None);
}

#[test]
fn test_aead_tampered_aad() {
    let key: [u8; 32] = hex::decode(
        "808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9f",
    )
    .unwrap()
    .try_into()
    .unwrap();
    let nonce: [u8; 12] = hex::decode("070000004041424344454647")
        .unwrap()
        .try_into()
        .unwrap();
    let mut aad = hex::decode("50515253c0c1c2c3c4c5c6c7").unwrap();
    let plaintext = b"Secret message";

    let (ciphertext, tag) = aead_encrypt(plaintext, &key, &nonce, &aad);
    aad[0] ^= 0x01;
    assert_eq!(aead_decrypt(&ciphertext, &key, &nonce, &aad, &tag), None);
}

#[test]
fn test_aead_empty_plaintext() {
    let mut key = [0u8; 32];
    for i in 0..32 {
        key[i] = i as u8;
    }
    let mut nonce = [0u8; 12];
    nonce[0] = 7;
    let aad = b"header data";

    let (ct, tag) = aead_encrypt(&[], &key, &nonce, aad);
    assert!(ct.is_empty());
    assert_eq!(tag.len(), 16);

    let pt = aead_decrypt(&ct, &key, &nonce, aad, &tag);
    assert_eq!(pt, Some(vec![]));
}

#[test]
fn test_aead_empty_aad() {
    let mut key = [0u8; 32];
    for i in 0..32 {
        key[i] = i as u8;
    }
    let nonce = [0u8; 12];
    let plaintext = b"Hello, World!";

    let (ct, tag) = aead_encrypt(plaintext, &key, &nonce, &[]);
    let pt = aead_decrypt(&ct, &key, &nonce, &[], &tag);
    assert_eq!(pt, Some(plaintext.to_vec()));
}

#[test]
fn test_aead_large_plaintext() {
    let mut key = [0u8; 32];
    for i in 0..32 {
        key[i] = i as u8;
    }
    let mut nonce = [0u8; 12];
    nonce[4] = 0xab;
    let aad = b"extra data";
    let mut plaintext = vec![0u8; 500];
    for i in 0..500 {
        plaintext[i] = (i % 256) as u8;
    }

    let (ct, tag) = aead_encrypt(&plaintext, &key, &nonce, aad);
    assert_eq!(ct.len(), 500);
    let pt = aead_decrypt(&ct, &key, &nonce, aad, &tag);
    assert_eq!(pt, Some(plaintext));
}

#[test]
fn test_aead_wrong_tag() {
    let key = [0u8; 32];
    let nonce = [0u8; 12];
    let plaintext = b"test";

    let (ciphertext, _tag) = aead_encrypt(plaintext, &key, &nonce, &[]);
    let wrong_tag = [0u8; 16];
    assert_eq!(
        aead_decrypt(&ciphertext, &key, &nonce, &[], &wrong_tag),
        None
    );
}

// ------------------------------------------------------------------
// HChaCha20 + XChaCha20-Poly1305 (draft-irtf-cfrg-xchacha)
// ------------------------------------------------------------------

#[test]
fn test_hchacha20_draft_section_2_2_1() {
    // From draft-irtf-cfrg-xchacha §2.2.1 -- the canonical HChaCha20
    // test vector.
    let key = hex::decode(
        "000102030405060708090a0b0c0d0e0f\
         101112131415161718191a1b1c1d1e1f",
    )
    .unwrap();
    let nonce = hex::decode("000000090000004a0000000031415927").unwrap();
    let expected = hex::decode(
        "82413b4227b27bfed30e42508a877d73\
         a0f9e4d58a74a853c12ec41326d3ecdc",
    )
    .unwrap();

    let mut k = [0u8; 32];
    k.copy_from_slice(&key);
    let mut n = [0u8; 16];
    n.copy_from_slice(&nonce);

    let subkey = hchacha20_subkey(&k, &n);
    assert_eq!(subkey.to_vec(), expected);
}

#[test]
fn test_xchacha20_poly1305_draft_appendix_a3() {
    // draft-irtf-cfrg-xchacha §A.3 -- the gold-standard AEAD vector.
    let key = hex::decode(
        "808182838485868788898a8b8c8d8e8f\
         909192939495969798999a9b9c9d9e9f",
    )
    .unwrap();
    let nonce = hex::decode(
        "404142434445464748494a4b4c4d4e4f5051525354555657",
    )
    .unwrap();
    let aad = hex::decode("50515253c0c1c2c3c4c5c6c7").unwrap();
    let plaintext = b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.";

    let expected_ct = hex::decode(
        "bd6d179d3e83d43b9576579493c0e939\
         572a1700252bfaccbed2902c21396cbb\
         731c7f1b0b4aa6440bf3a82f4eda7e39\
         ae64c6708c54c216cb96b72e1213b452\
         2f8c9ba40db5d945b11b69b982c1bb9e\
         3f3fac2bc369488f76b2383565d3fff9\
         21f9664c97637da9768812f615c68b13\
         b52e",
    )
    .unwrap();
    let expected_tag =
        hex::decode("c0875924c1c7987947deafd8780acf49").unwrap();

    let mut k = [0u8; 32];
    k.copy_from_slice(&key);
    let mut n = [0u8; 24];
    n.copy_from_slice(&nonce);
    let mut t_expected = [0u8; 16];
    t_expected.copy_from_slice(&expected_tag);

    let (ct, tag) =
        xchacha20_poly1305_aead_encrypt(plaintext, &k, &n, &aad);
    assert_eq!(ct, expected_ct);
    assert_eq!(tag, t_expected);

    // Round-trip: a correct tag must decrypt.
    let pt = xchacha20_poly1305_aead_decrypt(&ct, &k, &n, &aad, &tag);
    assert_eq!(pt.as_deref(), Some(&plaintext[..]));
}

#[test]
fn test_xchacha20_poly1305_wrong_tag_rejected() {
    let key = [0u8; 32];
    let nonce = [0u8; 24];
    let plaintext = b"hello";
    let (ct, _tag) =
        xchacha20_poly1305_aead_encrypt(plaintext, &key, &nonce, &[]);
    let wrong_tag = [0u8; 16];
    assert_eq!(
        xchacha20_poly1305_aead_decrypt(
            &ct,
            &key,
            &nonce,
            &[],
            &wrong_tag
        ),
        None,
    );
}

#[test]
fn test_xchacha20_poly1305_aad_binding() {
    let key = [7u8; 32];
    let nonce = [9u8; 24];
    let plaintext = b"secret";

    let (ct, tag) =
        xchacha20_poly1305_aead_encrypt(plaintext, &key, &nonce, b"ctx-a");

    // Decrypt with the *wrong* AAD must fail.
    assert_eq!(
        xchacha20_poly1305_aead_decrypt(
            &ct,
            &key,
            &nonce,
            b"ctx-b",
            &tag
        ),
        None,
    );
    // Decrypt with the *right* AAD must succeed.
    assert_eq!(
        xchacha20_poly1305_aead_decrypt(
            &ct,
            &key,
            &nonce,
            b"ctx-a",
            &tag
        )
        .as_deref(),
        Some(&plaintext[..]),
    );
}

#[test]
fn test_xchacha20_poly1305_tampered_ciphertext() {
    let key = [0x42u8; 32];
    let nonce = [0x24u8; 24];
    let plaintext = b"do not flip this byte";
    let (mut ct, tag) =
        xchacha20_poly1305_aead_encrypt(plaintext, &key, &nonce, &[]);

    // Flip one bit in the middle of the ciphertext.
    ct[5] ^= 0x01;
    assert_eq!(
        xchacha20_poly1305_aead_decrypt(&ct, &key, &nonce, &[], &tag),
        None,
    );
}

#[test]
fn test_xchacha20_poly1305_long_message() {
    // Exercise the multi-block path through ChaCha20.
    let key = [0x11u8; 32];
    let nonce = [0x22u8; 24];
    let mut plaintext = vec![0u8; 4096];
    for (i, b) in plaintext.iter_mut().enumerate() {
        *b = (i % 251) as u8;
    }

    let (ct, tag) =
        xchacha20_poly1305_aead_encrypt(&plaintext, &key, &nonce, b"ctx");
    assert_eq!(ct.len(), plaintext.len());
    let pt = xchacha20_poly1305_aead_decrypt(
        &ct,
        &key,
        &nonce,
        b"ctx",
        &tag,
    );
    assert_eq!(pt, Some(plaintext));
}

#[test]
fn test_xchacha20_encrypt_round_trip() {
    // XChaCha20 (no Poly1305 -- stream cipher on its own) round-trip.
    let key = [0x5au8; 32];
    let nonce = [0xa5u8; 24];
    let plaintext = b"raw stream cipher test, no AEAD";
    let ct = xchacha20_encrypt(plaintext, &key, &nonce, 1);
    assert_ne!(ct, plaintext.to_vec());
    let pt = xchacha20_encrypt(&ct, &key, &nonce, 1);
    assert_eq!(pt, plaintext);
}

#[test]
#[cfg(target_pointer_width = "64")]
fn fixed_aead_length_preflight_enforces_counter_space_without_allocating() {
    let maximum_length = (u32::MAX as usize) * 64;
    assert_eq!(
        validate_aead_request_lengths(maximum_length, maximum_length, usize::MAX),
        Ok((u64::MAX, maximum_length as u64)),
    );
    assert_eq!(
        validate_aead_request_lengths(maximum_length + 1, maximum_length + 1, 0),
        Err(FixedAeadError::CounterExhausted),
    );
    assert_eq!(
        validate_aead_request_lengths(maximum_length + 1, maximum_length, 0),
        Err(FixedAeadError::OutputLengthMismatch),
    );
    assert_eq!(
        map_fixed_chacha20_error(FixedChaCha20Error::OutputLengthMismatch),
        FixedAeadError::OutputLengthMismatch,
    );
    assert_eq!(
        map_fixed_chacha20_error(FixedChaCha20Error::CounterExhausted),
        FixedAeadError::CounterExhausted,
    );
}
