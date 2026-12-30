/// Pins the lane's trust boundaries, which mirror the Rust reference
/// deliberately (`code/packages/rust/lang-refinement-checker/src/`):
///
/// * The depth/call-site/return-site caps truncate the walk *without* a
///   sentinel (a sentinel would accumulate past the bounds —
///   reference `module_checker.rs` documents the same rationale).
///   Truncation is caller-observable through the site counts and
///   `isVacuous()`: compare collected counts against expected path
///   counts. Callers must bound depth and breadth at the boundary.
/// * SAT-but-no-model yields `ProvenUnsafe` with value zero and the
///   "no specific counter-example available" description — verbatim
///   the reference `lib.rs` fallback, including its wording.
///
/// These pins keep a future "hardening" from silently diverging from
/// the reference. Reference-hardening questions belong upstream.
library;

import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart'
    as rlt;
import 'package:coding_adventures_lang_refinement_checker/lang_refinement_checker.dart';
import 'package:test/test.dart';

BigInt _i(int n) => BigInt.from(n);

rlt.RefinedType _unrefined() => rlt.RefinedType.unrefined(const rlt.KindInt());

void main() {
  group('trust boundary pins (mirror, do not "fix")', () {
    test('depth truncation is exact and observable, bottom never visited', () {
      // 70 nested branches; the walk visits levels 0..64 then the
      // depth guard stops it. Each visited level records its else
      // return; the bottom return is never reached.
      ModuleCfgNode cfg = ModuleReturn(Literal(_i(999999)));
      for (var i = 0; i < 70; i++) {
        cfg = ModuleBranch(
          guard: BranchGuard(
            varName: 'x',
            predicate: rlt.Range(lo: null, hi: _i(128), inclusiveHi: false),
          ),
          thenNode: cfg,
          elseNode: ModuleReturn(Literal(_i(0))),
        );
      }
      final sig = FunctionSignature(
        params: [('x', _unrefined())],
        returnType: _unrefined(),
      );
      final result = ModuleChecker(ModuleScope()).checkFunction(sig, cfg);

      // The guard fires on the node *visit* (depth 65 > 64), so the
      // 65 entered levels yield 64 recorded else-returns; the run
      // completes without throwing. Same shape as the reference walk.
      expect(result.returnSites.length, equals(64));
      expect(
        result.returnSites.any((s) => s.label.contains('999999')),
        isFalse,
        reason: 'bottom return past the depth cap must never be visited',
      );
      expect(result.isVacuous(), isFalse);
    });

    test('breadth caps are exact and observable (truncation detectable)', () {
      // A depth-13 binary tree has 8192 leaves, each a call plus a
      // return. The walk stays far under the depth cap, so both
      // breadth caps engage: exactly 4096 call sites and 1024 return
      // sites. Expected (8192) vs observed (caps) is the
      // caller-visible truncation channel the reference documents.
      ModuleCfgNode leaf() => ModuleCall(
            callee: 'decode',
            args: [LiteralArg(_i(64))],
            next: ModuleReturn(Literal(_i(0))),
          );
      ModuleCfgNode tree(int depth) {
        if (depth == 0) return leaf();
        return ModuleBranch(
          guard: BranchGuard(
            varName: 'x',
            predicate: rlt.Range(lo: null, hi: _i(128), inclusiveHi: false),
          ),
          thenNode: tree(depth - 1),
          elseNode: tree(depth - 1),
        );
      }

      final scope = ModuleScope();
      scope.register(
        'decode',
        FunctionSignature(
          params: [
            (
              'codepoint',
              rlt.RefinedType.refined(
                const rlt.KindInt(),
                rlt.Range(lo: _i(0), hi: _i(128), inclusiveHi: false),
              ),
            ),
          ],
          returnType: _unrefined(),
        ),
      );
      final sig = FunctionSignature(
        params: [('x', _unrefined())],
        returnType: _unrefined(),
      );
      final result = ModuleChecker(scope).checkFunction(sig, tree(13));

      expect(result.callSites.length, equals(4096));
      expect(result.returnSites.length, equals(1024));
    });
  });
}
