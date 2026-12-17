use super::*;

/// Helper: decode hex string to bytes.
fn from_hex(s: &str) -> Vec<u8> {
    hex::decode(s).unwrap()
}

/// Helper: encode bytes to hex string.
fn to_hex(bytes: &[u8]) -> String {
    hex::encode(bytes)
}

fn array_16(bytes: Vec<u8>) -> [u8; 16] {
    bytes.try_into().expect("test vector must be 16 bytes")
}

fn array_12(bytes: Vec<u8>) -> [u8; 12] {
    bytes.try_into().expect("test vector must be 12 bytes")
}

fn ghash_multiply_reference(x: &[u8; 16], h: &[u8; 16]) -> [u8; 16] {
    let mut product = [0u8; 16];
    let mut multiplier = *h;
    for bit_index in 0..128 {
        if (x[bit_index / 8] >> (7 - bit_index % 8)) & 1 == 1 {
            for index in 0..16 {
                product[index] ^= multiplier[index];
            }
        }
        let carry = multiplier[15] & 1;
        for index in (1..16).rev() {
            multiplier[index] = (multiplier[index] >> 1) | ((multiplier[index - 1] & 1) << 7);
        }
        multiplier[0] >>= 1;
        if carry == 1 {
            multiplier[0] ^= 0xe1;
        }
    }
    product
}

fn ghash_reference(h: &[u8; 16], aad: &[u8], ciphertext: &[u8]) -> [u8; 16] {
    let mut accumulator = [0u8; 16];
    for data in [aad, ciphertext] {
        for chunk in data.chunks(16) {
            let mut block = [0u8; 16];
            block[..chunk.len()].copy_from_slice(chunk);
            for index in 0..16 {
                block[index] ^= accumulator[index];
            }
            accumulator = ghash_multiply_reference(&block, h);
        }
    }
    let mut length_block = [0u8; 16];
    length_block[..8].copy_from_slice(&((aad.len() as u64) * 8).to_be_bytes());
    length_block[8..].copy_from_slice(&((ciphertext.len() as u64) * 8).to_be_bytes());
    for index in 0..16 {
        length_block[index] ^= accumulator[index];
    }
    ghash_multiply_reference(&length_block, h)
}

// NIST SP 800-38A key and plaintext
const NIST_KEY_HEX: &str = "2b7e151628aed2a6abf7158809cf4f3c";
const NIST_PT_BLOCK1_HEX: &str = "6bc1bee22e409f96e93d7e117393172a";
const NIST_PT_ALL_HEX: &str = "6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e5130c81c46a35ce411e5fbc1191a0a52eff69f2445df4f9b17ad2b417be66c3710";

// ── PKCS#7 ──

#[test]
fn test_pkcs7_pad_aligned() {
    let input = vec![0xaa; 16];
    let padded = pkcs7_pad(&input);
    assert_eq!(padded.len(), 32);
    for &b in &padded[16..] {
        assert_eq!(b, 16);
    }
}

#[test]
fn test_pkcs7_pad_13_bytes() {
    let input = vec![0xbb; 13];
    let padded = pkcs7_pad(&input);
    assert_eq!(padded.len(), 16);
    assert_eq!(padded[13], 3);
    assert_eq!(padded[14], 3);
    assert_eq!(padded[15], 3);
}

#[test]
fn test_pkcs7_roundtrip() {
    let input = vec![1, 2, 3, 4, 5];
    let result = pkcs7_unpad(&pkcs7_pad(&input)).unwrap();
    assert_eq!(result, input);
}

#[test]
fn test_pkcs7_rejects_invalid() {
    let mut bad = vec![0u8; 16];
    bad[15] = 0;
    assert!(pkcs7_unpad(&bad).is_err());

    bad[15] = 2;
    bad[14] = 3; // inconsistent
    assert!(pkcs7_unpad(&bad).is_err());
}

// ── ECB ──

#[test]
fn test_ecb_nist_block1() {
    let key = from_hex(NIST_KEY_HEX);
    let pt = from_hex(NIST_PT_BLOCK1_HEX);
    let ct = ecb_encrypt(&pt, &key).unwrap();
    assert_eq!(to_hex(&ct[..16]), "3ad77bb40d7a3660a89ecaf32466ef97");
}

#[test]
fn test_ecb_nist_all_blocks() {
    let key = from_hex(NIST_KEY_HEX);
    let pt = from_hex(NIST_PT_ALL_HEX);
    let ct = ecb_encrypt(&pt, &key).unwrap();
    assert_eq!(ct.len(), 80);
    assert_eq!(to_hex(&ct[0..16]), "3ad77bb40d7a3660a89ecaf32466ef97");
    assert_eq!(to_hex(&ct[16..32]), "f5d3d58503b9699de785895a96fdbaaf");
    assert_eq!(to_hex(&ct[32..48]), "43b1cd7f598ece23881b00e3ed030688");
    assert_eq!(to_hex(&ct[48..64]), "7b0c785e27e8ad3f8223207104725dd4");
}

#[test]
fn test_ecb_roundtrip() {
    let key = from_hex(NIST_KEY_HEX);
    let pt = from_hex(NIST_PT_ALL_HEX);
    let ct = ecb_encrypt(&pt, &key).unwrap();
    let result = ecb_decrypt(&ct, &key).unwrap();
    assert_eq!(result, pt);
}

#[test]
fn test_ecb_identical_blocks_produce_identical_ct() {
    let key = from_hex(NIST_KEY_HEX);
    let block = from_hex(NIST_PT_BLOCK1_HEX);
    let mut two_blocks = Vec::new();
    two_blocks.extend_from_slice(&block);
    two_blocks.extend_from_slice(&block);
    let ct = ecb_encrypt(&two_blocks, &key).unwrap();
    assert_eq!(to_hex(&ct[..16]), to_hex(&ct[16..32]));
}

// ── CBC ──

#[test]
fn test_cbc_nist_block1() {
    let key = from_hex(NIST_KEY_HEX);
    let iv = from_hex("000102030405060708090a0b0c0d0e0f");
    let pt = from_hex(NIST_PT_BLOCK1_HEX);
    let ct = cbc_encrypt(&pt, &key, &iv).unwrap();
    assert_eq!(to_hex(&ct[..16]), "7649abac8119b246cee98e9b12e9197d");
}

#[test]
fn test_cbc_nist_all_blocks() {
    let key = from_hex(NIST_KEY_HEX);
    let iv = from_hex("000102030405060708090a0b0c0d0e0f");
    let pt = from_hex(NIST_PT_ALL_HEX);
    let ct = cbc_encrypt(&pt, &key, &iv).unwrap();
    assert_eq!(ct.len(), 80);
    assert_eq!(to_hex(&ct[0..16]), "7649abac8119b246cee98e9b12e9197d");
    assert_eq!(to_hex(&ct[16..32]), "5086cb9b507219ee95db113a917678b2");
    assert_eq!(to_hex(&ct[32..48]), "73bed6b8e3c1743b7116e69e22229516");
    assert_eq!(to_hex(&ct[48..64]), "3ff1caa1681fac09120eca307586e1a7");
}

#[test]
fn test_cbc_roundtrip() {
    let key = from_hex(NIST_KEY_HEX);
    let iv = from_hex("000102030405060708090a0b0c0d0e0f");
    let pt = from_hex(NIST_PT_ALL_HEX);
    let ct = cbc_encrypt(&pt, &key, &iv).unwrap();
    let result = cbc_decrypt(&ct, &key, &iv).unwrap();
    assert_eq!(result, pt);
}

#[test]
fn test_cbc_rejects_wrong_iv_length() {
    let key = from_hex(NIST_KEY_HEX);
    let pt = from_hex(NIST_PT_BLOCK1_HEX);
    assert!(cbc_encrypt(&pt, &key, &[0u8; 8]).is_err());
}

// ── CTR ──

#[test]
fn test_ctr_roundtrip() {
    let key = from_hex(NIST_KEY_HEX);
    let nonce = from_hex("f0f1f2f3f4f5f6f7f8f9fafb");
    let pt = from_hex(NIST_PT_ALL_HEX);
    let ct = ctr_encrypt(&pt, &key, &nonce).unwrap();
    let result = ctr_decrypt(&ct, &key, &nonce).unwrap();
    assert_eq!(result, pt);
}

#[test]
fn test_ctr_no_padding() {
    let key = from_hex(NIST_KEY_HEX);
    let nonce = from_hex("000000000000000000000000");
    let pt = vec![0xde, 0xad];
    let ct = ctr_encrypt(&pt, &key, &nonce).unwrap();
    assert_eq!(ct.len(), 2);
    let result = ctr_decrypt(&ct, &key, &nonce).unwrap();
    assert_eq!(result, pt);
}

#[test]
fn test_ctr_empty() {
    let key = from_hex(NIST_KEY_HEX);
    let nonce = from_hex("000000000000000000000000");
    let ct = ctr_encrypt(&[], &key, &nonce).unwrap();
    assert_eq!(ct.len(), 0);
}

#[test]
fn test_ctr_rejects_wrong_nonce() {
    let key = from_hex(NIST_KEY_HEX);
    assert!(ctr_encrypt(&[0], &key, &[0u8; 16]).is_err());
}

// ── GCM ──

#[test]
fn test_ghash_multiply_fixed_nist_intermediate() {
    let h = array_16(from_hex("66e94bd4ef8a2c3b884cfa59ca342b2e"));
    let x = array_16(from_hex("0388dace60b6a392f328c2b971b2fe78"));
    let mut output = [0u8; 16];
    ghash_multiply_fixed(&x, &h, &mut output);
    assert_eq!(to_hex(&output), "5e2ec746917062882c85b0685353deb7");
}

#[test]
fn test_ghash_fixed_nist_sp_800_38d_case_2() {
    let h = array_16(from_hex("66e94bd4ef8a2c3b884cfa59ca342b2e"));
    let ciphertext = from_hex("0388dace60b6a392f328c2b971b2fe78");
    let mut output = [0u8; 16];
    ghash_fixed(&h, &[], &ciphertext, &mut output).unwrap();
    assert_eq!(to_hex(&output), "f38cbb1ad69223dcc3457ae5b6b0f885");
}

#[test]
fn test_ghash_fixed_matches_reference_across_block_edges() {
    let h = array_16(from_hex("b83b533708bf535d0aa6e52980d53b78"));
    let data: Vec<u8> = (0..=255).map(|value| value as u8).collect();
    for aad_length in [0, 1, 15, 16, 17, 31, 32, 33, 127] {
        for ciphertext_length in [0, 1, 15, 16, 17, 31, 32, 33, 255] {
            let aad = &data[..aad_length];
            let ciphertext = &data[..ciphertext_length];
            let mut output = [0xa5; 16];
            ghash_fixed(&h, aad, ciphertext, &mut output).unwrap();
            assert_eq!(output, ghash_reference(&h, aad, ciphertext));
        }
    }
}

#[test]
fn test_ghash_fixed_binds_key_aad_and_ciphertext() {
    let h = [0x42; 16];
    let mut baseline = [0u8; 16];
    let mut changed_h = [0u8; 16];
    let mut changed_aad = [0u8; 16];
    let mut changed_ciphertext = [0u8; 16];
    ghash_fixed(&h, b"header", b"ciphertext", &mut baseline).unwrap();

    let mut other_h = h;
    other_h[0] ^= 1;
    ghash_fixed(&other_h, b"header", b"ciphertext", &mut changed_h).unwrap();
    ghash_fixed(&h, b"Header", b"ciphertext", &mut changed_aad).unwrap();
    ghash_fixed(&h, b"header", b"Ciphertext", &mut changed_ciphertext).unwrap();

    assert_ne!(baseline, changed_h);
    assert_ne!(baseline, changed_aad);
    assert_ne!(baseline, changed_ciphertext);
}

#[cfg(target_pointer_width = "64")]
#[test]
fn test_ghash_rejects_unrepresentable_bit_length() {
    assert_eq!(ghash_bit_length(usize::MAX), Err(GhashError::InputTooLong));
}

#[test]
fn fixed_aes128_gcm_matches_nist_empty_vector() {
    let key = [0u8; 16];
    let nonce = [0u8; 12];
    let mut ciphertext = [];
    let mut tag = [0xa5; 16];
    aes128_gcm_encrypt_fixed(&[], &key, &nonce, &[], &mut ciphertext, &mut tag).unwrap();
    assert_eq!(to_hex(&tag), "58e2fccefa7e3061367f1d57a4e7455a");

    let mut plaintext = [];
    aes128_gcm_decrypt_fixed(&ciphertext, &key, &nonce, &[], &tag, &mut plaintext).unwrap();
}

#[test]
fn fixed_aes128_gcm_matches_nist_single_block_vector() {
    let key = [0u8; 16];
    let nonce = [0u8; 12];
    let plaintext = [0u8; 16];
    let mut ciphertext = [0xa5; 16];
    let mut tag = [0xa5; 16];
    aes128_gcm_encrypt_fixed(&plaintext, &key, &nonce, &[], &mut ciphertext, &mut tag).unwrap();
    assert_eq!(to_hex(&ciphertext), "0388dace60b6a392f328c2b971b2fe78");
    assert_eq!(to_hex(&tag), "ab6e47d42cec13bdf53a67b21257bddf");

    let mut opened = [0xa5; 16];
    aes128_gcm_decrypt_fixed(&ciphertext, &key, &nonce, &[], &tag, &mut opened).unwrap();
    assert_eq!(opened, plaintext);
}

#[test]
fn fixed_aes128_gcm_matches_nist_aad_and_partial_block_vector() {
    let key = array_16(from_hex("feffe9928665731c6d6a8f9467308308"));
    let nonce = array_12(from_hex("cafebabefacedbaddecaf888"));
    let aad = from_hex("feedfacedeadbeeffeedfacedeadbeefabaddad2");
    let plaintext = from_hex(
        "d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a72\
         1c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b39",
    );
    let expected_ciphertext = from_hex(
        "42831ec2217774244b7221b784d0d49ce3aa212f2c02a4e035c17e2329aca12e\
         21d514b25466931c7d8f6a5aac84aa051ba30b396a0aac973d58e091",
    );
    let mut ciphertext = vec![0xa5; plaintext.len()];
    let mut tag = [0xa5; 16];
    aes128_gcm_encrypt_fixed(&plaintext, &key, &nonce, &aad, &mut ciphertext, &mut tag)
        .unwrap();
    assert_eq!(ciphertext, expected_ciphertext);
    assert_eq!(to_hex(&tag), "5bc94fbc3221a5db94fae95ae7121a47");

    let mut opened = vec![0xa5; plaintext.len()];
    aes128_gcm_decrypt_fixed(&ciphertext, &key, &nonce, &aad, &tag, &mut opened).unwrap();
    assert_eq!(opened, plaintext);
}

#[test]
fn fixed_aes128_gcm_authenticates_before_releasing_plaintext() {
    let key = [0x11; 16];
    let nonce = [0x22; 12];
    let plaintext = b"authenticated plaintext crosses block edges";
    let aad = b"tls-ciphertext-header";
    let mut ciphertext = vec![0u8; plaintext.len()];
    let mut tag = [0u8; 16];
    aes128_gcm_encrypt_fixed(plaintext, &key, &nonce, aad, &mut ciphertext, &mut tag).unwrap();

    for mutation in 0..3 {
        let mut changed_ciphertext = ciphertext.clone();
        let mut changed_aad = aad.to_vec();
        let mut changed_tag = tag;
        match mutation {
            0 => changed_ciphertext[0] ^= 1,
            1 => changed_aad[0] ^= 1,
            2 => changed_tag[15] ^= 1,
            _ => unreachable!(),
        }
        let mut output = vec![0xa5; plaintext.len()];
        assert_eq!(
            aes128_gcm_decrypt_fixed(
                &changed_ciphertext,
                &key,
                &nonce,
                &changed_aad,
                &changed_tag,
                &mut output,
            ),
            Err(FixedAes128GcmError::AuthenticationFailed)
        );
        assert_eq!(output, vec![0xa5; plaintext.len()]);
    }
}

#[test]
fn fixed_aes128_gcm_preflight_failures_leave_outputs_unchanged() {
    let key = [0x11; 16];
    let nonce = [0x22; 12];
    let mut ciphertext = [0xa5; 2];
    let mut tag = [0x5a; 16];
    assert_eq!(
        aes128_gcm_encrypt_fixed(b"three", &key, &nonce, b"aad", &mut ciphertext, &mut tag,),
        Err(FixedAes128GcmError::OutputLengthMismatch)
    );
    assert_eq!(ciphertext, [0xa5; 2]);
    assert_eq!(tag, [0x5a; 16]);

    let mut plaintext = [0xa5; 2];
    assert_eq!(
        aes128_gcm_decrypt_fixed(b"three", &key, &nonce, b"aad", &[0u8; 16], &mut plaintext,),
        Err(FixedAes128GcmError::OutputLengthMismatch)
    );
    assert_eq!(plaintext, [0xa5; 2]);
}

#[cfg(target_pointer_width = "64")]
#[test]
fn fixed_aes128_gcm_rejects_length_and_counter_exhaustion_before_work() {
    assert_eq!(
        validate_fixed_aes128_gcm_lengths(0, 0, usize::MAX),
        Err(FixedAes128GcmError::LengthOverflow)
    );
    let maximum_payload_bytes = (GCM_MAX_PAYLOAD_BLOCKS * BLOCK_SIZE as u128) as usize;
    assert!(
        validate_fixed_aes128_gcm_lengths(maximum_payload_bytes, maximum_payload_bytes, 0,)
            .is_ok()
    );
    assert_eq!(
        validate_fixed_aes128_gcm_lengths(
            maximum_payload_bytes + 1,
            maximum_payload_bytes + 1,
            0,
        ),
        Err(FixedAes128GcmError::CounterExhausted)
    );
}

#[test]
fn fixed_aes128_gcm_roundtrips_block_edges() {
    let key = [0x42; 16];
    let nonce = [0x24; 12];
    let input: Vec<u8> = (0..=255).map(|value| value as u8).collect();
    for length in [0, 1, 15, 16, 17, 31, 32, 33, 127, 255] {
        let plaintext = &input[..length];
        let mut ciphertext = vec![0u8; length];
        let mut tag = [0u8; 16];
        aes128_gcm_encrypt_fixed(
            plaintext,
            &key,
            &nonce,
            b"associated-data",
            &mut ciphertext,
            &mut tag,
        )
        .unwrap();
        let mut opened = vec![0xa5; length];
        aes128_gcm_decrypt_fixed(
            &ciphertext,
            &key,
            &nonce,
            b"associated-data",
            &tag,
            &mut opened,
        )
        .unwrap();
        assert_eq!(opened, plaintext);
    }
}

#[test]
fn test_gcm_nist_test_case() {
    let key = from_hex("feffe9928665731c6d6a8f9467308308");
    let iv = from_hex("cafebabefacedbaddecaf888");
    let pt = from_hex("d9313225f88406e5a55909c5aff5269a86a7a9531534f7da2e4c303d8a318a721c3c0c95956809532fcf0e2449a6b525b16aedf5aa0de657ba637b391aafd255");
    let expected_ct = from_hex("42831ec2217774244b7221b784d0d49ce3aa212f2c02a4e035c17e2329aca12e21d514b25466931c7d8f6a5aac84aa051ba30b396a0aac973d58e091473f5985");
    let expected_tag = from_hex("4d5c2af327cd64a62cf35abd2ba6fab4");

    let (ct, tag) = gcm_encrypt(&pt, &key, &iv, &[]).unwrap();
    assert_eq!(to_hex(&ct), to_hex(&expected_ct));
    assert_eq!(to_hex(&tag), to_hex(&expected_tag));
}

#[test]
fn test_gcm_roundtrip_with_aad() {
    let key = from_hex("feffe9928665731c6d6a8f9467308308");
    let iv = from_hex("cafebabefacedbaddecaf888");
    let pt = from_hex("d9313225f88406e5a55909c5aff5269a");
    let aad = from_hex("feedfacedeadbeeffeedfacedeadbeef");

    let (ct, tag) = gcm_encrypt(&pt, &key, &iv, &aad).unwrap();
    let result = gcm_decrypt(&ct, &key, &iv, &aad, &tag).unwrap();
    assert_eq!(result, pt);
}

#[test]
fn test_gcm_rejects_tampered_ciphertext() {
    let key = from_hex("feffe9928665731c6d6a8f9467308308");
    let iv = from_hex("cafebabefacedbaddecaf888");
    let pt = from_hex("d9313225f88406e5a55909c5aff5269a");

    let (mut ct, tag) = gcm_encrypt(&pt, &key, &iv, &[]).unwrap();
    ct[0] ^= 0x01;
    assert!(gcm_decrypt(&ct, &key, &iv, &[], &tag).is_err());
}

#[test]
fn test_gcm_rejects_tampered_tag() {
    let key = from_hex("feffe9928665731c6d6a8f9467308308");
    let iv = from_hex("cafebabefacedbaddecaf888");
    let pt = from_hex("d9313225f88406e5a55909c5aff5269a");

    let (ct, mut tag) = gcm_encrypt(&pt, &key, &iv, &[]).unwrap();
    tag[0] ^= 0x01;
    assert!(gcm_decrypt(&ct, &key, &iv, &[], &tag).is_err());
}

#[test]
fn test_gcm_empty_pt_empty_aad() {
    let key = from_hex("00000000000000000000000000000000");
    let iv = from_hex("000000000000000000000000");

    let (ct, tag) = gcm_encrypt(&[], &key, &iv, &[]).unwrap();
    assert_eq!(ct.len(), 0);
    assert_eq!(to_hex(&tag), "58e2fccefa7e3061367f1d57a4e7455a");
}

#[test]
fn test_gcm_rejects_wrong_iv() {
    let key = from_hex("feffe9928665731c6d6a8f9467308308");
    assert!(gcm_encrypt(&[], &key, &[0u8; 16], &[]).is_err());
}

#[test]
fn test_gcm_rejects_wrong_aad() {
    let key = from_hex("feffe9928665731c6d6a8f9467308308");
    let iv = from_hex("cafebabefacedbaddecaf888");
    let pt = from_hex("d9313225f88406e5a55909c5aff5269a");
    let aad = from_hex("feedfacedeadbeef");

    let (ct, tag) = gcm_encrypt(&pt, &key, &iv, &aad).unwrap();
    let wrong_aad = from_hex("deadbeeffeedface");
    assert!(gcm_decrypt(&ct, &key, &iv, &wrong_aad, &tag).is_err());
}
