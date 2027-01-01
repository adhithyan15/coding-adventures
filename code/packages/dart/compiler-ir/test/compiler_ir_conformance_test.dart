import 'dart:convert';
import 'dart:io';

import 'package:coding_adventures_compiler_ir/coding_adventures_compiler_ir.dart';
import 'package:test/test.dart';

const int _maxFixtureBytes = 1048576; // 1 MB ceiling per BF03-core-profile.md

const String _sparseIdGolden = '.version 1\n'
    '\n'
    '.entry _start\n'
    '\n'
    '_start:\n'
    '  LOAD_IMM   v0, -1  ; #42\n'
    '  ; note\n'
    '  NOP  ; #7\n'
    '  HALT  ; #99\n';

/// Independent literal 25-opcode specification oracle (BF03-core-profile.md).
const List<(String, String, List<String>)> _expectedOpcodeMatrix =
    <(String, String, List<String>)>[
  ('LOAD_IMM', 'constants', <String>['register', 'immediate']),
  ('LOAD_ADDR', 'constants', <String>['register', 'label']),
  (
    'LOAD_BYTE',
    'memory',
    <String>['register', 'register', 'register|immediate']
  ),
  (
    'STORE_BYTE',
    'memory',
    <String>['register', 'register', 'register|immediate']
  ),
  (
    'LOAD_WORD',
    'memory',
    <String>['register', 'register', 'register|immediate']
  ),
  (
    'STORE_WORD',
    'memory',
    <String>['register', 'register', 'register|immediate']
  ),
  ('ADD', 'arithmetic', <String>['register', 'register', 'register']),
  ('ADD_IMM', 'arithmetic', <String>['register', 'register', 'immediate']),
  ('SUB', 'arithmetic', <String>['register', 'register', 'register']),
  ('AND', 'arithmetic', <String>['register', 'register', 'register']),
  ('AND_IMM', 'arithmetic', <String>['register', 'register', 'immediate']),
  ('CMP_EQ', 'comparison', <String>['register', 'register', 'register']),
  ('CMP_NE', 'comparison', <String>['register', 'register', 'register']),
  ('CMP_LT', 'comparison', <String>['register', 'register', 'register']),
  ('CMP_GT', 'comparison', <String>['register', 'register', 'register']),
  ('LABEL', 'control_flow', <String>['label']),
  ('JUMP', 'control_flow', <String>['label']),
  ('BRANCH_Z', 'control_flow', <String>['register', 'label']),
  ('BRANCH_NZ', 'control_flow', <String>['register', 'label']),
  ('CALL', 'control_flow', <String>['label']),
  ('RET', 'control_flow', <String>[]),
  ('SYSCALL', 'system', <String>['immediate']),
  ('HALT', 'system', <String>[]),
  ('NOP', 'meta', <String>[]),
  ('COMMENT', 'meta', <String>['text']),
];

File _locateFixture(String relativePath) {
  var dir = Directory.current;
  for (var i = 0; i < 6; i++) {
    final candidate = File('${dir.path}/$relativePath');
    if (candidate.existsSync()) {
      return candidate;
    }
    final parent = dir.parent;
    if (parent.path == dir.path) break;
    dir = parent;
  }
  throw StateError('Could not find fixture: $relativePath');
}

Map<String, dynamic> _loadBoundedJson(String relativePath) {
  final file = _locateFixture(relativePath);
  final raf = file.openSync(mode: FileMode.read);
  try {
    final bytes = raf.readSync(_maxFixtureBytes + 1);
    if (bytes.length > _maxFixtureBytes) {
      throw StateError('Fixture file exceeds 1 MB limit: ${bytes.length}');
    }
    if (bytes.length >= 3 &&
        bytes[0] == 0xEF &&
        bytes[1] == 0xBB &&
        bytes[2] == 0xBF) {
      throw StateError('UTF-8 BOM rejected by BF03 profile');
    }
    final text = utf8.decode(bytes, allowMalformed: false);
    for (final unit in text.codeUnits) {
      if (unit >= 0xD800 && unit <= 0xDFFF) {
        // Paired astral scalars are valid UTF-16; validate via runes instead.
        break;
      }
    }
    return jsonDecode(text) as Map<String, dynamic>;
  } finally {
    raf.closeSync();
  }
}

void main() {
  final corpus = _loadBoundedJson(
    'code/specs/fixtures/compiler-ir-v1/cases.json',
  );

  group('BF03 core-text-v1 Conformance Suite (50 cases)', () {
    test('Exact 25-opcode table matches independent literal matrix and corpus',
        () {
      expect(corpus['schema_version'], equals(1));
      expect(corpus['profile'], equals(coreProfileName));

      final rows =
          (corpus['opcodes'] as List<dynamic>).cast<Map<String, dynamic>>();
      expect(rows, hasLength(25));
      expect(IrOp.values, hasLength(25));

      for (var i = 0; i < _expectedOpcodeMatrix.length; i++) {
        final (wantName, wantCategory, wantOperands) = _expectedOpcodeMatrix[i];
        final row = rows[i];
        expect(row['name'], equals(wantName));
        expect(row['category'], equals(wantCategory));
        expect(row['operands'], equals(wantOperands));

        final op = IrOp.values[i];
        expect(op.irName, equals(wantName));
        expect(op.category.id, equals(wantCategory));
        expect(op.roles.map((r) => r.tag).toList(), equals(wantOperands));
        expect(IrOp.fromName(wantName), equals(op));
        expect(IrOp.tryFromName(wantName), equals(op));
      }
      expect(IrOp.tryFromName('MUL'), isNull);
      expect(
        () => IrOp.fromName('MUL'),
        throwsA(
          isA<CompilerIrException>().having(
            (e) => e.errorCode,
            'errorCode',
            equals(CompilerIrErrorCode.invalidOpcode),
          ),
        ),
      );
    });

    test(
        'All 4 positive programs round-trip identically and match sparse golden',
        () {
      final programs =
          (corpus['programs'] as List<dynamic>).cast<Map<String, dynamic>>();
      expect(programs, hasLength(4));

      for (final entry in programs) {
        final name = entry['name'] as String;
        final text = entry['text'] as String;
        final program = decodeCoreProgramJson(entry['program']);
        expect(printCoreProfile(program), equals(text), reason: 'print $name');
        expect(parseCoreProfile(text), equals(program), reason: 'parse $name');
      }

      final goldenProgram = parseCoreProfile(_sparseIdGolden);
      expect(printCoreProfile(goldenProgram), equals(_sparseIdGolden));
      expect(goldenProgram.instructions.map((i) => i.id).toList(),
          equals(<int>[-1, 42, -1, 7, 99]));
    });

    test('All 20 invalid_programs throw CompilerIrException', () {
      final invalid = (corpus['invalid_programs'] as List<dynamic>)
          .cast<Map<String, dynamic>>();
      expect(invalid, hasLength(20));

      for (final entry in invalid) {
        final name = entry['name'] as String;
        expect(
          () => decodeCoreProgramJson(entry['program']),
          throwsA(isA<CompilerIrException>()),
          reason: 'Expected rejection for invalid_program "$name"',
        );
      }
    });

    test('All 22 invalid_texts throw CompilerIrException', () {
      final invalid = (corpus['invalid_texts'] as List<dynamic>)
          .cast<Map<String, dynamic>>();
      expect(invalid, hasLength(22));

      for (final entry in invalid) {
        final name = entry['name'] as String;
        expect(
          () => parseCoreProfile(entry['text'] as String),
          throwsA(isA<CompilerIrException>()),
          reason: 'Expected rejection for invalid_text "$name"',
        );
      }
    });

    test('All 4 id_sequences match coreIdSequence exactly', () {
      final sequences = (corpus['id_sequences'] as List<dynamic>)
          .cast<Map<String, dynamic>>();
      expect(sequences, hasLength(4));

      for (final entry in sequences) {
        final name = entry['name'] as String;
        final start = entry['start'] as int;
        final count = entry['count'] as int;
        final wantValues = (entry['values'] as List<dynamic>).cast<int>();
        final wantNext = entry['next'] as int;

        final result = coreIdSequence(start, count);
        expect(result.values, equals(wantValues), reason: 'values $name');
        expect(result.next, equals(wantNext), reason: 'next $name');
      }
    });
  });
}
