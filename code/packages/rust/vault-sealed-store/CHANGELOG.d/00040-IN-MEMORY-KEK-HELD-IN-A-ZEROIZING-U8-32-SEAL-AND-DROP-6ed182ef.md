- In-memory KEK held in a `Zeroizing<[u8; 32]>`; `seal()` and `drop`
  wipe the key. All ephemeral DEKs and KEKs are wrapped in `Zeroizing`
  at allocation so early-return error paths cannot leak key material.
