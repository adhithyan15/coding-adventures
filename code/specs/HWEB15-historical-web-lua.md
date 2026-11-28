# HWEB15 — Historical Web profiles in Lua 5.4

This port implements the shared HWEB00 `http-0.9` and `html-tags-1992`
profiles in dependency-free Lua 5.4.7. It does not implement the later HTML
2.0 paragraph slice. The package is `lua/historical_web`, requires
`coding_adventures.historical_web`, and publishes the rock
`coding-adventures-historical-web`.

## Public API and errors

The module exports `encode_http09_request(address)`,
`parse_http09_request(wire)`, `decode_http09_response(body)`, and
`parse_html_tags_1992(source)`. It exports no constructors for its errors or parser-owned records; returned
records can only be inspected through the documented operations.

Inputs and outputs are Lua strings (byte sequences). HTTP addresses and
responses are checked byte-for-byte and accept only printable ASCII address
bytes and ASCII response bytes. Request encoding emits exactly `GET SP
address CRLF`; parsing accepts one `GET SP address` line ending in CRLF or LF.
No extra words or lines are accepted. Response decoding preserves every
accepted ASCII byte, including line endings.

Malformed input raises a typed error with `kind`, `offset`, and `message`.
Kinds are `invalid_address`, `invalid_request`, `invalid_response`, and
`invalid_unicode`. Non-string HTTP arguments raise the corresponding typed
error without an offset; a non-string HTML argument raises `invalid_unicode`
without an offset. Offsets are zero-based byte indexes in the original Lua
string; absent offsets are `nil`. A bad request prefix reports its first
mismatching byte (or the input length if short); missing LF reports the input
length; an empty address reports byte 4; and invalid address/response bytes
report their first byte. An empty address passed to the encoder has no offset.

HTML input is validated as strict UTF-8 encoding Unicode scalar values before
parsing. Overlong encodings, surrogate encodings, out-of-range scalars,
continuation bytes without a lead, and truncated sequences raise
`invalid_unicode` at the zero-based byte offset where the first ill-formed
sequence begins (the offset convention of Lua's `utf8.len`). Syntax is ASCII and
is scanned monotonically in the original byte string; copied text and values
remain UTF-8 byte sequences. CRLF becomes LF; adjacent text under one parent
coalesces. Malformed markup remains text according to HWEB00. This contract
keeps Lua's byte-oriented strings explicit and never relies on locale or
implicit encoding conversion.

`parse_html_tags_1992` returns an opaque `HtmlDocument` backed by a flat node
and attribute arena. Public operations are `node_count()`,
`attribute_count()`, `root_count()`, `first_root()`, `node_at(index)`,
`attribute_at(index)`, `nodes()`, and `attributes()`. Indexes and links are
zero-based; absent links and `first_root()` use `-1`. Invalid indexes return
`nil`. Each read returns a detached record or detached collection snapshot.
Node records contain `kind`, `parent_index`, `first_child_index`,
`next_sibling_index`, `tag`, `text`, `first_attribute_index`, and
`attribute_count`. Root nodes use parent `-1` and form one sibling chain just
like children under an element. Attribute records contain `name` and `value`; `nil` means
valueless and `""` means explicitly empty. The backing arena is inaccessible,
and the document retains no reference to the input string.

## HTML Tags 1992 behavior

The parser follows HWEB00: ASCII-only tag and attribute folding; ASCII tag
whitespace (space, tab, LF, CR, form feed); single-quoted, double-quoted, and
unquoted anchor values; first recognized `name`, `href`, and `type` wins; and
one-pass decoding of `&lt;`, `&gt;`, and `&amp;` in ordinary text and anchor
values. Earlier recognized attributes survive a later malformed sequence.

Containers are `title`, `address`, `a`, headings `h1` through `h6`, list
containers and items, and glossary containers and entries. A new heading
closes the previous open heading. A new `li` closes the newest item newer
than the newest open list boundary, or the newest orphan item when there is no
boundary. A new `dt`/`dd` similarly closes the newest glossary entry within
its newest `dl`, or the newest orphan entry. Explicit recognized ends close
through the nearest same-name open element; unmatched ends are ignored.
`p` and `isindex` are empty marker nodes. `xmp` and `listing` preserve literal
source through the exact case-insensitive `</name>` spelling; `plaintext`
preserves through EOF. Comments are discarded through `-->` or EOF. Unknown
well-formed tags are skipped while their contents remain. Declarations and
malformed tag candidates remain text. The parser uses an explicit stack and
indexed nearest-open scopes; deeply nested documents do not recurse through
Lua calls.

This is a teaching parser for the archived November 1992 vocabulary. It does
not render, process DTDs or external entities, resolve URLs, access the
network or filesystem, or implement modern browser recovery. Shared behavior
and source links are documented in [HWEB00](HWEB00-historical-web.md).
