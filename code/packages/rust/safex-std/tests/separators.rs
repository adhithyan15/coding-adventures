//! Which separators a list of a `NAME_text` variant may be **split** at.
//!
//! A user validates a list with `NAME_text, repeated, separated by "S"`, then
//! splits the accepted text at `S` to read the items. That is safe only when
//! no item can hold the separator. **Nothing in the compiler checks it**: its
//! ambiguity check asks whether the *list* can be read two ways, which is a
//! different question.
//!
//! ```text
//!   mime_type_text separated by ", "           compiles (SFX-LIM-007-W only)
//!
//!   the text       text/plain;x=", text/html, a/b;y="
//!   as a list      ONE item: the commas are inside x's quoted string
//!   split at ", "  text/plain;x="  |  text/html  |  a/b;y="
//!                                     ^^^^^^^^^ a value nobody wrote
//! ```
//!
//! ## The argument
//!
//! Let `A` be the **alphabet** of a variant: every character some item can
//! consume. Let `S` hold a character `f` that is not in `A`, exactly once, at
//! offset `i`. In `item S item S item`, `f` then occurs only inside the
//! separators, once each, at offset `i`. So wherever `S` occurs, its `f` lies
//! on a separator's `f`, and the occurrence *is* that separator. Splitting at
//! `S` gives back the items, and nothing else.
//!
//! `A` is read off the lowered pattern: a character is consumed only by a
//! literal or a set outside a look-ahead or look-behind. That is a finite walk
//! of the grammar, and the test below puts **every scalar value** to it. A
//! character in `A` is shown to be really held by some accepted item, so no
//! entry is an over-approximation.

mod support;

use safex_lang::safex_vm::ir::{NodeId, NodeKind, Pattern};
use safex_lang::{compile_with, lower_ir, Modules, Options, Parameters};
use safex_std::{lock, BuiltIn, CompiledPattern, StdLoader, BUILT_INS};
use support::{accepts, generate, whole, Rng};

/// Every literal character and set range that consumes input under `at`.
fn consumed(pattern: &Pattern, at: NodeId, out: &mut Vec<(u32, u32)>) {
    match &pattern.nodes[at.0].kind {
        NodeKind::Literal { text, .. } => {
            out.extend(text.chars().map(|c| (u32::from(c), u32::from(c))));
        }
        NodeKind::Set { ranges } => out.extend_from_slice(ranges),
        NodeKind::Seq(children) | NodeKind::Choice(children) => {
            for &child in children {
                consumed(pattern, child, out);
            }
        }
        NodeKind::Repeat { child, .. } | NodeKind::Capture { child, .. } => {
            consumed(pattern, *child, out);
        }
        // A look-ahead or look-behind tests text and consumes none.
        NodeKind::Context { .. } | NodeKind::Position(_) => {}
        other => panic!("a node this walk does not know: {other:?}"),
    }
}

fn alphabet(name: &str) -> Vec<(u32, u32)> {
    let built_in = BuiltIn::named(name).unwrap_or_else(|| panic!("no built-in {name}"));
    let library = StdLoader::new();
    let lock = lock();
    let pattern = lower_ir(
        &built_in.whole_text_source(),
        None,
        &Parameters::new(),
        &Options::default(),
        &Modules::from_loader(&library).pinned(&lock),
    )
    .unwrap_or_else(|e| panic!("{name}: {e}"));
    let mut out = Vec::new();
    consumed(&pattern, pattern.root, &mut out);
    out
}

fn ascii_and(extra: &str, c: char) -> bool {
    c.is_ascii_alphanumeric() || extra.contains(c)
}

fn email_character(c: char) -> bool {
    ascii_and("!#$%&'*+-./=?@^_`{|}~", c)
}

fn date_character(c: char) -> bool {
    c.is_ascii_digit() || c == '-'
}

fn time_character(c: char) -> bool {
    c.is_ascii_digit() || ":.+-Zz".contains(c)
}

fn date_time_character(c: char) -> bool {
    time_character(c) || c == 'T' || c == 't'
}

fn version_character(c: char) -> bool {
    ascii_and(".-+", c)
}

/// The URL code points, `%` and `#`.
fn url_character(c: char) -> bool {
    let n = u32::from(c);
    ascii_and("!$&'()*+,-./:;=?@_~%#", c)
        || (0xA0..=0x10_FFFD).contains(&n)
            && !(0xFDD0..=0xFDEF).contains(&n)
            && n & 0xFFFE != 0xFFFE
}

/// Tab, printable ASCII with the space, and `obs-text`.
fn mime_character(c: char) -> bool {
    matches!(c, '\t' | ' '..='~' | '\u{80}'..='\u{FF}')
}

/// One variant: what SAFEX22 §5.1 says an item can hold, and the texts an
/// item holding `{}` may be written in.
struct Variant {
    name: &'static str,
    holds: fn(char) -> bool,
    witnesses: &'static [&'static str],
}

const EMAIL: &[&str] = &["a{}@a", "a@a{}a", "a{}a"];
const TIME: &[&str] = &[
    "00:00:0{}Z",
    "00{}00:00Z",
    "00:00:00{}0Z",
    "00:00:00{}",
    "00:00:00{}00:00",
];
const DATE_TIME: &[&str] = &[
    "2000-01-01T00:00:0{}Z",
    "2000-01-01T00{}00:00Z",
    "2000-01-01T00:00:00{}0Z",
    "2000-01-01T00:00:00{}",
    "2000-01-01T00:00:00{}00:00",
    "2000-01-01{}00:00:00Z",
    "2000{}01-01T00:00:00Z",
];

const VARIANTS: &[Variant] = &[
    Variant {
        name: "email_address_text",
        holds: email_character,
        witnesses: EMAIL,
    },
    Variant {
        name: "dot_atom_email_address_text",
        holds: email_character,
        witnesses: EMAIL,
    },
    Variant {
        name: "full_date_text",
        holds: date_character,
        witnesses: &["200{}-01-01", "2000{}01-01"],
    },
    Variant {
        name: "full_time_text",
        holds: time_character,
        witnesses: TIME,
    },
    Variant {
        name: "date_time_text",
        holds: date_time_character,
        witnesses: DATE_TIME,
    },
    Variant {
        name: "semantic_version_text",
        holds: version_character,
        witnesses: &["1.0.0-a{}a", "1.0.0{}a", "{}.0.0", "1{}0.0"],
    },
    Variant {
        name: "http_url_text",
        holds: url_character,
        witnesses: &["http://a/?{}", "http://a/{}41", "http://a/{}"],
    },
    Variant {
        name: "mime_type_text",
        holds: mime_character,
        witnesses: &[
            "a/a;a=\"{}\"",
            "a/a;a=\"\\{}\"",
            "a{}a/a",
            "a/a{}",
            "a/a;a{}a",
        ],
    },
];

#[test]
fn every_variant_is_listed() {
    let variants: Vec<&str> = BUILT_INS
        .iter()
        .map(BuiltIn::name)
        .filter(|n| n.ends_with("_text"))
        .collect();
    let listed: Vec<&str> = VARIANTS.iter().map(|v| v.name).collect();
    assert_eq!(variants, listed);
}

/// The table is exact over every scalar value: nothing outside it is consumed
/// by the grammar, and everything inside it is held by some accepted item.
#[test]
fn the_characters_an_item_can_hold_are_exactly_the_documented_ones() {
    for v in VARIANTS {
        let ranges = alphabet(v.name);
        let pattern = whole(v.name);
        let mut held = 0;
        for c in (0..=0x10_FFFF).filter_map(char::from_u32) {
            let n = u32::from(c);
            let consumable = ranges.iter().any(|&(low, high)| (low..=high).contains(&n));
            assert_eq!(consumable, (v.holds)(c), "{}: {c:?}", v.name);
            if consumable {
                let found = v
                    .witnesses
                    .iter()
                    .any(|w| accepts(&pattern, &w.replace("{}", c.encode_utf8(&mut [0; 4]))));
                assert!(found, "{}: no item holds {c:?}", v.name);
                held += 1;
            }
        }
        println!("{}: an item can hold {held} characters", v.name);
    }
}

fn list(item: &str, separator: &str) -> CompiledPattern {
    let module = BuiltIn::named(item)
        .unwrap_or_else(|| panic!("no built-in {item}"))
        .module();
    let escaped = separator
        .replace('\n', "\\n")
        .replace('\r', "\\u{D}")
        .replace('\t', "\\t");
    let source = format!(
        "use {item} from \"{module}\"\n\npattern list:\n    whole text\n    \
         {item}, repeated, separated by \"{escaped}\"\n"
    );
    let library = StdLoader::new();
    let lock = lock();
    compile_with(
        &source,
        None,
        &Parameters::new(),
        &Options::default(),
        &Modules::from_loader(&library).pinned(&lock),
    )
    .unwrap_or_else(|e| panic!("{item} {separator:?}: {e}"))
}

/// Every separator the documents name as safe: it holds, once, a character no
/// item can. An accepted list splits into items each of which the capturing
/// built-in accepts, and a list of items splits back into the same items.
#[test]
fn a_safe_separator_splits_into_the_items() {
    const EMAILS: &[&str] = &[",", ";", " ", "\t", "\n", ", ", "\r\n"];
    const DATES: &[&str] = &[",", ";", " ", "\t", "\n", ", ", "|", "/", "\r\n"];
    const URLS: &[&str] = &[" ", "\t", "\n", "\r\n", "|", ", "];
    const MIMES: &[&str] = &["\n", "\r\n", ",\n"];
    let cases: [(&str, &[&str], &[&str]); 8] = [
        ("email_address", EMAILS, &["a@b", ".a..|x@b-c.d", "a@1"]),
        ("dot_atom_email_address", EMAILS, &["a@b", "a.b|c@d.e"]),
        ("full_date", DATES, &["2000-02-29", "2023-12-31"]),
        ("full_time", DATES, &["00:00:00Z", "23:59:60.5-23:59"]),
        ("date_time", DATES, &["2000-02-29t00:00:00+01:00"]),
        ("semantic_version", DATES, &["1.0.0", "1.2.3-a.1+b-2"]),
        (
            "http_url",
            URLS,
            &["http://a", "https://a.com/x,?q=,;#,", "http://192.0.2.1:/,"],
        ),
        ("mime_type", MIMES, &["a/b", "a/b;x=\", ;\t|\"", "a/b ; "]),
    ];
    for (name, separators, items) in cases {
        let variant = VARIANTS
            .iter()
            .find(|v| v.name.strip_suffix("_text") == Some(name))
            .unwrap_or_else(|| panic!("no variant of {name}"));
        let capturing = whole(name);
        for &separator in separators {
            let once = separator
                .chars()
                .any(|f| !(variant.holds)(f) && separator.matches(f).count() == 1);
            assert!(once, "{name}: {separator:?} is not covered by the argument");
            let many = list(variant.name, separator);
            // Items in, the same items out.
            let written: Vec<&str> = items.iter().chain(items).copied().collect();
            let text = written.join(separator);
            assert!(accepts(&many, &text), "{name} {separator:?}: {text:?}");
            assert_eq!(text.split(separator).collect::<Vec<_>>(), written);
            // Any accepted text, however it was made, splits into items.
            let seeds = [items[0].to_owned(), text];
            let seeds: Vec<&str> = seeds.iter().map(String::as_str).collect();
            let pieces = [separator, items[0], "a", "1", ".", "-", ",", " ", "\"", "@"];
            let mut rng = Rng(0x5AFE_57D0_0000_0003);
            let mut accepted = 0;
            for _ in 0..3_000 {
                let text = generate(&mut rng, &seeds, &pieces);
                if accepts(&many, &text) {
                    accepted += 1;
                    for piece in text.split(separator) {
                        assert!(
                            accepts(&capturing, piece),
                            "{name} {separator:?}: {piece:?} of {text:?}"
                        );
                    }
                }
            }
            assert!(accepted > 100, "{name} {separator:?}: {accepted}");
        }
    }
}

/// Unsafe separators, each with a text the list accepts whose split is not
/// its items: `(variant, separator, ONE item, a piece of the split)`. Where
/// the piece is itself accepted, a value has been smuggled.
const UNSAFE: &[(&str, &str, &str, &str, bool)] = &[
    (
        "mime_type",
        ", ",
        "text/plain;x=\", text/html, a/b;y=\"",
        "text/html",
        true,
    ),
    (
        "mime_type",
        ",",
        "text/plain;x=\",text/html,a/b;y=\"",
        "text/html",
        true,
    ),
    (
        "mime_type",
        ";",
        "a/b;x=\";text/html;y=\"",
        "text/html",
        true,
    ),
    ("mime_type", " ", "a/b;x=\" text/html \"", "text/html", true),
    (
        "mime_type",
        "\t",
        "a/b;x=\"\ttext/html\t\"",
        "text/html",
        true,
    ),
    ("mime_type", "|", "a/b;x=\"|text/html|\"", "text/html", true),
    (
        "http_url",
        ",",
        "http://a.com/?u=,http://evil.example",
        "http://evil.example",
        true,
    ),
    (
        "http_url",
        ";",
        "http://a.com/?u=;http://evil.example",
        "http://evil.example",
        true,
    ),
    ("email_address", "|", "x|admin@b", "admin@b", true),
    ("email_address", "/", "x/admin@b", "admin@b", true),
    ("email_address", ".", "a@b.co", "co", false),
    ("email_address", "-", "a@b-co", "co", false),
    ("dot_atom_email_address", "|", "x|admin@b", "admin@b", true),
    ("full_date", "-", "2024-01-02", "01", false),
    ("full_time", ":", "00:00:00Z", "00", false),
    ("full_time", "+", "00:00:00+00:00", "00:00", false),
    ("date_time", "-", "2024-01-02T00:00:00Z", "01", false),
    ("semantic_version", "-", "1.0.0-2.0.0", "2.0.0", true),
    ("semantic_version", "+", "1.0.0+2.0.0", "2.0.0", false),
    ("semantic_version", ".", "1.0.0", "0", false),
];

#[test]
fn an_unsafe_separator_splits_into_something_else() {
    for &(name, separator, item, piece, smuggled) in UNSAFE {
        let text = format!("{name}_text");
        // One item, so the split should give back that one item.
        assert!(accepts(&whole(&text), item), "{name}: {item:?}");
        assert!(accepts(&list(&text, separator), item), "{name}: {item:?}");
        let pieces: Vec<&str> = item.split(separator).collect();
        assert!(pieces.len() > 1 && pieces.contains(&piece), "{pieces:?}");
        // For `+` the second version is build metadata, itself a version.
        let accepted = accepts(&whole(name), piece);
        assert!(!smuggled || accepted, "{name}: {piece:?}");
    }
}

/// A report, or its absence, says nothing about whether splitting is safe.
/// These are the warnings on lists that **cannot** be split.
#[test]
fn the_compiler_does_not_report_an_unsafe_separator() {
    let codes = |name: &str, separator: &str| -> Vec<&'static str> {
        list(name, separator)
            .warnings
            .iter()
            .map(|d| d.code.as_str())
            .collect()
    };
    // The check did not run at all.
    for separator in [", ", ",", ";", " "] {
        assert_eq!(codes("mime_type_text", separator), ["SFX-LIM-007-W"]);
    }
    assert_eq!(codes("full_date_text", "-"), ["SFX-LIM-007-W"]);
    // A warning about splits that change nothing, not about this one.
    assert_eq!(codes("http_url_text", ","), ["SFX-AMBIG-004-W"]);
    // Nothing at all: the list does have only one reading.
    assert!(codes("full_time_text", ":").is_empty());
    assert_eq!(codes("semantic_version_text", "+"), ["SFX-AMBIG-004-W"]);
    assert!(codes("email_address_text", "|").is_empty());
}

/// A library's "split into lines" or "split on white space" breaks at more
/// than the separator that was checked. Items hold those characters.
#[test]
fn split_at_the_separator_itself_not_at_any_white_space() {
    for (name, item) in [
        ("http_url_text", "http://a/?\u{2028}"),
        ("http_url_text", "http://a/?\u{A0}http://evil.example"),
        ("http_url_text", "http://a/?\u{3000}http://evil.example"),
        ("mime_type_text", "a/b;x=\"\u{85}text/html\""),
        ("mime_type_text", "a/b;x=\"\u{A0}text/html\""),
    ] {
        assert!(accepts(&list(name, "\n"), item), "{name}: {item:?}");
        // U+2028 and U+0085 are line breaks to Unicode (and to Python's
        // `splitlines`); Rust's `split_whitespace` breaks at all of these.
        assert!(item.split_whitespace().count() > 1 || item.contains(['\u{2028}', '\u{85}']));
        assert_eq!(item.split('\n').count(), 1);
    }
}
