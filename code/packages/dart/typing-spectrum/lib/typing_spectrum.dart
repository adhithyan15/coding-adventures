/// Compilation strategy for the optional-typing spectrum.
///
/// The Dart lane of the Rust `typing-spectrum` crate (LANG22): the
/// strategy layer bridging type-tier information and compilation
/// decisions — [advise] maps a checked module to modes and
/// thresholds.
///
/// ```dart
/// import 'package:coding_adventures_typing_spectrum/typing_spectrum.dart';
///
/// final advisory = advise(module);
/// print(advisory.summary());
/// ```
library;

export 'src/advisory.dart';
export 'src/canonical.dart';
export 'src/mode.dart';
export 'src/threshold.dart';
