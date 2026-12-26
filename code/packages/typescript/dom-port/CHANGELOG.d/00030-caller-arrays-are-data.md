## Unreleased

- Security (CWE-20, CWE-843, CWE-79), critical: `tree.replaceChildren` called
  `map` on the caller's array, so a custom `map` could return forged records.
  That put a `script` element with an `onerror` attribute in the tree, past the
  handle check, the element and attribute deny rules and `maxNodes`. Caller
  arrays are now copied by indexed reads, never through their own methods, and
  every entry is resolved before anything changes.
- `components.define` copies `observedAttributes` the same way (it called the
  caller's `includes`), requires strings, bounds the list by
  `maxAttributesPerElement`, and reads the lifecycle before checking whether
  the tag is taken.
