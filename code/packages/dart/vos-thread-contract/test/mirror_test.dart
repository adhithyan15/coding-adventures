/// Behavioral mirror of the Rust `vos-thread-contract` test suite:
/// the single `#[test]` in `tests/trait_usable.rs`.
library;

import 'package:coding_adventures_vos_thread_contract/vos_thread_contract.dart';
import 'package:test/test.dart';

/// Proves that unrelated code can name and implement the
/// contract interface.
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
  group('mirrors', () {
    test('external code can implement the trait', () {
      final example = Example();
      expect(example.t, 2);
      const config = Config(high0: false, tag0: false, tag1: true);
      final state = example.init(config);
      expect(example.create(state, 0), (Reply.invalidTransition, (0, 0)));
      expect(
        example.run(state, RunTarget.noSlot),
        (Reply.unchanged, (0, 0)),
      );
    });
  });
}
