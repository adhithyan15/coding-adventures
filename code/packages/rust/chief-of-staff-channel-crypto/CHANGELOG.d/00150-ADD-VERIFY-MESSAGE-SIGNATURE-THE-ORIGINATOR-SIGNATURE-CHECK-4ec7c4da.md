- Add `verify_message_signature`: the originator-signature check, needing
  only the public key. `decrypt_message` calls it. It proves who wrote the
  header, not that the ciphertext decrypts; a test pins that limit.
