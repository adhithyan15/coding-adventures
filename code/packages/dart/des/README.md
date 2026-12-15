# coding_adventures_des (Dart)

DES and 3DES block cipher (FIPS 46-3 / SP 800-67).
The Dart lane of the Rust `des` crate: key expansion, single-block
encrypt/decrypt, ECB mode with PKCS#7 padding, and Triple-DES EDE —
all bit-for-bit compatible with the FIPS known-answer vectors.

```dart
import 'package:coding_adventures_des/des.dart';

final key = [0x13, 0x34, 0x57, 0x79, 0x9b, 0xbc, 0xdf, 0xf1];
final plain = [0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef];
final cipher = encryptBlock(plain, key);
print(decryptBlock(cipher, key));
```

## API

- `expandKey(key)` derives the 16 48-bit round subkeys.
- `encryptBlock` / `decryptBlock` run one 8-byte block (decrypt
  reverses the subkeys; the Feistel structure needs no inverse).
- `ecbEncrypt` / `ecbDecrypt` run variable-length ECB with PKCS#7
  padding (educational only — ECB leaks block patterns).
- `tdeaEncryptBlock` / `tdeaDecryptBlock` run EDE Triple-DES.
- [DesError] carries the ECB/padding failure message verbatim.
