---
category: Haskell
---

# A flat Haskell parser arena must force its lazy String payloads

The HWEB scanner slices its indexed source into `String` values. A Haskell
`String` is a lazy list, so storing an unevaluated list comprehension as a
node's text or tag can keep the closure that indexes the parser's source array.
The implementation forces copied payload characters before storing them in the
flat result arena; once the document is returned, its text, tag names, and
attribute values do not depend on the parser state.

Comments disappear from HWEB output. Text before and after a closed comment
therefore remains one adjacent text run in the same parent. Keep pending text
while advancing over a closed comment, then flush it at a real tree boundary.
For an unterminated comment, discard the comment and the rest of the source but
flush any text that preceded it.
