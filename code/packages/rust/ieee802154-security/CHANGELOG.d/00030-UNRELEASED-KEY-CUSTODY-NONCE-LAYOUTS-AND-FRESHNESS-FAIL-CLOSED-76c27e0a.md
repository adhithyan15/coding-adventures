## Unreleased: key custody, nonce layouts and freshness fail closed

Breaking changes. Refs #23433.

- `Aes128Key` prints `Aes128Key(..)`, is wiped on drop, and is no longer
  `Copy`, `Clone` or comparable. Functions borrow it; `InMemoryKeyStore::lookup`
  returns a reference.
- Every AES block uses the fixed-work entry point.
- `build_ccm_star_nonce` takes a `NonceLayout`. The IEEE 802.15.4 layout is now
  big-endian, as in Annex C; the Zigbee layout is little-endian with the whole
  security control field.
- Authentication-only levels place the payload in CCM*'s authenticated data,
  and a pre-2015 MAC command identifier stays in the clear. Encrypted frames
  whose clear prefix is unknown are refused (`UnsupportedOpenPayload`).
- `OutgoingFrameCounterStore`, its key and summary types are replaced by
  `OutgoingFrameCounters` over an injected `FrameCounterStore`, with explicit
  provisioning. The fault-injecting `InMemoryFrameCounterStore` is in the
  `testing` module, behind the non-default `testing` feature.
- `ReplayWindow` is replaced by `IncomingReplayGuard::open_frame`, which takes
  the received bytes and a minimum security level.
- `SecuredFrameParts::from_frame` is replaced by `parse`, which authenticates
  the received header bytes and refuses set reserved bits.
  `FrameEncodingFailed` gives way to `MalformedFrame` and `ReservedBitsSet`.
- `decrypt_and_verify` refuses levels without a MIC; `decrypt_unauthenticated`
  reads them.
- CBC-MAC input, tags and intermediate plaintext are wiped.
- `seal_frame` and `seal_zigbee` are the send paths. They consume a lease, whose
  counter and source can no longer be read; `into_security_context` is gone and
  `SecurityContext` has private fields and no `Clone`.
- `ccm_star_encrypt`, `ccm_star_decrypt`, `CcmStarNonce`, `CcmStarOutput`,
  `NonceLayout` and `build_ccm_star_nonce` move to `hazmat`, whose decryption
  refuses levels without a MIC.
- Sending returns `SealError`; refusals before the counter is used return the
  lease. A destination address and PAN id must come together.
- `SecurityError::CryptoFailed` is removed.

