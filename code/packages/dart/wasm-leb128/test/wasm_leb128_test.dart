import 'dart:io';

import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';
import 'package:coding_adventures_wasm_leb128/wasm_leb128.dart';

void _expectThrowsLeb128Exception(void Function() body) {
  try {
    body();
  } on Leb128Exception {
    return;
  }
  throw BootstrapAssertionError('expected Leb128Exception to be thrown');
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('leb128/encodes-and-decodes-unsigned-values', (_) {
      final encoded = encodeUnsigned(624485);
      expect(encoded.toList()).toEqual([0xe5, 0x8e, 0x26]);

      final decoded = decodeUnsigned(encoded);
      expect(decoded.value).toBe(624485);
      expect(decoded.bytesRead).toBe(3);
      return const Pass();
    })
    ..add('leb128/encodes-and-decodes-signed-values', (_) {
      final encoded = encodeSigned(-2);
      expect(encoded.toList()).toEqual([0x7e]);

      final decoded = decodeSigned(encoded, bitWidth: 32);
      expect(decoded.value).toBe(-2);
      expect(decoded.bytesRead).toBe(1);
      return const Pass();
    })
    ..add('leb128/throws-on-unterminated-encoding', (_) {
      _expectThrowsLeb128Exception(() => decodeUnsigned([0x80, 0x80]));
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
