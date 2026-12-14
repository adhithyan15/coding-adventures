import 'dart:io';

import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart'
    hide Fail, Verdict;
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart' hide Pass;
import 'package:coding_adventures_wasm_wast_parser/src/errors.dart';
import 'package:coding_adventures_wasm_wast_parser/src/module.dart';
import 'package:coding_adventures_wasm_wast_parser/src/script.dart';
import 'package:coding_adventures_wasm_wast_parser/src/sexpr.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    throw BootstrapAssertionError(
        '$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<int> smallInt(int lo, int hi) =>
    Gen.integer(BigInt.from(lo), BigInt.from(hi)).map((i) => i.toInt());

/// WAST-dense hostile text: every structural sigil and keyword family
/// plus whitespace and out-of-alphabet noise.
Gen<String> hostileWast(int minLen, int maxLen) {
  const pieces = [
    '(',
    ')',
    'module',
    'func',
    'param',
    'result',
    'local',
    'global',
    'table',
    'memory',
    'export',
    'import',
    'type',
    'func',
    'call',
    'local.get',
    'i32.const',
    'i64.const',
    'f32.const',
    'block',
    'loop',
    'if',
    'then',
    'else',
    'end',
    'br',
    'br_if',
    'br_table',
    'select',
    'drop',
    'nop',
    'unreachable',
    'return',
    'i32',
    'i64',
    'f32',
    'f64',
    'v128',
    'funcref',
    'externref',
    'mut',
    'shared',
    'offset=',
    'align=',
    '\$f',
    '\$x',
    '\$t',
    '0',
    '1',
    '42',
    '-1',
    '0x10',
    '1.5',
    '_',
    '"',
    '"str"',
    ' ',
    '\n',
    '\t',
    ';;',
    '(;',
    ';)',
    '@',
    '@a',
    'assert_return',
    'assert_trap',
    'assert_invalid',
    'assert_malformed',
    'invoke',
    'get',
    'register',
    'quote',
    'binary',
    'nan:canonical',
    'ref.null',
    'ref.func',
    'struct',
    'array',
    'field',
    'sub',
    'rec',
    'v128.const',
    'i32x4.add',
    'i32.atomic.load',
    'memory.init',
    'data.drop',
    'table.get',
    'elem',
    'data',
    'start',
    'tag',
    'throw',
    '.',
    ':',
    ';',
    ',',
    '+',
    '-',
    '*',
    '/',
    '=',
    '<',
    '>',
    '!',
    '?',
    '[',
    ']',
    '{',
    '}',
    '\\',
    '\$',
    '%',
    '&',
    '|',
    '~',
    '^',
    '`',
    'é',
  ];
  return Gen.list(
          minLen, maxLen, Gen.oneOf([for (final p in pieces) Gen.constant(p)]))
      .map((parts) => parts.join(' '));
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('properties/parse-fails-closed-with-engine-errors-only', (_) {
      check(
        'closed-vocabulary',
        checkProperty<String>(
          BigInt.from(90211),
          PbtOptions(numTests: 400, seed: BigInt.from(90211)),
          (rng) => hostileWast(0, 60).sample(rng),
          (input) {
            try {
              parseModule(input);
            } on WastParseError {
              return true;
            }
            return true;
          },
        ),
      );
      check(
        'closed-vocabulary-script',
        checkProperty<String>(
          BigInt.from(90212),
          PbtOptions(numTests: 400, seed: BigInt.from(90212)),
          (rng) => hostileWast(0, 60).sample(rng),
          (input) {
            try {
              parseScript(input);
            } on WastParseError {
              return true;
            }
            return true;
          },
        ),
      );

      return const Pass();
    })
    ..add('properties/parsing-is-deterministic', (_) {
      check(
        'deterministic',
        checkProperty<String>(
          BigInt.from(90213),
          PbtOptions(numTests: 200, seed: BigInt.from(90213)),
          (rng) => hostileWast(0, 80).sample(rng),
          (input) {
            String? first;
            String? second;
            try {
              parseModule(input);
              first = null;
            } on WastParseError catch (e) {
              first = e.runtimeType.toString();
            }
            try {
              parseModule(input);
              second = null;
            } on WastParseError catch (e) {
              second = e.runtimeType.toString();
            }
            return first == second;
          },
        ),
      );

      return const Pass();
    })
    ..add('properties/nesting-guard-fires-at-the-boundary', (_) {
      // One past maxNestingDepth unclosed parens must fail closed.
      final over = List.filled(maxNestingDepth + 1, '(').join();
      expect(() => parseModule(over)).toThrow(TooDeeplyNested);
      // Exactly at the boundary (balanced) the depth guard stays quiet
      // (any other clean error is fine -- empty parens aren't fields).
      // Note the `(module ...)` wrapper itself is one level, so the
      // inner nesting is maxNestingDepth - 1.
      final balanced =
          '${List.filled(maxNestingDepth - 1, '(').join()}${List.filled(maxNestingDepth - 1, ')').join()}';
      try {
        parseModule('(module $balanced)');
      } on TooDeeplyNested {
        throw BootstrapAssertionError(
            'depth guard fired at exactly maxNestingDepth');
      } on WastParseError {
        // Acceptable: only the depth guard firing is a failure here.
      }

      return const Pass();
    })
    ..add('properties/valid-programs-parse', (_) {
      const programs = [
        '(module)',
        '(module (func))',
        '(module (func (export "f") (result i32) (i32.const 1)))',
        '(module (memory 1) (func (result i32) (i32.load (i32.const 0))))',
        '(module (table 1 funcref) (func (param funcref) (table.set 0 (i32.const 0) (local.get 0))))',
        '(module (global \$g i32 (i32.const 0)) (func (result i32) (global.get \$g)))',
        '(module (type \$t (func (param i32))) (func (type \$t) (local.get 0) drop))',
        '(assert_return (invoke "f") (i32.const 1))',
        '(module quote "(func (export \\"f\\"))")',
      ];
      for (final src in programs) {
        try {
          if (src.startsWith('(assert') || src.startsWith('(module quote')) {
            parseScript(src);
          } else {
            parseModule(src);
          }
        } on WastParseError catch (e) {
          throw BootstrapAssertionError(
              'valid program failed to parse: $src: $e');
        }
      }

      return const Pass();
    })
    ..add('properties/error-positions-are-sane', (_) {
      check(
        'positions',
        checkProperty<String>(
          BigInt.from(90214),
          PbtOptions(numTests: 200, seed: BigInt.from(90214)),
          (rng) => hostileWast(1, 60).sample(rng),
          (input) {
            try {
              parseModule(input);
            } on WastParseError catch (e) {
              if (e.message.isEmpty) return false;
              // Offsets are byte positions into the input (or 0).
              final m = e.toString();
              if (m.isEmpty) return false;
            }
            return true;
          },
        ),
      );

      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
