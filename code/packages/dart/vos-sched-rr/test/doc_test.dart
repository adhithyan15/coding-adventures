/// Documentation tests for `coding_adventures_vos_sched_rr`:
/// the README snippet, exactly as written.
library;

import 'package:coding_adventures_vos_sched_contract/vos_sched_contract.dart';
import 'package:coding_adventures_vos_sched_rr/vos_sched_rr.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final sched = RoundRobin();
      var state = sched.init();
      final (changed, ready) = sched.insert(state, 6);
      state = ready;
      final (pick, next) = sched.dispatch(state);
      expect(sched.n, 8);
      expect(changed, Upd.changed);
      expect(pick, Pick.run(6));
      expect(next.toString(), 'Rr { mask: 0, ptr: 7 }');
    });
  });
}
