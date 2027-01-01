## [Unreleased] — Repeat raw last-axis broadcast words

- Repeat each raw source word across its contiguous target row when only the
  last axis grows from one. Broadcast keeps its existing staged destination
  write and copies every bit of the input words.
