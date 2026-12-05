/// Generic protocol wiring the refinement solver into any type checker.
///
/// The Dart lane of the Rust `lang-refinement-protocol` crate
/// (LANG54). Implement [RefinementBridge] once for a language to get
/// [checkCallSiteRefinements] and [computeIfNarrowing] for free.
///
/// Import the dependency lanes directly for their types:
///
/// ```dart
/// import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart'
///     as rlt;
/// import 'package:coding_adventures_lang_refinement_checker/lang_refinement_checker.dart'
///     as lrc;
/// ```
library;

export 'src/protocol.dart';
