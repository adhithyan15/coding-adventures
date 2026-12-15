/// DES and 3DES block cipher (FIPS 46-3 / SP 800-67).
///
/// Transcribed from the Rust `des` crate: the same FIPS tables entry
/// by entry (0-indexed, as in the source), the same Feistel rounds,
/// the same PKCS#7 padding, and the same ECB failure messages
/// carried verbatim by [DesError].
library;

/// Crate version this lane mirrors.
const String desVersion = '0.1.0';

// Permutation and selection tables. All tables store 0-indexed
// positions (original FIPS values minus 1).

/// IP — Initial Permutation (0-indexed).
const List<int> _ip = [
  57,
  49,
  41,
  33,
  25,
  17,
  9,
  1,
  59,
  51,
  43,
  35,
  27,
  19,
  11,
  3,
  61,
  53,
  45,
  37,
  29,
  21,
  13,
  5,
  63,
  55,
  47,
  39,
  31,
  23,
  15,
  7,
  56,
  48,
  40,
  32,
  24,
  16,
  8,
  0,
  58,
  50,
  42,
  34,
  26,
  18,
  10,
  2,
  60,
  52,
  44,
  36,
  28,
  20,
  12,
  4,
  62,
  54,
  46,
  38,
  30,
  22,
  14,
  6,
];

/// FP — Final Permutation / IP^-1 (0-indexed).
const List<int> _fp = [
  39,
  7,
  47,
  15,
  55,
  23,
  63,
  31,
  38,
  6,
  46,
  14,
  54,
  22,
  62,
  30,
  37,
  5,
  45,
  13,
  53,
  21,
  61,
  29,
  36,
  4,
  44,
  12,
  52,
  20,
  60,
  28,
  35,
  3,
  43,
  11,
  51,
  19,
  59,
  27,
  34,
  2,
  42,
  10,
  50,
  18,
  58,
  26,
  33,
  1,
  41,
  9,
  49,
  17,
  57,
  25,
  32,
  0,
  40,
  8,
  48,
  16,
  56,
  24,
];

/// PC-1 — Permuted Choice 1 (0-indexed).
const List<int> _pc1 = [
  56,
  48,
  40,
  32,
  24,
  16,
  8,
  0,
  57,
  49,
  41,
  33,
  25,
  17,
  9,
  1,
  58,
  50,
  42,
  34,
  26,
  18,
  10,
  2,
  59,
  51,
  43,
  35,
  62,
  54,
  46,
  38,
  30,
  22,
  14,
  6,
  61,
  53,
  45,
  37,
  29,
  21,
  13,
  5,
  60,
  52,
  44,
  36,
  28,
  20,
  12,
  4,
  27,
  19,
  11,
  3,
];

/// PC-2 — Permuted Choice 2 (0-indexed).
const List<int> _pc2 = [
  13,
  16,
  10,
  23,
  0,
  4,
  2,
  27,
  14,
  5,
  20,
  9,
  22,
  18,
  11,
  3,
  25,
  7,
  15,
  6,
  26,
  19,
  12,
  1,
  40,
  51,
  30,
  36,
  46,
  54,
  29,
  39,
  50,
  44,
  32,
  47,
  43,
  48,
  38,
  55,
  33,
  52,
  45,
  41,
  49,
  35,
  28,
  31,
];

/// E — Expansion permutation (0-indexed).
const List<int> _e = [
  31,
  0,
  1,
  2,
  3,
  4,
  3,
  4,
  5,
  6,
  7,
  8,
  7,
  8,
  9,
  10,
  11,
  12,
  11,
  12,
  13,
  14,
  15,
  16,
  15,
  16,
  17,
  18,
  19,
  20,
  19,
  20,
  21,
  22,
  23,
  24,
  23,
  24,
  25,
  26,
  27,
  28,
  27,
  28,
  29,
  30,
  31,
  0,
];

/// P — Post-S-box permutation (0-indexed).
const List<int> _p = [
  15,
  6,
  19,
  20,
  28,
  11,
  27,
  16,
  0,
  14,
  22,
  25,
  4,
  17,
  30,
  9,
  1,
  7,
  23,
  13,
  31,
  26,
  2,
  8,
  18,
  12,
  29,
  5,
  21,
  10,
  3,
  24,
];

/// Left-rotation amounts for the key schedule halves.
const List<int> _shifts = [1, 1, 2, 2, 2, 2, 2, 2, 1, 2, 2, 2, 2, 2, 2, 1];

/// DES S-boxes: 8 boxes x 4 rows x 16 columns.
const List<List<List<int>>> _sboxes = [
  // S1
  [
    [14, 4, 13, 1, 2, 15, 11, 8, 3, 10, 6, 12, 5, 9, 0, 7],
    [0, 15, 7, 4, 14, 2, 13, 1, 10, 6, 12, 11, 9, 5, 3, 8],
    [4, 1, 14, 8, 13, 6, 2, 11, 15, 12, 9, 7, 3, 10, 5, 0],
    [15, 12, 8, 2, 4, 9, 1, 7, 5, 11, 3, 14, 10, 0, 6, 13],
  ],
  // S2
  [
    [15, 1, 8, 14, 6, 11, 3, 4, 9, 7, 2, 13, 12, 0, 5, 10],
    [3, 13, 4, 7, 15, 2, 8, 14, 12, 0, 1, 10, 6, 9, 11, 5],
    [0, 14, 7, 11, 10, 4, 13, 1, 5, 8, 12, 6, 9, 3, 2, 15],
    [13, 8, 10, 1, 3, 15, 4, 2, 11, 6, 7, 12, 0, 5, 14, 9],
  ],
  // S3
  [
    [10, 0, 9, 14, 6, 3, 15, 5, 1, 13, 12, 7, 11, 4, 2, 8],
    [13, 7, 0, 9, 3, 4, 6, 10, 2, 8, 5, 14, 12, 11, 15, 1],
    [13, 6, 4, 9, 8, 15, 3, 0, 11, 1, 2, 12, 5, 10, 14, 7],
    [1, 10, 13, 0, 6, 9, 8, 7, 4, 15, 14, 3, 11, 5, 2, 12],
  ],
  // S4
  [
    [7, 13, 14, 3, 0, 6, 9, 10, 1, 2, 8, 5, 11, 12, 4, 15],
    [13, 8, 11, 5, 6, 15, 0, 3, 4, 7, 2, 12, 1, 10, 14, 9],
    [10, 6, 9, 0, 12, 11, 7, 13, 15, 1, 3, 14, 5, 2, 8, 4],
    [3, 15, 0, 6, 10, 1, 13, 8, 9, 4, 5, 11, 12, 7, 2, 14],
  ],
  // S5
  [
    [2, 12, 4, 1, 7, 10, 11, 6, 8, 5, 3, 15, 13, 0, 14, 9],
    [14, 11, 2, 12, 4, 7, 13, 1, 5, 0, 15, 10, 3, 9, 8, 6],
    [4, 2, 1, 11, 10, 13, 7, 8, 15, 9, 12, 5, 6, 3, 0, 14],
    [11, 8, 12, 7, 1, 14, 2, 13, 6, 15, 0, 9, 10, 4, 5, 3],
  ],
  // S6
  [
    [12, 1, 10, 15, 9, 2, 6, 8, 0, 13, 3, 4, 14, 7, 5, 11],
    [10, 15, 4, 2, 7, 12, 9, 5, 6, 1, 13, 14, 0, 11, 3, 8],
    [9, 14, 15, 5, 2, 8, 12, 3, 7, 0, 4, 10, 1, 13, 11, 6],
    [4, 3, 2, 12, 9, 5, 15, 10, 11, 14, 1, 7, 6, 0, 8, 13],
  ],
  // S7
  [
    [4, 11, 2, 14, 15, 0, 8, 13, 3, 12, 9, 7, 5, 10, 6, 1],
    [13, 0, 11, 7, 4, 9, 1, 10, 14, 3, 5, 12, 2, 15, 8, 6],
    [1, 4, 11, 13, 12, 3, 7, 14, 10, 15, 6, 8, 0, 5, 9, 2],
    [6, 11, 13, 8, 1, 4, 10, 7, 9, 5, 0, 15, 14, 2, 3, 12],
  ],
  // S8
  [
    [13, 2, 8, 4, 6, 15, 11, 1, 10, 9, 3, 14, 5, 0, 12, 7],
    [1, 15, 13, 8, 10, 3, 7, 4, 12, 5, 6, 11, 0, 14, 9, 2],
    [7, 11, 4, 1, 9, 12, 14, 2, 0, 6, 10, 13, 15, 3, 5, 8],
    [2, 1, 14, 7, 4, 10, 8, 13, 15, 12, 9, 0, 3, 5, 6, 11],
  ],
];

/// A DES failure: ECB length or PKCS#7 padding. [message] carries the
/// source's error string verbatim.
final class DesError implements Exception {
  const DesError(this.message);

  final String message;

  @override
  bool operator ==(Object other) =>
      other is DesError && other.message == message;

  @override
  int get hashCode => message.hashCode;

  @override
  String toString() => message;
}

void _checkBlock(List<int> block, String what) {
  if (block.length != 8) {
    throw RangeError('$what must be exactly 8 bytes');
  }
  for (final byte in block) {
    if (byte < 0 || byte > 255) {
      throw RangeError('byte $byte out of the 0-255 range');
    }
  }
}

void _checkBytes(List<int> bytes) {
  for (final byte in bytes) {
    if (byte < 0 || byte > 255) {
      throw RangeError('byte $byte out of the 0-255 range');
    }
  }
}

/// Bytes to a 64-bit array of bits (MSB first within each byte).
List<int> _bytesToBits(List<int> data) {
  final bits = <int>[];
  for (final byte in data) {
    for (var i = 7; i >= 0; i--) {
      bits.add((byte >> i) & 1);
    }
  }
  return bits;
}

/// A bit array (MSB first) back to bytes.
List<int> _bitsToBytes(List<int> bits) {
  final result = <int>[];
  for (var i = 0; i < bits.length; i += 8) {
    var byte = 0;
    for (var j = i; j < i + 8; j++) {
      byte = (byte << 1) | bits[j];
    }
    result.add(byte);
  }
  return result;
}

/// Applies a 0-indexed permutation table to a bit vector.
List<int> _permute(List<int> bits, List<int> table) =>
    [for (final pos in table) bits[pos]];

/// Left-rotates a 28-bit key half by [n] positions.
List<int> _leftRotate28(List<int> half, int n) =>
    [...half.sublist(n), ...half.sublist(0, n)];

/// Derives the 16 DES round subkeys (each 6 bytes / 48 bits) from an
/// 8-byte key. Parity bits are ignored.
List<List<int>> expandKey(List<int> key) {
  _checkBlock(key, 'key');
  final keyBits = _bytesToBits(key);
  final permuted = _permute(keyBits, _pc1);
  var c = permuted.sublist(0, 28);
  var d = permuted.sublist(28);
  final subkeys = <List<int>>[];
  for (var i = 0; i < 16; i++) {
    final shift = _shifts[i];
    c = _leftRotate28(c, shift);
    d = _leftRotate28(d, shift);
    final cd = [...c, ...d];
    final subkeyBits = _permute(cd, _pc2);
    subkeys.add(_bitsToBytes(subkeyBits));
  }
  return subkeys;
}

/// The DES round function f(R, K): expand, mix subkey, S-boxes, P.
List<int> _feistelF(List<int> right, List<int> subkey) {
  final expanded = _permute(right, _e);
  final subkeyBits = _bytesToBits(subkey);
  final xored = [for (var i = 0; i < 48; i++) expanded[i] ^ subkeyBits[i]];
  final sboxOut = <int>[];
  for (var box = 0; box < 8; box++) {
    final chunk = xored.sublist(box * 6, (box + 1) * 6);
    final row = (chunk[0] << 1) | chunk[5];
    final col = (chunk[1] << 3) | (chunk[2] << 2) | (chunk[3] << 1) | chunk[4];
    final val = _sboxes[box][row][col];
    for (var bitPos = 3; bitPos >= 0; bitPos--) {
      sboxOut.add((val >> bitPos) & 1);
    }
  }
  return _permute(sboxOut, _p);
}

/// Runs one 8-byte block through [subkeys] (forward for encrypt,
/// reversed for decrypt).
List<int> _desBlock(List<int> block, List<List<int>> subkeys) {
  var bits = _bytesToBits(block);
  bits = _permute(bits, _ip);
  var left = bits.sublist(0, 32);
  var right = bits.sublist(32);
  for (final subkey in subkeys) {
    final fOut = _feistelF(right, subkey);
    final newRight = [for (var i = 0; i < 32; i++) left[i] ^ fOut[i]];
    left = right;
    right = newRight;
  }
  final combined = [...right, ...left];
  return _bitsToBytes(_permute(combined, _fp));
}

/// Encrypts one 8-byte block with DES.
List<int> encryptBlock(List<int> block, List<int> key) {
  _checkBlock(block, 'block');
  final subkeys = expandKey(key);
  return _desBlock(block, subkeys);
}

/// Decrypts one 8-byte block with DES (subkeys reversed).
List<int> decryptBlock(List<int> block, List<int> key) {
  _checkBlock(block, 'block');
  final subkeys = expandKey(key).reversed.toList();
  return _desBlock(block, subkeys);
}

List<int> _pkcs7Pad(List<int> data, int blockSize) {
  final padLen = blockSize - (data.length % blockSize);
  return [...data, ...List.filled(padLen, padLen)];
}

List<int> _pkcs7Unpad(List<int> data) {
  // Proof of dead arm: the sole caller always passes a non-empty
  // decrypted buffer (ciphertext is a non-empty multiple of 8), so
  // this never fires; the source keeps the guard, so the lane does.
  if (data.isEmpty) {
    throw const DesError('Cannot unpad empty data');
  }
  final padLen = data.last;
  if (padLen == 0 || padLen > 8) {
    throw DesError('Invalid PKCS#7 padding byte: $padLen');
  }
  // Proof of dead arm: padLen <= 8 here while data holds a non-empty
  // multiple of 8 decrypted bytes, so data is never shorter; the
  // source keeps the guard, so the lane mirrors it.
  if (data.length < padLen) {
    throw const DesError('Padding length exceeds data length');
  }
  final padding = data.sublist(data.length - padLen);
  if (!padding.every((b) => b == padLen)) {
    throw const DesError('Invalid PKCS#7 padding (bytes do not match)');
  }
  return data.sublist(0, data.length - padLen);
}

/// Encrypts variable-length plaintext in ECB mode (PKCS#7 padding).
///
/// Educational only: ECB leaks block patterns.
List<int> ecbEncrypt(List<int> plaintext, List<int> key) {
  _checkBytes(plaintext);
  final subkeys = expandKey(key);
  final padded = _pkcs7Pad(plaintext, 8);
  final result = <int>[];
  for (var i = 0; i < padded.length; i += 8) {
    result.addAll(_desBlock(padded.sublist(i, i + 8), subkeys));
  }
  return result;
}

/// Decrypts ECB ciphertext; throws [DesError] for bad lengths or bad
/// padding.
List<int> ecbDecrypt(List<int> ciphertext, List<int> key) {
  _checkBytes(ciphertext);
  if (ciphertext.length % 8 != 0) {
    throw const DesError(
        'DES ECB ciphertext length must be a multiple of 8 bytes');
  }
  if (ciphertext.isEmpty) {
    throw const DesError('Ciphertext must not be empty');
  }
  final subkeys = expandKey(key).reversed.toList();
  final result = <int>[];
  for (var i = 0; i < ciphertext.length; i += 8) {
    result.addAll(_desBlock(ciphertext.sublist(i, i + 8), subkeys));
  }
  return _pkcs7Unpad(result);
}

/// Encrypts one block with Triple DES: E_K1(D_K2(E_K3(P))).
List<int> tdeaEncryptBlock(
    List<int> block, List<int> k1, List<int> k2, List<int> k3) {
  final step1 = encryptBlock(block, k3);
  final step2 = decryptBlock(step1, k2);
  return encryptBlock(step2, k1);
}

/// Decrypts one block with Triple DES: D_K3(E_K2(D_K1(C))).
List<int> tdeaDecryptBlock(
    List<int> block, List<int> k1, List<int> k2, List<int> k3) {
  final step1 = decryptBlock(block, k1);
  final step2 = encryptBlock(step1, k2);
  return decryptBlock(step2, k3);
}
