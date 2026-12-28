- Reject over-deep evidence JSON with `ValueError` instead of letting `RecursionError` escape.
  `_json` bounded the size of a document but not its nesting, so a small one could
  exhaust the parser's stack (#24124).
