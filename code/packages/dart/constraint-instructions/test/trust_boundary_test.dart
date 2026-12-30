/// Pins the lane's trust boundaries, which mirror the Rust reference
/// deliberately (`code/packages/rust/constraint-instructions/src/lib.rs`):
///
/// * `SetOption` keys skip identifier validation there
///   (`check_instr_identifiers` has an explicit empty arm) and here.
///   A hostile key is accepted by the constructor but its serialized
///   text does not re-parse to the same program. Callers must use
///   trusted keys or validate them first.
/// * The text parser recurses on parenthesis depth with no internal
///   cap there and here; callers bound untrusted input at the boundary.
///
/// These pins keep a future "hardening" from silently diverging from
/// the reference. Reference-hardening questions belong upstream.
library;

import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;
import 'package:coding_adventures_constraint_instructions/constraint_instructions.dart';
import 'package:test/test.dart';

void main() {
  group('trust boundary pins (mirror, do not "fix")', () {
    test('legit option keys validate and round-trip exactly', () {
      final p = Program([
        const SetLogic(logic: core.Logic.ALL),
        const SetOption(key: ':produce-models', value: OptionBool(true)),
        const SetOption(key: ':random-seed', value: OptionInt(42)),
      ]);
      // Program has no value equality; compare serialized text.
      expect(parseProgram(p.toString()).toString(), equals(p.toString()));
    });

    test('hostile option key is accepted (mirrors reference skip)', () {
      // The reference `check_instr_identifiers` skips `SetOption`
      // explicitly; the constructor mirrors that. The emitted text is
      // documented as not re-parseable (see SetOption.key docs).
      final p = Program([
        const SetOption(key: 'and (', value: OptionBool(true)),
      ]);
      expect(p.length, equals(1));
      expect(p.toString(), contains('(set-option and ( true)'));
    });

    test('moderately nested input parses within the fuzz range', () {
      var text = 'true';
      for (var i = 0; i < 50; i++) {
        text = '(and $text)';
      }
      final p = parseProgram('(assert $text)');
      expect(p.length, equals(1));
    });
  });
}
