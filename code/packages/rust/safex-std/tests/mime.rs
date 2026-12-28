//! `mime_type`: WHATWG MIME Sniffing, "valid MIME type string", which is
//! HTTP's `media-type` (RFC 9110 §8.3.1).
//! <https://mimesniff.spec.whatwg.org/#valid-mime-type>

mod support;

use support::{oracles::mime_type as oracle, *};

const ACCEPT: &[&str] = &[
    "text/html",
    "TEXT/HTML",
    "application/vnd.api+json",
    "*/*",
    "text/html;charset=UTF-8",
    "text/html; charset=\"utf-8\"",
    "text/html ; charset=utf-8",
    "text/html\t;\ta=b;c=d",
    "a/b;",
    "a/b;;",
    "a/b; ; ",
    "a/b ;\t",
    "a/b;x=\"\"",
    "a/b;x=\"; \\\" \\\\ é\"",
    "a/b;x=\"y\";z=1",
    // `obs-text` as code points: the C1 controls are inside it.
    "a/b;x=\"\u{80}\u{85}\u{9F}\u{FF}\"",
    "a/b;x=\"\\\u{85}\"",
];
const REJECT: &[&str] = &[
    "",
    "text",
    "text/",
    "/html",
    "text//html",
    "text/html/x",
    " text/html",
    "text/html ",
    "text /html",
    "text/ html",
    "text/html\n",
    "téxt/html",
    "text/html;charset",
    "text/html;charset=",
    "text/html;=utf-8",
    "text/html;charset =utf-8",
    "text/html;charset= utf-8",
    "text/html;x=\"unterminated",
    "text/html;x=\"a\"b",
    "text/html;x=a b",
    "text/html;x=é",
    "text/html;x=\"\u{100}\"",
    "text/html;x=\"\u{7F}\"",
    "text/html;x=\"a\nb\"",
    "text/html,text/plain",
    "a/b; x=1 ",
];
const PIECES: &[&str] = &[
    "a", "b", "/", ";", "=", "\"", "\\", " ", "\t", "é", "\u{100}", "\n", ",", "; ", "x=1",
];

#[test]
fn conformance() {
    for name in ["mime_type", "mime_type_text"] {
        vectors(name, oracle, ACCEPT, REJECT);
    }
}

#[test]
fn agrees_with_the_oracle() {
    // Control: trailing blanks forgiven.
    fn trimmed(s: &str) -> bool {
        oracle(s.trim_end_matches([' ', '\t']))
    }
    differential("mime_type", oracle, trimmed, ACCEPT, PIECES);
    exhaustive("mime_type", oracle, &['a', '/', ';', '=', ' ', '"'], 8);
}

#[test]
fn the_parts_are_captured() {
    let found = search("mime_type")
        .replace(
            "text/html; charset=utf-8",
            "{value.type}|{value.subtype}|{value.parameters}",
        )
        .unwrap();
    assert_eq!(found, "text|html|; charset=utf-8");
}

/// A MIME type may hold `,` and `;` inside a quoted string, so a list of them
/// cannot be split at either: here is ONE type that a split turns into three
/// pieces, one of them a type nobody wrote (SAFEX22 §5.1).
#[test]
fn a_quoted_comma_is_part_of_one_type() {
    let one = "text/plain;x=\", text/html, a/b;y=\"";
    for name in ["mime_type", "mime_type_text"] {
        assert!(accepts(&whole(name), one), "{name}");
    }
    let pieces: Vec<&str> = one.split(", ").collect();
    assert_eq!(pieces, ["text/plain;x=\"", "text/html", "a/b;y=\""]);
    let alone = whole("mime_type");
    assert!(accepts(&alone, pieces[1]) && !accepts(&alone, pieces[0]));
}

#[test]
fn explains_as_unambiguous_and_linear() {
    explains_clean("mime_type");
}

#[test]
fn hostile_inputs_stay_linear() {
    for (label, unit) in [("letters", "a"), ("types", "a/b "), ("non-ASCII", "é")] {
        linear(label, "mime_type", |n| unit.repeat(n / unit.len()));
    }
    // Blanks and semicolons: where a careless grammar backtracks.
    linear("many empty", "mime_type", |n| {
        format!("a/b{}x", " ; ".repeat(n / 3))
    });
    linear("long blanks", "mime_type", |n| {
        format!("a/b;{}x", " ".repeat(n))
    });
    linear("long quoted", "mime_type", |n| {
        format!("a/b;x=\"{}", "\\a".repeat(n / 2))
    });
}
