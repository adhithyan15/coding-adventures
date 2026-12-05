/// LANG23 refinement type data model.
///
/// The Dart lane of the Rust `lang-refined-types` crate: [Kind],
/// [Predicate] ([CmpOp], [VarId]), and [RefinedType].
///
/// Import with a prefix alongside `constraint_core` — both libraries
/// export a `Predicate`:
///
/// ```dart
/// import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart'
///     as refined;
/// ```
library;

export 'src/kind.dart';
export 'src/predicate.dart';
export 'src/refined_type.dart';
