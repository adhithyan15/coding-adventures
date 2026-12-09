/// Fuzz campaign for `coding_adventures_dom_core` over the
/// in-lane `fuzz` package: hostile byte-built trees must never
/// throw and must be deterministic, with hygienic Debugs.
library;

import 'dart:typed_data';

import 'package:coding_adventures_dom_core/dom_core.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

String _str(Uint8List input, int Function() b, int maxLen) {
  // Printable bytes plus a hostile slice (C0, DEL, C1,
  // NBSP, U+2028, snowman): never unassigned Cn.
  const hostile = [0x00, 0x01, 0x1f, 0x7f, 0x80, 0x9f, 0x22, 0x5c];
  final len = b() % (maxLen + 1);
  final codes = <int>[];
  for (var i = 0; i < len; i++) {
    final v = b();
    if (v < 200) {
      codes.add(0x20 + (v % 0x5f));
    } else if (v < 230) {
      codes.add(hostile[v % hostile.length]);
    } else if (v < 240) {
      codes.add(0xa0);
    } else if (v < 250) {
      codes.add(0x2028);
    } else {
      codes.add(0x2603);
    }
  }
  return String.fromCharCodes(codes);
}

Node _node(Uint8List input, int Function() b, int depth) {
  String? opt() => b() % 2 == 0 ? _str(input, b, 4) : null;
  switch (b() % (depth > 0 ? 6 : 5)) {
    case 0:
      return Node.documentType(
        DocumentType(
          name: opt(),
          publicIdentifier: opt(),
          systemIdentifier: opt(),
          forceQuirks: b() % 2 == 0,
        ),
      );
    case 1:
      return NodeElement(
        Element(
          namespace: opt(),
          name: _str(input, b, 5),
          attributes: [
            for (var i = 0, n = b() % 3; i < n; i++)
              Attribute(
                name: _str(input, b, 3),
                value: _str(input, b, 4),
              ),
          ],
          children: [
            for (var i = 0, n = depth > 0 ? b() % 3 : 0; i < n; i++)
              _node(input, b, depth - 1),
          ],
        ),
      );
    case 2:
      return Node.text(_str(input, b, 6));
    case 3:
      return Node.comment(_str(input, b, 6));
    default:
      return Node.processingInstruction(
        _str(input, b, 3),
        _str(input, b, 5),
      );
  }
}

bool _hygienic(String s) {
  for (final r in s.runes) {
    if (r < 0x20 || (r >= 0x7f && r <= 0x9f)) {
      return false;
    }
  }
  return true;
}

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  if (input.isEmpty) {
    return const OutcomePass();
  }
  cov.recordEdge(input[0] % 32);
  var j = 0;
  int b() {
    final v = _at(input, j);
    j++;
    return v;
  }

  String run() {
    final mark = j;
    j = 0;
    try {
      final doc = Document();
      final n = 1 + (b() % 4);
      for (var i = 0; i < n; i++) {
        cov.recordEdge(32 + (b() % 16));
        doc.pushChild(_node(input, b, 2));
      }
      final text = doc.toString();
      // Exercise accessors over the built tree.
      final out = StringBuffer(text);
      for (final kid in doc.children) {
        out.write(kid.children()?.length ?? -1);
        if (kid case NodeElement(:final element)) {
          out.write(element.attribute(_str(input, b, 2)) ?? 'none');
        }
      }
      if (!_hygienic(text)) {
        return 'UNHYGIENIC:$text';
      }
      return out.toString();
    } finally {
      j = mark;
    }
  }

  try {
    final a = run();
    final b2 = run();
    if (a != b2) {
      return const OutcomeCrash('nondeterministic', ['run']);
    }
    if (a.startsWith('UNHYGIENIC:')) {
      return const OutcomeCrash('unhygienic-debug', ['debug']);
    }
    return const OutcomePass();
  } on UnsupportedError {
    // Only the read-only children() view throws this; the
    // target never mutates through it, so reaching here is a bug.
    return const OutcomeCrash('unexpected-unsupported', ['view']);
  }
}

void main() {
  group('fuzz', () {
    test('hostile trees never throw and stay deterministic', () {
      final report = fuzzTarget(
        [
          Uint8List.fromList([1, 2, 3, 4, 5, 6]),
          Uint8List.fromList(List.filled(12, 0xff)),
          Uint8List.fromList([1, 1, 2, 3, 5, 8, 13, 21]),
        ],
        FuzzOptions(maxIterations: 600, seed: BigInt.from(18907)),
        _target,
      );
      expect(
        report.crashes,
        isEmpty,
        reason: 'crashes: ${report.crashes.map((c) => c.signature).join(',')}',
      );
      expect(report.totalEdges, greaterThan(0));
    });
  });
}
