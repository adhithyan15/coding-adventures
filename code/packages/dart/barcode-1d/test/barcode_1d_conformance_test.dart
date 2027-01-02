import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_barcode_1d/barcode_1d.dart';
import 'package:coding_adventures_barcode_layout_1d/barcode_layout_1d.dart'
    show Barcode1DSceneOptions;
import 'package:coding_adventures_paint_vm_ascii/coding_adventures_paint_vm_ascii.dart'
    show AsciiOptions;
import 'package:test/test.dart';

const int _maxCorpusBytes = 1048576;
const int _readChunkBytes = 16384;
const String _corpusPath =
    '../../../specs/fixtures/barcode-1d-facade-v1/cases.json';

Map<String, Object?> _loadCorpus(String path) {
  final raf = File(path).openSync();
  try {
    final builder = BytesBuilder(copy: false);
    var total = 0;
    while (true) {
      final chunk = raf.readSync(_readChunkBytes);
      if (chunk.isEmpty) break;
      total += chunk.length;
      if (total > _maxCorpusBytes) {
        throw StateError('Corpus exceeded bounded read limit.');
      }
      builder.add(chunk);
    }
    return jsonDecode(utf8.decode(builder.toBytes())) as Map<String, Object?>;
  } finally {
    raf.closeSync();
  }
}

Barcode1DOptions _buildOptions(Map<String, Object?> vector) {
  final hasSceneOpts = vector.containsKey('module_width') ||
      vector.containsKey('bar_height') ||
      vector.containsKey('foreground') ||
      vector.containsKey('background') ||
      vector.containsKey('metadata') ||
      vector.containsKey('include_human_readable_text');
  final rawMeta = vector['metadata'] as Map<String, Object?>?;
  final meta = rawMeta == null
      ? const <String, String>{}
      : {for (final e in rawMeta.entries) e.key: e.value! as String};

  final sceneOpts = hasSceneOpts
      ? Barcode1DSceneOptions(
          moduleWidth: vector['module_width'] as int? ?? 4,
          barHeight: vector['bar_height'] as int? ?? 120,
          foreground: vector['foreground'] as String? ?? '#000000',
          background: vector['background'] as String? ?? '#ffffff',
          metadata: meta,
          includeHumanReadableText:
              vector['include_human_readable_text'] as bool? ?? false,
        )
      : null;

  final asciiOpts =
      vector.containsKey('scale_x') && vector.containsKey('scale_y')
          ? AsciiOptions(
              scaleX: vector['scale_x']! as int,
              scaleY: vector['scale_y']! as int,
            )
          : null;

  return Barcode1DOptions(
    sceneOptions: sceneOpts,
    codabarStart: vector['codabar_start'] as String? ?? defaultCodabarGuard,
    codabarStop: vector['codabar_stop'] as String? ?? defaultCodabarGuard,
    asciiOptions: asciiOpts,
  );
}

void main() {
  final corpus = _loadCorpus(_corpusPath);
  final cases = (corpus['cases']! as List<Object?>)
      .map((entry) => entry! as Map<String, Object?>)
      .toList();

  test('barcode-1d-facade-v1 corpus contains at least 32 vectors', () {
    expect(corpus['version'], equals(1));
    expect(cases.length, greaterThanOrEqualTo(32));
  });

  for (final vector in cases) {
    final id = vector['id']! as String;
    final op = vector['operation']! as String;
    final outcome = vector['outcome']! as String;

    test('conformance[$id]', () {
      if (outcome == 'error') {
        final expectedKind = vector['error_kind']! as String;
        void run() {
          switch (op) {
            case 'normalize_symbology':
              normalizeSymbology(vector['symbology']! as String);
              break;
            case 'build_scene':
              buildSceneForSymbology(
                vector['symbology']! as String,
                vector['data']! as String,
                _buildOptions(vector),
              );
              break;
            case 'render_ascii':
              renderAsciiForSymbology(
                vector['symbology']! as String,
                vector['data']! as String,
                _buildOptions(vector),
              );
              break;
            default:
              fail('Unexpected error op: $op');
          }
        }

        expect(
          run,
          throwsA(
            isA<Barcode1DError>().having(
              (e) => e.kind.name,
              'kind',
              expectedKind,
            ),
          ),
        );
        return;
      }

      switch (op) {
        case 'normalize_symbology':
          final sym = normalizeSymbology(vector['symbology']! as String);
          expect(symbologyName(sym), equals(vector['expected_symbology']));
          break;
        case 'build_scene':
          final scene = buildSceneForSymbology(
            vector['symbology']! as String,
            vector['data']! as String,
            _buildOptions(vector),
          );
          expect(scene.width, equals(vector['expected_width']));
          expect(scene.height, equals(vector['expected_height']));
          expect(
            scene.instructions.length,
            equals(vector['expected_instruction_count']),
          );
          final expMeta = vector['expected_metadata']! as Map<String, Object?>;
          for (final entry in expMeta.entries) {
            expect(scene.metadata[entry.key], equals(entry.value));
          }
          break;
        case 'render_ascii':
          final ascii = renderAsciiForSymbology(
            vector['symbology']! as String,
            vector['data']! as String,
            _buildOptions(vector),
          );
          expect(ascii.trim(), isNotEmpty);
          expect(ascii, contains('\n'));
          expect(ascii, contains('\u2588'));
          break;
        default:
          fail('Unsupported op: $op');
      }
    });
  }
}
