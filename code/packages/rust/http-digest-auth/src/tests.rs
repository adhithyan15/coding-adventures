use super::*;

#[test]
fn published_md5_example_matches() {
    let challenge = DigestChallenge::parse(
        r#"Digest realm="testrealm@host.com", qop="auth,auth-int", nonce="dcd98b7102dd2f0e8b11d0f600bfb0c093", opaque="5ccc069c403ebaf9f0171e9517f40e41""#,
    )
    .unwrap();
    let header = challenge
        .authorization(
            "Mufasa",
            "Circle Of Life",
            "GET",
            "/dir/index.html",
            "0a4f113b",
            1,
        )
        .unwrap();
    assert!(header.contains("response=\"6629fae49393a05397450978507c4ef1\""));
    assert!(header.contains("qop=auth, nc=00000001, cnonce=\"0a4f113b\""));
}

#[test]
fn published_sha256_example_matches() {
    let challenge = DigestChallenge::parse(
        r#"Digest realm="http-auth@example.org", qop="auth, auth-int", algorithm=SHA-256, nonce="7ypf/xlj9XXwfDPEoM4URrv/xwf94BcCAzFZH4GiTo0v", opaque="FQhe/qaU925kfnzjCev0ciny7QMkPqMAFRtzCUYo5tdS""#,
    )
    .unwrap();
    let header = challenge
        .authorization(
            "Mufasa",
            "Circle of Life",
            "GET",
            "/dir/index.html",
            "f2/wE4q74E6zIJEtWaHKaf5wv/H5QzzpXusqGemxURZJ",
            1,
        )
        .unwrap();
    assert!(header.contains(
        "response=\"753927fa0e85d155564e2e272a28d1802ca10daf4496794697cf8db5856cb6c1\""
    ));
    assert_eq!(challenge.algorithm(), DigestAlgorithm::Sha256);
}

#[test]
fn parses_session_and_legacy_variants() {
    let challenge = DigestChallenge::parse(
        r#"Digest realm="camera", nonce="n\"once", algorithm=MD5-sess, stale=true"#,
    )
    .unwrap();
    assert_eq!(challenge.algorithm(), DigestAlgorithm::Md5Sess);
    assert_eq!(challenge.qop(), DigestQop::Legacy);
    assert!(challenge.stale());
    let header = challenge
        .authorization("root", "secret", "GET", "/status", "client", 0)
        .unwrap();
    assert!(!header.contains("qop="));
    assert!(header.contains("nonce=\"n\\\"once\""));
}

#[test]
fn rejects_ambiguous_or_unsafe_challenges() {
    assert!(matches!(
        DigestChallenge::parse(r#"Digest realm="a", realm="b", nonce="n""#),
        Err(DigestAuthError::DuplicateDirective(name)) if name == "realm"
    ));
    assert!(matches!(
        DigestChallenge::parse(r#"Digest realm="a", nonce="n", qop="auth-int""#),
        Err(DigestAuthError::UnsupportedQop)
    ));
    assert!(matches!(
        DigestChallenge::parse("Digest realm=\"a\r\nb\", nonce=\"n\""),
        Err(DigestAuthError::UnsafeText("challenge"))
    ));
    assert!(matches!(
        DigestChallenge::parse(r#"Basic realm="a""#),
        Err(DigestAuthError::WrongScheme)
    ));
}

#[test]
fn authorization_rejects_injection_and_zero_nonce_count() {
    let challenge =
        DigestChallenge::parse(r#"Digest realm="camera", nonce="nonce", qop="auth""#).unwrap();
    assert!(challenge
        .authorization("root", "secret", "GET\r\nInjected", "/", "c", 1)
        .is_err());
    assert!(challenge
        .authorization("root", "secret", "GET", "/", "c", 0)
        .is_err());
}
