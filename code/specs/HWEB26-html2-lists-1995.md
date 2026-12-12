# HWEB26 — HTML 2.0 text-only list slice (1995)

HWEB26 defines the separately versioned Python profile
`html2-lists-1995`. Its public entry point is:

```python
parse_html2_lists_1995(source: str) -> list[Node]
```

It returns a one-element list containing one root `Element` of tag `ul` or
`ol`. The tree uses the existing `historical_web.Element | str` types. The
root list has an empty attributes mapping and one or more `li` children. Each
item also has an empty attributes mapping and contains either no child or one
text child. This narrow list profile leaves HWEB00 and HWEB06 unchanged.

## Accepted source

The input must be a Python `str`. Another type raises `TypeError`. The complete
source has CRLF replaced with LF before scanning. The scanner is iterative and
linear. It recognizes only exact `<UL>`, `</UL>`, `<OL>`, `</OL>`, `<LI>`, and
`</LI>` spellings, with ASCII case-insensitive tag letters. Whitespace,
attributes, self-closing forms, comments, declarations, inline tags, and all
other markup are unsupported. A malformed or unsupported string raises
`ValueError`. Parsing is atomic and returns no partial tree. Exception message
wording is not part of the API.

Exactly one root list is required. Its opening tag determines the matching
required closing tag. There may be ASCII separator whitespace before and
after that one root, and between explicitly ended items. There may be no
second root, non-whitespace text outside the root, or non-whitespace text
directly between items. The separator set is ASCII space, tab, LF, CR, and
form feed.

A list must contain at least one item. Before its first `<LI>`, only separator
whitespace is accepted. Every item requires a start tag, and the content
between item boundaries is text only. A raw `<` inside an item must begin one
of the six recognized list tags or the call fails. No list nesting is
accepted, even though the RFC DTD permits nested lists as block content. An
item may be empty. The DTD requires one or more items in a list, while
`%flow` allows an item to contain no content.

An item end tag may be omitted. An open `li` ends at an explicit `</LI>`, the
next `<LI>`, or the matching root `</UL>`/`</OL>`. A list end tag is required
and must match the root kind. A list end closes its current open item first.
EOF while the root list is open is invalid, even when an item was explicitly
closed. An explicit `</LI>` must match an open item. Stray or repeated item
ends, an item outside the list, an empty list, and a mismatched list end are
invalid.

Between an explicitly closed item and the next `<LI>` or root end, only
separator whitespace is allowed and discarded. Whitespace after an omitted
`</LI>` remains text in that item until the next item start or root end. All
text inside an item is preserved in order without trimming or collapsing.
Adjacent text is coalesced into its single child string.

The archived lower-case `&lt;`, `&gt;`, and `&amp;` references decode once in
item text, using HWEB00's shared decoder. Unknown and differently cased
references remain literal. Decoded characters are text and are not parsed
again as markup. Whole-source CRLF normalization is a teaching convention.
This profile does not perform display-time whitespace processing.

## RFC 1866 context and deliberate limits

RFC 1866 section 5.6.1 describes UL as a sequence of LI items. Section 5.6.2
does the same for OL and illustrates list items without explicit `</LI>` tags.
The section 9.1 DTD declares
`<!ELEMENT (OL|UL) - - (LI)+>`: both list tags are required and each list has
one or more items. It declares `<!ELEMENT LI - O %flow>`: an LI start tag is
required and its end tag is optional. In SGML's DTD minimization notation,
`-` marks a required tag and `O` an optional tag.

The RFC's `%flow` content model admits text and block elements, including
nested lists. HWEB26 intentionally narrows item content to plain text and
supports one list root without nesting. It omits attributes such as COMPACT,
the DIR/MENU list forms, DL/DT/DD, inline markup, general DTD/entity handling,
rendering, URLs, I/O, and modern HTML recovery. See [RFC 1866](https://www.rfc-editor.org/rfc/rfc1866),
sections 5.6.1–5.6.2 and 9.1.

## Historical comparisons

For `<UL><LI>One<LI>Two</UL>`, HWEB26 and HWEB00 produce an unordered list
with two items. HWEB26 requires the list end tag. HWEB00's recovery profile
closes open elements at EOF. For `<OL><LI>One<LI>Two</OL>`, HWEB26 preserves
the ordered list. HWEB00 does not recognize `ol` and skips that tag while
retaining its recognized `li` elements. HWEB06 is a P/H1-only slice and
rejects list markup. XML01 requires explicit, case-sensitive matching end tags
and does not insert an omitted `</LI>`.

For example, after the source CRLF convention:

```html
<OL>
  <LI>One<LI>Two</OL>
```

returns an `ol` root with two `li` children containing `One` and `Two`.
Whitespace immediately before the next `<LI>` belongs to the still-open
preceding item. Use an explicit `</LI>` when intervening separator whitespace
should be discarded.

## Verification goals

An independent transition model should cover list kind, whether the first item
has begun, whether an item is open, item count, and whether the single root has
closed. Finite token sequences should check valid and invalid transitions,
including omitted-item closure at the next LI and at list end, explicit item
closure, required and matching list ends, nonempty-list enforcement, one-root
scope, and EOF behavior. Source-linked cases should compare exact trees for
both UL and OL, empty items, whitespace ownership, CRLF, entity one-pass
behavior, case folding, and atomic `TypeError`/`ValueError` outcomes. The
existing HWEB00 parser and XML01 parser provide distinct comparison cases.
They are not used as HWEB26 implementation delegates.
