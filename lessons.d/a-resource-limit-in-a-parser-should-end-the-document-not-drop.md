---
category: Security boundaries
---

# A resource limit in a parser should end the document, not drop or move single elements

A tree builder's state (open elements, text modes, scopes, insertion modes) is
all interdependent. Moving an over-limit element to a shallower parent, or
leaving it out and tracking it on the side, changes what contains what, and
containment decides what is disabled, inert or script text. Each patch to the
side bookkeeping leaves another case where it disagrees with the real state.

End the document at the limit instead: keep the prefix, ignore every later
token but end-of-file. Then there is one property to test - parsing at the
limit equals parsing the prefix up to the cut - and a generator of tag soup can
check it differentially. It found levels that fixed cases missed: a `body` not
yet created, and a copied subtree landing deeper than its original.
