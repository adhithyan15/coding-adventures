/// Documentation tests for `coding_adventures_vos_sched_any`:
/// the README snippet, exactly as written.
library;

import 'package:coding_adventures_vos_sched_any/vos_sched_any.dart';
import 'package:coding_adventures_vos_sched_contract/vos_sched_contract.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final sched = AnySched();
      var state = sched.init();
      final (changed, ready) = sched.insert(state, 6);
      state = ready;
      final (pick, next) = sched.dispatch(state);
      expect(sched.n, 8);
      expect(changed, Upd.changed);
      // Production oracle is 0; thread 0 is not ready.
      expect(pick, Pick.idle);
      expect(next, state);
    });
  });
}
