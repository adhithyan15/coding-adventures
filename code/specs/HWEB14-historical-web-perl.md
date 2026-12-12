# HWEB14 — Historical Web profiles in Perl

This port implements HWEB00 `http-0.9` and `html-tags-1992` independently in
Perl. It does not include the later HTML 2.0 paragraph slice. The installable
module is `CodingAdventures::HistoricalWeb` in `perl/historical-web`.

## Public API and errors

Import these functions:

```perl
use CodingAdventures::HistoricalWeb qw(
    encode_http09_request
    parse_http09_request
    decode_http09_response
    parse_html_tags_1992
);
```

HTTP functions accept scalar byte strings and return byte strings for wire
data. `decode_http09_response` returns an ASCII-only Perl scalar preserving
the response bytes as characters. The HTML function accepts one Perl string
and returns a `CodingAdventures::HistoricalWeb::HtmlDocument`.

All malformed-profile and Unicode failures throw a blessed
`CodingAdventures::HistoricalWeb::Error` object. It has `kind` and `offset`
accessors and a readable string form. Error kinds are `invalid_address`,
`invalid_request`, `invalid_response`, and `invalid_unicode`. HTTP offsets are
octet indexes in the accepted byte-domain snapshot. If an HTTP scalar contains
a Unicode code point above 255 and cannot be losslessly downgraded into a byte
string, the corresponding error has an undefined offset because there is no
input octet at that position. A flagged Latin-1 scalar is copied and
losslessly downgraded first, then checked as octets; e.g. U+00E9 becomes byte
`0xE9` and fails the printable-ASCII rule at byte offset zero. Caller values
are never modified. A malformed internally UTF-8-flagged Perl scalar is
rejected by `utf8::valid` before downgrade, with the corresponding typed HTTP
error and an undefined offset. Invalid arguments that are references or
undefined throw `invalid_*` errors without offsets.

Perl character semantics are explicit: an unflagged HTML scalar supplies
code points 0 through 255, while a UTF-8-flagged scalar supplies its Unicode
characters. Valid Unicode scalar values, including NUL, are accepted.
Surrogate code points and values above U+10FFFF throw `invalid_unicode` at the
character index. A flagged scalar whose internal UTF-8 storage fails Perl's
`utf8::valid` check throws `invalid_unicode` with an undefined offset because
its character sequence cannot be safely indexed. HTML offsets count Perl
characters under these rules, not UTF-8 bytes or UTF-16 code units. Validation
walks characters monotonically with an explicit character counter. After
validation and CRLF normalization, the parser scans one private UTF-8 byte
snapshot because its syntax is ASCII; completed text and attribute values are
decoded back to Perl characters once.

The HTML document is an opaque, flat arena rather than a recursive object
tree. Its public methods are `nodes()`, `attributes()`, `node_at($index)`,
`attribute_at($index)`, `node_count()`, `attribute_count()`, `root_count()`,
and `first_root()`. Node records are copied hashes with `kind`, `parent_index`,
`first_child_index`, `next_sibling_index`, `tag`, `text`,
`first_attribute_index`, and `attribute_count`. Attribute records are copied
hashes with `name` and `value`; undefined value means valueless and an empty
string means explicitly empty. `first_root()` returns zero or -1. Missing
links and attributes use -1. Collection accessors return defensive snapshots,
and individual record accessors return detached copies; callers cannot mutate
the parser's retained arena through a returned value. `node_at` and
`attribute_at` return undef for negative, malformed, or out-of-range indexes.
The arena retains no reference to the input string.

## HTTP/0.9 byte behavior

An address is nonempty printable ASCII `0x21..0x7e`. Encoding emits exactly
`GET SP address CRLF`. Request parsing accepts exactly one `GET SP address`
line with CRLF or LF termination, requires a nonempty address, and rejects
extra lines or words. Response decoding accepts ASCII octets only and
preserves body bytes and line endings; an empty body becomes an empty scalar.
For HTTP arguments, a private scalar copy is first checked with `utf8::valid`,
then downgraded only when every code point fits in one byte. ASCII values
therefore have the same behavior whether
or not Perl marked their scalar UTF-8; wider characters are rejected before
byte parsing. No implicit encoding conversion is performed.

## HTML Tags 1992 behavior

`parse_html_tags_1992` follows HWEB00. It normalizes CRLF to LF, coalesces
adjacent text, folds names with ASCII-only case conversion, and decodes only
`&lt;`, `&gt;`, and `&amp;` once in normal text and recognized anchor values.
Tag whitespace is ASCII space, tab, LF, CR, and form feed. Anchor values can
be single-quoted, double-quoted, or unquoted. The first recognized `name`,
`href`, or `type` attribute wins; malformed attribute sequences preserve
earlier recognized attributes.

The parser uses an explicit open-element stack and indexed nearest-open
scopes. It implements the HWEB00 container, empty marker, omitted-end, raw
text, comment, unknown-tag, and malformed-markup rules. `xmp` and `listing`
end only at their exact ASCII-case-insensitive `</name>` spelling;
`plaintext` continues through EOF. Construction and public traversal use
indexes, so nested documents do not recurse through the Perl call stack.

This port is a teaching parser for the archived November 1992 vocabulary. It
does not perform rendering, DTD processing, entity declarations, URL
resolution, network access, or filesystem access. Compare the archive with
the repository XML parser and current WHATWG-oriented HTML builders; they
implement different grammars and recovery models.
