/// Pins the lane's trust boundaries, which mirror the Rust reference
/// deliberately (`code/packages/rust/constraint-engine/src/lib.rs`):
///
/// * The quantifier scan runs before the depth gates, and LIA
///   elimination recurses per variable — the reference orders
///   `check_sat`/`has_quantifier`/`eliminate_all` the same way and
///   documents the caller-side bound. Callers reject
///   `depthOf(p) > maxPredicateDepth` and cap declared variables
///   before calling [Engine.checkSat].
///
/// These pins keep a future "hardening" from silently diverging from
/// the reference. Reference-hardening questions belong upstream.
library;

import 'package:coding_adventures_constraint_core/constraint_core.dart' as core;
import 'package:coding_adventures_constraint_engine/constraint_engine.dart';
import 'package:test/test.dart';

void main() {
  group('trust boundary pins (mirror, do not "fix")', () {
    test('depthOf flags a 600-deep chain past the engine cap', () {
      core.Predicate deep = core.PBool(true);
      for (var i = 0; i < 600; i++) {
        deep = core.PNot(deep);
      }
      expect(core.depthOf(deep), greaterThan(core.maxPredicateDepth));
    });

    test('quantified input degrades to Unknown, never a verdict', () {
      final engine = Engine();
      engine.declareVar('x', const core.SortInt());
      engine.assertPred(core.PExists(
        variable: 'y',
        sort: const core.SortInt(),
        body: core.PBool(true),
      ));
      expect(engine.checkSat(), isA<Unknown>());
    });

    test('empty conjunction stays SAT (fast path unaffected)', () {
      expect(Engine().checkSat(), isA<Sat>());
    });
  });
}
