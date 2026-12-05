/// Coverage-closing extras: the doctest pipeline, CR edges, discard
/// subtleties, and drain idempotence.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_irc_framing/irc_framing.dart';
import 'package:test/test.dart';

Uint8List bytes(String s) => Uint8List.fromList(utf8.encode(s));

void main() {
  group('extras', () {
    test('doctest pipeline', () {
      final f = Framer();
      f.feed(bytes('NICK alice\r\nUSER alice 0 * :Al'));
      f.feed(bytes('ice Smith\r\n'));
      final frames = f.frames();
      expect(frames.length, equals(2));
      expect(frames[0], equals(bytes('NICK alice')));
      expect(frames[1], equals(bytes('USER alice 0 * :Alice Smith')));
    });

    test('bare lf yields an empty frame', () {
      final f = Framer();
      f.feed(bytes('\n'));
      final frames = f.frames();
      expect(frames.length, equals(1));
      expect(frames[0], equals(Uint8List(0)));
    });

    test('interior cr is preserved', () {
      final f = Framer();
      f.feed(bytes('a\rb'));
      expect(f.frames(), isEmpty);
      f.feed(bytes('\n'));
      final frames = f.frames();
      expect(frames.length, equals(1));
      expect(frames[0], equals(bytes('a\rb')));
    });

    test('only the cr before lf is stripped', () {
      final f = Framer();
      f.feed(bytes('a\r\r\n'));
      final frames = f.frames();
      expect(frames.length, equals(1));
      expect(frames[0], equals(bytes('a\r')));
    });

    test('consecutive lfs yield empty frames', () {
      final f = Framer();
      f.feed(bytes('a\n\nb\n'));
      final frames = f.frames();
      expect(frames.length, equals(3));
      expect(frames[0], equals(bytes('a')));
      expect(frames[1], equals(Uint8List(0)));
      expect(frames[2], equals(bytes('b')));
    });

    test('drain is idempotent without new data', () {
      final f = Framer();
      f.feed(bytes('a\n'));
      expect(f.frames().length, equals(1));
      expect(f.frames(), isEmpty);
      expect(f.frames(), isEmpty);
    });

    test('one-shot overlong line is discarded', () {
      final f = Framer();
      final data = BytesBuilder()
        ..add(List<int>.filled(511, 65))
        ..add(bytes('\r\n'));
      f.feed(data.toBytes());
      expect(f.frames(), isEmpty);
      expect(f.bufferSize(), equals(0));
    });

    test('reset mid-partial leaves no residue', () {
      final f = Framer();
      f.feed(bytes('NICK al'));
      f.reset();
      f.feed(bytes('ice\r\n'));
      final frames = f.frames();
      expect(frames.length, equals(1));
      expect(frames[0], equals(bytes('ice')));
    });

    test('empty feed while discarding stays discarding', () {
      final f = Framer();
      f.feed(Uint8List.fromList(List<int>.filled(2000, 65)));
      f.feed(Uint8List(0));
      // The first LF ends the discard; everything before it is trash,
      // including this line.
      f.feed(bytes('PING\r\n'));
      expect(f.frames(), isEmpty);
      // The *next* line frames normally.
      f.feed(bytes('PONG\r\n'));
      final frames = f.frames();
      expect(frames.length, equals(1));
      expect(frames[0], equals(bytes('PONG')));
    });

    test('cr-only data never frames', () {
      final f = Framer();
      f.feed(bytes('a\rb\r'));
      expect(f.frames(), isEmpty);
      expect(f.bufferSize(), equals(4));
      f.feed(bytes('c\n'));
      final frames = f.frames();
      expect(frames.length, equals(1));
      expect(frames[0], equals(bytes('a\rb\rc')));
    });
  });
}
