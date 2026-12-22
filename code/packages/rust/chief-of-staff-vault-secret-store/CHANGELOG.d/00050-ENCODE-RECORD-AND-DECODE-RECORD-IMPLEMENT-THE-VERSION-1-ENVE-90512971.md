- `encode_record` and `decode_record` implement the version-1 envelope:
  `CHIEFSEC` magic, version byte, tier, mode, rotation time, a canonical
  allow-list, then the payload. Every field is bounded. Decoding is total and
  closed, and rejects unknown tags, truncation, trailing bytes, out-of-order or
  duplicate agent ids, empty allow-lists and empty payloads.
