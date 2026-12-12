---
category: Testing & coverage
---

# Shared TeX input migrations must update the typography witnesses that inspect them

The TeX input-policy change migrated shared imports to basenames, but the
long-nasal-vowel test still searched for `_shared/nasal-macron.tex`. Hosted CI
therefore reported all eight carrier tracks missing the repair even though
their preambles imported the shared file through the new trusted search root.
The test's ordering and override checks also skipped those imports.

Follow the executable import contract in every static consumer when changing a
path convention. Require a real canonical input line, exercise a comment-only
counterexample, and retain the original hyperref-order, Unicode-override and
combining-mark assertions. A compatibility repair must keep those witnesses
effective; passing native builds alone does not execute this separate gate.
