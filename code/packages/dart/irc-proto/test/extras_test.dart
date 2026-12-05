/// Coverage-closing extras: error texts, empty middles, the 15th
/// slot, prefix edges, and lossy serialization corners.
library;

import 'dart:convert';

import 'package:coding_adventures_irc_proto/irc_proto.dart';
import 'package:test/test.dart';

void main() {
  group('error texts', () {
    test('empty line text', () {
      try {
        parse('');
        fail('expected ParseError');
      } on ParseError catch (e) {
        expect(e.toString(),
            equals('IRC parse error: empty or whitespace-only line: ""'));
      }
    });

    test('whitespace line text quotes input', () {
      try {
        parse(' \t ');
        fail('expected ParseError');
      } on ParseError catch (e) {
        expect(e.message, equals('empty or whitespace-only line: " \\t "'));
      }
    });

    test('prefix without command text', () {
      try {
        parse(':irc.local');
        fail('expected ParseError');
      } on ParseError catch (e) {
        expect(
            e.message, equals('line has prefix but no command: ":irc.local"'));
      }
    });

    test('error text escapes per rust debug', () {
      final nbsp = String.fromCharCode(0xA0);
      final zwsp = String.fromCharCode(0x200B);
      final priv = String.fromCharCode(0xE000);
      try {
        parse(':$nbsp$zwsp$priv');
        fail('expected ParseError');
      } on ParseError catch (e) {
        // NBSP / ZWSP / private-use all escaped (Rust table).
        expect(e.message, contains(r'\u{a0}'));
        expect(e.message, contains(r'\u{200b}'));
        expect(e.message, contains(r'\u{e000}'));
      }
      // Letters print literally.
      try {
        parse(':é');
        fail('expected ParseError');
      } on ParseError catch (e) {
        expect(e.message, contains('é'));
      }
    });

    test('missing command text', () {
      try {
        parse(':p  CMD');
        fail('expected ParseError');
      } on ParseError catch (e) {
        expect(e.message,
            equals('could not extract command from line: ":p  CMD"'));
      }
    });
  });

  group('message value', () {
    test('equality and hash', () {
      final a = Message(prefix: 'p', command: 'C', params: ['x', 'y']);
      final b = Message(prefix: 'p', command: 'C', params: ['x', 'y']);
      expect(a, equals(b));
      expect(a.hashCode, equals(b.hashCode));
      expect(
          a == Message(prefix: 'q', command: 'C', params: ['x', 'y']), isFalse);
      expect(
          a == Message(prefix: 'p', command: 'D', params: ['x', 'y']), isFalse);
      expect(a == Message(prefix: 'p', command: 'C', params: ['x']), isFalse);
      expect(
          a == Message(prefix: 'p', command: 'C', params: ['x', 'z']), isFalse);
      expect(a == 'C', isFalse);
    });

    test('fields are mutable', () {
      final msg = Message(prefix: null, command: 'A', params: []);
      msg.prefix = 'p';
      msg.command = 'B';
      msg.params.add('x');
      expect(msg.prefix, equals('p'));
      expect(msg.command, equals('B'));
      expect(msg.params, equals(['x']));
    });

    test('params list is copied', () {
      final params = ['a'];
      final msg = Message(prefix: null, command: 'C', params: params);
      params.add('rogue');
      expect(msg.params, equals(['a']));
    });
  });

  group('parse edges', () {
    test('empty middles preserved', () {
      final msg = parse('CMD a  b');
      expect(msg.params, equals(['a', '', 'b']));
    });

    test('trailing in fifteenth slot', () {
      final middles = List.generate(14, (i) => 'm$i').join(' ');
      final msg = parse('CMD $middles :trailing here');
      expect(msg.params.length, equals(15));
      expect(msg.params.last, equals('trailing here'));
    });

    test('trailing past fifteen dropped', () {
      final middles = List.generate(15, (i) => 'm$i').join(' ');
      final msg = parse('CMD $middles :trailing here');
      expect(msg.params.length, equals(15));
      expect(msg.params.last, equals('m14'));
    });

    test('empty prefix name', () {
      final msg = parse(': CMD');
      expect(msg.prefix, equals(''));
      expect(msg.command, equals('CMD'));
    });

    test('tabs do not split', () {
      final msg = parse('CMD\ta');
      expect(msg.command, equals('CMD\ta'.toUpperCase()));
      expect(msg.params, isEmpty);
    });

    test('unicode whitespace only errors', () {
      final nbsp = String.fromCharCode(0xA0);
      expect(() => parse('$nbsp$nbsp'), throwsA(isA<ParseError>()));
    });

    test('lone colon is a prefix without command', () {
      expect(() => parse(':'), throwsA(isA<ParseError>()));
    });

    test('colon param only', () {
      final msg = parse('CMD :');
      expect(msg.params, equals(['']));
    });

    test('many trailing colons collapse', () {
      final msg = parse('CMD ::abc');
      expect(msg.params, equals([':abc']));
    });
  });

  group('serialize edges', () {
    test('non-last spaces emitted raw', () {
      final msg = Message(prefix: null, command: 'CMD', params: ['a b', 'c']);
      expect(utf8.decode(serialize(msg)), equals('CMD a b c\r\n'));
    });

    test('last colon param gets another', () {
      final msg = Message(prefix: null, command: 'CMD', params: ['::x']);
      expect(utf8.decode(serialize(msg)), equals('CMD :::x\r\n'));
    });

    test('prefix without params', () {
      final msg = Message(prefix: 'p', command: 'PING', params: []);
      expect(utf8.decode(serialize(msg)), equals(':p PING\r\n'));
    });

    test('non-ascii encodes utf8', () {
      final msg =
          Message(prefix: null, command: 'PRIVMSG', params: ['#c', 'é']);
      expect(serialize(msg), equals(utf8.encode('PRIVMSG #c é\r\n')));
    });

    test('serialize has no param cap', () {
      final msg = Message(
          prefix: null,
          command: 'CMD',
          params: List.generate(20, (i) => 'p$i'));
      final bytes = serialize(msg);
      expect(utf8.decode(bytes),
          equals('CMD ${List.generate(20, (i) => 'p$i').join(' ')}\r\n'));
    });
  });
}
