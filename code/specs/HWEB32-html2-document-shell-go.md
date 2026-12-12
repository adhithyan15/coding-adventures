# HWEB32 — HTML 2.0 document shell in Go

HWEB32 defines the Go profile `html2-document-shell-1995`:

```go
func ParseHTML2DocumentShell1995(source string) ([]Node, error)

type HTML2DocumentShellErrorKind string

const (
    HTML2DocumentShellUnsupportedMarkup HTML2DocumentShellErrorKind = "unsupported markup"
    HTML2DocumentShellTextOutsideContent HTML2DocumentShellErrorKind = "text outside TITLE or BODY"
    HTML2DocumentShellInvalidTransition HTML2DocumentShellErrorKind = "invalid shell transition"
    HTML2DocumentShellUnclosedTitle HTML2DocumentShellErrorKind = "TITLE is required and must close explicitly"
)

type HTML2DocumentShellError struct {
    Kind   HTML2DocumentShellErrorKind
    Offset int
}
```

The success value is a one-element `[]Node` containing one `Element` with tag
`html`. It has two children in order: `head` and `body`. The head contains one
`title`. These four elements have empty attributes maps. The title and body
each have zero or one `TextNode` child. Every parse error returns a nil node
slice and a non-nil `*HTML2DocumentShellError`.

## Input bytes and diagnostics

Go strings are byte sequences. The parser does not validate UTF-8. Title and
body text preserve arbitrary bytes except for CRLF normalization and one pass
of the archived entity decoder. For valid UTF-8 input, the tree text agrees
with HWEB28's Python profile.

The scanner reads the original source bytes and advances monotonically. Error
offsets are zero-based byte indexes into that original Go string. CRLF is
normalized to LF only when text is appended, so it does not shift diagnostic
coordinates. Outside text, CR and LF are each allowed ASCII separators. EOF
errors use `len(source)`.

## Recognized shell and omission rules

Only exact `<HTML>`, `</HTML>`, `<HEAD>`, `</HEAD>`, `<TITLE>`, `</TITLE>`,
`<BODY>`, and `</BODY>` tags are recognized. ASCII tag letters compare
case-insensitively. Attributes, whitespace inside tags, self-closing forms,
comments, declarations, body markup, and all other `<` constructs are
unsupported. A decoded `<` in title or body text remains text.

At most one shell is accepted. An explicit HTML start, if present, is the
first shell tag. An explicit HEAD start may occur before TITLE and after
either an explicit or inferred HTML start. Exactly one TITLE start and end
tag are required. HTML and HEAD starts may be omitted. An explicit HEAD end
may close an inferred HEAD after the title. HEAD also ends implicitly when
BODY starts or inferred body text begins.

BODY may start explicitly after the title closes. It may be empty. If its
start is omitted, body content begins at the first non-separator byte after
the title. ASCII separator bytes before that first body byte are discarded.
An explicitly opened BODY preserves all of its text, including leading and
trailing whitespace. After inferred body text begins, all remaining text up
to a recognized closing tag is also preserved.

An explicit BODY end may close either an explicit or inferred BODY. It may
also close an inferred empty BODY immediately after the title. An explicit
HTML end is accepted after a complete title even when its start was omitted.
It closes an open explicit or inferred body, or an inferred empty body. EOF
after a complete title closes any remaining shell implicitly. Neither BODY
nor HTML may reopen after its end. After `</BODY>`, only ASCII separators, an
optional `</HTML>`, and EOF are accepted. After `</HTML>`, only ASCII
separators and EOF are accepted.

Before title text begins, only ASCII space, tab, LF, CR, and form feed are
allowed outside tags and are discarded. The same separator set is discarded
between the title end and an explicit BODY tag, explicit HEAD end, inferred
body text, or completed shell. Non-separator text outside title/body content
is invalid. A missing or unclosed TITLE is invalid. CRLF becomes LF in title
and body text, lone CR remains CR, and lowercase `&lt;`, `&gt;`, and `&amp;`
decode exactly once through HWEB22's `html2AppendText` helper, which applies
the archived HWEB00 entity meanings. Unknown entities remain literal.

## Errors

`Kind` has four stable values:

| Kind | Meaning |
| --- | --- |
| `unsupported markup` | A raw `<` does not begin one of the eight recognized tags. |
| `text outside TITLE or BODY` | A byte outside text content is not an ASCII separator. |
| `invalid shell transition` | A recognized tag is duplicated, unmatched, or out of order. |
| `TITLE is required and must close explicitly` | EOF arrives before a complete TITLE. |

Unsupported markup and invalid tag transitions point to the tag's opening
`<`. Outside text points to its first non-separator byte. Missing or unclosed
TITLE points to `len(source)`. These rules determine the kind and offset. Error
message wording is not part of the API.

## Implementation boundaries and historical context

The scan is iterative and linear in source bytes. Fixed tag widths are checked
against the remaining input before slicing. The parser reuses the Go package's
`Node`, `Element`, `TextNode`, `isSpace`, `asciiEqualFold`, and
`html2AppendText` helpers. The shared text appender preserves arbitrary Go
string bytes while normalizing CRLF and decoding the three archived entities
once. HWEB00, HWEB22, and HWEB27 retain their existing behavior.

RFC 1866 sections 5.1–5.3 describe the HTML document, HEAD, required TITLE,
and BODY. Its section 9.1 DTD marks HTML, HEAD, and BODY start and end tags
optional with `O`, while TITLE's two tags are required with `-`. HWEB32 teaches
this shell-level omission behavior for a deliberately text-only subset. It
does not parse Doctype declarations, HEAD metadata, general body elements,
attributes, rendering, URLs, networking, or filesystem data. See
[RFC 1866](https://www.rfc-editor.org/rfc/rfc1866), sections 5.1–5.3 and 9.1.

## Verification goals

Exercise every allowed presence/omission combination for HTML, HEAD, and
BODY tags. Check required TITLE boundaries, empty and nonempty title/body,
written ends with omitted starts, and invalid duplicate or out-of-order tags.
Verify exact trees and original byte offsets for valid UTF-8 with non-ASCII
prefixes, arbitrary body bytes, CRLF, one-pass entities, explicit body
leading whitespace, inferred body separator trimming, and malformed markup.
Check that every failure returns nil and that no decoded text is reparsed as
markup.
