/// Mirror of the reference crate's `lib.rs` test module.
library;

import 'package:coding_adventures_javascript_ast/javascript_ast.dart';
import 'package:coding_adventures_javascript_tokens/javascript_tokens.dart';
import 'package:test/test.dart';

void main() {
  test('program_new_is_traced', () {
    final program =
        Program.traced('synthetic.1', EsVersion.es2025, SourceType.module);
    expect(program.cv, 'synthetic.1');
    expect(program.version, EsVersion.es2025);
    expect(program.sourceType, SourceType.module);
    expect(program.body, isEmpty);
  });

  test('program_new_untraced_has_none_cv', () {
    final program = Program.untraced(EsVersion.es2025, SourceType.script);
    expect(program.cv, isNull);
    expect(program.sourceType, SourceType.script);
    expect(program.body, isEmpty);
  });

  test('program_supports_both_source_types', () {
    final script = Program.traced('s.1', EsVersion.es5, SourceType.script);
    final module = Program.traced('m.1', EsVersion.es2025, SourceType.module);
    expect(script.sourceType, SourceType.script);
    expect(module.sourceType, SourceType.module);
    expect(script.sourceType == module.sourceType, isFalse);
  });

  test('program_clone_eq', () {
    final p1 = Program.traced('c.1', EsVersion.es2020, SourceType.script);
    final p2 = Program(
        cv: p1.cv,
        version: p1.version,
        sourceType: p1.sourceType,
        body: p1.body);
    expect(p1, p2);
  });

  test('source_type_wire_strings', () {
    // (The reference asserts Copy-ness; Dart enums are always cheap
    // values. Pin the wire spelling instead.)
    expect(SourceType.script.wire, 'Script');
    expect(SourceType.module.wire, 'Module');
    expect(SourceType.fromWire('Script'), SourceType.script);
    expect(SourceType.fromWire('Module'), SourceType.module);
  });

  test('traced_program_serializes_cv_field', () {
    final program = Program.traced('p.1', EsVersion.es2025, SourceType.module);
    final json = program.toJsonString();
    expect(json.contains('"cv":"p.1"'), isTrue);
  });

  test('untraced_program_omits_cv_field', () {
    final program = Program.untraced(EsVersion.es2025, SourceType.module);
    final json = program.toJsonString();
    expect(json.contains('"cv"'), isFalse);
  });

  test('program_round_trips_via_serde', () {
    final p1 = Program.traced('round.1', EsVersion.es2025, SourceType.module);
    final json = p1.toJsonString();
    final p2 = Program.fromJsonString(json);
    expect(p1, p2);
  });

  test('untraced_program_round_trips_via_serde', () {
    final p1 = Program.untraced(EsVersion.es5, SourceType.script);
    final json = p1.toJsonString();
    final p2 = Program.fromJsonString(json);
    expect(p1, p2);
  });

  test('program_with_body_builder', () {
    // Extra: withBody replaces the body.
    final p = Program.untraced(EsVersion.es2025, SourceType.script).withBody(
        [StatementItem(Statement.emptyStatement(const EmptyStatement()))]);
    expect(p.body.length, 1);
    expect(Program.fromJsonString(p.toJsonString()), p);
  });

  test('program_missing_body_defaults_empty', () {
    // Extra: absent body defaults to empty (serde `default`).
    final p =
        Program.fromJsonString('{"version":"es2025","sourceType":"Script"}');
    expect(p.body, isEmpty);
  });

  test('program_rejects_malformed_json', () {
    // Extra: every fromJson failure shares AstFormatException.
    expect(
        () => Program.fromJsonString('{"version":"es2099",'
            '"sourceType":"Script"}'),
        throwsA(isA<AstFormatException>()));
    expect(
        () => Program.fromJsonString('{"version":"es2025",'
            '"sourceType":"Bogus"}'),
        throwsA(isA<AstFormatException>()));
    expect(() => Program.fromJsonString('{"version":"es2025"}'),
        throwsA(isA<AstFormatException>()));
    expect(
        () => Program.fromJsonString('[]'), throwsA(isA<AstFormatException>()));
  });
}
