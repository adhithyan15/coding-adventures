- `LeasePayload` — owned bytes wrapped in
  `coding_adventures_zeroize::Zeroizing<Vec<u8>>`. `Debug` is
  hand-rolled "redacted" so a stray `dbg!` cannot leak the body.
