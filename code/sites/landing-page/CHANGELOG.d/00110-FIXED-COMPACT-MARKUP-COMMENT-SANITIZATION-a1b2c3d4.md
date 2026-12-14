### Security (compactMarkup comment sanitization)

- Fixed CodeQL `js/incomplete-multi-character-sanitization` alert (`#326`) in
  `render-landing.ts` (`compactMarkup`) by stripping `<!--[\s\S]*?-->\n?` in a
  fixed-point loop so nested comment markers cannot leave `<!--` behind.
- Added nested HTML comment regression test in `landing.test.ts`.
