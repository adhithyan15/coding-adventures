//! `http_url`: a subset of the WHATWG URL Standard's writing grammar.
//! <https://url.spec.whatwg.org/#url-writing>

mod support;

use support::{oracles::http_url as oracle, *};

const ACCEPT: &[&str] = &[
    "http://a",
    "https://example.com",
    "HTTPS://Example.COM/",
    "http://example.com:80/a/b.html",
    "http://example.com:/",
    "http://example.com:00065535",
    "http://example.com:0",
    "http://192.0.2.1:8080/x?y=1&z=%20#top",
    "http://a.b//c/./../%2e",
    "http://a.b?q/?",
    "http://a.b#/?",
    "http://a.b/é/日本?q=é#é",
    "http://a.b/!$&'()*+,-.:;=@_~",
    "http://a.b/\u{A0}\u{10FFFD}",
    "http://1.2.3.a",
    "http://ab-cd.ex-a-y",
];
const REJECT: &[&str] = &[
    "",
    "example.com",
    "//example.com",
    "http:/example.com",
    "http:example.com",
    "http://",
    "http:///path",
    "ftp://example.com",
    "javascript:alert(1)",
    "http://user@example.com",
    "http://user:pw@example.com",
    "http://example.com\\@evil.com",
    "http://exa mple.com",
    "http://example.com/a b",
    "http://example.com:65536",
    "http://example.com:99999",
    "http://example.com:8a",
    "http://example.com::80",
    "http://-a.com",
    "http://a-.com",
    "http://a..com",
    "http://a.com.",
    "http://a_b.com",
    "http://ab--c.com",
    "http://ab-cd.ex--y",
    "http://xn--bcher-kva.example",
    "http://é.com",
    "http://256.1.1.1",
    "http://1.2.3",
    "http://01.2.3.4",
    "http://123",
    "http://0x7f.1",
    "http://[::1]/",
    "http://a.b/%",
    "http://a.b/%2",
    "http://a.b/%zz",
    "http://a.b/<>",
    "http://a.b/{}",
    "http://a.b/|",
    "http://a.b/[",
    "http://a.b/#a#b",
    "http://a.b/\u{80}",
    "http://a.b/\u{FDD0}",
    "http://a.b/\u{FFFF}",
    "http://a.b/\u{10FFFF}",
    " http://a.b",
    "http://a.b\n",
];
const PIECES: &[&str] = &[
    "a", "b", "1", "2", "5", ".", "-", "/", ":", "?", "#", "%", "@", " ", "é", "[", "%4", "--",
    "http://", "65536", "\u{9F}", "\u{FFFE}",
];

#[test]
fn conformance() {
    for name in ["http_url", "http_url_text"] {
        vectors(name, oracle, ACCEPT, REJECT);
    }
}

#[test]
fn agrees_with_the_oracle() {
    // Control: any port number.
    fn any_port(s: &str) -> bool {
        oracle(s)
            || (s.starts_with("http://example.com:") && s.ends_with("a/b.html"))
            || oracle(&s.replace(":65536", ":1"))
    }
    let mut seeds: Vec<&str> = ACCEPT.to_vec();
    seeds.extend(["http://a.b:65536", "http://a.b:65535/x"]);
    differential("http_url", oracle, any_port, &seeds, PIECES);
}

/// The limits of the domain, and what the subset refuses in a label.
#[test]
fn the_domain_limits_and_refused_labels() {
    let pattern = whole("http_url");
    let label = |n: usize| "a".repeat(n);
    assert!(accepts(&pattern, &format!("http://{}.com", label(63))));
    assert!(!accepts(&pattern, &format!("http://{}.com", label(64))));
    let l = label(63);
    let longest = format!("{l}.{l}.{l}.{}", label(61));
    assert_eq!(longest.len(), 253);
    assert!(accepts(&pattern, &format!("http://{longest}:80/x")));
    assert!(!accepts(&pattern, &format!("http://a{longest}")));
    // CheckHyphens: any label with "--" third and fourth, not only "xn--".
    for host in ["ab--c.com", "a.r3--x.com", "xn--a.com", "a_b.com", "a.b_c"] {
        assert!(!accepts(&pattern, &format!("http://{host}/")), "{host}");
    }
}

#[test]
fn every_port() {
    let pattern = whole("http_url");
    for port in 0..100_000_u32 {
        let text = format!("http://a:{port}");
        assert_eq!(accepts(&pattern, &text), port <= 65_535, "{text}");
    }
}

/// Every character, in a path and in a query.
#[test]
fn every_character_in_path_and_query() {
    let pattern = whole("http_url");
    let mut members = 0;
    for c in (0..=0x10_FFFF).filter_map(char::from_u32) {
        for text in [format!("http://a/x{c}"), format!("http://a?x{c}")] {
            let found = accepts(&pattern, &text);
            assert_eq!(found, oracle(&text), "U+{:04X}", u32::from(c));
            members += u32::from(found);
        }
    }
    println!("http_url: every scalar in a path and a query, {members} accepted");
}

#[test]
fn the_parts_are_captured() {
    let found = search("http_url")
        .replace(
            "HTTPS://a.example:443/p/q?r=1#s",
            "{value.scheme}|{value.host}|{value.port}|{value.path}|{value.query}|{value.fragment}",
        )
        .unwrap();
    assert_eq!(found, "HTTPS|a.example|443|/p/q|r=1|s");
}

#[test]
fn explains_as_unambiguous_and_linear() {
    // Unambiguous, with one thing not looked at: `safex-lang` cannot check a
    // repetition with a look-ahead in it for *harmless* splits, and says so.
    // Ambiguity that would change a result is checked in full.
    explains_with_unchecked_warnings("http_url");
}

#[test]
fn hostile_inputs_stay_linear() {
    for (label, unit) in [
        ("letters", "a"),
        ("urls", "http://a.b/c "),
        ("non-ASCII", "é"),
    ] {
        linear(label, "http_url", |n| unit.repeat(n / unit.len()));
    }
    linear("long path", "http_url", |n| {
        format!("http://a.b{}", "/x".repeat(n / 2))
    });
    linear("long bad query", "http_url", |n| {
        format!("http://a.b?{} ", "%41".repeat(n / 3))
    });
}
