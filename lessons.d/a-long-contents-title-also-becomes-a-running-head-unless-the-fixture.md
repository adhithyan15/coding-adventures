---
category: Testing & coverage
---

# A long contents title also becomes a running head unless the fixture uses the book policy

The extended native contents fixture added real long optional chapter titles
to reproduce loose contents lines. Those optional titles also feed the default
book-class running heads, so the fixture then produced unrelated overfull
headers even after its contents margins were corrected. Canonical Books
preambles already use short chapter-number heads.

Give the focused fixture that same header policy before asserting a completely
clean log. Do not silence the warnings or mistake a header problem for failed
contents spacing. Verify the intended page-number alignment in a real rendered
contents page as well as checking the warning counts.
