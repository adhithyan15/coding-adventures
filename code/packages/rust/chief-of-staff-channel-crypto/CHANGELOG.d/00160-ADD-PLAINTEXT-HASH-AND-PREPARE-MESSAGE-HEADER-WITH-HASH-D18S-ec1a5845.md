- Add `plaintext_hash` and `prepare_message_header_with_hash` (D18S P2.6d).
  These build a message header from the plaintext's hash alone, so a store
  holding no keys can reserve a sequence without seeing the plaintext.
  `prepare_message_header` delegates to them.
