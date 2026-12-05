/// Mirrors of the reference crate-level integration tests.
///
/// Skipped (unrepresentable — Rust memory layout has no Dart
/// meaning): `lang20_abi_invariant_object_header_is_16_bytes`,
/// `lang20_abi_invariant_id_types_are_4_bytes`.
library;

import 'package:coding_adventures_lang_runtime_core/lang_runtime_core.dart';
import 'package:test/test.dart';

void main() {
  group('surface', () {
    test('public surface re-exports are complete', () {
      // Compile-only in the reference: touch every re-exported
      // type so a missing export breaks compilation here too.
      const symbol = SymbolId.empty;
      const repr = BoxedRef();
      final header = ObjectHeader(classOrKind: 1, sizeBytes: 16);
      const icState = ICState.Uninit;
      const icId = ICId(0);
      const classId = ClassId(0);
      final frame = FrameDescriptor(0);
      const anchor = DeoptAnchor(0);
      const location = Register(0);
      final entry = RegisterEntry(
        irName: 'x',
        location: const Register(0),
        repr: const I64Unboxed(),
        speculatedTypeTag: null,
      );
      const err = NotCallable();
      expect(symbol.value, equals(0));
      expect(repr, isA<BoxedReprToken>());
      expect(header.sizeBytes, equals(16));
      expect(icState.isWarm(), isFalse);
      expect(icId.value, equals(0));
      expect(classId.value, equals(0));
      expect(frame.irIndex, equals(0));
      expect(anchor.value, equals(0));
      expect(location, isA<NativeLocation>());
      expect(entry.irName, equals('x'));
      expect(err, isA<RuntimeError>());
    });

    test('lang20 default pic width is four', () {
      expect(maxPicEntries, equals(4));
    });
  });
}
