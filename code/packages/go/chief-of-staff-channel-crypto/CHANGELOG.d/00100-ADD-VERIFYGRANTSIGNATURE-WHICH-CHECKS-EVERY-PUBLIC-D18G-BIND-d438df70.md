- Add `VerifyGrantSignature`, which checks every public `D18G` binding and the
  originator's Ed25519 signature without a receiver private key. Go previously
  reached these checks only through `OpenChannelKeyGrant`, which needs a
  `ReceiverKeyPair` in order to unwrap — so an originator, holding no receiver
  secrets, had no way to verify the grants it had just sealed. D18T plan
  validation requires exactly that, which is why Rust, Python, and TypeScript
  already export the equivalent. Brings Go to parity with them.
