- Fixed: `sign` derives the public key from the seed and ignores
  `secretKey[32..64]`. Before this, a substituted half gave two signatures with
  one nonce `R` and different `S`, which reveals the private scalar (#23750).
  The README notes that signing is not constant-time and now also multiplies
  the long-term scalar.
