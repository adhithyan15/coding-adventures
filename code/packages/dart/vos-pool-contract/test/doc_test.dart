/// Documentation tests for
/// `coding_adventures_vos_pool_contract`: the README snippet,
/// exactly as written.
library;

import 'package:coding_adventures_vos_pool_contract/vos_pool_contract.dart';
import 'package:test/test.dart';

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
  group('docs', () {
    test('readme snippet', () {
      final example = Example();
      final state = example.init();
      expect(example.b, 8);
      expect(state, 0);
    });
  });
}
