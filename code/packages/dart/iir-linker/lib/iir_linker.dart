/// Static linker for `IIRModule`s.
///
/// The Dart lane of the Rust `iir-linker` crate (LANG33): [link]
/// merges compilation units into one self-contained module that can
/// be handed to a VM or native backend.
///
/// ```dart
/// import 'package:coding_adventures_iir_linker/iir_linker.dart';
///
/// final merged = link([math, app]);
/// ```
library;

export 'src/error.dart';
export 'src/linker.dart';
export 'src/merge.dart';
export 'src/resolve.dart';
