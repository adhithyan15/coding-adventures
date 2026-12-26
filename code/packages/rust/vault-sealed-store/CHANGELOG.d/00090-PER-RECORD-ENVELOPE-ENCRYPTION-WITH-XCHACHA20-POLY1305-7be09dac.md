- Per-record envelope encryption with XChaCha20-Poly1305:
  - Fresh CSPRNG-drawn DEK per record, wrapped under the master KEK.
  - AEAD AAD binds the ciphertext to its `(namespace, key)` slot.
  - Wrapped-DEK AEAD AAD also binds to the KEK id, so swaps across
    KEKs are detected.
