/// Behavioral mirror of the Rust `vos-pool-contract` test suite:
/// the single `#[test]` in `tests/trait_usable.rs`.
library;

import 'package:coding_adventures_vos_pool_contract/vos_pool_contract.dart';
import 'package:test/test.dart';

/// A minimal implementation proves the public contract
/// interface can be named and implemented by independent
/// code. Behavioral obligations live in Warrant.
class Example implements Pool<int> {
  @override
  int get b => 8;

  @override
  int init() => 0;

  @override
  (Alloc, int) alloc(int state) => (Alloc.empty, state);

  @override
  (Free, int) free(int state, int id) => (Free.unchanged, state);
}

void main() {
  group('mirrors', () {
    test('external code can implement the trait', () {
      final example = Example();
      expect(example.b, 8);
      final state = example.init();
      expect(example.alloc(state), (Alloc.empty, 0));
      expect(example.free(state, 0), (Free.unchanged, 0));
    });
  });
}
