---
category: Python
---

# JATS tables live in floats-group outside body, so a canonicalizer that walks only front and body silently drops them

Found while building ADJ106's real-data Naranjo extractor. ADJ105's `canon.py` walks `<front>`
and `<body>` and skips `<table-wrap>`; that was a deliberate choice for chest-pain case text.
Reusing it for Naranjo tables dropped them for two reasons, and the second was invisible:

* `<table-wrap>` is in its skip list (intended, and fixed by a table-aware wrapper);
* many PMC articles keep their tables in `<floats-group>`, a sibling of `<body>`, so even a
  walker that *does* emit tables from the body finds none. The first extractor run reported
  "span not located" for a document whose table was clearly in the XML.

Fix: `canon_tables.py` appends `<floats-group>` content after the body. Do differently: when
reusing a canonicalizer for a new purpose, diff its output against a plain
`itertext()` of the XML for a few documents and look at what is missing, before trusting
that "every byte range indexes into the canonical text" covers the content you need. A strict
span check proves a quote is at its offset; it cannot tell you the canonical text left out the
thing you meant to cite.
