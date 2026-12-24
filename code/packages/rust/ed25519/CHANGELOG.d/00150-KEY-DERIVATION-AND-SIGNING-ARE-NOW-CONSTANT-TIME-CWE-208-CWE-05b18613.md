- Key derivation and signing are now constant-time (CWE-208, CWE-385): they
  no longer branch, index or loop differently depending on the private scalar or
  nonce. Verification may still vary with its public inputs. Signing is also
  faster (fixed 4-bit window).
