import 'dart:io';

import 'package:coding_adventures_note_frequency/note_frequency.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

void _expectThrows<E extends Object>(void Function() fn) {
  try {
    fn();
  } on E {
    return;
  }
  throw BootstrapAssertionError('expected $E to be thrown');
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('note-frequency/parse-note-extracts-fields', (ctx) {
      final note = parseNote('C#5');
      expect(note.letter).toBe('C');
      expect(note.accidental).toBe('#');
      expect(note.octave).toBe(5);
      return const Pass();
    })
    ..add('note-frequency/lowercase-letters-are-normalized', (ctx) {
      expect(parseNote('g4').toString()).toBe('G4');
      return const Pass();
    })
    ..add('note-frequency/malformed-notes-throw', (ctx) {
      for (final value in ['', 'A', 'H4', '#4', '4A', 'A##4', 'Bb']) {
        _expectThrows<ArgumentError>(() => parseNote(value));
      }
      return const Pass();
    })
    ..add('note-frequency/unsupported-spellings-throw', (ctx) {
      _expectThrows<ArgumentError>(() => Note('E', '#', 4));
      return const Pass();
    })
    ..add('note-frequency/semitone-offsets-match-examples', (ctx) {
      expect(parseNote('A4').semitonesFromA4()).toBe(0);
      expect(parseNote('A5').semitonesFromA4()).toBe(12);
      expect(parseNote('A3').semitonesFromA4()).toBe(-12);
      expect(parseNote('C4').semitonesFromA4()).toBe(-9);
      return const Pass();
    })
    ..add('note-frequency/frequencies-match-examples', (ctx) {
      expect(parseNote('A4').frequency()).toBeCloseTo(440.0, 12);
      expect(parseNote('A5').frequency()).toBeCloseTo(880.0, 12);
      expect(parseNote('A3').frequency()).toBeCloseTo(220.0, 12);
      expect(noteToFrequency('C4')).toBeCloseTo(261.6255653005986, 12);
      expect(noteToFrequency('C#4')).toBeCloseTo(noteToFrequency('Db4'), 12);
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
