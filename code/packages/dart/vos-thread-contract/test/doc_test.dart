/// Documentation tests for
/// `coding_adventures_vos_thread_contract`: the README snippet,
/// exactly as written.
library;

import 'package:coding_adventures_vos_thread_contract/vos_thread_contract.dart';
import 'package:test/test.dart';

class Example implements ThreadTable<(int, int)> {
  @override
  int get t => 2;
  @override
  (int, int) init(Config config) => (0, 0);
  @override
  (Reply, (int, int)) create((int, int) state, int id) =>
      (Reply.invalidTransition, state);
  @override
  (Reply, (int, int)) exit((int, int) state, int id) =>
      (Reply.invalidTransition, state);
  @override
  (Reply, (int, int)) block((int, int) state, int id) =>
      (Reply.invalidTransition, state);
  @override
  (Reply, (int, int)) unblock((int, int) state, int id) =>
      (Reply.invalidTransition, state);
  @override
  (Reply, (int, int)) run((int, int) state, RunTarget target) =>
      (Reply.unchanged, state);
}

void main() {
  group('docs', () {
    test('readme snippet', () {
      const config = Config(high0: false, tag0: false, tag1: true);
      final state = Example().init(config);
      expect(Example().t, 2);
      expect(state, (0, 0));
    });
  });
}
