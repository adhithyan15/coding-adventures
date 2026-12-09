/// Property tests for `coding_adventures_dom_core` over the
/// in-lane `pbt` package: attribute lookup against a
/// first-match model, Debug hygiene over hostile strings, and
/// equality laws over random trees. Fixed seeds.
library;

import 'package:coding_adventures_dom_core/dom_core.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

int _next(List<int> state) {
  state[0] = (state[0] * 1103515245 + 12345) & 0x7fffffff;
  return state[0];
}

/// Hostile codepoints, never unassigned Cn (the documented
/// escape-table boundary).
const _pool = [
  0x61,
  0x62,
  0x22,
  0x5c,
  0x0a,
  0x0d,
  0x09,
  0x00,
  0x01,
  0x1f,
  0x7f,
  0x80,
  0x9f,
  0xa0,
  0xad,
  0x200b,
  0x2028,
  0xfeff,
  0x2603,
  0x10348,
  0xe0001,
  0xfdd0,
  0xfffe,
  0x20,
  0x3c,
  0x3e,
  0x26,
];

String _str(List<int> state, int maxLen) {
  final len = (_next(state) >> 16) % (maxLen + 1);
  return String.fromCharCodes([
    for (var i = 0; i < len; i++) _pool[(_next(state) >> 16) % _pool.length],
  ]);
}

Node _node(List<int> state, int depth) {
  int draw(int n) => (_next(state) >> 16) % n;
  switch (draw(depth > 0 ? 5 : 4)) {
    case 0:
      return Node.documentType(
        DocumentType(
          name: draw(2) == 0 ? _str(state, 4) : null,
          publicIdentifier: draw(2) == 0 ? _str(state, 4) : null,
          systemIdentifier: draw(2) == 0 ? _str(state, 4) : null,
          forceQuirks: draw(2) == 0,
        ),
      );
    case 1:
      return NodeElement(
        Element(
          namespace: draw(3) == 0 ? _str(state, 3) : null,
          name: _str(state, 5),
          attributes: [
            for (var i = 0; i < draw(3); i++)
              Attribute(name: _str(state, 3), value: _str(state, 4)),
          ],
          children: [
            for (var i = 0; i < (depth > 0 ? draw(3) : 0); i++)
              _node(state, depth - 1),
          ],
        ),
      );
    case 2:
      return Node.text(_str(state, 6));
    case 3:
      return Node.comment(_str(state, 6));
    default:
      return Node.processingInstruction(_str(state, 3), _str(state, 5));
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

void main() {
  group('properties', () {
    test('attribute agrees with the first-match model', () {
      _check(
        'attribute model',
        checkProperty<BigInt>(
          _b(18901),
          PbtOptions(numTests: 300, seed: _b(18901)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            int draw(int n) => (_next(state) >> 16) % n;
            const names = ['a', 'b', 'c', ''];
            final attrs = [
              for (var i = 0; i < draw(5); i++)
                Attribute(
                  name: names[draw(names.length)],
                  value: _str(state, 4),
                ),
            ];
            final el = Element(name: 'e', attributes: attrs);
            for (final name in names) {
              String? want;
              for (final a in attrs) {
                if (a.name == name) {
                  want = a.value;
                  break;
                }
              }
              if (el.attribute(name) != want) {
                return false;
              }
            }
            return el.attribute('zzz-missing') == null;
          },
        ),
      );
    });

    test('debug never leaks raw controls', () {
      _check(
        'debug hygiene',
        checkProperty<BigInt>(
          _b(18902),
          PbtOptions(numTests: 300, seed: _b(18902)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            final doc = Document(
              children: [
                for (var i = 0; i < 3; i++) _node(state, 2),
              ],
            );
            return _hygienic(doc.toString());
          },
        ),
      );
    });

    test('equality is reflexive and mutation-sensitive', () {
      _check(
        'equality laws',
        checkProperty<BigInt>(
          _b(18903),
          PbtOptions(numTests: 300, seed: _b(18903)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            final a = Document(
              children: [
                for (var i = 0; i < 2; i++) _node(state, 2),
              ],
            );
            // Reflexive: rebuilt twin with identical leaves.
            final state2 = [seed.toInt() + 1];
            final b = Document(
              children: [
                for (var i = 0; i < 2; i++) _node(state2, 2),
              ],
            );
            if (a != b || a.hashCode != b.hashCode) {
              return false;
            }
            // Mutation-sensitive: one extra leaf breaks equality.
            b.pushChild(Node.text('extra'));
            return a != b;
          },
        ),
      );
    });
  });
}
