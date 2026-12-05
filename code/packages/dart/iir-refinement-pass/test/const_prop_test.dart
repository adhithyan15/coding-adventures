/// Mirrors of the reference `const_prop` tests.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_refinement_pass/iir_refinement_pass.dart';
import 'package:test/test.dart';

iir.IIRFunction _funcWithInstrs(List<iir.IIRInstr> instrs) => iir.IIRFunction(
      name: 'test',
      params: [],
      returnType: 'i64',
      instructions: instrs,
    );

void main() {
  group('const prop', () {
    test('single int const is captured', () {
      final f = _funcWithInstrs([
        iir.IIRInstr(
            op: 'const', dest: 'arg0', srcs: [iir.OpInt(42)], typeHint: 'i64'),
      ]);
      final map = buildConstMap(f);
      expect(map['arg0'], equals(BigInt.from(42)));
    });

    test('two consts to same dest evict', () {
      final f = _funcWithInstrs([
        iir.IIRInstr(
            op: 'const', dest: 'v', srcs: [iir.OpInt(1)], typeHint: 'i64'),
        iir.IIRInstr(
            op: 'const', dest: 'v', srcs: [iir.OpInt(2)], typeHint: 'i64'),
      ]);
      final map = buildConstMap(f);
      expect(map.containsKey('v'), isFalse,
          reason: "eviction should have removed 'v'");
    });

    test('non-int const is skipped', () {
      final f = _funcWithInstrs([
        iir.IIRInstr(
            op: 'const', dest: 'b', srcs: [iir.OpBool(true)], typeHint: 'bool'),
      ]);
      final map = buildConstMap(f);
      expect(map.containsKey('b'), isFalse);
    });

    test('non-const instructions are ignored', () {
      final f = _funcWithInstrs([
        iir.IIRInstr(
            op: 'add',
            dest: 'r',
            srcs: [iir.OpVar('a'), iir.OpVar('b')],
            typeHint: 'i64'),
      ]);
      final map = buildConstMap(f);
      expect(map.isEmpty, isTrue);
    });

    test('multiple distinct consts', () {
      final f = _funcWithInstrs([
        iir.IIRInstr(
            op: 'const', dest: 'x', srcs: [iir.OpInt(10)], typeHint: 'i64'),
        iir.IIRInstr(
            op: 'const', dest: 'y', srcs: [iir.OpInt(20)], typeHint: 'i64'),
        iir.IIRInstr(
            op: 'const', dest: 'z', srcs: [iir.OpInt(30)], typeHint: 'i64'),
      ]);
      final map = buildConstMap(f);
      expect(map['x'], equals(BigInt.from(10)));
      expect(map['y'], equals(BigInt.from(20)));
      expect(map['z'], equals(BigInt.from(30)));
    });

    test('negative int const', () {
      final f = _funcWithInstrs([
        iir.IIRInstr(
            op: 'const', dest: 'neg', srcs: [iir.OpInt(-99)], typeHint: 'i64'),
      ]);
      final map = buildConstMap(f);
      expect(map['neg'], equals(BigInt.from(-99)));
    });
  });
}
