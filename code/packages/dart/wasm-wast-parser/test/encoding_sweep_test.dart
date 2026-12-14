import 'dart:io';

import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';
import 'package:coding_adventures_wasm_opcodes/wasm_opcodes.dart';
import 'package:coding_adventures_wasm_wast_parser/src/module.dart';

int _readU32Leb(List<int> code, int pos) {
  var result = 0;
  var shift = 0;
  while (true) {
    final byte = code[pos++];
    result |= (byte & 0x7f) << shift;
    if ((byte & 0x80) == 0) break;
    shift += 7;
  }
  return result;
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add(
        'encoding_sweep/every_simd_op_encodes_folded_and_flat_with_its_real_sub_opcode',
        (_) {
      expect(wasmSimdTable.length).toEqual(252);
      for (final op in wasmSimdTable) {
        final name = op.name;
        final String folded;
        final String flat;
        if (name == 'v128.const') {
          folded = '(v128.const i32x4 0 0 0 0)';
          flat = 'v128.const i32x4 0 0 0 0';
        } else if (name.contains('extract_lane')) {
          folded = '($name 0 (i32.const 0))';
          flat = 'i32.const 0 $name 0';
        } else if (name.contains('replace_lane')) {
          folded = '($name 0 (i32.const 0) (i32.const 0))';
          flat = 'i32.const 0 i32.const 0 $name 0';
        } else if (name == 'i8x16.shuffle') {
          folded =
              '($name 0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 (i32.const 0) (i32.const 0))';
          flat =
              'i32.const 0 i32.const 0 $name 0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15';
        } else if (name.startsWith('v128.load') ||
            name.startsWith('v128.store')) {
          if (name.contains('_lane')) {
            folded = '($name 0 (i32.const 0) (i32.const 0))';
            flat = 'i32.const 0 i32.const 0 $name 0';
          } else {
            folded = '($name (i32.const 0))';
            flat = 'i32.const 0 $name';
          }
        } else {
          folded = '($name)';
          flat = name;
        }
        for (final body in [folded, flat]) {
          final m = parseModule('(module (memory 1) (func $body))');
          final code = m.code.single.code;
          final fdPos = code.indexOf(0xfd);
          expect(fdPos == -1).toBeFalsy();
          expect(_readU32Leb(code, fdPos + 1) == op.subOpcode).toBeTruthy();
        }
      }

      return const Pass();
    })
    ..add('encoding_sweep/every_atomic_op_encodes_folded_and_flat', (_) {
      expect(wasmAtomicTable.length).toEqual(67);
      for (final op in wasmAtomicTable) {
        final name = op.name;
        final String folded;
        final String flat;
        if (name == 'atomic.fence') {
          folded = '(atomic.fence)';
          flat = 'atomic.fence';
        } else {
          folded = '($name (i32.const 0) (i32.const 0) (i32.const 0))';
          flat = 'i32.const 0 i32.const 0 i32.const 0 $name';
        }
        for (final body in [folded, flat]) {
          final m = parseModule('(module (memory 1 1 shared) (func $body))');
          final code = m.code.single.code;
          final fePos = code.indexOf(0xfe);
          expect(fePos == -1).toBeFalsy();
          expect(code[fePos + 1] == op.subOpcode).toBeTruthy();
        }
      }

      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
