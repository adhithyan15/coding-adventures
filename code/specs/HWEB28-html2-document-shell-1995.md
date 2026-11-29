# HWEB28 — HTML 2.0 document shell (1995)

HWEB28 defines the Python profile `html2-document-shell-1995` with this public
entry point:

```python
parse_html2_document_shell_1995(source: str) -> list[Node]
```

The result is a one-element list containing one `html` `Element`. It contains
one `head` with one `title`, followed by one `body`. All four elements have
empty attributes mappings. The title and body contain either no child or one
string child. A non-`str` argument raises `TypeError`. A malformed or
unsupported document raises `ValueError`. The actual Python type is checked
before any string operation with `issubclass(type(source), str)`, accepting
`str` subclasses without consulting an overridden `__class__` attribute.
Parsing is atomic, so an error exposes no partial tree. Exception message
text is not part of the API.

## Shell tags and omission rules

The parser recognizes only exact `<HTML>`, `</HTML>`, `<HEAD>`, `</HEAD>`,
`<TITLE>`, `</TITLE>`, `<BODY>`, and `</BODY>` tags. Tag names are ASCII
case-insensitive. Attributes, whitespace inside tags, self-closing syntax,
comments, declarations, inline markup, and every other tag are unsupported.
Malformed tag candidates are also rejected. The scanner is iterative and
linear. A decoded `<` in text remains text and is never tokenized again.

At most one document shell is accepted. An explicit HTML start, when present,
must be first. An explicit HEAD start, when present, must precede TITLE. It
may follow an explicit HTML start or an inferred HTML container. Exactly one
explicit TITLE start and end are required. HTML and
HEAD starts may be omitted, in which case their containers are inferred. An
explicit HEAD end is accepted after the required title closes even when its
start was omitted. HEAD ends implicitly when BODY starts or body content
begins. An explicit BODY start therefore also implies the omitted HEAD end.

BODY may start explicitly after the title closes and the head has ended. Its
start may be omitted, in which case body content is inferred from the first
non-separator text after the title. BODY may be empty. An explicit BODY end
closes a body whose start was explicit or inferred. If BODY is empty and its
start was omitted, an explicit BODY end still closes the inferred body.
HTML's end tag is optional. A written `</HTML>` is accepted after the required
title even when `<HTML>` was omitted. It closes an open explicit or inferred
body, or the inferred empty body. Neither BODY nor HTML can reopen after its
end. After `</BODY>`, only ASCII separator whitespace, an optional `</HTML>`,
and EOF are accepted. After `</HTML>`, only ASCII separator whitespace and
EOF are accepted.

EOF is accepted only after one complete TITLE. It ends any remaining inferred
or explicit shell containers. Thus a document may end after its title, after
an explicit HEAD end, after inferred or explicit body text, or after an
explicit BODY end. An unclosed TITLE is always invalid.

The required title must occur exactly once and before any body. `</TITLE>` is
required. A second title, body start before title completion, head start after
title begins, or head end before title completion is invalid. A written head
end after body inference has begun is invalid. A missing title, unclosed
title, duplicate/out-of-order shell tag, unmatched end tag, or unsupported
content is a `ValueError`.

## Text and boundary whitespace

The complete source has CRLF replaced with LF before scanning. The archived
lowercase `&lt;`, `&gt;`, and `&amp;` entities decode once in title and body
text using the existing HWEB00 decoder. Other references remain literal.
Decoded entity characters do not become markup.

Title text is preserved exactly after CRLF normalization and one entity pass.
Explicit BODY text, including leading and trailing whitespace, is preserved
in order. Each text-bearing element has one coalesced string child. Empty
title and body elements have no text child.

At shell boundaries, only ASCII space, tab, LF, CR, and form feed are allowed
outside title and body text. They are discarded before HTML, HEAD, and TITLE
starts, between the title end and a later shell tag or inferred body, and
after the completed HTML shell. Non-whitespace text in those positions is
invalid. When BODY is omitted, leading ASCII separator whitespace after the
title or HEAD end is discarded until the first non-separator body character.
From that first body character onward, all body text, including whitespace,
is preserved. An omitted BODY containing only separators is an inferred empty
body. This makes the first non-separator character the unambiguous boundary
between shell formatting and inferred body content.

## RFC 1866 context and deliberate scope

RFC 1866 section 5.1 describes an HTML document as a head and body. Sections
5.2 and 5.2.1 say that every document must contain a TITLE. Section 5.3
describes BODY as the document text flow. The section 9.1 DTD declares
`<!ELEMENT HTML O O (%html.content)>`,
`<!ELEMENT HEAD O O (%head.content) +(META|LINK)>`,
`<!ELEMENT TITLE - - (#PCDATA)* -(META|LINK)>`, and
`<!ELEMENT BODY O O %body.content>`.
In SGML tag minimization notation, `O` makes a tag optional and `-` makes it
required. HWEB28 demonstrates shell-level tag omission and the required
explicit title tags. Its accepted syntax is limited to these shell tags and
title/body text. It does not parse Doctype declarations, HEAD metadata, body
markup, attributes, URLs, rendering, networking, or filesystem data. See
[RFC 1866](https://www.rfc-editor.org/rfc/rfc1866), sections 5.1–5.3 and 9.1.

## Historical comparisons and verification

HWEB28 preserves the required `html/head/title/body` document shape while
allowing the HTML, HEAD, and BODY tags to be inferred. HWEB26 parses one
explicit UL or OL list and HWEB06 parses text-only P/H1 blocks. HWEB00's
recovery parser has a different tree policy and is not an implementation
delegate.

Verification should cover every valid presence/omission combination for
HTML, HEAD, and BODY tags, required TITLE boundaries, empty and nonempty body,
written ends with omitted starts, and rejection of duplicate or out-of-order
tags. Check exact title/body strings for CRLF, entities, explicit body leading
whitespace, inferred body leading separators, and trailing body whitespace.
Confirm decoded markup remains text, malformed candidates fail atomically,
and only whitespace may follow a closed HTML shell.
