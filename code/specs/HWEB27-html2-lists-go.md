# HWEB27 — HTML 2.0 text-only list slice in Go

HWEB27 adds the Go profile `html2-lists-1995` as a separate API from the
historical 1992 parser and the 1995 paragraph parser:

```go
func ParseHTML2Lists1995(source string) ([]Node, error)

type HTML2ListsErrorKind string

const (
    HTML2ListsUnsupportedMarkup HTML2ListsErrorKind = "unsupported markup"
    HTML2ListsTextOutsideList   HTML2ListsErrorKind = "text outside list"
    HTML2ListsTextOutsideItem   HTML2ListsErrorKind = "text outside item"
    HTML2ListsItemOutsideList   HTML2ListsErrorKind = "item outside list"
    HTML2ListsUnmatchedItemEnd  HTML2ListsErrorKind = "unmatched item end"
    HTML2ListsNestedList        HTML2ListsErrorKind = "nested list"
    HTML2ListsMismatchedListEnd HTML2ListsErrorKind = "mismatched list end"
    HTML2ListsUnmatchedListEnd  HTML2ListsErrorKind = "unmatched list end"
    HTML2ListsEmptyList         HTML2ListsErrorKind = "empty list"
    HTML2ListsMultipleRoots     HTML2ListsErrorKind = "multiple roots"
    HTML2ListsUnclosedList      HTML2ListsErrorKind = "unclosed list"
)

type HTML2ListsError struct {
    Kind   HTML2ListsErrorKind
    Offset int
}
```

The result is a one-element `[]Node` containing one `Element` with tag `ul` or
`ol`. Its attributes map is empty. It has one or more `li` element children,
also with empty attributes maps. Each item has zero or one `TextNode` child;
text from all source spans within that item is coalesced into that one child.
On any refusal the result is nil and the error is a non-nil
`*HTML2ListsError`. `Error()` reports the kind and byte offset. The exported
kind strings and offset rules below are stable. Error wording beyond those
fields is not.

## Input bytes and text

Go strings are treated as byte sequences. The scanner recognizes only ASCII
syntax and does not validate UTF-8. Every byte inside item text that is not
transformed by the rules below is preserved, including malformed UTF-8. For
valid UTF-8 input, returned node content agrees with the HWEB26 Python profile.
The implementation scans the original source so every reported offset is a
zero-based byte index into that exact string. EOF diagnostics use
`len(source)`.

CRLF is normalized to LF in item text. A lone CR is preserved in item text.
Both CR and LF are accepted separators outside an item, so the scanner can
check those source bytes directly without changing source coordinates. This is
equivalent for accepted input to HWEB26's whole-source CRLF normalization.
The archived lowercase `&lt;`,
`&gt;`, and `&amp;` byte sequences decode once in item text. Unknown references
remain literal, and decoded `<` bytes are text, not markup. All other item
bytes are copied unchanged.

## Recognized grammar

Only exact `<UL>`, `</UL>`, `<OL>`, `</OL>`, `<LI>`, and `</LI>` tags are
recognized, with ASCII case-insensitive letters. Attributes, whitespace in
tags, self-closing tags, comments, declarations, inline markup, nested lists,
and every other `<` construct are unsupported. The scanner is iterative and
monotonic. It checks a fixed tag's width against the remaining source before
forming the tag end index.

Exactly one root `UL` or `OL` is required. Its matching explicit end tag is
required. A mismatched end tag is invalid. The list must contain at least one
item. Each `LI` start tag is required, but its end tag is optional: an open
item ends at explicit `</LI>`, the next `<LI>`, or the matching root end tag.
An item may be empty. An explicit `</LI>` must close an open item. No list may
be nested, and a second root is rejected.

Before and after the root, before its first item, and between explicitly
closed items, only ASCII space, tab, LF, CR, and form feed are accepted. Those
separators are discarded. Inside an open item, all bytes up to the next tag
are retained, including separator whitespace. Therefore whitespace before a
new `<LI>` belongs to the preceding item when that item's end tag was omitted.
After an explicit `</LI>`, separator whitespace is between items and is
discarded. Non-separator text between items or outside the root is invalid.
EOF before the matching root end is invalid, even if the last item was
explicitly closed.

## Errors and precedence

The `Kind` values are:

| Kind | Meaning |
| --- | --- |
| `unsupported markup` | A `<` does not begin one of the six exact recognized tags. |
| `text outside list` | A non-separator byte occurs outside the root. |
| `text outside item` | Non-separator text occurs inside the root but before the first item or after an explicit item end. |
| `item outside list` | An `LI` start or end occurs before the root or after it closes. |
| `unmatched item end` | `</LI>` occurs when no item is open. |
| `nested list` | A `UL` or `OL` start occurs while the root is open. |
| `mismatched list end` | A list end tag does not match the root kind. |
| `unmatched list end` | A list end tag occurs before a root or after the root has closed. |
| `empty list` | The matching root end occurs before any `LI` start. |
| `multiple roots` | Another root start occurs after the first root closed. |
| `unclosed list` | EOF occurs before the required matching root end, or no root was provided. |

For byte-scanned source, unsupported markup and invalid tag transitions point
to the tag's opening `<`. Invalid text points to its first non-separator byte.
Missing-root and unclosed-list errors point to `len(source)`. A wrong root
closing tag while the root is open is always `mismatched list end`, even before
the first item. A list end before any root or after the root closes is
`unmatched list end`. A second root start after closure is `multiple roots`.
Any `LI` tag outside an open root is `item outside list`. EOF without any root
also uses `unclosed list`. These precedence rules make the error kind and
offset deterministic without making message wording part of the contract.

## Historical scope

RFC 1866 section 5.6 describes UL and OL lists and examples with omitted LI
end tags. Section 9.1 declares `<!ELEMENT (OL|UL) - - (LI)+>` and
`<!ELEMENT LI - O %flow>`: list tags are required, each list has one or more
items, and an LI end tag is optional. The full `%flow` content model permits
more than this profile's text-only items. HWEB27 intentionally supports one
plain-text list root and omits other flow content, nested lists, list
attributes, other list types, rendering, networking, filesystem access, and
general SGML/HTML recovery. HWEB26 is the Python reference for tree semantics.
HWEB22 provides the separate Go paragraph profile. Neither is called by this
parser. See [RFC 1866](https://www.rfc-editor.org/rfc/rfc1866), sections
5.6.1–5.6.2 and 9.1.

## Verification goals

An independent transition model should cover no root, before-first-item,
open-item, between-explicit-items, and root-closed states, with root kind and
item count. Exercise every recognized token in every state, EOF from each
state, separator and non-separator text, matching and mismatching root ends,
and repeated roots. Compare valid UTF-8 inputs against HWEB26 trees and verify
Go byte preservation with arbitrary bytes inside items. Include CRLF offset
cases to show that diagnostics remain in original byte coordinates. Check
that each failure returns nil rather than a partial node slice.
