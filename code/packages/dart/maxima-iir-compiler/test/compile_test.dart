/// Mirrors of the reference `maxima-iir-compiler` unit tests:
/// end-to-end through the re-exported `compileSource` and
/// `macsyma_vm`'s `run`.
library;

import 'package:coding_adventures_macsyma_parser/macsyma_parser.dart';
import 'package:coding_adventures_macsyma_vm/macsyma_vm.dart';
import 'package:coding_adventures_maxima_iir_compiler/maxima_iir_compiler.dart';
import 'package:test/test.dart';

void main() {
  group('compile', () {
    test('bare arithmetic compiles and runs', () {
      final module = compileSource('2 + 3\$\n', 'demo');
      final value = run(module);
      expect(value.asInt(), equals(5));
    });

    test('a maxima style display terminated statement compiles', () {
      // `;` (display) vs `$` (suppress) is the same Macsyma
      // terminator pair Maxima itself uses unchanged — no
      // rewriting needed.
      final module = compileSource('x: 3;\n', 'demo');
      final value = run(module);
      expect(value.asInt(), equals(3));
    });

    test('out of scope construct is rejected identically to macsyma', () {
      expect(() => compileSource('1.5\$\n', 'demo'),
          throwsA(isA<MacsymaIirError>()));
    });

    test('a malformed program errors cleanly not panicking', () {
      expect(() => compileSource('(((\n', 'demo'),
          throwsA(isA<MacsymaIirError>()));
    });

    test('compile and compile source are both reexported', () {
      // Symmetry check: both entry points must exist under this
      // lane's own name.
      final tree = createMacsymaParser('1\$\n').parse();
      final module = compile(tree, 'demo');
      final value = run(module);
      expect(value.asInt(), equals(1));
    });
  });
}
