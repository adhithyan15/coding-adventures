## Unreleased

### Security

- Page-controlled CSS can no longer abort or panic the process. Grid lines,
  spans, `repeat()` expansion and template areas are clamped to 1,000 tracks
  (CWE-789, #23123); selector specificity is `u32`, saturating, over a bounded
  number of parts (CWE-190); element nesting deeper than 128 is flattened
  (CWE-674); stylesheets, style attributes, rule counts, value lengths,
  `var()` expansion and generated content are all size-limited (CWE-770,
  #23272). The limits are public in `html_to_layout::limits`.
- `inf` and `nan` are no longer read as numbers, `font-weight` outside
  1..=1000 is invalid, and lengths, font sizes and line heights are clamped.
  Non-finite values written straight into `HtmlStyleContext`'s public fields
  are cleaned before layout.

### Fixed

- `.a .b` is the descendant combinator again, not `.a.b`.
- Descendant matching backtracks past a failed child step (#23129).
- Unsupported pseudo-classes and pseudo-elements match nothing instead of
  everything (#23120). `:root` matches only the document.
- An attribute selector value of `]` or `[` is no longer lost (#23295).
- An unknown `@media` feature is false (#23121).
- A style attribute ending in `;` applies, and one bad declaration no longer
  takes the rest of the attribute with it (#23119).
- Nested `var()` fallbacks resolve.
