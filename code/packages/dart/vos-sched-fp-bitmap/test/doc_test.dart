/// Documentation tests for
/// `coding_adventures_vos_sched_fp_bitmap`: the README snippet,
/// exactly as written.
library;

import 'package:coding_adventures_vos_sched_contract/vos_sched_contract.dart';
import 'package:coding_adventures_vos_sched_fp_bitmap/vos_sched_fp_bitmap.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final sched = FpBitmap();
      var state = sched.init();
      final (changed, ready) = sched.insert(state, 6);
      state = ready;
      final (pick, next) = sched.dispatch(state);
      expect(sched.n, 8);
      expect(changed, Upd.changed);
      expect(pick, Pick.run(6));
      expect(next, sched.init());
    });
  });
}
