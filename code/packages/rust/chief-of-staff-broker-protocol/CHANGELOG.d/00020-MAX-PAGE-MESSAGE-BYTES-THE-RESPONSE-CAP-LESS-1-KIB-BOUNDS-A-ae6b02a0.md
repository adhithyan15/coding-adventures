- `MAX_PAGE_MESSAGE_BYTES` (the response cap less 1 KiB) bounds a page's
  messages. `MAX_PAGE_BYTES` (960 KiB) bounds messages and grants
  together, so the worst case (64 grants with 4 KiB identities) still fits
  one frame.
