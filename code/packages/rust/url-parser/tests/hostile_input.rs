//! Hostile-input tests for `url-parser` (slice LP-5 of epic #21869).
//!
//! A URL parser sits on a trust boundary: its input is attacker text.  The
//! contract under attack is: every input yields an `Err` or a well-defined,
//! documented `Ok` -- never a panic -- and the work done grows linearly with
//! the input length.
//!
//! Attack classes covered here:
//!
//! 1. Huge components: a 1e6-character host, path, query, userinfo.
//! 2. Dot-segment storms: 1e5 `../` and `./` segments (normalisation).
//! 3. IPv6 bracket edge cases: unclosed `[`, `[]`, `[::1`, nested brackets,
//!    zone ids (`%25eth0`), garbage inside the brackets, junk after `]`.
//! 4. Invalid percent-encoding: `%`, `%G1`, `%F`, truncated UTF-8 after
//!    decoding, 1e6 escapes.
//! 5. Control characters: NUL, tab, newline, CR inside every component.
//! 6. IDNA / punycode: this crate does NO IDNA processing.  `xn--` labels,
//!    invalid punycode, 1e5-char labels and mixed scripts are carried through
//!    verbatim (host is only ASCII-lowercased by `to_lowercase`).  We assert
//!    "no panic, host preserved", which is the documented behaviour.
//! 7. Ports: 65535 ok, 65536 and a 1e3-digit port are `InvalidPort`.
//! 8. Degenerate shapes: empty, scheme-only, `://`, and every prefix of
//!    several representative URLs (also every char-boundary prefix of a
//!    multi-byte URL).
//!
//! Linear scaling is checked without asserting wall-clock bounds: each
//! operation is timed at size n and 8n (best of five) and the ratio must stay
//! below 32 (linear predicts 8, quadratic predicts 64).

use std::time::Instant;
use url_parser::{percent_decode, percent_encode, Url, UrlError};

/// Best-of-five wall time of `f`, in nanoseconds (never 0).
fn best_of_5(mut f: impl FnMut()) -> u128 {
    (0..5)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed().as_nanos().max(1)
        })
        .min()
        .unwrap()
}

/// Assert that `work(8n)` costs less than 32x `work(n)`.
fn assert_linear(n: usize, work: impl Fn(usize)) {
    let small = best_of_5(|| work(n));
    let large = best_of_5(|| work(8 * n));
    assert!(
        large < small * 32,
        "super-linear scaling: n={n} took {small}ns, 8n took {large}ns"
    );
}

// ---------------------------------------------------------------- huge input

#[test]
fn huge_host_path_query_userinfo_do_not_panic() {
    let big = "a".repeat(1_000_000);
    let u = Url::parse(&format!("http://{big}/")).unwrap();
    assert_eq!(u.host.as_deref().map(str::len), Some(1_000_000));
    let u = Url::parse(&format!("http://h/{big}")).unwrap();
    assert_eq!(u.path.len(), 1_000_001);
    let u = Url::parse(&format!("http://h/?{big}#{big}")).unwrap();
    assert_eq!(u.query.as_deref().map(str::len), Some(1_000_000));
    assert_eq!(u.fragment.as_deref().map(str::len), Some(1_000_000));
    let u = Url::parse(&format!("http://{big}@h/")).unwrap();
    assert_eq!(u.userinfo.as_deref().map(str::len), Some(1_000_000));
    // Canonicalisation and round trip of the huge path are fine too.
    let u = Url::parse(&format!("http://h/{big}")).unwrap();
    assert_eq!(u.canonicalize().unwrap().path.len(), 1_000_001);
    assert_eq!(u.to_url_string().len(), "http://h/".len() + 1_000_000);
}

#[test]
fn many_at_signs_and_colons_are_linear() {
    assert_linear(20_000, |n| {
        let _ = Url::parse(&format!("http://{}h/", "@".repeat(n)));
        let _ = Url::parse(&format!("http://{}h:80/", ":".repeat(n)));
        let _ = Url::parse(&format!("http://{}", "[".repeat(n)));
        let _ = Url::parse(&format!("{}://h", "a".repeat(n)));
    });
}

// ------------------------------------------------------------- dot segments

#[test]
fn dot_dot_storm_collapses_to_root() {
    let rel = "../".repeat(100_000);
    let base = Url::parse("http://h/a/b/c").unwrap();
    let r = base.resolve(&rel).unwrap();
    assert_eq!(r.path, "/");
    let r = base.resolve(&format!("/{rel}x")).unwrap();
    assert_eq!(r.path, "/x");
    let u = Url::parse(&format!("http://h/{rel}x")).unwrap();
    assert_eq!(u.canonicalize().unwrap().path, "/x");
    let u = Url::parse(&format!("http://h/{}", "./".repeat(100_000))).unwrap();
    assert_eq!(u.canonicalize().unwrap().path, "/");
}

#[test]
fn deep_path_then_dot_dot_back_is_linear_and_correct() {
    // 1e5 pushed segments, then 1e5 pops: the stack-based implementation
    // must not rescan the output for every `..`.
    let path = format!("/{}{}x", "a/".repeat(100_000), "../".repeat(100_000));
    let u = Url::parse(&format!("http://h{path}")).unwrap();
    assert_eq!(u.canonicalize().unwrap().path, "/x");
    assert_linear(10_000, |n| {
        let p = format!("/{}{}x", "a/".repeat(n), "../".repeat(n));
        let u = Url::parse(&format!("http://h{p}")).unwrap();
        u.canonicalize().unwrap();
    });
    assert_linear(10_000, |n| {
        let base = Url::parse("http://h/a/b").unwrap();
        base.resolve(&"../".repeat(n)).unwrap();
    });
}

// -------------------------------------------------------------------- IPv6

#[test]
fn ipv6_bracket_edge_cases_never_panic() {
    let cases = [
        "http://[",
        "http://[]",
        "http://[::1",
        "http://[::1/",
        "http://[::1]",
        "http://[::1]:80",
        "http://[::1]:",
        "http://[::1]:99999",
        "http://[::1]junk",
        "http://[[::1]]",
        "http://[[::1]",
        "http://[::1]]",
        "http://]::1[",
        "http://[fe80::1%25eth0]:8080/",
        "http://[fe80::1%eth0]/",
        "http://[zz:gg:hh]/",
        "http://[\u{1F600}]/",
        "http://[::1]@[::2]/",
        "http://user@[::1]:8080/p",
        "http://[:",
        "http://[]:",
        "http://[]:80",
    ];
    for c in cases {
        let _ = Url::parse(c); // Ok or Err, never a panic
    }
    // Documented results of a few of them.
    let u = Url::parse("http://[::1]:8080/p").unwrap();
    assert_eq!(u.host.as_deref(), Some("[::1]"));
    assert_eq!(u.port, Some(8080));
    // Unclosed bracket: the whole authority is kept as an (odd) host.
    let u = Url::parse("http://[::1").unwrap();
    assert_eq!(u.host.as_deref(), Some("[::1"));
    assert_eq!(u.port, None);
    // Empty brackets are carried through as a host; no IPv6 validation here.
    assert_eq!(
        Url::parse("http://[]/").unwrap().host.as_deref(),
        Some("[]")
    );
    // `[::1]:` has an empty port string, which is not a valid port.
    assert_eq!(Url::parse("http://[::1]:"), Err(UrlError::InvalidPort));
    assert_eq!(Url::parse("http://[::1]:99999"), Err(UrlError::InvalidPort));
    // Zone id is kept verbatim inside the host.
    let u = Url::parse("http://[fe80::1%25eth0]/").unwrap();
    assert_eq!(u.host.as_deref(), Some("[fe80::1%25eth0]"));
}

// ------------------------------------------------------ percent-encoding

#[test]
fn invalid_percent_encoding_is_an_error() {
    for bad in [
        "%", "%G1", "%F", "%1", "a%", "a%4", "%zz", "%%41", "%4G", "%é1",
    ] {
        assert_eq!(
            percent_decode(bad),
            Err(UrlError::InvalidPercentEncoding),
            "{bad:?}"
        );
    }
    // Truncated / invalid UTF-8 after decoding.
    for bad in ["%C3", "%E2%82", "%FF", "%80", "%F0%9F%98", "%C0%AF"] {
        assert_eq!(
            percent_decode(bad),
            Err(UrlError::InvalidPercentEncoding),
            "{bad:?}"
        );
    }
    // Valid multi-byte sequence decodes.
    assert_eq!(percent_decode("%E2%82%AC").unwrap(), "\u{20AC}");
    // Valid escape as the very last bytes of input must work.
    assert_eq!(percent_decode("a%41").unwrap(), "aA");
    assert_eq!(percent_decode("%41").unwrap(), "A");
}

#[test]
fn canonicalize_reports_bad_escapes_in_every_component() {
    for url in [
        "http://u%@h/",
        "http://h/%G1",
        "http://h/p?%",
        "http://h/p#%4",
        "http://h/p%",
    ] {
        let u = Url::parse(url).unwrap();
        assert_eq!(
            u.canonicalize(),
            Err(UrlError::InvalidPercentEncoding),
            "{url}"
        );
    }
}

#[test]
fn million_escapes_are_linear() {
    let enc = "%41".repeat(1_000_000);
    assert_eq!(percent_decode(&enc).unwrap().len(), 1_000_000);
    assert_eq!(percent_encode(&"\u{20AC}".repeat(100_000)).len(), 900_000);
    assert_linear(20_000, |n| {
        let s = "%7e%2F".repeat(n);
        percent_decode(&s).unwrap();
        let u = Url::parse(&format!("http://h/{s}?{s}#{s}")).unwrap();
        u.canonicalize().unwrap();
    });
}

// ------------------------------------------------------- control characters

#[test]
fn nul_tab_newline_inside_url_are_well_defined() {
    for ctl in ["\0", "\t", "\n", "\r", "\r\n", "\u{0B}", "\u{7F}", "\u{85}"] {
        for tmpl in [
            "ht{}tp://h/",
            "http://h{}ost/",
            "http://us{}er@h/",
            "http://h:8{}0/",
            "http://h/pa{}th",
            "http://h/?q{}x",
            "http://h/#f{}x",
            "{}http://h/",
            "http://h/{}",
        ] {
            let url = tmpl.replace("{}", ctl);
            let _ = Url::parse(&url);
            if let Ok(u) = Url::parse(&url) {
                let _ = u.canonicalize();
                let _ = u.to_url_string();
            }
            if let Ok(b) = Url::parse("http://h/a/b") {
                let _ = b.resolve(&url);
            }
        }
    }
    // Documented results.  A control char inside the scheme is rejected.
    assert_eq!(Url::parse("ht\ttp://h/"), Err(UrlError::InvalidScheme));
    assert_eq!(Url::parse("ht\0tp://h/"), Err(UrlError::InvalidScheme));
    // A control char inside the port makes the port-looking tail part of the
    // host (no digit-only suffix), so the parse succeeds with no port.
    assert_eq!(Url::parse("http://h:8\n0/").unwrap().port, None);
    // Leading/trailing ASCII whitespace is trimmed; interior is preserved.
    assert_eq!(
        Url::parse("\t http://h/ \n").unwrap().host.as_deref(),
        Some("h")
    );
    assert_eq!(Url::parse("http://h/a\0b").unwrap().path, "/a\0b");
}

// ------------------------------------------------------------ IDNA / punycode

#[test]
fn idna_and_punycode_hosts_are_passed_through_verbatim() {
    // The crate performs no IDNA/punycode processing; hosts are lowercased
    // and otherwise untouched.  We only demand no panic and no mangling.
    let long_label = "a".repeat(100_000);
    let hosts = [
        "xn--".to_string(),
        "xn--a".to_string(),
        "xn--zzzzzzzzzzzzzzzzzzzzzzzzzzzz".to_string(),
        "xn--\u{FFFD}".to_string(),
        "xn--bcher-kva.example".to_string(),
        format!("xn--{long_label}.com"),
        format!("{long_label}.{long_label}.com"),
        "m\u{00FC}nchen.\u{4E2D}\u{6587}.\u{0440}\u{0444}".to_string(),
        "p\u{0430}ypal.com".to_string(), // Cyrillic 'a' homograph
        "\u{202E}evil.com".to_string(),  // bidi override
        "a..b".to_string(),
        ".".to_string(),
        "..".to_string(),
        "\u{FF21}\u{FF22}.com".to_string(),
    ];
    for h in &hosts {
        let u = Url::parse(&format!("http://{h}/p")).unwrap();
        assert_eq!(u.host.as_deref(), Some(h.to_lowercase().as_str()));
        u.canonicalize().unwrap();
    }
}

// --------------------------------------------------------------------- ports

#[test]
fn port_bounds() {
    assert_eq!(Url::parse("http://h:65535/").unwrap().port, Some(65535));
    assert_eq!(Url::parse("http://h:0/").unwrap().port, Some(0));
    assert_eq!(Url::parse("http://h:00080/").unwrap().port, Some(80));
    assert_eq!(Url::parse("http://h:65536/"), Err(UrlError::InvalidPort));
    assert_eq!(
        Url::parse("http://h:99999999999/"),
        Err(UrlError::InvalidPort)
    );
    let digits = "9".repeat(1_000);
    assert_eq!(
        Url::parse(&format!("http://h:{digits}/")),
        Err(UrlError::InvalidPort)
    );
    let zeros = "0".repeat(1_000);
    assert_eq!(
        Url::parse(&format!("http://h:{zeros}80/")).unwrap().port,
        Some(80)
    );
    // Non-digit "ports" are part of the host, not an error.
    assert_eq!(Url::parse("http://h:8a/").unwrap().port, None);
    assert_eq!(Url::parse("http://h:/").unwrap().port, None);
    assert_eq!(Url::parse("http://h:-1/").unwrap().port, None);
    assert_eq!(Url::parse("http://h:+1/").unwrap().port, None);
    let _ = Url::parse(&format!("http://h:{}/", "9".repeat(1_000_000)));
}

// ----------------------------------------------------- degenerate / prefixes

#[test]
fn degenerate_shapes() {
    assert_eq!(Url::parse(""), Err(UrlError::MissingScheme));
    assert_eq!(Url::parse("   "), Err(UrlError::MissingScheme));
    assert_eq!(Url::parse("://"), Err(UrlError::InvalidScheme));
    assert_eq!(Url::parse("http"), Err(UrlError::MissingScheme));
    assert_eq!(Url::parse(":"), Err(UrlError::MissingScheme));
    assert_eq!(Url::parse("://x"), Err(UrlError::InvalidScheme));
    assert_eq!(Url::parse("1http://h"), Err(UrlError::InvalidScheme));
    assert_eq!(Url::parse("ht\u{00E9}://h"), Err(UrlError::InvalidScheme));
    assert!(Url::parse("http:").unwrap().host.is_none());
    assert!(Url::parse("http://").unwrap().host.is_none());
    assert!(Url::parse("mailto:a@b").unwrap().host.is_none());
    for s in [
        "", "#", "?", "/", "//", ":", "::", "..", "%", "[", "\0", "//[", "///",
    ] {
        let base = Url::parse("http://h/a/b?q#f").unwrap();
        let _ = base.resolve(s);
    }
    let rel = Url::parse("http://h/a").unwrap().resolve("//");
    let _ = rel;
}

#[test]
fn every_prefix_of_representative_urls_is_safe() {
    let urls = [
        "https://user:pa%73s@Example.COM:8443/a/./b/../c%2Fd?x=1&y=%7E#frag%41",
        "http://[fe80::1%25eth0]:80/p?q#f",
        "mailto:someone@example.com?subject=hi",
        "ftp://h/\u{20AC}/\u{1F600}?\u{00E9}#\u{4E2D}",
        "xn--bcher-kva://xn--m\u{00FC}nchen-\u{0430}.de:65535/",
    ];
    for url in urls {
        let base = Url::parse("http://b/x/y").unwrap();
        for (end, _) in url.char_indices().chain(std::iter::once((url.len(), ' '))) {
            let prefix = &url[..end];
            if let Ok(u) = Url::parse(prefix) {
                let _ = u.canonicalize();
                let _ = u.to_url_string();
                let _ = u.authority();
                let _ = u.effective_port();
            }
            let _ = base.resolve(prefix);
            let _ = percent_decode(prefix);
        }
    }
}
