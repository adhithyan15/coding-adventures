/// Property tests for `coding_adventures_formatdoc`: determinism,
/// render/tree consistency, and layout laws over generated docs.
library;

import 'dart:io';

import 'package:coding_adventures_formatdoc/formatdoc.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart' as pbt;
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

int _nextInt(pbt.SplitMix64 rng, int n) =>
    (rng.nextU64() % BigInt.from(n)).toInt();

/// Small doc generator: bounded depth/breadth over text/line/group.
Doc genDoc(pbt.SplitMix64 rng, int depth) {
  final pick = _nextInt(rng, depth <= 0 ? 4 : 9);
  switch (pick) {
    case 0:
      return nil();
    case 1:
      return text(_genText(rng));
    case 2:
      return line();
    case 3:
      return softline();
    case 4:
      return hardline();
    case 5:
      return group(genDoc(rng, depth - 1));
    case 6:
      return indent(genDoc(rng, depth - 1), _nextInt(rng, 3));
    case 7:
      return ifBreak(genDoc(rng, depth - 1), genDoc(rng, depth - 1));
    default:
      final n = _nextInt(rng, 4);
      return concat([for (var i = 0; i < n; i++) genDoc(rng, depth - 1)]);
  }
}

String _genText(pbt.SplitMix64 rng) {
  final alphabet = [
    'a',
    'bb',
    ' ',
    'é',
    String.fromCharCode(0x1F600),
    'x\ny',
    'p,q',
  ];
  final n = _nextInt(rng, 3);
  return [
    for (var i = 0; i < n; i++) alphabet[_nextInt(rng, alphabet.length)],
  ].join();
}

void checkVerdict(String name, pbt.Verdict verdict) {
  if (verdict is pbt.Fail) {
    throw StateError(
      'property $name failed: [${verdict.failureId}] ${verdict.message}',
    );
  }
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('properties/layout-is-deterministic', (_) {
      checkVerdict(
        'determinism',
        pbt.checkProperty<Doc>(
          BigInt.from(22601),
          pbt.PbtOptions(numTests: 300, seed: BigInt.from(22601)),
          (rng) => genDoc(rng, 4),
          (doc) {
            final width = 1 + (doc.hashCode.abs() % 40);
            final opts = LayoutOptions(printWidth: width);
            return layoutDoc(doc, opts) == layoutDoc(doc, opts);
          },
        ),
      );
      return const Pass();
    })
    ..add('properties/render-matches-tree', (_) {
      checkVerdict(
        'render-consistency',
        pbt.checkProperty<Doc>(
          BigInt.from(22602),
          pbt.PbtOptions(numTests: 300, seed: BigInt.from(22602)),
          (rng) => genDoc(rng, 4),
          (doc) {
            final tree = layoutDoc(doc, LayoutOptions(printWidth: 20));
            final rendered = renderText(tree);
            final parts = rendered.split('\n');
            if (parts.length != tree.lines.length) return false;
            for (var i = 0; i < parts.length; i++) {
              final line = tree.lines[i];
              final prefix = ' ' * line.indentColumns;
              if (!parts[i].startsWith(prefix)) return false;
              final rest = parts[i].substring(prefix.length);
              final expectTail = line.spans.map((s) => s.text).join();
              // Gap-fill spaces may pad between spans; strip them.
              if (rest.replaceAll(' ', '') != expectTail.replaceAll(' ', '')) {
                return false;
              }
            }
            return true;
          },
        ),
      );
      return const Pass();
    })
    ..add('properties/width-laws', (_) {
      checkVerdict(
        'widths',
        pbt.checkProperty<Doc>(
          BigInt.from(22603),
          pbt.PbtOptions(numTests: 300, seed: BigInt.from(22603)),
          (rng) => genDoc(rng, 4),
          (doc) {
            final tree = layoutDoc(doc, LayoutOptions(printWidth: 20));
            var max = 0;
            for (final line in tree.lines) {
              if (line.width < line.indentColumns) return false;
              if (line.width > max) max = line.width;
              for (final span in line.spans) {
                if (span.column < line.indentColumns) return false;
                if (span.text.contains('\n')) {
                  // Only raw DocText can smuggle newlines; generated
                  // docs go through builders, so spans stay clean.
                  return false;
                }
              }
            }
            if (tree.width != max && tree.lines.isNotEmpty) return false;
            if (tree.height != tree.lines.length * tree.lineHeight) {
              return false;
            }
            return true;
          },
        ),
      );
      return const Pass();
    })
    ..add('properties/annotations-preserve-render', (_) {
      checkVerdict(
        'annotate-neutral',
        pbt.checkProperty<Doc>(
          BigInt.from(22604),
          pbt.PbtOptions(numTests: 200, seed: BigInt.from(22604)),
          (rng) => genDoc(rng, 3),
          (doc) {
            final opts = LayoutOptions(printWidth: 20);
            final plain = renderText(layoutDoc(doc, opts));
            final ann = renderText(
              layoutDoc(annotate(const DocAnnotationInt(7), doc), opts),
            );
            return plain == ann;
          },
        ),
      );
      return const Pass();
    });
  exitCode = await runMain(suite, args);
}
