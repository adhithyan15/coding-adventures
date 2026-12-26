---
category: TypeScript / JavaScript
---

# readFileSync with utf8 silently replaces invalid bytes, so a byte-exact tool must decode strictly

`readFileSync(path, "utf8")` never throws on bad input: each invalid byte
becomes U+FFFD. doc-shard promises byte-exact round trips, but it read every
document and shard that way. A file holding one Windows-1252 byte would
therefore be rewritten with that byte changed, and `--check` would pass on
the changed text.

REPO01 1b's property test found the gap with a generated lone surrogate, and
switching to a strict decoder immediately found two real shards in
`mosaic-emit-xaml`'s changelog holding byte 0x97 (the Windows-1252 em dash).

A tool that must preserve bytes decodes with
`new TextDecoder("utf-8", { fatal: true, ignoreBOM: true })`:
- `fatal` refuses malformed input;
- `ignoreBOM` keeps a leading byte order mark, which `TextDecoder` strips by
  default and `readFileSync` keeps.

A property test that writes generated text to disk must compare against
`text.toWellFormed()`, because UTF-8 cannot store a lone surrogate.
