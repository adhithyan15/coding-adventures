## 0.1.0

- Initial Dart lane of the des crate: key expansion, single-block
  encrypt/decrypt, ECB mode with PKCS#7 padding, and Triple-DES EDE
  (`lib/src/des.dart`), with the FIPS tables transcribed entry by
  entry and a `DesError` carrying the ECB/padding messages verbatim.
