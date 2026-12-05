# HWEB21 — historical Web support and reading path

This map connects the historical profiles to their runnable library targets
and to adjacent tools that can host later work. Read [HWEB00](HWEB00-historical-web.md)
for the profile contract, then use the package links below to inspect an
implementation. Eighteen independent libraries implement HWEB00's `http-0.9`
and `html-tags-1992` profiles and replay the shared vectors. A bounded Twig
source implementation also covers HTTP/0.9 request and response operations
under HWEB24. Package READMEs identify the local verification route. The
repository's layered validation guidance is
[VER27](VER27-layered-validation-roadmap.md) and
[VER-BACKLOG](VER-BACKLOG.md); Python's bounded assurance contract is
[HWEB01](HWEB01-historical-web-assurance.md).

## History in order

1. **1991 — HTTP/0.9.** The CERN description records a simple `GET` request
   line and a response body delimited by connection close. HWEB00 consumes and
   emits request and completed-response bytes in memory. HWEB24 provides a
   bounded pure Twig implementation executed through the Rust TwigVM; its
   address and response-body limits are 256 bytes.
   [Original HTTP as defined in 1991](https://www.w3.org/Protocols/HTTP/AsImplemented.html)
   [Twig source profile](HWEB24-http09-twig.md)
2. **November 3, 1992 — HTML Tags archive.** The W3C history snapshot documents
   SGML-era HTML, including omitted list-item end tags. HWEB00's
   `html-tags-1992` profile implements its selected vocabulary and deterministic
   recovery rules. The date identifies the archive, not an IETF standard.
   [Archived Tags](https://www.w3.org/History/19921103-hypertext/hypertext/WWW/MarkUp/Tags.html)
3. **November 1995 — HTML 2.0, RFC 1866.** This was the first IETF HTML
   specification. HWEB06 defines a `P`/`H1` text-paragraph slice, including
   the optional paragraph end tag defined in RFC 1866. Python is the reference
   implementation; Go implements the same profile in [HWEB22](HWEB22-html2-paragraphs-go.md).
   HWEB26 adds Python's text-only `UL`/`OL` list profile, and HWEB27 is a Go
   port that replays the same canonical list vectors. HWEB28 adds a Python
   document shell with explicit TITLE and inferred HTML, HEAD, and BODY
   containers. These are separate entry points and fixture sets.
   [RFC 1866](https://www.rfc-editor.org/rfc/rfc1866)
4. **May 1996 — HTTP/1.0, RFC 1945.** RFC 1945 is an Informational RFC that
   records HTTP/1.0 already in use. The Python reading path proceeds from the
   exact request line (HWEB08) and status line (HWEB23), through one field line
   (HWEB29), a complete header block (HWEB30), and a status-plus-header
   response head (HWEB31). HWEB38 interprets one already-extracted
   Content-Length value; HWEB39 ports that scalar operation to Go. These
   profiles stop at their stated byte boundary and do not implement entity-body
   framing.
   [RFC 1945](https://www.rfc-editor.org/rfc/rfc1945)

SGML is the framework for defining markup languages. The 1992 HTML archive and
HTML 2.0 use SGML-era declarations, entities, and optional-tag rules; HWEB00 and
HWEB06 model selected profile rules. See [the archived SGML notes](https://www.w3.org/History/19921103-hypertext/hypertext/WWW/MarkUp/SGML.html).

XML 1.0 defines a later restricted syntax with case-sensitive names and
explicit matching end tags, available for comparison in XML01. See [the XML
1.0 Recommendation](https://www.w3.org/TR/1998/REC-xml-19980210).

## A runnable HTML comparison

From the repository root, the Python reference produces different trees for
the same paragraph-looking input. HWEB00 treats each `P` as an empty marker;
HWEB06 creates text-bearing paragraphs and uses the next `P` to close the
previous one.

```sh
PYTHONPATH=code/packages/python/historical-web/src python3 - <<'PY'
from historical_web import parse_html2_paragraphs_1995, parse_html_tags_1992

source = "<P>One<P>Two"
print("HWEB00", repr(parse_html_tags_1992(source)))
print("HWEB06", repr(parse_html2_paragraphs_1995(source)))
PY
```

Expected output:

```text
HWEB00 [Element(tag='p', attributes={}, children=[]), 'One', Element(tag='p', attributes={}, children=[]), 'Two']
HWEB06 [Element(tag='p', attributes={}, children=['One']), Element(tag='p', attributes={}, children=['Two'])]
```

XML requires explicit closure. The XML01 crate test
[`test_decimal_char_ref`](../packages/rust/xml-parser/src/lib.rs) checks
`<p>&#65;&#66;</p>` becomes `AB`; `test_hex_char_ref` checks numeric
hexadecimal references, and `test_unclosed_element_is_error` rejects a missing
end tag. The equivalent element example
`<?xml version="1.0"?><note>One&amp;&#65;</note>` parses with root `note` and
text `One&A`; a missing `</note>` is an error:

For a client crate under `code/packages/rust`, add this dependency:
`coding-adventures-xml-parser = { path = "../xml-parser" }`.

```rust
use coding_adventures_xml_parser::parse_xml;

fn main() {
    let doc = parse_xml(r#"<?xml version="1.0"?><note>One&amp;&#65;</note>"#).unwrap();
    println!("version={:?} root={} text={}", doc.version.as_deref(), doc.root.local_name, doc.root.text_content());
    assert!(parse_xml("<note>One&amp;&#65;").is_err());

    let explicit_list = parse_xml("<ul><li>One</li><li>Two</li></ul>").unwrap();
    println!("XML list root={} text={}", explicit_list.root.local_name, explicit_list.root.text_content());
    assert!(parse_xml("<ul><li>One<li>Two</ul>").is_err());
    assert!(parse_xml("<ul><LI>One</li></ul>").is_err());

    // HWEB28 infers these shell containers, while XML needs explicit matching tags.
    assert!(parse_xml("<TITLE>Early Web</TITLE>Body").is_err());
    let explicit = parse_xml(
        "<html><head><title>Early Web</title></head><body>Body</body></html>"
    ).unwrap();
    println!("XML shell root={}", explicit.root.local_name);
    assert!(parse_xml("<html><head><title>Early Web</head><body>Body</body></html>").is_err());
}
```

The XML client example output is shown below.

```text
version=Some("1.0") root=note text=One&A
XML list root=ul text=OneTwo
XML shell root=html
```

XML01 supports comments, CDATA, processing instructions and namespace
resolution. It decodes the five predefined named entities plus decimal/hex
numeric references and accepts no DTD input. Its XML lexer currently
drops whitespace immediately after an entity in mixed content: `a &amp; b`
becomes `a &b`; whitespace inside a single text run is preserved. See
[XML01](XML01-xml-parser.md) for the grammar and limits.

Run the crate tests from the repository root with
`cd code/packages/rust/xml-parser && cargo +1.100.0 test --locked`.

## HTML 2.0 lists and document shell

HWEB26 and HWEB27 share the canonical
[`historical-web-html2-lists-v1` vectors](fixtures/historical-web-html2-lists-v1/vectors.json).
HWEB26 is the Python reference. HWEB27 is the Go implementation of that same
list contract and fixture set. A list has one required UL or OL root and a
matching explicit end tag. LI ends may be omitted before the next item or the
list end. HWEB28 has a separate
[`historical-web-html2-document-shell-v1` fixture](fixtures/historical-web-html2-document-shell-v1/vectors.json).
It requires written TITLE tags while allowing the HTML, HEAD, and BODY
containers to be inferred.

Run this Python example from the repository root to compare unordered and
ordered lists with HWEB00 and inspect the inferred HWEB28 shell:

```sh
PYTHONPATH=code/packages/python/historical-web/src python3 - <<'PY'
from historical_web import (
    parse_html2_document_shell_1995,
    parse_html2_lists_1995,
    parse_html_tags_1992,
)

source = "<UL><LI>One<LI>Two</UL>"
for profile, tree in (
    ("HWEB26", parse_html2_lists_1995(source)),
    ("HWEB00", parse_html_tags_1992(source)),
):
    root = tree[0]
    print(profile, root.tag, [item.children[0] for item in root.children])

ordered_source = "<OL><LI>One<LI>Two</OL>"
ordered = parse_html2_lists_1995(ordered_source)[0]
legacy_ordered = parse_html_tags_1992(ordered_source)
print("HWEB26", ordered.tag, [item.children[0] for item in ordered.children])
print("HWEB00 OL roots", [node.tag for node in legacy_ordered])

shell = parse_html2_document_shell_1995(
    "<TITLE>Early Web</TITLE>A &amp; B"
)[0]
head, body = shell.children
print("HWEB28", shell.tag, head.tag, head.children[0].tag, body.tag, body.children[0])
PY
```

The Python example output is shown below.

```text
HWEB26 ul ['One', 'Two']
HWEB00 ul ['One', 'Two']
HWEB26 ol ['One', 'Two']
HWEB00 OL roots ['li', 'li']
HWEB28 html head title body A & B
```

For HWEB27's Go API, run its package tests, which replay the same list
fixture, from the repository root:

```sh
cd code/packages/go/historical-web && GOTOOLCHAIN=local go test ./...
```

The HWEB28 input omits all three wrappers while keeping `<TITLE>` and
`</TITLE>` explicit. XML01 has a different grammar: the same shell-shaped tree
uses explicit, case-sensitive matching tags such as
`<html><head><title>Early Web</title></head><body>Body</body></html>`. It
rejects omitted or mismatched closing tags. The XML client example above
checks these requirements.

See the profile contracts and verification receipts below.

- [HWEB26 Python list contract](HWEB26-html2-lists-1995.md), [Python package](../packages/python/historical-web/README.md), and [Python verification](../packages/python/historical-web/verification/README.md#hweb26-list-slice).
- [HWEB27 Go list contract](HWEB27-html2-lists-go.md), [Go package](../packages/go/historical-web/README.md), and [Go verification](../packages/go/historical-web/verification/README.md#hweb27-html-20-list-profile).
- [HWEB28 Python shell contract](HWEB28-html2-document-shell-1995.md), [Python package](../packages/python/historical-web/README.md), and [Python verification](../packages/python/historical-web/verification/README.md#hweb28-html-20-document-shell).

These profiles follow selected rules in RFC 1866 §§5.1–5.3, 5.6.1–5.6.2, and
§9.1. HWEB26 narrows list items to plain text and one root. HWEB28 implements
only the document shell and title/body text.

## Verified independent HWEB00 library targets

The shared HWEB00 corpus is
[`historical-web-v1/vectors.json`](fixtures/historical-web-v1/vectors.json).
The HTTP/1.0 request-line and status-line additions have separate corpora:
[`historical-web-http10-request-line-v1/vectors.json`](fixtures/historical-web-http10-request-line-v1/vectors.json)
and [`historical-web-http10-status-line-v1/vectors.json`](fixtures/historical-web-http10-status-line-v1/vectors.json).
HTML 2.0 paragraph, list, and shell profiles also have distinct fixtures:
[`historical-web-html2-paragraphs-v1/vectors.json`](fixtures/historical-web-html2-paragraphs-v1/vectors.json),
[`historical-web-html2-lists-v1/vectors.json`](fixtures/historical-web-html2-lists-v1/vectors.json),
and [`historical-web-html2-document-shell-v1/vectors.json`](fixtures/historical-web-html2-document-shell-v1/vectors.json).
Each HWEB00 port below has its own implementation and replays the shared
vectors.

| Language | Package README | HWEB profile/spec |
| --- | --- | --- |
| Python reference | [python/historical-web](../packages/python/historical-web/README.md) | [HWEB00](HWEB00-historical-web.md), [HWEB01 assurance](HWEB01-historical-web-assurance.md) |
| Go | [go/historical-web](../packages/go/historical-web/README.md) | [HWEB02](HWEB02-historical-web-go.md) |
| Rust | [rust/historical-web](../packages/rust/historical-web/README.md) | [HWEB03](HWEB03-historical-web-rust.md) |
| TypeScript | [typescript/historical-web](../packages/typescript/historical-web/README.md) | [HWEB04](HWEB04-historical-web-typescript.md) |
| Ruby | [ruby/historical_web](../packages/ruby/historical_web/README.md) | [HWEB05](HWEB05-historical-web-ruby.md) |
| C | [c/historical-web](../packages/c/historical-web/README.md) | [HWEB07](HWEB07-historical-web-c.md) |
| C++ | [cpp/historical-web](../packages/cpp/historical-web/README.md) | [HWEB09](HWEB09-historical-web-cpp.md) |
| C# | [csharp/historical-web](../packages/csharp/historical-web/README.md) | [HWEB10](HWEB10-historical-web-csharp.md) |
| F# | [fsharp/historical-web](../packages/fsharp/historical-web/README.md) | [HWEB11](HWEB11-historical-web-fsharp.md) |
| Java | [java/historical-web](../packages/java/historical-web/README.md) | [HWEB12](HWEB12-historical-web-java.md) |
| Kotlin | [kotlin/historical-web](../packages/kotlin/historical-web/README.md) | [HWEB13](HWEB13-historical-web-kotlin.md) |
| Perl | [perl/historical-web](../packages/perl/historical-web/README.md) | [HWEB14](HWEB14-historical-web-perl.md) |
| Lua | [lua/historical_web](../packages/lua/historical_web/README.md) | [HWEB15](HWEB15-historical-web-lua.md) |
| Elixir | [elixir/historical_web](../packages/elixir/historical_web/README.md) | [HWEB16](HWEB16-historical-web-elixir.md) |
| Dart | [dart/historical-web](../packages/dart/historical-web/README.md) | [HWEB17](HWEB17-historical-web-dart.md) |
| Haskell | [haskell/historical-web](../packages/haskell/historical-web/README.md) | [HWEB18](HWEB18-historical-web-haskell.md) |
| Swift | [swift/historical-web](../packages/swift/historical-web/README.md) | [HWEB19](HWEB19-historical-web-swift.md) |
| OCaml | [ocaml/historical-web](../packages/ocaml/historical-web/README.md) | [HWEB20](HWEB20-historical-web-ocaml.md) |

HWEB06 and HWEB08 are separate profiles. The Python HWEB06 reference is
[`html2_paragraphs_1995.py`](../packages/python/historical-web/src/historical_web/html2_paragraphs_1995.py);
the Go HWEB06 port is in the
[Go historical-web package](../packages/go/historical-web/README.md). Their
contracts are [HWEB06](HWEB06-html2-paragraph-slice.md) and
[HWEB22](HWEB22-html2-paragraphs-go.md). HWEB06 accepts simple `P` and `H1`
tags with text content and the optional paragraph end tag.

HTTP/1.0 is a sequence of separately scoped byte parsers. Python [HWEB08](HWEB08-http10-request-line.md)
accepts a closed method and ASCII path subset on one exact request line through
[`http10_request_line.py`](../packages/python/historical-web/src/historical_web/http10_request_line.py).
[HWEB23](HWEB23-http10-status-line.md) parses one exact status line through
[`http10_status_line.py`](../packages/python/historical-web/src/historical_web/http10_status_line.py).
[HWEB29](HWEB29-http10-header-field-line.md) parses one field line and retains
its name and value bytes; [HWEB30](HWEB30-http10-header-block.md) keeps field
order and duplicate names in a complete block. [HWEB31](HWEB31-http10-response-head.md)
composes one status line and that block through the final empty line. Its parser
requires EOF at that boundary: it does not accept or return a body. The Python
implementations are [`http10_header_field_line.py`](../packages/python/historical-web/src/historical_web/http10_header_field_line.py),
[`http10_header_block.py`](../packages/python/historical-web/src/historical_web/http10_header_block.py),
and [`http10_response_head.py`](../packages/python/historical-web/src/historical_web/http10_response_head.py).
Each boundary has its own fixture corpus. The 18-language matrix above covers
HWEB00.

Go implements the corresponding request-line, status-line, field-line,
header-block, and response-head slices in [HWEB33](HWEB33-http10-request-line-go.md),
[HWEB34](HWEB34-http10-status-line-go.md),
[HWEB35](HWEB35-http10-header-field-line-go.md),
[HWEB36](HWEB36-http10-header-block-go.md), and
[HWEB37](HWEB37-http10-response-head-go.md). Their implementations are in the
[Go historical-web package](../packages/go/historical-web/README.md). [HWEB38](HWEB38-http10-content-length.md)
adds the Python [`parse_http10_content_length`](../packages/python/historical-web/src/historical_web/http10_content_length.py)
operation for one extracted field value. [HWEB39](HWEB39-http10-content-length-go.md)
ports it to Go through
[`http10_content_length.go`](../packages/go/historical-web/http10_content_length.go).
The HWEB33–HWEB37 Go sources are
[`http10_request_line.go`](../packages/go/historical-web/http10_request_line.go),
[`http10_status_line.go`](../packages/go/historical-web/http10_status_line.go),
[`http10_header_field_line.go`](../packages/go/historical-web/http10_header_field_line.go),
[`http10_header_block.go`](../packages/go/historical-web/http10_header_block.go),
and [`http10_response_head.go`](../packages/go/historical-web/http10_response_head.go).
Each operation has a separate fixture corpus: [request line](fixtures/historical-web-http10-request-line-v1/vectors.json),
[status line](fixtures/historical-web-http10-status-line-v1/vectors.json),
[field line](fixtures/historical-web-http10-header-field-line-v1/vectors.json),
[header block](fixtures/historical-web-http10-header-block-v1/vectors.json),
[response head](fixtures/historical-web-http10-response-head-v1/vectors.json),
and [Content-Length value](fixtures/historical-web-http10-content-length-v1/vectors.json).

## A runnable HTTP reading path

From the repository root, this in-memory example shows the HTTP/0.9 response
body handed to the caller after connection close, then parses an HTTP/1.0
response head terminated with exact CRLF bytes. HWEB31 preserves both
Content-Length fields in order. HWEB38 is called separately on one scalar
value; the example does not resolve duplicates or apply a body-length policy.

```sh
PYTHONPATH=code/packages/python/historical-web/src python3 - <<'PY'
from historical_web import (
    decode_http09_response,
    parse_http10_content_length,
    parse_http10_response_head,
)

# The HTTP/0.9 caller supplies the completed body after EOF/connection close.
body = decode_http09_response(b"legacy body")
print("HTTP/0.9 body", repr(body))

wire = (
    b"HTTP/1.0 200 OK\r\n"
    b"Content-Length: 5\r\n"
    b"X-Trace: edge\r\n"
    b"Content-Length: 05\r\n"
    b"\r\n"
)
head = parse_http10_response_head(wire)
print("HTTP/1.0 status", head.status_line.status_code, repr(head.status_line.reason))
print("ordered headers", [(field.name, field.value) for field in head.headers])
# Demonstrate the scalar parser only; duplicate handling and framing are out of scope.
print("one Content-Length value", parse_http10_content_length(b" 5\t"))
PY
```

Expected output:

```text
HTTP/0.9 body 'legacy body'
HTTP/1.0 status 200 b'OK'
ordered headers [(b'Content-Length', b' 5'), (b'X-Trace', b' edge'), (b'Content-Length', b' 05')]
one Content-Length value 5
```

RFC 1945 section 4.1 distinguishes Full-Request/Full-Response heads from the
optional entity body; sections 4.2 and 6 define header fields and status lines,
and section 10.4 defines Content-Length values. HWEB29 consumes one exact
field line and its CRLF. HWEB30 and HWEB31 require the final empty CRLF line
and reject a suffix. Together these examples operate on caller-supplied bytes:
they show line and header parsing, followed by interpretation of one scalar
field value. See [RFC 1945](https://www.rfc-editor.org/rfc/rfc1945), sections
4.1, 4.2, 6, and 10.4.

## Other host targets and bounded next steps

The four targets below have distinct readiness levels alongside the completed
HWEB00 library ports.

| Target | Reusable surface and current evidence | Smallest next step |
| --- | --- | --- |
| **Mosaic UI DSL** | [UI00](UI00-mosaic.md) and [`mosaic-compile`](../packages/rust/mosaic-compile/README.md) describe a compile-time UI component language that emits platform code. | Keep the UI component target separate from browser parsing. |
| **Go Starlark** | [`starlark-interpreter`](../packages/go/starlark-interpreter/README.md) executes source through lexer, parser, compiler and VM; [`library-rules`](../packages/starlark/library-rules/README.md) is loaded by the Go build tool. Scratch preflight ran byte-list operations for HTTP work. It observed indexed assignment, append and dict updates not persisting; nested calls panicked; Unicode string indexing returned encoded byte values. The host retains dispatch traces, has a recursion limit, and has no identified work budget. | Add a host fixture runner and explicit input/work bounds for a byte-list HTTP slice. Before HTML work, resolve mutation, nested-call and text handling behavior. |
| **Twig on Rust VM** | [`twig-vm`](../packages/rust/twig-vm/README.md) exposes `TwigVM::run`; scratch execution proved source-level numeric lists, recursion, comparisons, `map`, and `cons` result construction. Typed string operations count/index UTF-8 bytes. The evaluator caps a run at `2^25` instructions and 131,072 dispatch frames; HOF lists cap at `2^25` elements. The CLI bounds each source file to 1 MiB. Runtime list/string backing storage is not collected. HWEB24 uses the dedicated [`historical-web-twig` test host](../packages/rust/historical-web-twig/README.md), which runs the unchanged source against an independent oracle and returns a scalar test sentinel. From `code/packages/rust`, run `cargo +1.100.0 test --locked -p historical-web-twig`; see the [HWEB24 verification receipt](../packages/twig/historical-web/verification/README.md) for the scoped exhaustive command and results. | Keep interpreter-backed HTTP checks in the dedicated host. One shared-vector test in the former `twig-vm` location took 4,238.22 s in a targeted Miri run, so recurring interpreter checks stay outside the canonical `twig-vm` Miri workload. This is a result for that one targeted test, not the full `miri-twig-vm.sh` suite. |
| **WebAssembly** | [`xml-lexer-wasm`](../packages/wasm/xml-lexer/README.md) wraps the Rust XML lexer and emits tokens as JSON. The Rust [`wasm-runtime`](../packages/rust/wasm-runtime/README.md) provides an existing host for Wasm modules. | Wrap Rust HWEB03 with a small wasm32 API and replay shared vectors through the Rust Wasm runtime or a browser host. This exercises a hosted artifact of the Rust library. |

The repository's UI DSL and NCSA Mosaic-era browser tooling are separate
projects. For the historical browser, [`html-lexer`](../packages/rust/html-lexer/README.md)
has executable HTML1 state-machine fixtures specified by [TE04](TE04-html1.0-lexer.md).
[TE05](TE05-html1.0-parser.md) specifies a tree builder; a dedicated TE05
parser target is planned. The existing [`html-parser`](../packages/rust/html-parser/README.md)
implements Venture's modern browser rules.

Further historical changes stay in small, versioned profiles. The current
HTTP/1.0 path covers the request line, status line, field line, complete header
block, response head, and scalar Content-Length value. Body framing and entity
body consumption remain separate work. Host feasibility findings above come
from bounded scratch runs and guide the next implementation step.
