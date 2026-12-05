/// IIR-level coverage projection.
///
/// The Dart lane of the Rust `iir-coverage` crate: [buildReport]
/// projects an [ExecutionTrace] through source maps into a
/// [LineCoverageReport] answering "which source lines ran?".
library;

export 'src/coverage.dart';
