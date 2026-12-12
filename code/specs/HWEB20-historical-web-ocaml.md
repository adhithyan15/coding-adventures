# HWEB20 — Historical Web profiles in OCaml

This port independently implements HWEB00's `http-0.9` and `html-tags-1992`
profiles in pure OCaml. It does not implement the later HTML 2.0 paragraph
slice. The library package is `ocaml/historical-web`, with public module
`Coding_adventures_historical_web`. It has no runtime authority or I/O and no
cross-language calls. HWEB00 is normative for both profiles; this document
defines their OCaml representation and the places where OCaml's string model
requires a more specific rule.

## Public API

The module exports `error_kind`, `error`, `node_kind`, `node`, `attribute`, the
abstract `document`, the four profile functions, total `node_at` and
`attribute_at` lookups, and count/root observers.

```ocaml
type error_kind =
  | Invalid_address
  | Invalid_request
  | Invalid_response
  | Invalid_unicode

type error = { kind : error_kind; offset : int option }

type node_kind = Text | Element

type node = {
  kind : node_kind;
  parent_index : int;
  first_child_index : int;
  next_sibling_index : int;
  tag : string option;
  text : string option;
  first_attribute_index : int;
  attribute_count : int;
}

type attribute = { name : string; value : string option }
type document

val encode_http09_request : string -> (string, error) result
val parse_http09_request : string -> (string, error) result
val decode_http09_response : string -> (string, error) result
val parse_html_tags1992 : string -> (document, error) result
val node_at : document -> int -> node option
val attribute_at : document -> int -> attribute option
val node_count : document -> int
val attribute_count : document -> int
val root_count : document -> int
val first_root : document -> int
```

OCaml strings are sequences of bytes. The HTTP functions therefore treat each
input string as an immutable octet sequence; they do not interpret it as UTF-8.
Encoding accepts a nonempty printable ASCII address (`0x21..0x7e`) and returns
exactly `GET SP address CRLF`. Parsing accepts exactly one `GET SP address`
line terminated by LF or CRLF and returns the address bytes verbatim. Response
decoding accepts ASCII octets and preserves every accepted character and line
ending; an empty body returns the empty string. HTTP errors use zero-based
offsets in the original bytes. An empty encoded address has no offset. Request
parsing checks the `GET ` prefix first; report the first differing byte, or the
input length for a short prefix. After a valid prefix, a missing final LF
reports input length, an empty address reports byte 4, and an invalid address
byte reports its original request offset. Non-ASCII response bytes report the
first offending offset.

Before HTML scanning or CRLF normalization, validate the entire input as
well-formed UTF-8 using the original byte sequence. `Invalid_unicode` reports
the byte offset at the start of the first invalid UTF-8 sequence (including an
invalid leading byte, continuation, overlong form, surrogate encoding, or
out-of-range scalar). A valid NUL and every Unicode scalar through U+10FFFF are
accepted. Once validated, preserve all scalar values and their UTF-8 byte
sequences exactly except for the specified CRLF-to-LF conversion. Internal
scanner positions are byte offsets into the normalized input and are not
observable. UTF-8 validation errors always refer to the original bytes.

The document is an immutable flat arena. Node and attribute links and indexes
are zero-based; absent links use -1. Roots form a sibling chain in source order.
`node_at` and `attribute_at` return `None` for every negative or out-of-range
index. The count observers report arena lengths and root count; `first_root`
returns -1 for an empty document. Node and attribute records are immutable,
and the abstract document does not expose its construction arrays or mutable
parser state. A `None`
attribute value means valueless; `Some ""` means explicitly empty. The parser
returns a fully detached snapshot: no field retains an input path, mutable
buffer, or parser state.

## HTML Tags 1992 behavior

`parse_html_tags1992` implements HWEB00 exactly: CRLF becomes LF, adjacent
text in one parent coalesces, and tag and attribute names use ASCII-only case
folding. Tag whitespace is ASCII space, tab, LF, CR, or form feed. Anchors
accept single-quoted, double-quoted, unquoted, and valueless recognized
attributes; the first `name`, `href`, or `type` wins. Archived `&lt;`, `&gt;`,
and `&amp;` references decode once in regular text and anchor values; other
references remain literal. Earlier recognized attributes survive a malformed
later attribute sequence.

Containers, implied list and glossary item closure, heading closure, empty
`p` and `isindex`, comment removal, unknown-tag skipping, malformed `<`
retention, matched end-tag stack behavior, and `xmp`, `listing`, and
`plaintext` raw-text behavior follow HWEB00. Raw-text end tags require exact
spelling apart from ASCII case. Markup declarations remain text. The parser
uses indexed scanning, an indexed open-element scope, buffered text
coalescing, and bounded nonrecursive arena finalization. Appending a character
or closing an element must not repeatedly copy a growing prefix or scan every
open element. Nesting depth must not induce recursive traversal or finalization.

The library performs no I/O, URL resolution, network access, DTD processing,
external entity access, rendering, or cross-language calls.
