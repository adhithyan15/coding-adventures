/// Port of the reference `irc-proto` suite (19 tests).
library;

import 'dart:convert';

import 'package:coding_adventures_irc_proto/irc_proto.dart';
import 'package:test/test.dart';

String decode(List<int> bytes) => utf8.decode(bytes);

void main() {
  group('parse', () {
    test('simple nick', () {
      final msg = parse('NICK alice');
      expect(msg.prefix, isNull);
      expect(msg.command, equals('NICK'));
      expect(msg.params, equals(['alice']));
    });

    test('command uppercased', () {
      final msg = parse('join #general');
      expect(msg.command, equals('JOIN'));
    });

    test('server prefix', () {
      final msg = parse(':irc.local 001 alice :Welcome to the network!');
      expect(msg.prefix, equals('irc.local'));
      expect(msg.command, equals('001'));
      expect(msg.params, equals(['alice', 'Welcome to the network!']));
    });

    test('user mask prefix', () {
      final msg = parse(':alice!alice@127.0.0.1 PRIVMSG #chan :hello world');
      expect(msg.prefix, equals('alice!alice@127.0.0.1'));
      expect(msg.command, equals('PRIVMSG'));
      expect(msg.params, equals(['#chan', 'hello world']));
    });

    test('trailing param preserves spaces', () {
      final msg = parse('PRIVMSG #chan :hello   world   !');
      expect(msg.params, equals(['#chan', 'hello   world   !']));
    });

    test('no params', () {
      final msg = parse('PING');
      expect(msg.command, equals('PING'));
      expect(msg.params, isEmpty);
    });

    test('empty line errors', () {
      expect(() => parse(''), throwsA(isA<ParseError>()));
    });

    test('whitespace only errors', () {
      expect(() => parse('   '), throwsA(isA<ParseError>()));
    });

    test('prefix only errors', () {
      expect(() => parse(':irc.local'), throwsA(isA<ParseError>()));
    });

    test('user command', () {
      final msg = parse('USER alice 0 * :Alice Smith');
      expect(msg.command, equals('USER'));
      expect(msg.params, equals(['alice', '0', '*', 'Alice Smith']));
    });

    test('max params enforced', () {
      final line = 'CMD ${List.filled(16, 'x').join(' ')}';
      final msg = parse(line);
      expect(msg.params.length, equals(15));
    });

    test('empty trailing', () {
      final msg = parse('AWAY :');
      expect(msg.params, equals(['']));
    });

    test('numeric command', () {
      final msg = parse(':server.local 433 * nick :Nickname is already in use');
      expect(msg.command, equals('433'));
      expect(msg.params, equals(['*', 'nick', 'Nickname is already in use']));
    });
  });

  group('serialize', () {
    test('simple', () {
      final msg = Message(prefix: null, command: 'NICK', params: ['alice']);
      expect(decode(serialize(msg)), equals('NICK alice\r\n'));
    });

    test('trailing param with spaces', () {
      final msg = Message(
          prefix: 'alice!alice@host',
          command: 'PRIVMSG',
          params: ['#chan', 'hello world']);
      expect(decode(serialize(msg)),
          equals(':alice!alice@host PRIVMSG #chan :hello world\r\n'));
    });

    test('no params', () {
      final msg = Message(prefix: null, command: 'PING', params: []);
      expect(decode(serialize(msg)), equals('PING\r\n'));
    });

    test('empty trailing param', () {
      final msg = Message(prefix: null, command: 'AWAY', params: ['']);
      expect(decode(serialize(msg)), equals('AWAY :\r\n'));
    });
  });

  group('round trip', () {
    test('privmsg', () {
      const original = ':alice!alice@host PRIVMSG #chan :hello world\r\n';
      var stripped = original;
      while (stripped.endsWith('\r\n')) {
        stripped = stripped.substring(0, stripped.length - 2);
      }
      final msg = parse(stripped);
      expect(serialize(msg), equals(utf8.encode(original)));
    });

    test('nick', () {
      final msg = parse('NICK alice');
      expect(serialize(msg), equals(utf8.encode('NICK alice\r\n')));
    });
  });
}
