use super::*;

fn filled(n: usize, b: u8) -> Vec<u8> {
    vec![b; n]
}

fn hex_decode(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

#[test]
fn rfc9106_vector_5_1() {
    let password = filled(32, 0x01);
    let salt = filled(16, 0x02);
    let key = filled(8, 0x03);
    let ad = filled(12, 0x04);
    let expected = hex_decode("512b391b6f1162975371d30919734294f868e3be3984f3c1a13a4db9fabe4acb");

    let tag = argon2d(
        &password,
        &salt,
        3,
        32,
        4,
        32,
        &Options {
            key: Some(&key),
            associated_data: Some(&ad),
            version: None,
        },
    )
    .unwrap();
    assert_eq!(tag, expected);
}

#[test]
fn hex_matches_bytes() {
    let tag = argon2d(b"password", b"saltsalt", 1, 8, 1, 32, &Options::default()).unwrap();
    let h = argon2d_hex(b"password", b"saltsalt", 1, 8, 1, 32, &Options::default()).unwrap();
    assert_eq!(h, tag.iter().map(|b| format!("{:02x}", b)).collect::<String>());
}

#[test]
fn short_salt_rejected() {
    assert!(argon2d(b"pw", b"short", 1, 8, 1, 32, &Options::default()).is_err());
}

#[test]
fn tag_length_too_small_rejected() {
    assert!(argon2d(b"pw", b"saltsalt", 1, 8, 1, 3, &Options::default()).is_err());
}

#[test]
fn memory_below_minimum_rejected() {
    assert!(argon2d(b"pw", b"saltsalt", 1, 1, 1, 32, &Options::default()).is_err());
}

#[test]
fn zero_time_cost_rejected() {
    assert!(argon2d(b"pw", b"saltsalt", 0, 8, 1, 32, &Options::default()).is_err());
}

#[test]
fn zero_parallelism_rejected() {
    assert!(argon2d(b"pw", b"saltsalt", 1, 8, 0, 32, &Options::default()).is_err());
}

#[test]
fn unsupported_version_rejected() {
    assert!(argon2d(
        b"pw",
        b"saltsalt",
        1,
        8,
        1,
        32,
        &Options { key: None, associated_data: None, version: Some(0x10) }
    )
    .is_err());
}

#[test]
fn deterministic() {
    let a = argon2d(b"password", b"somesalt", 1, 8, 1, 32, &Options::default()).unwrap();
    let b = argon2d(b"password", b"somesalt", 1, 8, 1, 32, &Options::default()).unwrap();
    assert_eq!(a, b);
    assert_eq!(a.len(), 32);
}

#[test]
fn different_passwords_differ() {
    let a = argon2d(b"password1", b"somesalt", 1, 8, 1, 32, &Options::default()).unwrap();
    let b = argon2d(b"password2", b"somesalt", 1, 8, 1, 32, &Options::default()).unwrap();
    assert_ne!(a, b);
}

#[test]
fn different_salts_differ() {
    let a = argon2d(b"password", b"saltsalt", 1, 8, 1, 32, &Options::default()).unwrap();
    let b = argon2d(b"password", b"saltsal2", 1, 8, 1, 32, &Options::default()).unwrap();
    assert_ne!(a, b);
}

#[test]
fn key_binds() {
    let a = argon2d(b"password", b"saltsalt", 1, 8, 1, 32, &Options::default()).unwrap();
    let b = argon2d(
        b"password",
        b"saltsalt",
        1,
        8,
        1,
        32,
        &Options { key: Some(b"secret!!"), associated_data: None, version: None },
    )
    .unwrap();
    assert_ne!(a, b);
}

#[test]
fn associated_data_binds() {
    let a = argon2d(b"password", b"saltsalt", 1, 8, 1, 32, &Options::default()).unwrap();
    let b = argon2d(
        b"password",
        b"saltsalt",
        1,
        8,
        1,
        32,
        &Options { key: None, associated_data: Some(b"ad"), version: None },
    )
    .unwrap();
    assert_ne!(a, b);
}

#[test]
fn tag_length_variants() {
    for t in [4, 16, 32, 64, 65, 128] {
        let tag = argon2d(b"password", b"saltsalt", 1, 8, 1, t, &Options::default()).unwrap();
        assert_eq!(tag.len(), t as usize);
    }
}

#[test]
fn multi_lane_parameters() {
    let tag = argon2d(&filled(32, 0x01), &filled(16, 0x02), 3, 32, 4, 32, &Options::default()).unwrap();
    assert_eq!(tag.len(), 32);
}

#[test]
fn multiple_passes() {
    let t1 = argon2d(b"password", b"saltsalt", 1, 8, 1, 32, &Options::default()).unwrap();
    let t2 = argon2d(b"password", b"saltsalt", 2, 8, 1, 32, &Options::default()).unwrap();
    let t3 = argon2d(b"password", b"saltsalt", 3, 8, 1, 32, &Options::default()).unwrap();
    assert_ne!(t1, t2);
    assert_ne!(t2, t3);
    assert_ne!(t1, t3);
}
