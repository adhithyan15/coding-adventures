/// Documentation tests for `coding_adventures_vos_probe_ready`:
/// the README snippet, exactly as written.
library;

import 'package:coding_adventures_vos_probe_ready/vos_probe_ready.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final ready = insert8(6, 3);
      final top = pick8(ready);
      expect(ready, 14);
      expect(top, 3);
    });
  });
}
