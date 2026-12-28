## Fixed: sign derives the public key from the seed

- `sign` no longer reads the public key from bytes 32..64 of the secret key; it derives it from the seed and ignores that half. Before this, a substituted half gave two signatures with one nonce `R` and different `S`, which reveals the private scalar (#23750).
- README: signing is not constant-time, and now also multiplies the long-term scalar.

