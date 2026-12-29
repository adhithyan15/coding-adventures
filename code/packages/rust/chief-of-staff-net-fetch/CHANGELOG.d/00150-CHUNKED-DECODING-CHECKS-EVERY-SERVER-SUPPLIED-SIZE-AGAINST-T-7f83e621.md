- Chunked decoding checks every server-supplied size against the bytes
  present and the remaining budget, using checked arithmetic. A size near
  `usize::MAX` can no longer wrap and panic.
