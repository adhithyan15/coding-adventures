/// Port of the reference `irc-framing` suite (20 tests).
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_irc_framing/irc_framing.dart';
import 'package:test/test.dart';

Uint8List bytes(String s) => Uint8List.fromList(utf8.encode(s));

Uint8List filled(int byte, int count) =>
    Uint8List.fromList(List<int>.filled(count, byte));

void main() {
  group('framing', () {
    test('single complete crlf message', () {
      final f = Framer();
      f.feed(bytes('NICK alice\r\n'));
      final frames = f.frames();
      expect(frames.length, equals(1));
      expect(frames[0], equals(bytes('NICK alice')));
    });

    test('single lf only message', () {
      final f = Framer();
      f.feed(bytes('NICK alice\n'));
      final frames = f.frames();
      expect(frames.length, equals(1));
      expect(frames[0], equals(bytes('NICK alice')));
    });

    test('multiple messages in one feed', () {
      final f = Framer();
      f.feed(bytes('NICK alice\r\nUSER alice 0 * :Alice\r\n'));
      final frames = f.frames();
      expect(frames.length, equals(2));
      expect(frames[0], equals(bytes('NICK alice')));
      expect(frames[1], equals(bytes('USER alice 0 * :Alice')));
    });

    test('partial message buffered', () {
      final f = Framer();
      f.feed(bytes('NICK al'));
      expect(f.frames(), isEmpty);
      expect(f.bufferSize(), equals(7));

      f.feed(bytes('ice\r\n'));
      final frames = f.frames();
      expect(frames.length, equals(1));
      expect(frames[0], equals(bytes('NICK alice')));
      expect(f.bufferSize(), equals(0));
    });

    test('split across crlf boundary', () {
      final f = Framer();
      f.feed(bytes('NICK alice\r'));
      expect(f.frames(), isEmpty);
      f.feed(bytes('\n'));
      final frames = f.frames();
      expect(frames.length, equals(1));
      expect(frames[0], equals(bytes('NICK alice')));
    });

    test('empty feed', () {
      final f = Framer();
      f.feed(Uint8List(0));
      expect(f.bufferSize(), equals(0));
      expect(f.frames(), isEmpty);
    });

    test('just crlf', () {
      final f = Framer();
      f.feed(bytes('\r\n'));
      final frames = f.frames();
      expect(frames.length, equals(1));
      expect(frames[0], equals(Uint8List(0)));
    });

    test('overlong line discarded', () {
      final f = Framer();
      f.feed(filled(65, 511));
      f.feed(bytes('\r\n'));
      expect(f.frames(), isEmpty);
    });

    test('exact max length accepted', () {
      final f = Framer();
      f.feed(filled(65, 510));
      f.feed(bytes('\r\n'));
      final frames = f.frames();
      expect(frames.length, equals(1));
      expect(frames[0].length, equals(510));
    });

    test('overlong followed by valid', () {
      final f = Framer();
      final data = BytesBuilder()
        ..add(filled(88, 511))
        ..add(bytes('\r\n'))
        ..add(bytes('NICK alice\r\n'));
      f.feed(data.toBytes());
      final frames = f.frames();
      expect(frames.length, equals(1));
      expect(frames[0], equals(bytes('NICK alice')));
    });

    test('reset clears buffer', () {
      final f = Framer();
      f.feed(bytes('partial data'));
      f.reset();
      expect(f.bufferSize(), equals(0));
      expect(f.frames(), isEmpty);
    });

    test('default produces empty framer', () {
      final f = Framer();
      expect(f.bufferSize(), equals(0));
    });

    test('three messages split across feeds', () {
      final f = Framer();
      f.feed(bytes('JOIN #one\r\nJOIN'));
      final f1 = f.frames();
      expect(f1.length, equals(1));
      expect(f1[0], equals(bytes('JOIN #one')));

      f.feed(bytes(' #two\r\nJOIN #three\r\n'));
      final f2 = f.frames();
      expect(f2.length, equals(2));
      expect(f2[0], equals(bytes('JOIN #two')));
      expect(f2[1], equals(bytes('JOIN #three')));
    });
  });

  group('sec-011 flood bound', () {
    const sixteenMib = 16 * 1024 * 1024;

    test('no lf in chunks is bounded', () {
      final f = Framer();
      final chunk = filled(65, 4096);
      var worst = 0;
      for (var i = 0; i < sixteenMib ~/ chunk.length; i++) {
        f.feed(chunk);
        if (f.bufferSize() > worst) worst = f.bufferSize();
      }
      expect(worst, lessThanOrEqualTo(512),
          reason: 'buffer grew to $worst bytes with no LF');
      expect(f.frames(), isEmpty);
    });

    test('no lf in one feed is bounded', () {
      final f = Framer();
      f.feed(filled(65, sixteenMib));
      expect(f.bufferSize(), lessThanOrEqualTo(512),
          reason: 'buffer grew to ${f.bufferSize()}');
      expect(f.frames(), isEmpty);
    });

    test('framer recovers after flood', () {
      // The flooded line is dropped whole, including bytes that arrive
      // after the cap, up to its LF; the next line frames normally.
      final f = Framer();
      f.feed(filled(65, 4096));
      f.feed(filled(66, 4096));
      f.feed(bytes('tail\r\nNICK alice\r\n'));
      final frames = f.frames();
      expect(frames.length, equals(1));
      expect(frames[0], equals(bytes('NICK alice')));
      expect(f.bufferSize(), equals(0));
    });

    test('pending line at limit is kept', () {
      // 510 content bytes plus a CR is a legal line still waiting
      // for its LF.
      final f = Framer();
      final data = BytesBuilder()
        ..add(filled(65, 510))
        ..add([13]);
      f.feed(data.toBytes());
      expect(f.bufferSize(), equals(511));
      f.feed(bytes('\n'));
      final frames = f.frames();
      expect(frames.length, equals(1));
      expect(frames[0], equals(filled(65, 510)));
    });

    test('pending line over limit is dropped', () {
      final f = Framer();
      f.feed(filled(65, 512));
      expect(f.bufferSize(), equals(0));
      f.feed(bytes('\r\nPING x\r\n'));
      final frames = f.frames();
      expect(frames.length, equals(1));
      expect(frames[0], equals(bytes('PING x')));
    });

    test('complete lines before flood survive', () {
      final f = Framer();
      final data = BytesBuilder()
        ..add(bytes('NICK a\r\n'))
        ..add(filled(65, 2000));
      f.feed(data.toBytes());
      final frames = f.frames();
      expect(frames.length, equals(1));
      expect(frames[0], equals(bytes('NICK a')));
      expect(f.bufferSize(), equals(0));
    });

    test('reset clears discard mode', () {
      final f = Framer();
      f.feed(filled(65, 2000));
      f.reset();
      f.feed(bytes('PING y\r\n'));
      final frames = f.frames();
      expect(frames.length, equals(1));
      expect(frames[0], equals(bytes('PING y')));
    });
  });
}
