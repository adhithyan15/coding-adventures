/// Documentation tests for `coding_adventures_vos_pool_any`:
/// the README snippet, exactly as written.
library;

import 'package:coding_adventures_vos_pool_any/vos_pool_any.dart';
import 'package:coding_adventures_vos_pool_contract/vos_pool_contract.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final pool = AnyPool();
      var state = pool.init();
      final (result, next) = pool.alloc(state);
      state = next;
      expect(pool.b, 8);
      expect(result, Alloc.id(0));
      expect(state.toString(), 'State { mask: 254, lastchoice: 0 }');
    });
  });
}
