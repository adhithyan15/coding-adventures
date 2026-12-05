/// Optional-typing spectrum checker for InterpreterIR.
///
/// The Dart lane of the Rust `iir-type-checker` crate: [TypingTier]
/// classification, [checkModule] validation, [inferTypesMut]
/// SSA-propagation inference, and the combined [inferAndCheck]
/// pipeline.
///
/// ```dart
/// import 'package:coding_adventures_iir_type_checker/iir_type_checker.dart';
/// import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart'
///     as iir;
///
/// final module = iir.IIRModule(name: 'demo', language: 'tetrad');
/// final report = inferAndCheck(module);
/// print(report.summary()); // tier=Untyped typed=0% errors=0 ...
/// ```
library;

export 'src/check.dart';
export 'src/errors.dart';
export 'src/infer.dart';
export 'src/report.dart';
export 'src/tier.dart';
export 'src/type_checker.dart';
