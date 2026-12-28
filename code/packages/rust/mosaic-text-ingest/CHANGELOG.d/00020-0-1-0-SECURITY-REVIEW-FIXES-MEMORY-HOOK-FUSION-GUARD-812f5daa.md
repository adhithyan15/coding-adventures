### 0.1.0: security review fixes (memory hook, fusion guard)

- **`Memory` changed:** `reserve(&mut String, bytes)` is now `grant(bytes)`. An
  implementation approves a size and never sees the buffer. Before, whatever it
  left there became part of the text, unjudged and uncounted.
- **Fusion guard narrowed:** plain letters of any script may now join when a
  hint between them is removed. Flags, emoji, Hangul syllables, conjuncts and
  prepended graphemes are still refused, now including a skin tone after ASCII.
- Promise 3, the README and the Warrant claim on the length rule are reworded.
