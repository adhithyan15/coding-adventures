## Unreleased — whole-manifest book-hash tests group the corpus once

The two `tests/bookhashes.test.ts` checks that walk all ~1,088 generated
chapters now group the lessons by `(language, chapter)` in one pass and hand
each chapter's own lessons to `actualChapterHash`/`bookHashStatus`, instead of
the full corpus. Both functions already filter by chapter, so they see exactly
the subset they used to filter out; the functions under test are unchanged.
Locally the hash check fell from 16.8 s to 0.6 s and the lesson-count check
from 9.3 s to 0.12 s. On the macOS runner the hash check had passed its
60-second budget. Dropping one Spanish lesson from the grouping still fails
both checks.
