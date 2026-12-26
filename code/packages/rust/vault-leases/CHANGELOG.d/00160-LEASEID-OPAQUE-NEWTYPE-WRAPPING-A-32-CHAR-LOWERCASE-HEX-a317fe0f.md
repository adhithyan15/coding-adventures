- `LeaseId` — opaque newtype wrapping a 32-char lowercase-hex
  string drawn from 128 bits of CSPRNG output. Strict
  `from_hex` rejects malformed input at the boundary instead of
  bouncing back as a confusing `NotFound`.
