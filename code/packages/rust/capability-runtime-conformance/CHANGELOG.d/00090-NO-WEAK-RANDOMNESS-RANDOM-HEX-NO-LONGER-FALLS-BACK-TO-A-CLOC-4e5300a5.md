- No weak randomness. `random_hex()` no longer falls back to a clock/address
  mix when `getrandom` fails or reads short; it returns an error. The private
  directory creation reports NOT-LIVE `RCG013` ("no OS randomness"), and a
  nonce that cannot be drawn mid-run stops the gate with a panic rather than
  proceeding with a predictable value.
