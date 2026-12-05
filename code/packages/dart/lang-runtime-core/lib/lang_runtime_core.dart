/// Language-agnostic runtime substrate.
///
/// The Dart lane of the Rust `lang-runtime-core` crate (LANG20):
/// the [LangBinding] contract every language implements, plus the
/// shared value, cache, header, deopt, visitor, and error types.
///
/// Note: [TypeError] shadows `dart:core`'s `TypeError` inside
/// libraries that import this barrel unprefixed (the name is kept
/// for reference fidelity). Import with a prefix if you need both:
///
/// ```dart
/// import 'package:coding_adventures_lang_runtime_core/lang_runtime_core.dart'
///     as runtime;
/// ```
library;

export 'src/binding.dart';
export 'src/deopt.dart';
export 'src/error.dart';
export 'src/ic.dart';
export 'src/object.dart';
export 'src/value.dart';
export 'src/visitor.dart';
