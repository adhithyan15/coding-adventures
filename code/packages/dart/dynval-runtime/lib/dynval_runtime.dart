/// `LispyBinding` for Lisp/Scheme/Twig/Clojure.
///
/// The Dart lane of the Rust `dynval-runtime` crate (LANG20 PR 2):
/// the tagged value representation, heap objects, intern table,
/// builtins, and the `dyn_*` ABI surface.
///
/// Name notes: `print` keeps its reference name (implemented via
/// `core.print`; import with a prefix if you also need Dart's).
/// Heap `car`/`cdr` are re-exported at the barrel like the
/// reference's crate root; the builtins of the same name live in
/// `src/builtins.dart` — import it with a prefix to use both:
///
/// ```dart
/// import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
/// import 'package:coding_adventures_dynval_runtime/src/builtins.dart'
///     as builtins;
/// ```
library;

export 'src/abi.dart';
export 'src/binding.dart';
export 'src/builtins.dart' hide car, cdr, dynSymbol;
export 'src/heap.dart';
export 'src/intern.dart';
export 'src/value.dart';
