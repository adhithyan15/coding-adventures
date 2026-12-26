### Fixed

- Parse time no longer grows with the cube of nesting depth (#23705), or with
  the square of the number of siblings (#23130). Open elements are resolved in
  one pass instead of from the document root each, and a document that has
  never held a `frameset` is no longer walked on every token to look for a
  closed one.
