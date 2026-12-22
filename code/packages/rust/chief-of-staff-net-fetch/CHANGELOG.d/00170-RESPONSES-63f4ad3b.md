- Responses:
  - Bounded head and body, decoded by length, chunked or EOF, with a
    `truncated` flag.
  - A response-header allowlist, so `set-cookie` never reaches the model.
  - UTF-8 bodies only.
