## 0.1.0

- PBKDF2 (RFC 8018) over AES-CMAC-PRF-128 (RFC 4615): `derive` into a
  caller's array, with bounds on password, salt, iteration count and output,
  and typed errors.
- Checked against three published commissioning-key values and a separately
  written reference.
