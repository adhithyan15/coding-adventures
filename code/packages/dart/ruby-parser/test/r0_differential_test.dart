/// Mirrors of `tests/r0_differential.rs`: the 3.3.6 pair against the
/// committed Ripper oracle and against the hand-written lexer.
library;

import 'dart:convert';
import 'dart:io';

import 'package:coding_adventures_ruby_lexer/ruby_lexer.dart'
    show tokenizeRubyForVersion, sourceSpelling;
import 'package:coding_adventures_ruby_parser/ruby_parser.dart';
import 'package:test/test.dart';

/// A positioned Ripper event: (line, 0-based column, event, value).
typedef Positioned = (int, int, String, String);

/// A positioned newline: (line, 0-based column).
typedef Newline = (int, int);

String _unescape(String text) {
  final out = StringBuffer();
  final units = text.codeUnits;
  var i = 0;
  while (i < units.length) {
    if (units[i] != 0x5C) {
      out.writeCharCode(units[i]);
      i += 1;
      continue;
    }
    if (i + 1 >= units.length) {
      throw StateError('bad oracle escape None: $text');
    }
    final next = units[i + 1];
    if (next == 0x6E) {
      out.write('\n');
    } else if (next == 0x74) {
      out.write('\t');
    } else if (next == 0x5C) {
      out.writeCharCode(0x5C);
    } else {
      throw StateError('bad oracle escape ${String.fromCharCode(next)}: $text');
    }
    i += 2;
  }
  return out.toString();
}

void main() {
  List<File> corpus() {
    final files = Directory('test/fixtures/r0')
        .listSync()
        .whereType<File>()
        .where((f) => f.path.endsWith('.rb'))
        .toList()
      ..sort((a, b) => a.path.compareTo(b.path));
    return files;
  }

  group('r0 differential', () {
    test('grammar lexer matches committed ripper oracle', () {
      final files = corpus();
      expect(files.length, equals(24), reason: 'corpus: $files');
      var compared = 0;
      const release = '3.3.6';
      for (final program in files) {
        final source = program.readAsStringSync();
        final oraclePath =
            program.path.substring(0, program.path.length - 3) + '.ripper';
        final header = File(oraclePath).readAsStringSync().split('\n').first;
        expect(header.startsWith('# oracle: Ripper.lex, ruby 3.3.6 '), isTrue,
            reason: oraclePath);
        final (events, newlines) = _readOracle(oraclePath);
        final (_, tokens) =
            tokenizeRubyAt(source, release, const FrontendBudgets());
        compared += events.length;
        final stream = _splitNewlines(tokens);
        expect(stream.$1, equals(events),
            reason: '${program.path} token events');
        expect(stream.$2, equals(newlines),
            reason: '${program.path} newline positions');
      }
      expect(compared, greaterThan(500));
    });

    test('committed oracle matches host ripper when it is 3.3.6', () async {
      final which = await Process.run('ruby', ['--version'], runInShell: true);
      if (which.exitCode != 0) {
        // ignore: avoid_print
        print('SKIP: no ruby on PATH');
        return;
      }
      final version = (which.stdout as String).split(' ')[1];
      if (version != '3.3.6') {
        // ignore: avoid_print
        print('SKIP: host ruby is $version, not 3.3.6');
        return;
      }
      final dir = await Directory.systemTemp.createTemp('ruby_ripper_oracle');
      try {
        for (final program in corpus()) {
          final out = File('${dir.path}/${program.uri.pathSegments.last}.out');
          final run = await Process.run(
              'ruby', ['test/fixtures/ripper_oracle.rb', program.path],
              runInShell: true);
          expect(run.exitCode, equals(0), reason: program.path);
          out.writeAsStringSync(run.stdout as String);
          final expected = File(
                  '${program.path.substring(0, program.path.length - 3)}.ripper')
              .readAsStringSync();
          expect(out.readAsStringSync(), equals(expected),
              reason: program.path);
        }
      } finally {
        dir.deleteSync(recursive: true);
      }
    });

    test('grammar lexer against hand written ruby lexer', () {
      const knownDivergences = [
        '05_variables',
        '07_chars',
        '09_operators',
        '19_unary',
        '22_plus_sign',
        '23_embdoc',
        '24_end_marker',
      ];
      final agree = <String>[];
      final differ = <String>[];
      for (final program in corpus()) {
        final name = program.uri.pathSegments.last.replaceAll('.rb', '');
        final source = program.readAsStringSync();
        final (_, tokens) =
            tokenizeRubyAt(source, '3.3.6', const FrontendBudgets());
        final grammar = _spellings(tokens);
        List<String> legacy;
        try {
          legacy = _legacySpellings(tokenizeRubyForVersion(source, '3.3'));
        } on RubyLexError catch (e) {
          legacy = ['<ruby-lexer error: $e>'];
        }
        if (_stringListsEqual(grammar, legacy)) {
          agree.add(name);
        } else {
          var first =
              grammar.length < legacy.length ? grammar.length : legacy.length;
          for (var i = 0; i < grammar.length && i < legacy.length; i++) {
            if (grammar[i] != legacy[i]) {
              first = i;
              break;
            }
          }
          // ignore: avoid_print
          print('ruby-lexer differs on $name: grammar '
              '${first < grammar.length ? grammar[first] : '<end>'} vs '
              'ruby-lexer ${first < legacy.length ? legacy[first] : '<end>'}');
          differ.add(name);
        }
      }
      // ignore: avoid_print
      print('ruby-lexer agrees on ${agree.length} programs: $agree');
      expect(differ, equals(knownDivergences),
          reason: 'divergence list is out of date');
    });
  });
}

/// Token values, skipping newlines and EOF.
List<String> _spellings(List<Token> tokens) => [
      for (final t in tokens)
        if (t.type != TokenType.newline && t.type != TokenType.eof) t.value,
    ];

/// The hand-written lexer's spellings, as the source wrote them.
/// `sourceSpelling` undoes statement-end tagging, so only real lexing
/// differences are compared.
List<String> _legacySpellings(List<Token> tokens) {
  final out = <String>[];
  for (final t in tokens) {
    if (t.type == TokenType.eof) continue;
    if (t.type == TokenType.newline && t.value != ';') continue;
    final spelling = sourceSpelling(t);
    if (spelling != null) out.add(spelling);
  }
  return out;
}

bool _stringListsEqual(List<String> a, List<String> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// Token events and newline positions of the grammar stream, with
/// newlines split out exactly like the oracle rows.
(List<Positioned>, List<Newline>) _splitNewlines(List<Token> tokens) {
  final events = <Positioned>[];
  final newlines = <Newline>[];
  for (final token in tokens) {
    if (token.type == TokenType.eof) continue;
    if (token.type == TokenType.newline) {
      newlines.add((token.line, token.column - 1));
      continue;
    }
    events.add((
      token.line,
      token.column - 1,
      _ripperEvent(token),
      token.value,
    ));
  }
  return (events, newlines);
}

/// The Ripper event a grammar-lexer token corresponds to.
String _ripperEvent(Token token) {
  switch (token.effectiveTypeName) {
    case 'NUMBER' ||
          'HEX_INTEGER' ||
          'BINARY_INTEGER' ||
          'OCTAL_INTEGER' ||
          'DECIMAL_PREFIXED_INTEGER':
      return 'on_int';
    case 'FLOAT':
      return 'on_float';
    case 'NAME' || 'FID':
      return 'on_ident';
    case 'CONSTANT':
      return 'on_const';
    case 'KEYWORD':
      return 'on_kw';
    case 'IVAR':
      return 'on_ivar';
    case 'CVAR':
      return 'on_cvar';
    case 'GVAR':
      return 'on_gvar';
    case 'NTH_REF' || 'BACK_REF':
      return 'on_backref';
    case 'CHAR':
      return 'on_CHAR';
    case 'SYMBEG':
      return 'on_symbeg';
    case 'LPAREN':
      return 'on_lparen';
    case 'RPAREN':
      return 'on_rparen';
    case 'LBRACKET':
      return 'on_lbracket';
    case 'RBRACKET':
      return 'on_rbracket';
    case 'LBRACE':
      return 'on_lbrace';
    case 'RBRACE':
      return 'on_rbrace';
    case 'COMMA':
      return 'on_comma';
    case 'SEMICOLON':
      return 'on_semicolon';
    case 'DOT':
      return 'on_period';
    case 'LAMBDA':
      return 'on_tlambda';
    default:
      return 'on_op';
  }
}

/// Parse one committed `.ripper` oracle: (events, newlines).
(List<Positioned>, List<Newline>) _readOracle(String path) {
  final events = <Positioned>[];
  final newlines = <Newline>[];
  for (final row in File(path).readAsLinesSync()) {
    if (row.startsWith('#')) continue;
    final parts = row.split('\t');
    final line = int.parse(parts[0]);
    final column = int.parse(parts[1]);
    final event = parts[2];
    final value = _unescape(parts.sublist(3).join('\t'));
    if (event == 'on_nl' || event == 'on_ignored_nl') {
      newlines.add((line, column));
    } else if (event == 'on_comment' && value.endsWith('\n')) {
      newlines.add((line, column + utf8.encode(value).length - 1));
    } else if (event == 'on_embdoc_beg' ||
        event == 'on_embdoc' ||
        event == 'on_embdoc_end' ||
        event == 'on___end__') {
      continue;
    } else if (event == 'on_tlambeg') {
      events.add((line, column, 'on_lbrace', value));
    } else {
      events.add((line, column, event, value));
    }
  }
  return (events, newlines);
}
