/// Property tests for `coding_adventures_intel_4004_assembler` over
/// the in-lane `pbt` package: determinism, comment insertion,
/// mnemonic casing, and trailing newlines over random programs.
library;

import 'package:coding_adventures_intel_4004_assembler/intel_4004_assembler.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

int _next(List<int> state) {
  state[0] = (state[0] * 1103515245 + 12345) & 0x7fffffff;
  return state[0];
}

int _draw(List<int> state, int n) => (_next(state) >> 16) % n;

// Hostile codepoints for programs, never unassigned Cn (the
// documented escape-table boundary). Includes the uppercase
// edge scalars (dotless-i shrinks, sharp-s and ligatures grow,
// precomposed-n overruns) so panic parity is exercised.
const _pool = [
  0x61,
  0x62,
  0x22,
  0x5C,
  0x0A,
  0x0D,
  0x09,
  0x00,
  0x01,
  0x1F,
  0x7F,
  0x80,
  0x9F,
  0xA0,
  0xAD,
  0x200B,
  0x2028,
  0xFEFF,
  0x2603,
  0x10348,
  0xE0001,
  0xFDD0,
  0xFFFE,
  0x131,
  0xDF,
  0x149,
  0xFB01,
];

const _mnemonics = [
  'NOP',
  'HLT',
  'WRM',
  'LDM',
  'BBL',
  'INC',
  'ADD',
  'SUB',
  'LD',
  'XCH',
  'SRC',
  'FIN',
  'JIN',
  'JCN',
  'FIM',
  'JUN',
  'JMS',
  'ISZ',
  'ADD_IMM',
  'CLB',
  'CLC',
  'IAC',
  'CMC',
  'CMA',
  'RAL',
  'RAR',
  'TCC',
  'DAC',
  'TCS',
  'STC',
  'DAA',
  'KBP',
  'DCL',
  'ORG',
  'BOGUS',
];

String _operand(List<int> state) {
  switch (_draw(state, 10)) {
    case 0:
      return '${_draw(state, 300)}';
    case 1:
      return '0x${_draw(state, 70000).toRadixString(16)}';
    case 2:
      return 'R${_draw(state, 260)}';
    case 3:
      return 'P${_draw(state, 260)}';
    case 4:
      return 'L${_draw(state, 4)}';
    case 5:
      return '+${_draw(state, 30)}';
    default:
      final len = _draw(state, 4);
      return String.fromCharCodes(
        [for (var i = 0; i < len; i++) _pool[_draw(state, _pool.length)]],
      );
  }
}

String _line(List<int> state) {
  final roll = _draw(state, 12);
  if (roll < 2) {
    return ';${_operand(state)}';
  }
  if (roll < 3) {
    return '';
  }
  final label = _draw(state, 3) == 0 ? 'L${_draw(state, 4)}: ' : '';
  final mnemonic = _mnemonics[_draw(state, _mnemonics.length)];
  final count = _draw(state, 4);
  final operands = [for (var i = 0; i < count; i++) _operand(state)];
  final tail = operands.isEmpty ? '' : ' ${operands.join(',')}';
  final comment = _draw(state, 4) == 0 ? ' ;c' : '';
  return '$label$mnemonic$tail$comment';
}

String _program(List<int> state) {
  final count = 1 + _draw(state, 6);
  return [for (var i = 0; i < count; i++) _line(state)].join('\n');
}

/// The observable outcome of one assembly: bytes, the failure text,
/// or the panic marker (StateError is the only non-error throw).
String _outcome(String source) {
  try {
    return 'OK:${assemble(source).join(',')}';
  } on AssemblerError catch (error) {
    return 'ERR:${error.message}';
  } on StateError {
    return 'PANIC';
  }
}

/// Lowercases ASCII letters in the first token of colon-free lines.
/// The token uppercases back identically, so semantics hold.
String _lowerMnemonics(String source) {
  final out = <String>[];
  for (final line in source.split('\n')) {
    if (line.contains(':')) {
      out.add(line);
      continue;
    }
    final match = RegExp(r'^([ \t]*)([A-Za-z0-9_]*)').firstMatch(line)!;
    out.add(
      '${match.group(1)}${match.group(2)!.toLowerCase()}'
      '${line.substring(match.group(0)!.length)}',
    );
  }
  return out.join('\n');
}

void main() {
  group('properties', () {
    test('assembly is deterministic', () {
      _check(
        'determinism',
        checkProperty<BigInt>(
          _b(20301),
          PbtOptions(numTests: 300, seed: _b(20301)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            final source = _program(state);
            return _outcome(source) == _outcome(source);
          },
        ),
      );
    });

    test('comment-only lines change nothing', () {
      _check(
        'comment insertion',
        checkProperty<BigInt>(
          _b(20302),
          PbtOptions(numTests: 300, seed: _b(20302)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            final source = _program(state);
            final lines = source.split('\n');
            final at = _draw(state, lines.length + 1);
            // The filler must stay on one line: operands can hold
            // newlines, which would splice in a second real line.
            final comment = ';${_operand(state).replaceAll('\n', ' ')}';
            final filler = _draw(state, 2) == 0 ? '' : comment;
            lines.insert(at, filler);
            return _outcome(source) == _outcome(lines.join('\n'));
          },
        ),
      );
    });

    test('mnemonic casing changes nothing', () {
      _check(
        'mnemonic case',
        checkProperty<BigInt>(
          _b(20303),
          PbtOptions(numTests: 300, seed: _b(20303)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            final source = _program(state);
            return _outcome(source) == _outcome(_lowerMnemonics(source));
          },
        ),
      );
    });

    test('trailing newlines change nothing', () {
      _check(
        'trailing newline',
        checkProperty<BigInt>(
          _b(20304),
          PbtOptions(numTests: 300, seed: _b(20304)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            final source = _program(state);
            return _outcome(source) == _outcome('$source\n');
          },
        ),
      );
    });
  });
}
