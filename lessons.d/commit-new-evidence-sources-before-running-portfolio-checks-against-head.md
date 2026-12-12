---
category: Testing & coverage
---

# Commit new evidence sources before running portfolio checks against HEAD

The Forme product record linked a newly authored blog article in `paths`.
The article existed in the working tree, but the first product-suite run
failed because the claims lint deliberately checks Git's committed HEAD.
It must not accept an untracked file as published evidence, including in a
sparse checkout.

Commit the new source before qualifying a record that cites it, then rerun
the claims test. Do not weaken the HEAD check or silently fall back to file
existence. The follow-up product test passed once the article was committed.
