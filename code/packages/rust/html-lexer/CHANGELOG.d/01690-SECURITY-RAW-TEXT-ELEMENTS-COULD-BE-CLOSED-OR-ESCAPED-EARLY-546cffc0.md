- **Security: raw-text elements could be closed or escaped early.** Three
  pre-existing tokenizer differences from WHATWG let markup that a spec
  parser keeps inert become live elements (found by the security review of
  the end-tag change below):
  - `</` followed by a non-letter in RCDATA, RAWTEXT or script data started
    an end-tag name, so `<style></</style>` never closed and a later
    `<img onerror>` hidden in an attribute value became real. It is now `</`
    text, reconsumed in the text state.
  - Attributes on a matching text-mode end tag were scanned to the first `>`
    (RCDATA/RAWTEXT ignored quotes; script data opened a quote on any `"`),
    so `</style a="><img ...>">` ended early. They now run through the
    ordinary attribute states, entered by `text_end_tag_attributes` (which
    flushes the preceding text first) and dropped on emit.
  - Data-state end tags with attributes (`</p a="><img ...>">`) did the same
    and now use the ordinary attribute states too. End of input inside them
    reports WHATWG's `eof-in-tag`; the fixtures that expected the local
    `eof-in-end-tag-name-state` for that case were updated.
