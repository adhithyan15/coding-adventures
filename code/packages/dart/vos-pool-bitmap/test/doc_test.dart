/// Documentation tests for
/// `coding_adventures_vos_pool_bitmap`: the README snippet,
/// exactly as written.
library;

import 'package:coding_adventures_vos_pool_bitmap/vos_pool_bitmap.dart';
import 'package:coding_adventures_vos_pool_contract/vos_pool_contract.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final pool = BitmapPool();
      var state = pool.init();
      final (result, next) = pool.alloc(state);
      state = next;
      expect(pool.b, 8);
      expect(result, Alloc.id(0));
      expect(state.toString(), 'Bitmap { free_mask: 254 }');
    });
  });
}
