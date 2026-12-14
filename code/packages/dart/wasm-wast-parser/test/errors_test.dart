import 'dart:io';

import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';
import 'package:coding_adventures_wasm_wast_parser/src/errors.dart';

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('errors/error_value_equality_hashing_and_messages', (_) {
      final errors = <WastParseError>[
        const UnterminatedBlockComment(1),
        const UnterminatedString(2),
        const InvalidEscape(3),
        const InvalidUtf8(4),
        const UnexpectedByte(5, 0xff),
        const UnexpectedEof(),
        const UnexpectedToken(6, 'a', 'b'),
        const UnknownInstruction(7, 'x.y'),
        const UnknownIdentifier(8, '\$x', 'func'),
        const DuplicateIdentifier(9, '\$x', 'func'),
        const InvalidNumericLiteral(10, '1e'),
        const InvalidNumericLiteralForType(11, '1e39', 'f32'),
        const TooDeeplyNested(12),
        const TypeUseParamCountMismatch(13, 2, 1),
        const EmbeddedBinaryModuleError(14, 'boom'),
        const EmptyAnnotationId(15),
        const IllegalStringCharacter(16, 0x00),
        const InvalidAlignment(17, 7),
      ];
      for (var i = 0; i < errors.length; i++) {
        final e = errors[i];
        expect(e == e).toBeTruthy();
        expect(e.hashCode == e.hashCode).toBeTruthy();
        expect(e.toString()).toContain(e.message);
        expect(e.message).not.toHaveLength(0);
        expect(e == 'not an error').toBeFalsy();
        // Unequal across classes and across field values.
        final other = errors[(i + 1) % errors.length];
        expect(e == other).toBeFalsy();
      }
      // Same-class, distinct-field inequality.
      expect(const UnexpectedByte(5, 0xff) == const UnexpectedByte(5, 0xfe))
          .toBeFalsy();
      expect(const UnexpectedToken(6, 'a', 'b') ==
              const UnexpectedToken(6, 'a', 'c'))
          .toBeFalsy();
      expect(const UnknownIdentifier(8, '\$x', 'func') ==
              const UnknownIdentifier(8, '\$x', 'global'))
          .toBeFalsy();
      expect(const InvalidNumericLiteralForType(11, '1e39', 'f32') ==
              const InvalidNumericLiteralForType(11, '1e39', 'f64'))
          .toBeFalsy();
      expect(const TypeUseParamCountMismatch(13, 2, 1) ==
              const TypeUseParamCountMismatch(13, 2, 2))
          .toBeFalsy();

      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
