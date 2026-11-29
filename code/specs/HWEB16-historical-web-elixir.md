# HWEB16 — Historical Web profiles in Elixir 1.18

This port implements the shared HWEB00 `http-0.9` and `html-tags-1992`
profiles in Elixir 1.18 on OTP 27. It does not implement later HTML profiles.
The package is `elixir/historical_web`, its Mix application is
`:coding_adventures_historical_web`, and its public namespace is
`CodingAdventures.HistoricalWeb`.

## Public API and errors

The module exports `encode_http09_request(address)`,
`parse_http09_request(wire)`, `decode_http09_response(body)`, and
`parse_html_tags_1992(source)`. HTTP functions accept and return binaries.
Request encoding emits exactly `GET SP address CRLF`; request parsing accepts
one `GET SP address` line terminated by CRLF or LF. The address is a nonempty
sequence of printable ASCII bytes excluding space. The parser rejects extra
words, additional lines, and bytes outside the profile. Response decoding
accepts ASCII bytes and preserves them, including line endings.

Malformed arguments raise `%CodingAdventures.HistoricalWeb.Error{}` with
`kind`, `offset`, and `message`. Kinds are `:invalid_address`,
`:invalid_request`, `:invalid_response`, and `:invalid_unicode`. Offsets are
zero-based byte indexes into the original binary; absent offsets are `nil`.
Bad request prefixes report their first mismatching byte (or input length when
short); missing LF reports input length; empty request address reports byte 4;
invalid address or response bytes report their first byte. Empty encoder input
has no offset. Non-binary HTTP arguments raise the corresponding error without
an offset; a non-binary HTML argument raises `:invalid_unicode` without offset.

HTML input is validated as strict UTF-8 encoding Unicode scalar values before
parsing. Invalid or incomplete UTF-8 raises `:invalid_unicode` at the byte
offset where the first ill-formed sequence begins. Parsing follows HWEB00
exactly: ASCII tag and attribute folding and whitespace, quoted and unquoted
anchor values, first recognized attribute wins, one-pass decoding of `&lt;`,
`&gt;`, and `&amp;` in text and anchor values, text coalescing, container and
implied-end behavior, empty markers, raw-text regions, comments, and malformed
markup recovery. See HWEB00 for the complete profile definition.

`parse_html_tags_1992/1` returns an opaque document backed by a flat node and
attribute arena. Public query operations are `node_count/1`,
`attribute_count/1`, `root_count/1`, `first_root/1`, `node_at/2`,
`attribute_at/2`, `nodes/1`, and `attributes/1`. Indexes and links are
zero-based; absent links and `first_root/1` use `-1`; invalid indexes return
`nil`. Node maps contain `kind`, `parent_index`, `first_child_index`,
`next_sibling_index`, `tag`, `text`, `first_attribute_index`, and
`attribute_count`. Attribute maps contain `name` and `value`; `nil` means
valueless while `""` means explicitly empty. Every query returns detached data,
and the document does not retain the input binary or expose mutable arena state.

The parser scans input in bounded linear work, uses an explicit stack and
indexed nearest-open scopes, and coalesces adjacent text. Returned strings are
compact copies of source slices, so a short node cannot keep a large source
binary alive. It does not use input-derived atoms. This educational port does
not render, process DTDs or external entities, resolve URLs, access the network
or filesystem, or implement modern browser recovery.
