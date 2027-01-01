import 'messages.dart';

enum Symbology {
  codabar,
  code128,
  code39,
  ean13,
  itf,
  upca,
}

enum Barcode1DErrorKind {
  unsupportedSymbology,
  inputTooLarge,
  encoderFailure,
  layoutFailure,
  asciiBackendFailure,
}

sealed class Barcode1DError implements Exception {
  const Barcode1DError._(this.kind, this.code, this.message);

  final Barcode1DErrorKind kind;
  final String code;
  final String message;

  @override
  String toString() => '$exceptionPrefix[$code]: $message';
}

final class UnsupportedSymbologyError extends Barcode1DError {
  const UnsupportedSymbologyError()
      : super._(
          Barcode1DErrorKind.unsupportedSymbology,
          errorIdUnsupportedSymbology,
          msgUnsupportedSymbology,
        );
}

final class InputTooLargeError extends Barcode1DError {
  const InputTooLargeError()
      : super._(
          Barcode1DErrorKind.inputTooLarge,
          errorIdInputTooLarge,
          msgInputTooLarge,
        );
}

final class EncoderFailureError extends Barcode1DError {
  const EncoderFailureError(this.symbology)
      : super._(
          Barcode1DErrorKind.encoderFailure,
          errorIdEncoderFailure,
          msgEncoderFailure,
        );

  final Symbology symbology;
}

final class LayoutFailureError extends Barcode1DError {
  const LayoutFailureError()
      : super._(
          Barcode1DErrorKind.layoutFailure,
          errorIdLayoutFailure,
          msgLayoutFailure,
        );
}

final class AsciiBackendFailureError extends Barcode1DError {
  const AsciiBackendFailureError()
      : super._(
          Barcode1DErrorKind.asciiBackendFailure,
          errorIdAsciiBackendFailure,
          msgAsciiBackendFailure,
        );
}
