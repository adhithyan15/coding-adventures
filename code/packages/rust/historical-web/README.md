# Historical Web profiles

This dependency-free Rust crate implements two early-Web profiles from
[HWEB00](../../../specs/HWEB00-historical-web.md): CERN's 1991 HTTP/0.9 request
and response rules, and the W3C archive's November 3, 1992 *HTML Tags*
vocabulary. It accepts caller-owned in-memory bytes and strings. It does not
open sockets, fetch URLs, read files, or render markup.

```rust
use coding_adventures_historical_web::{
    decode_http09_response, encode_http09_request, parse_html_tags_1992,
    Http09Address, HtmlNodeKind,
};

let address = Http09Address::new("/index.html")?;
assert_eq!(encode_http09_request(&address), b"GET /index.html\r\n");
assert_eq!(decode_http09_response(b"Hello\r\n")?, "Hello\r\n");

let document = parse_html_tags_1992("<UL><LI>One<LI>Two</UL>")?;
let list = document.node(document.roots[0]).unwrap();
assert!(matches!(list.kind, HtmlNodeKind::Element { ref tag, .. } if tag == "ul"));
# Ok::<(), Box<dyn std::error::Error>>(())
```

The flat `HtmlDocument` arena represents children with integer indices, so a
deep document can be built and dropped without recursive ownership. The parser
uses an explicit open-element stack with tag-indexed positions, coalesces text
in place, and applies only ASCII case folding. Its documented recovery behavior
is the archived profile's small deterministic model, not modern browser error
recovery.

## Three different tree models

The 1992 *HTML Tags* archive describes an SGML-era vocabulary. It documents
omitted list and glossary end tags; for example, `<UL><LI>One<LI>Two</UL>`
contains two list items. XML 1.0 is a later, case-sensitive, explicit-end-tag
markup language, so that exact source is not well-formed XML. Compare the
repository's [XML parser](../../../specs/XML01-xml-parser.md). Venture's current
browser parser follows the WHATWG HTML tokenizer and tree construction model,
including its much larger modern error-recovery rules. This crate deliberately
preserves only the archived 1992 teaching profile.

The package replays `code/specs/fixtures/historical-web-v1/vectors.json`, shared
with the Python reference and Go port. See HWEB03 for the public API and
evidence boundaries.

## HTML 2.0 paragraph and heading slice

`parse_html2_paragraphs_1995` ports the bounded HWEB06 profile to Rust and
returns this crate's flat `HtmlDocument` arena. Root and child vectors contain
stable node indices. Elements are text-only `p` and `h1` nodes. Paragraph ends
may be omitted at the next paragraph, before H1, or at EOF. H1 requires an
explicit closing tag. CRLF becomes LF and the archived `&lt;`, `&gt;`, and
`&amp;` references decode once. Unsupported markup returns an error without a
partial document.

```rust
use coding_adventures_historical_web::{
    parse_html2_paragraphs_1995, parse_html_tags_1992, HtmlNodeKind,
};

// This is the shared HWEB06 historical comparison vector.
let source = "<P>word</P>";
let document = parse_html2_paragraphs_1995(source)?;
assert_eq!(document.roots.len(), 1);
let paragraph = document.node(document.roots[0]).unwrap();
let HtmlNodeKind::Element { tag, children, .. } = &paragraph.kind else {
    panic!("expected paragraph element");
};
assert_eq!(tag, "p");
assert_eq!(children.len(), 1);
assert!(matches!(
    &document.node(children[0]).unwrap().kind,
    HtmlNodeKind::Text(text) if text == "word"
));

// HWEB00 treated P as an empty marker, leaving the following word as root text.
let archived = parse_html_tags_1992(source)?;
assert_eq!(archived.roots.len(), 2);
let marker = archived.node(archived.roots[0]).unwrap();
assert!(matches!(
    &marker.kind,
    HtmlNodeKind::Element { tag, children, .. } if tag == "p" && children.is_empty()
));
assert!(matches!(
    &archived.node(archived.roots[1]).unwrap().kind,
    HtmlNodeKind::Text(text) if text == "word"
));
# Ok::<(), Box<dyn std::error::Error>>(())
```

The same HWEB06 fixture also records `<P>one<P>two`: HWEB41 returns two
text-bearing paragraphs through its shared flat arena, while HWEB00 creates
empty paragraph markers and keeps `one` and `two` as root text. XML01 requires
explicit matching end tags, so that omitted-end source is not well-formed XML;
`<P>one</P>` is the matching explicit form. See the shared
[HWEB06 paragraph vectors](../../../specs/fixtures/historical-web-html2-paragraphs-v1/vectors.json),
the [Rust HWEB41 contract](../../../specs/HWEB41-html2-paragraphs-rust.md),
[HWEB06](../../../specs/HWEB06-html2-paragraph-slice.md),
[HWEB00](../../../specs/HWEB00-historical-web.md), and
[XML01](../../../specs/XML01-xml-parser.md). The profile follows RFC 1866
§§5.4, 5.5.1, and 9.1 as a text-only subset, not a general SGML parser.
