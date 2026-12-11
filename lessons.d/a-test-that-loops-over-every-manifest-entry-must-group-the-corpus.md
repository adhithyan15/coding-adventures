---
category: Testing & coverage
---

# A test that loops over every manifest entry must group the corpus once instead of rescanning it per entry

**What went wrong.** language-ladder's `tests/bookhashes.test.ts` enumerates
all ~1,088 generated chapters and, for each one, passed the whole lesson corpus
to `actualChapterHash` and `bookHashStatus`. Each of those filters the full
list again, so one test made about three corpus scans per chapter. On Ubuntu it
fit, but on the 7 GB macOS runner the hash test passed its 60 s budget and
failed PR #21106, which had only touched an upstream package. Locally the
lesson-count test, which does no hashing at all, still took 9.3 s: the scans
were the cost, not the hashing.

**Fix.** Group the lessons by `(language, chapter)` in one pass and hand each
chapter its own subset. The functions under test already filter by chapter, so
they see exactly what they used to filter out. 16.8 s fell to 0.6 s and 9.3 s
to 0.12 s, and a negative control (dropping one lesson from the grouping)
still fails both tests.

**Do differently.** When a test loops over a manifest and calls a lookup that
takes the whole corpus, check the cost of the loop as entries x corpus before
raising a timeout. Raising the budget would have hidden a quadratic loop that
keeps growing with every lesson added.
