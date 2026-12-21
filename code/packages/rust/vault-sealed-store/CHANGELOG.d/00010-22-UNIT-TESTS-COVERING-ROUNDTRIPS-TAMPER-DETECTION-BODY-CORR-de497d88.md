- 22 unit tests covering roundtrips, tamper detection (body corruption,
  body swap, address rewrite), wrong-password rejection, reserved
  namespace rejection, CAS conflicts, empty / large plaintexts, list
  without decryption, re-unseal across store instances, Argon2 param
  bounds (both caller-supplied and manifest-sourced), duplicate-KEK-id
  rejection, namespace-registry tamper defence, and full `rotate_kek`
  across multiple namespaces with retired-KEK recovery semantics.
