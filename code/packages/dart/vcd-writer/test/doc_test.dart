/// Documentation tests for `coding_adventures_vcd_writer`:
/// the README snippet, exactly as written.
library;

import 'package:coding_adventures_vcd_writer/vcd_writer.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final vcd = VcdWriter('1ps');
      vcd.openScope('adder');
      final aId = vcd.declare('a', 4, 'wire');
      final sumId = vcd.declare('sum', 5, 'wire');
      vcd.closeScope();
      vcd.endDefinitions();

      vcd.time(0);
      vcd.valueChange(aId, 0);
      vcd.valueChange(sumId, 0);

      vcd.time(10);
      vcd.valueChange(aId, 3);
      vcd.valueChange(sumId, 8);

      final text = vcd.finish();
      expect(text.contains('#10'), isTrue);
      expect(text.contains('b1000'), isTrue);
    });
  });
}
