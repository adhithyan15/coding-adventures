/// Mirror of the reference crate's `lib.rs` test module.
library;

import 'dart:io';

import 'package:coding_adventures_grammar_tools/grammar_tools.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart' hide Program;
import 'package:coding_adventures_perl_lexer/src/_grammar.dart' as perllex;
import 'package:coding_adventures_perl_parser/perl_parser.dart';
import 'package:test/test.dart';

const _perlDir = '../../../grammars/perl';

// Release sets transcribed verbatim from the reference test module.
const _leadingZeroReleases = <String>{
  '1.000',
  '1.0.15',
  '1.0_16',
  '2.000',
  '2.001',
  '3.000',
  '3.044',
  '4.000',
  '4.036',
  '5.000',
  '5.001',
  '5.001n',
  '5.002',
  '5.002_01',
  '5.003',
  '5.003_01',
  '5.003_02',
  '5.003_03',
  '5.003_04',
  '5.003_05',
  '5.003_06',
  '5.003_07',
  '5.003_08',
  '5.003_09',
  '5.003_10',
  '5.003_11',
  '5.003_12',
  '5.003_13',
  '5.003_14',
  '5.003_15',
  '5.003_16',
  '5.003_17',
  '5.003_18',
  '5.003_19',
  '5.003_20',
  '5.003_21',
  '5.003_22',
  '5.003_23',
  '5.003_24',
  '5.003_25',
  '5.003_26',
  '5.003_27',
  '5.003_28',
  '5.003_90',
  '5.003_91',
  '5.003_92',
  '5.003_93',
  '5.003_94',
  '5.003_95',
  '5.003_96',
  '5.003_97',
  '5.003_97a',
  '5.003_97b',
  '5.003_97c',
  '5.003_97d',
  '5.003_97e',
  '5.003_97f',
  '5.003_97g',
  '5.003_97h',
  '5.003_97i',
  '5.003_97j',
  '5.003_98',
  '5.003_99',
  '5.003_99a',
  'p54rc1',
  'p54rc2',
  '5.004',
  '5.004_01-t2',
  '5.004_01',
  '5.004_01_01',
  '5.004_01_02',
  '5.004_01_03',
  '5.004_02',
  '5.004_02_01',
  '5.004_03-t2',
  '5.004_03',
  '5.004_04-t1',
  '5.004_04-t2',
  '5.004_04-t3',
  '5.004_04-t4',
  '5.004_04',
  '5.004_04-m1',
  '5.004_04-m2',
  '5.004_04-m3',
  '5.004_04-m4',
  '5.004_05-MT5',
  '5.004_05-MT6',
  '5.004_05-MT7',
  '5.004_05-MT8',
  '5.004_05-MT9',
  '5.004_05',
  '5.004_50',
  '5.004_51',
  '5.004_52',
  '5.004_53',
  '5.004_54',
  '5.004_55',
  '5.004_56',
  '5.004_57',
  '5.004_58',
  '5.004_59',
  '5.004_60',
  '5.004_61',
  '5.004_62',
  '5.004_63',
  '5.004_64',
  '5.004_65',
  '5.004_66',
  '5.004_67',
  '5.004_68',
  '5.004_69',
  '5.004_70',
  '5.004_71',
  '5.004_72',
  '5.38.0',
  '5.38.2',
  '5.44.0',
  '5.45.3',
};
const _carriageReturnReleases = <String>{
  '5.003_26',
  '5.003_27',
  '5.003_28',
  '5.003_90',
  '5.003_91',
  '5.003_92',
  '5.003_93',
  '5.003_94',
  '5.003_95',
  '5.003_96',
  '5.003_97',
  '5.003_97a',
  '5.003_97b',
  '5.003_97c',
  '5.003_97d',
  '5.003_97e',
  '5.003_97f',
  '5.003_97g',
  '5.003_97h',
  '5.003_97i',
  '5.003_97j',
  '5.003_98',
  '5.003_99',
  '5.003_99a',
  'p54rc1',
  'p54rc2',
  '5.004',
  '5.004_01-t2',
  '5.004_01',
  '5.004_01_01',
  '5.004_01_02',
  '5.004_01_03',
  '5.004_02',
  '5.004_02_01',
  '5.004_03-t2',
  '5.004_03',
  '5.004_04-t1',
  '5.004_04-t2',
  '5.004_04-t3',
  '5.004_04-t4',
  '5.004_04',
  '5.004_04-m1',
  '5.004_04-m2',
  '5.004_04-m3',
  '5.004_04-m4',
  '5.004_05-MT5',
  '5.004_05-MT6',
  '5.004_05-MT7',
  '5.004_05-MT8',
  '5.004_05-MT9',
  '5.004_05',
  '5.004_50',
  '5.004_51',
  '5.004_52',
  '5.004_53',
  '5.004_54',
  '5.004_55',
  '5.004_56',
  '5.004_57',
  '5.004_58',
  '5.004_59',
  '5.004_60',
  '5.004_61',
  '5.004_62',
  '5.004_63',
  '5.004_64',
  '5.004_65',
  '5.004_66',
  '5.004_67',
  '5.004_68',
  '5.004_69',
  '5.004_70',
  '5.004_71',
};
const _unknownCharReleases = <String>{
  '5.003_96',
  '5.003_97',
  '5.003_97a',
  '5.003_97b',
  '5.003_97c',
  '5.003_97d',
  '5.003_97e',
  '5.003_97f',
  '5.003_97g',
  '5.003_97h',
  '5.003_97i',
  '5.003_97j',
  '5.003_98',
  '5.003_99',
  '5.003_99a',
  'p54rc1',
  'p54rc2',
  '5.004',
  '5.004_01-t2',
  '5.004_01',
  '5.004_01_01',
  '5.004_01_02',
  '5.004_01_03',
  '5.004_02',
  '5.004_02_01',
  '5.004_03-t2',
  '5.004_03',
  '5.004_04-t1',
  '5.004_04-t2',
  '5.004_04-t3',
  '5.004_04-t4',
  '5.004_04',
  '5.004_04-m1',
  '5.004_04-m2',
  '5.004_04-m3',
  '5.004_04-m4',
  '5.004_05-MT5',
  '5.004_05-MT6',
  '5.004_05-MT7',
  '5.004_05-MT8',
  '5.004_05-MT9',
  '5.004_05',
  '5.004_50',
  '5.004_51',
  '5.004_52',
  '5.004_53',
  '5.004_54',
  '5.004_55',
  '5.004_56',
  '5.004_57',
  '5.004_58',
  '5.004_59',
  '5.004_60',
  '5.004_61',
  '5.004_62',
  '5.004_63',
  '5.004_64',
  '5.004_65',
  '5.004_66',
  '5.004_67',
  '5.004_68',
  '5.004_69',
  '5.004_70',
  '5.004_71',
  '5.004_72',
};
const _digit250Releases = <String>{
  '5.003_97i',
  '5.003_97j',
  '5.003_98',
  '5.003_99',
  '5.003_99a',
  'p54rc1',
  'p54rc2',
  '5.004',
  '5.004_01-t2',
  '5.004_01',
  '5.004_01_01',
  '5.004_01_02',
  '5.004_01_03',
  '5.004_02',
  '5.004_02_01',
  '5.004_03-t2',
  '5.004_03',
  '5.004_04-t1',
  '5.004_04-t2',
  '5.004_04-t3',
  '5.004_04-t4',
  '5.004_04',
  '5.004_04-m1',
  '5.004_04-m2',
  '5.004_04-m3',
  '5.004_04-m4',
  '5.004_05-MT5',
  '5.004_05-MT6',
  '5.004_05-MT7',
  '5.004_05-MT8',
  '5.004_05-MT9',
  '5.004_05',
  '5.004_50',
  '5.004_51',
  '5.004_52',
  '5.004_53',
  '5.004_54',
  '5.004_55',
  '5.004_56',
  '5.004_57',
  '5.004_58',
  '5.004_59',
  '5.004_60',
  '5.004_61',
  '5.004_62',
  '5.004_63',
  '5.004_64',
  '5.004_65',
  '5.004_66',
  '5.004_67',
  '5.004_68',
  '5.004_69',
  '5.004_70',
  '5.004_71',
  '5.004_72',
  '5.38.0',
  '5.38.2',
};

/// `code/grammars/perl/releases.csv` read by header NAME, one map per
/// row from column to cell. No test may read a column by position or
/// match a row by its ending. Every row must have exactly the
/// header's field count, so a shifted row cannot pass as another
/// column.
List<Map<String, String>> inventoryRows() {
  final text = File('$_perlDir/releases.csv').readAsStringSync();
  final lines =
      text.split('\n').where((line) => !line.startsWith('#')).toList();
  final header = lines.first.split(',');
  return [
    for (final line in lines.skip(1))
      if (line.isNotEmpty)
        (() {
          final fields = line.split(',');
          expect(fields.length, header.length,
              reason: 'malformed Perl release row: $line');
          return Map.fromIterables(header, fields);
        })(),
  ];
}

/// A LANG82 `partial` row as LANG84 phase 2b migrated it: status
/// `partial`, measured stage `P`, covering the `pl-decimal-print` subset.
void assertPartialRow(String release) {
  final rows = inventoryRows();
  final row = rows.firstWhere(
    (row) => row['release'] == release,
    orElse: () => throw StateError('$release: no inventory row'),
  );
  expect(row['grammar_status'], 'partial', reason: release);
  expect(row['grammar_stage'], 'P', reason: release);
  expect(row['grammar_subset'], 'pl-decimal-print', reason: release);
}

bool parsesWith(
    TokenGrammar tokenGrammar, ParserGrammar parserGrammar, String source) {
  try {
    final tokens = GrammarLexer(source, tokenGrammar).tokenize();
    GrammarParser(tokens, parserGrammar,
            options: const GrammarParserOptions(maxDepth: maxRuleDepth))
        .parse();
    return true;
  } catch (_) {
    return false;
  }
}

TokenGrammar tokenGrammarFor(String release) =>
    parseTokenGrammar(File('$_perlDir/perl$release.tokens').readAsStringSync());

ParserGrammar parserGrammarFor(String release) => parseParserGrammar(
    File('$_perlDir/perl$release.grammar').readAsStringSync());

/// Zero the one field deduplication may disagree on: a release shares
/// the FIRST release's module in its class, so its line numbers belong
/// there.
ParserGrammar withoutLineNumbers(ParserGrammar grammar) => ParserGrammar(
      version: grammar.version,
      rules: [
        for (final rule in grammar.rules)
          GrammarRule(name: rule.name, body: rule.body, lineNumber: 0),
      ],
    );

void expectSameGrammar(
    ParserGrammar actual, ParserGrammar expected, String reason) {
  expect(actual.version, expected.version, reason: reason);
  expect(actual.rules.length, expected.rules.length, reason: reason);
  for (var i = 0; i < actual.rules.length; i++) {
    expect(actual.rules[i], expected.rules[i],
        reason: '$reason (rule $i: ${expected.rules[i].name})');
  }
}

void main() {
  group('reference', () {
    test('inventory_rows_use_the_lang84_header', () {
      final rows = inventoryRows();
      final columns = rows.first.keys.toSet();
      for (final column in [
        'release',
        'date',
        'channel',
        'source_ref',
        'source_sha',
        'predecessor',
        'grammar_status',
        'grammar_stage',
        'grammar_subset',
        'iir_status',
        'backend_status',
        'profile',
        'perlhist_line',
        'lineage',
      ]) {
        expect(columns, contains(column), reason: 'missing column $column');
      }
      expect(columns.length, 14);
      // Every compiled release is a migrated partial row, and only those.
      for (final row in rows) {
        final compiled = supportedReleases.contains(row['release']);
        expect(compiled, row['grammar_stage'] == 'P', reason: row['release']);
      }
      for (final release in supportedReleases) {
        assertPartialRow(release);
      }
    });

    test('every_inventoried_pair_is_valid_and_parses_a_small_program', () {
      final rows = inventoryRows();
      final releases = <String>{};
      var checked = 0;
      for (final row in rows) {
        final release = row['release']!;
        final status = row['grammar_status']!;
        final first = release.codeUnitAt(0);
        final isDigit = first >= 0x30 && first <= 0x39;
        final safeChars = release.codeUnits.every((c) =>
            (c >= 0x30 && c <= 0x39) ||
            (c >= 0x41 && c <= 0x5A) ||
            (c >= 0x61 && c <= 0x7A) ||
            c == 0x2E ||
            c == 0x5F ||
            c == 0x2D);
        expect(
          (isDigit || release == 'p54rc1' || release == 'p54rc2') &&
              safeChars &&
              !release.contains('..'),
          isTrue,
          reason: 'unsafe Perl release ID: $release',
        );
        expect(releases.add(release), isTrue,
            reason: 'duplicate Perl release ID: $release');
        expect(
          status == 'pending' || status == 'partial' || status == 'complete',
          isTrue,
          reason: '$release: $status',
        );
        if (status == 'pending') continue;
        final tokenText =
            File('$_perlDir/perl$release.tokens').readAsStringSync();
        final grammarText =
            File('$_perlDir/perl$release.grammar').readAsStringSync();
        final tokenGrammar = parseTokenGrammar(tokenText);
        final parserGrammar = parseParserGrammar(grammarText);
        final issues = crossValidate(tokenGrammar, parserGrammar);
        expect(issues.every((issue) => !issue.startsWith('Error:')), isTrue,
            reason: '$release: $issues');
        for (final source in [
          'print(0);',
          'print(10);',
          'print(1);',
          'print(1+2*3);',
          'print(-4);',
        ]) {
          expect(parsesWith(tokenGrammar, parserGrammar, source), isTrue,
              reason: '$release: $source');
        }
        expect(parsesWith(tokenGrammar, parserGrammar, 'print('), isFalse,
            reason: '$release: malformed print accepted');
        final hasDecrement =
            tokenGrammar.definitions.any((d) => d.name == 'DECREMENT');
        expect(hasDecrement, isTrue,
            reason: '$release: missing decrement token');
        expect(
          parsesWith(tokenGrammar, parserGrammar, 'print(1--2);'),
          isFalse,
          reason: '$release: decrement parsed as two minus operators',
        );
        expect(
          parsesWith(tokenGrammar, parserGrammar, 'print(1- -2);'),
          isTrue,
          reason: '$release: spaced minus operators should parse',
        );
        if (_leadingZeroReleases.contains(release)) {
          for (final source in ['print(08);', 'print(09);', 'print(012);']) {
            expect(
              parsesWith(tokenGrammar, parserGrammar, source),
              isFalse,
              reason: '$release: leading-zero literal accepted: $source',
            );
          }
        }
        if (_carriageReturnReleases.contains(release)) {
          expect(
            parsesWith(tokenGrammar, parserGrammar, 'print(1);\r'),
            isFalse,
            reason: '$release: carriage return accepted',
          );
        }
        if (_unknownCharReleases.contains(release)) {
          expect(
            parsesWith(tokenGrammar, parserGrammar, 'print(1);\x01'),
            isFalse,
            reason: '$release: unrecognized character accepted',
          );
        }
        // scan_num's decimal bound: 250 digits from 5.003_97i
        // (tokenbuf[256] less six reserved bytes); 1018 in 5.44.0 and
        // 5.45.3, whose tokenbuf is 256 * MAX_UNICODE_UTF8_BYTES
        // (1024) bytes. The older pairs have no bound.
        int? digitBound;
        if (_digit250Releases.contains(release)) {
          digitBound = 250;
        } else if (release == '5.44.0' || release == '5.45.3') {
          digitBound = 1018;
        }
        final bound = digitBound;
        if (bound != null) {
          final accepted = 'print(${'9' * bound});';
          expect(parsesWith(tokenGrammar, parserGrammar, accepted), isTrue,
              reason: '$release: $bound-digit decimal rejected');
          final tooLong = 'print(${'9' * (bound + 1)});';
          expect(parsesWith(tokenGrammar, parserGrammar, tooLong), isFalse,
              reason: '$release: ${bound + 1}-digit decimal accepted');
        }
        checked += 1;
      }
      expect(checked >= 13, isTrue,
          reason: 'release pair coverage unexpectedly shrank');
    });

    test('parses_print_expression_with_precedence', () {
      final tree = parsePerl('print(7 - 2 * 3);');
      expect(tree.ruleName, 'program');
    });

    test('perl_5_004_55_has_its_own_partial_pair', () {
      assertPartialRow('5.004_55');
      expect(File('$_perlDir/perl5.004_55.tokens').existsSync(), isTrue);
      expect(File('$_perlDir/perl5.004_55.grammar').existsSync(), isTrue);
    });

    test('perl_5_004_56_and_57_have_distinct_partial_pairs', () {
      for (final release in ['5.004_56', '5.004_57']) {
        assertPartialRow(release);
        expect(File('$_perlDir/perl$release.tokens').existsSync(), isTrue);
        expect(File('$_perlDir/perl$release.grammar').existsSync(), isTrue);
      }
    });

    test('perl_5_004_58_has_its_own_partial_pair', () {
      assertPartialRow('5.004_58');
      expect(File('$_perlDir/perl5.004_58.tokens').existsSync(), isTrue);
      expect(File('$_perlDir/perl5.004_58.grammar').existsSync(), isTrue);
    });

    test('perl_5_004_59_has_its_own_partial_pair', () {
      assertPartialRow('5.004_59');
      expect(File('$_perlDir/perl5.004_59.tokens').existsSync(), isTrue);
      expect(File('$_perlDir/perl5.004_59.grammar').existsSync(), isTrue);
    });

    test('perl_5_004_60_has_its_own_partial_pair', () {
      assertPartialRow('5.004_60');
      expect(File('$_perlDir/perl5.004_60.tokens').existsSync(), isTrue);
      expect(File('$_perlDir/perl5.004_60.grammar').existsSync(), isTrue);
    });

    test('perl_5_004_61_has_its_own_partial_pair', () {
      assertPartialRow('5.004_61');
      expect(File('$_perlDir/perl5.004_61.tokens').existsSync(), isTrue);
      expect(File('$_perlDir/perl5.004_61.grammar').existsSync(), isTrue);
    });

    test('perl_5_004_62_has_its_own_partial_pair', () {
      assertPartialRow('5.004_62');
      expect(File('$_perlDir/perl5.004_62.tokens').existsSync(), isTrue);
      expect(File('$_perlDir/perl5.004_62.grammar').existsSync(), isTrue);
    });

    test('perl_5_004_63_has_its_own_partial_pair', () {
      assertPartialRow('5.004_63');
      expect(File('$_perlDir/perl5.004_63.tokens').existsSync(), isTrue);
      expect(File('$_perlDir/perl5.004_63.grammar').existsSync(), isTrue);
    });

    test('perl_5_004_64_has_its_own_partial_pair', () {
      assertPartialRow('5.004_64');
      expect(File('$_perlDir/perl5.004_64.tokens').existsSync(), isTrue);
      expect(File('$_perlDir/perl5.004_64.grammar').existsSync(), isTrue);
    });

    test('perl_5_004_65_has_its_own_partial_pair', () {
      assertPartialRow('5.004_65');
      expect(File('$_perlDir/perl5.004_65.tokens').existsSync(), isTrue);
      expect(File('$_perlDir/perl5.004_65.grammar').existsSync(), isTrue);
    });

    test('perl_5_004_66_has_its_own_partial_pair', () {
      assertPartialRow('5.004_66');
      expect(File('$_perlDir/perl5.004_66.tokens').existsSync(), isTrue);
      expect(File('$_perlDir/perl5.004_66.grammar').existsSync(), isTrue);
    });

    test('perl_5_004_67_has_its_own_partial_pair', () {
      assertPartialRow('5.004_67');
      expect(File('$_perlDir/perl5.004_67.tokens').existsSync(), isTrue);
      expect(File('$_perlDir/perl5.004_67.grammar').existsSync(), isTrue);
    });

    test('perl_5_004_68_has_its_own_partial_pair', () {
      assertPartialRow('5.004_68');
      expect(File('$_perlDir/perl5.004_68.tokens').existsSync(), isTrue);
      expect(File('$_perlDir/perl5.004_68.grammar').existsSync(), isTrue);
    });

    test('perl_5_004_69_has_its_own_partial_pair_without_constant_hooks', () {
      assertPartialRow('5.004_69');
      final tokenGrammar = tokenGrammarFor('5.004_69');
      final parserGrammar = parserGrammarFor('5.004_69');
      // This release adds hints-controlled constant hooks. The partial
      // standalone grammar cannot install or invoke those hooks.
      for (final source in [
        'use overload; print(1);',
        'BEGIN { print(1); } print(2);',
        r'$^H = 4096; print(1);',
      ]) {
        expect(
          parsesWith(tokenGrammar, parserGrammar, source),
          isFalse,
          reason: '5.004_69: constant-hook context accepted: $source',
        );
      }
    });

    test('perl_5_004_70_has_its_own_partial_pair_without_hooks_or_overrides',
        () {
      assertPartialRow('5.004_70');
      final tokenGrammar = tokenGrammarFor('5.004_70');
      final parserGrammar = parserGrammarFor('5.004_70');
      // The archive changes keyword override resolution and constant-hook
      // internals. A standalone partial grammar must not accept the contexts
      // that install these hooks or shadow the builtin print keyword.
      for (final source in [
        'use overload; print(1);',
        'BEGIN { print(1); } print(2);',
        r'$^H = 4096; print(1);',
        'sub print { 1; } print(2);',
        'package CORE::GLOBAL; sub print { 1; } print(2);',
        "use subs 'print'; print(1);",
        r'our $x; print(1);',
        'print(m/a/t);',
      ]) {
        expect(
          parsesWith(tokenGrammar, parserGrammar, source),
          isFalse,
          reason: '5.004_70: unsupported context accepted: $source',
        );
      }
    });

    test('perl_5_004_71_has_its_own_partial_pair_without_hooks_or_overrides',
        () {
      assertPartialRow('5.004_71');
      final tokenGrammar = tokenGrammarFor('5.004_71');
      final parserGrammar = parserGrammarFor('5.004_71');
      // This archive changes builtin-shadowing diagnostics, overload-stack
      // naming, and regex hooks. The standalone subset excludes every
      // context that installs hooks or replaces the builtin print keyword.
      for (final source in [
        'use overload; print(1);',
        'BEGIN { print(1); } print(2);',
        r'$^H = 4096; print(1);',
        'sub print { 1; } print(2);',
        'package CORE::GLOBAL; sub print { 1; } print(2);',
        "use subs 'print'; print(1);",
        r'our $x; print(1);',
        'print(m/a/);',
        'print(m/a/t);',
      ]) {
        expect(
          parsesWith(tokenGrammar, parserGrammar, source),
          isFalse,
          reason: '5.004_71: unsupported context accepted: $source',
        );
      }
    });

    test('perl_5_004_72_has_its_own_partial_pair_without_hooks_or_overrides',
        () {
      assertPartialRow('5.004_72');
      final tokenGrammar = tokenGrammarFor('5.004_72');
      final parserGrammar = parserGrammarFor('5.004_72');
      // TMP_CRLF_PATCH makes CR whitespace in this own-release tokenizer.
      // It cannot join integer tokens or admit string/heredoc contexts.
      for (final source in [
        '\rprint(1);\r',
        'print\r(1);',
        'print(1\r+\r2);',
        'print(1);\rprint(2);',
        'print(1);\r\nprint(2);',
        'print(1);\n\rprint(2);',
        'print(1-\r-2);',
      ]) {
        expect(
          parsesWith(tokenGrammar, parserGrammar, source),
          isTrue,
          reason: '5.004_72: supported CR whitespace rejected: $source',
        );
      }
      for (final source in [
        'print(1\r2);',
        'pri\rnt(1);',
        'print(1--\r2);',
        'print(1);\x01',
        'print("a\r\nb");',
        'print(<<END);\r\na\r\nEND\r\n',
        '\ruse overload;\rprint(1);',
        '\rBEGIN { print(1); }\r',
        'use overload; print(1);',
        'BEGIN { print(1); } print(2);',
        r'$^H = 4096; print(1);',
        'sub print { 1; } print(2);',
        'package CORE::GLOBAL; sub print { 1; } print(2);',
        "use subs 'print'; print(1);",
        r'our $x; print(1);',
        'print(m/a/);',
        'print(m/a/t);',
      ]) {
        expect(
          parsesWith(tokenGrammar, parserGrammar, source),
          isFalse,
          reason: '5.004_72: unsupported context accepted: $source',
        );
      }
    });

    test('perl_5_38_0_has_its_own_partial_pair_grounded_in_its_tag', () {
      // LANG84 phase 4b: the default release's own pair, grounded in the
      // `v5.38.0` tag's `perly.y`, `toke.c`, `keywords.h` and `parser.h`.
      assertPartialRow('5.38.0');
      final tokenText = File('$_perlDir/perl5.38.0.tokens').readAsStringSync();
      final grammarText =
          File('$_perlDir/perl5.38.0.grammar').readAsStringSync();
      // The headers cite the tag and the exact blobs the rules come from.
      for (final text in [tokenText, grammarText]) {
        for (final evidence in [
          'https://github.com/Perl/perl5/tree/v5.38.0',
          'f47267bec5921b10a8cc16545c9fdf11972c5f2d',
          'c0c09092c5e9305af5638535effebf18ea62cfe3',
          '1f81b3614c9a186468098cb15216c1dfe7ab3f2c',
          'feae6f6dce7ac861ac1ca207c097e51209a2191b',
          '46d6a19c7b1e8638c26ceaa8b30dfa3e75b8f62c',
          'PARTIAL',
        ]) {
          expect(text.contains(evidence), isTrue,
              reason: '5.38.0 pair lacks $evidence');
        }
      }
      // The compiled tables are the ones the frontend uses by default.
      final tokenGrammar = perllex.perlReleaseTokenGrammar('5.38.0')!;
      final parserGrammar = releaseParserGrammar('5.38.0')!;
      bool parses(String source) =>
          parsesWith(tokenGrammar, parserGrammar, source);
      // CR is whitespace: yylex falls through to the space case unless
      // PERL_STRICT_CR is defined, which a default build does not do.
      for (final source in [
        'print(1);\r\nprint(2);\r\n',
        'print\r(1\r+\r2);',
        'print (1);',
        'print(1- -2);',
        'print((1 + 2) * -3);',
      ]) {
        expect(parses(source), isTrue,
            reason: '5.38.0: supported form rejected: $source');
      }
      for (final source in [
        // scan_num: a leading 0 is octal (and 8/9 are illegal there),
        // `_` separators, fractions, exponents and radix prefixes are
        // all real 5.38.0 syntax outside this subset.
        'print(012);',
        'print(08);',
        'print(1_000);',
        'print(1.5);',
        'print(1e3);',
        'print(0x1F);',
        'print(0b101);',
        'print(0o17);',
        // FF and VT are whitespace upstream; this subset excludes them.
        'print(1)\x0c;',
        'print(1)\x0b;',
        // print without parentheses, a list, a filehandle, other ops.
        'print 1;',
        'print(1, 2);',
        'print(STDOUT 1);',
        'print(+1);',
        'print(2 ** 3);',
        'print(7 / 2);',
        'print(7 % 2);',
        'printf(1);',
        'say(1);',
        // Comments, POD and the decrement token.
        'print(1); # one',
        '=pod\n\n=cut\nprint(1);',
        'print(1);\n__END__\n',
        'print(1--2);',
        'print(--1);',
        'use v5.38; print(1);',
        'BEGIN { print(1); }',
      ]) {
        expect(parses(source), isFalse,
            reason: '5.38.0: unsupported form accepted: $source');
      }
      // toke.c scan_num: tokenbuf[256] minus six reserved bytes.
      expect(parses('print(${'9' * 250});'), isTrue);
      expect(parses('print(${'9' * 251});'), isFalse);
    });

    test('rejects_octal_shaped_source_before_lowering', () {
      for (final source in ['print(08);', 'print(09);', 'print(010);']) {
        expect(() => parsePerl(source), throwsA(anything), reason: source);
      }
      for (final source in ['print(0);', 'print(10);']) {
        expect(() => parsePerl(source), returnsNormally, reason: source);
      }
    });

    test('rejects_unsupported_and_trailing_tokens', () {
      for (final source in [
        'print(1); x',
        'say(1);',
        'print(1 / 2);',
        'print(1, 2);'
      ]) {
        expect(() => parsePerl(source), throwsA(anything), reason: source);
      }
    });

    test('deep_parentheses_fail_without_stack_overflow', () {
      final source = 'print(${'(' * 1000}1${')' * 1000});';
      expect(() => parsePerl(source), throwsA(anything));
    });

    test('compiled_tables_match_every_inventoried_pair', () {
      final rows = inventoryRows();
      // perlInventory is every row as (release, grammar_stage), read from
      // the migrated inventory's own `grammar_stage` column.
      final all = [
        for (final row in rows) (row['release']!, row['grammar_stage']!),
      ];
      final compiled = [
        for (final row in rows)
          if (row['grammar_status'] != 'pending') row['release']!,
      ];
      expect(perlInventory, equals(all));
      expect(supportedReleases, equals(compiled));
      expect(
        supportedReleases,
        equals(perllex.supportedPerlReleases),
        reason: 'lexer and parser tables must cover the same releases',
      );
      for (final release in supportedReleases) {
        final text = File('$_perlDir/perl$release.grammar').readAsStringSync();
        expectSameGrammar(
          withoutLineNumbers(releaseParserGrammar(release)!),
          withoutLineNumbers(parseParserGrammar(text)),
          '$release: compiled table is stale',
        );
      }
      for (final row in perlInventory) {
        final release = row.$1;
        expect(
          grammarClass(release) != null,
          supportedReleases.contains(release),
        );
        expect(
          releaseParserGrammar(release) != null,
          supportedReleases.contains(release),
          reason: '$release: a pending release must have no table',
        );
      }
      final text = File('$_perlDir/perl.grammar').readAsStringSync();
      expectSameGrammar(
        withoutLineNumbers(unversionedParserGrammar()),
        withoutLineNumbers(parseParserGrammar(text)),
        'unversioned table is stale',
      );
    });

    test('every_compiled_release_parses_the_shared_probe', () {
      for (final release in supportedReleases) {
        final tokens = perllex.perlReleaseTokenGrammar(release)!;
        final grammar = releaseParserGrammar(release)!;
        for (final entry in [
          ('print(1+2*3); print(-4);', true),
          ('print(', false),
        ]) {
          final source = entry.$1;
          final accepted = entry.$2;
          expect(
            parsesWith(tokens, grammar, source),
            accepted,
            reason: '$release: $source',
          );
        }
      }
    });
  });
}
