/// Behavioral mirrors of the Rust `vcd_writer` test suite:
/// each `test` below matches one `#[test]` in
/// `tests/test_vcd_writer.rs`.
library;

import 'package:coding_adventures_vcd_writer/vcd_writer.dart';
import 'package:test/test.dart';

void main() {
  group('mirrors', () {
    test('header contains timescale', () {
      final vcd = VcdWriter('1ns');
      vcd.endDefinitions();
      final text = vcd.finish();
      expect(text.contains('\$timescale 1ns \$end'), isTrue);
    });

    test('header contains enddefinitions', () {
      final vcd = VcdWriter('1ps');
      vcd.endDefinitions();
      final text = vcd.finish();
      expect(text.contains('\$enddefinitions \$end'), isTrue);
    });

    test('scope appears in header', () {
      final vcd = VcdWriter('1ps');
      vcd.openScope('top');
      vcd.closeScope();
      vcd.endDefinitions();
      final text = vcd.finish();
      expect(text.contains('\$scope module top \$end'), isTrue);
      expect(text.contains('\$upscope \$end'), isTrue);
    });

    test('declare var appears in header', () {
      final vcd = VcdWriter('1ps');
      vcd.openScope('dut');
      final id = vcd.declare('clk', 1, 'wire');
      vcd.closeScope();
      vcd.endDefinitions();
      final text = vcd.finish();
      expect(text.contains('\$var wire 1 $id clk \$end'), isTrue);
    });

    test('declare wide var includes bit range', () {
      final vcd = VcdWriter('1ps');
      final id = vcd.declare('data', 8, 'wire');
      vcd.endDefinitions();
      final text = vcd.finish();
      expect(text.contains('\$var wire 8 $id data [7:0] \$end'), isTrue);
    });

    test('time stamp written', () {
      final vcd = VcdWriter('1ps');
      final id = vcd.declare('clk', 1, 'wire');
      vcd.endDefinitions();
      vcd.time(0);
      vcd.valueChange(id, 0);
      vcd.time(5);
      vcd.valueChange(id, 1);
      final text = vcd.finish();
      expect(text.contains('#0'), isTrue);
      expect(text.contains('#5'), isTrue);
    });

    test('scalar value change format', () {
      final vcd = VcdWriter('1ps');
      final id = vcd.declare('clk', 1, 'wire');
      vcd.endDefinitions();
      vcd.time(0);
      vcd.valueChange(id, 1);
      final text = vcd.finish();
      // 1-bit signal: "<value><id>\n"
      expect(text.contains('1$id'), isTrue);
    });

    test('vector value change format', () {
      final vcd = VcdWriter('1ps');
      final id = vcd.declare('bus', 4, 'wire');
      vcd.endDefinitions();
      vcd.time(0);
      vcd.valueChange(id, 10);
      final text = vcd.finish();
      expect(text.contains('b1010 $id'), isTrue);
    });

    test('no duplicate emission on same value', () {
      final vcd = VcdWriter('1ps');
      final id = vcd.declare('sig', 1, 'wire');
      vcd.endDefinitions();
      vcd.time(0);
      vcd.valueChange(id, 0);
      vcd.time(5);
      vcd.valueChange(id, 0); // same — should not emit
      vcd.time(10);
      vcd.valueChange(id, 1); // changed — should emit
      final text = vcd.finish();
      // Only one #5 is written (the time stamp may appear even if no values change,
      // but more importantly, the value should only appear twice: once at t=0 (0), once at t=10 (1).
      final count1 = '1$id'.allMatches(text).length;
      expect(count1, 1);
    });

    test('value change at convenience', () {
      final vcd = VcdWriter('1ps');
      final id = vcd.declare('x', 4, 'wire');
      vcd.endDefinitions();
      vcd.valueChangeAt(100, id, 0xf);
      final text = vcd.finish();
      expect(text.contains('#100'), isTrue);
      expect(text.contains('b1111 $id'), isTrue);
    });

    test('multiple vars unique ids', () {
      final vcd = VcdWriter('1ps');
      final idA = vcd.declare('a', 1, 'wire');
      final idB = vcd.declare('b', 1, 'wire');
      expect(idA == idB, isFalse);
    });

    test('text before finish', () {
      final vcd = VcdWriter('1ps');
      vcd.endDefinitions();
      expect(vcd.text().contains('\$enddefinitions \$end'), isTrue);
    });

    test('dump initial block', () {
      final vcd = VcdWriter('1ps');
      final id = vcd.declare('x', 1, 'wire');
      vcd.endDefinitions();
      final init = {id: 0};
      vcd.dumpInitial(init);
      final text = vcd.finish();
      expect(text.contains('\$dumpvars'), isTrue);
      expect(text.contains('\$end'), isTrue);
    });

    test('attach routes known signal', () {
      final nameToId = {'clk': '!'};
      final router = attach(nameToId);
      const event = SignalEvent(time: 10, signal: 'clk', newValue: 1);
      final result = router(event);
      expect(result, (10, '!', 1));
    });

    test('attach ignores unknown signal', () {
      final router = attach({});
      const event = SignalEvent(time: 5, signal: 'ghost', newValue: 1);
      expect(router(event), isNull);
    });

    test('full vcd output structure', () {
      final vcd = VcdWriter('1ps');
      vcd.openScope('adder');
      final aId = vcd.declare('a', 4, 'wire');
      final bId = vcd.declare('b', 4, 'wire');
      final sId = vcd.declare('sum', 5, 'wire');
      vcd.closeScope();
      vcd.endDefinitions();

      vcd.time(0);
      vcd.valueChange(aId, 0);
      vcd.valueChange(bId, 0);
      vcd.valueChange(sId, 0);

      vcd.time(10);
      vcd.valueChange(aId, 3);
      vcd.valueChange(bId, 5);
      vcd.valueChange(sId, 8);

      final text = vcd.finish();
      expect(text.contains('\$scope module adder \$end'), isTrue);
      expect(text.contains('\$upscope \$end'), isTrue);
      expect(text.contains('#10'), isTrue);
      expect(text.contains('b11 '), isTrue); // 3 in binary
      expect(text.contains('b101 '), isTrue); // 5 in binary
      expect(text.contains('b1000 '), isTrue); // 8 in binary
    });
  });
}
