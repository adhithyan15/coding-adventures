- Add `verify_grant_signature/5`, which checks every public `D18G` binding and
  the originator's Ed25519 signature without a receiver private key. Elixir
  could previously reach those checks only through `open_channel_key_grant/6`,
  which requires a `ReceiverKeyPair` in order to unwrap -- so an originator,
  holding no receiver secrets, had no way to verify the grants it had just
  sealed. D18T plan validation requires exactly that, which is why Rust, Python,
  TypeScript, Go, and Ruby already expose the equivalent. Brings Elixir to
  parity and completes the six-language surface.
