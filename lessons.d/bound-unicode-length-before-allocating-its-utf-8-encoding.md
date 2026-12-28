---
category: Security boundaries
---

# Bound Unicode length before allocating its UTF-8 encoding

KILN08 initially checked an output label's UTF-8 byte budget by encoding the
entire string before comparing its length. An already allocated but arbitrarily
large label could therefore cause another large allocation during admission,
even though the configured name budget was tiny.

For a valid Unicode string, UTF-8 never uses fewer bytes than the number of
codepoints. Check the scalar string length against the byte budget first. Only
then encode the now-bounded string and check the exact byte length, rejecting
invalid surrogate encodings as well. The second check remains necessary for
multibyte characters. The existing overlong ASCII and multibyte boundary tests
exercise the two refusal paths; the exact multibyte budget remains accepted.

Apply cheap bounds before transformations that can amplify memory. A bounded
result check alone does not bound the work or allocation performed to obtain it.

KILN09 repeated this mistake in its fixed fixture-source helper before native
execution: source and expected diagnostic strings were encoded before their
limits were checked. Review moved the codepoint preflight before encoding and
added overlong ASCII, multibyte and surrogate controls. A fixed native fixture
does not excuse an unbounded reusable admission helper.

The SAFEX31 independent choice model repeated it in its text adapter. Source
review caught encoding before text admission and a raw UnicodeEncodeError for
surrogate text. The fix checks type and cheap character length first, maps
encoding failures to its typed Refusal, then enforces exact byte length. Owned
malformed/oversized and multibyte controls pass without changing any authored
positive fixture. Offline conformance recipes need the same admission ordering.
