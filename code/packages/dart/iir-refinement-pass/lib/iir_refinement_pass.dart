/// LANG42 pre-codegen refinement obligation checker.
///
/// The Dart lane of the Rust `iir-refinement-pass` crate: after the
/// compiler emits an IIR module, [checkModule] scans call sites and return
/// sites and discharges proof obligations through the refinement checker,
/// turning provably-violating literals into compile errors with
/// counter-examples.
///
/// Import the dependency lanes directly for their types:
///
/// ```dart
/// import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart'
///     as iir;
/// import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart'
///     as rlt;
/// import 'package:coding_adventures_lang_refinement_checker/lang_refinement_checker.dart'
///     as lrc;
/// ```
library;

export 'src/call_checker.dart';
export 'src/const_prop.dart';
export 'src/refinement_pass.dart';
export 'src/ret_checker.dart';
