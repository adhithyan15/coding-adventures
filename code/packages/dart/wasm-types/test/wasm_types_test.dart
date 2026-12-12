import 'dart:io';

import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';
import 'package:coding_adventures_wasm_types/wasm_types.dart';

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('wasm_types/resolves-value-types-from-bytes', (_) {
      expect(ValueType.fromCode(0x7f)).toBe(ValueType.i32);
      expect(ValueType.fromCode(0x7c)).toBe(ValueType.f64);
      return const Pass();
    })
    ..add('wasm_types/builds-a-mutable-module-container', (_) {
      final module = WasmModule();
      module.types.add(
        FuncType(params: [ValueType.i32], results: [ValueType.i32]),
      );
      module.functions.add(0);

      expect(module.types.single.params).toEqual([ValueType.i32]);
      expect(module.functions.single).toBe(0);
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
