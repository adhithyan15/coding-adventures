import 'package:coding_adventures_barcode_layout_1d/barcode_layout_1d.dart'
    show Barcode1DSceneOptions, Barcode1DV1Error;
import 'package:coding_adventures_codabar/codabar.dart'
    show CodabarError, layoutCodabar;
import 'package:coding_adventures_code_128/code_128.dart'
    show Code128Error, layoutCode128;
import 'package:coding_adventures_code_39/code_39.dart'
    show Code39Error, layoutCode39;
import 'package:coding_adventures_ean_13/ean_13.dart'
    show Ean13Error, layoutEan13;
import 'package:coding_adventures_itf/itf.dart' show ItfError, layoutItf;
import 'package:coding_adventures_paint_instructions/coding_adventures_paint_instructions.dart'
    show PaintScene;
import 'package:coding_adventures_paint_vm_ascii/coding_adventures_paint_vm_ascii.dart'
    show AsciiOptions, PaintVmAsciiErr, PaintVmAsciiOk, render, renderDefault;
import 'package:coding_adventures_upc_a/upc_a.dart' show UpcAError, layoutUpcA;

import 'constants.dart';
import 'errors.dart';

const String currentBackend = backendAscii;

const Barcode1DOptions defaultOptions = Barcode1DOptions();

final class Barcode1DOptions {
  const Barcode1DOptions({
    this.symbology = Symbology.code39,
    this.sceneOptions,
    this.codabarStart = defaultCodabarGuard,
    this.codabarStop = defaultCodabarGuard,
    this.asciiOptions,
  });

  final Symbology symbology;
  final Barcode1DSceneOptions? sceneOptions;
  final String codabarStart;
  final String codabarStop;
  final AsciiOptions? asciiOptions;
}

Symbology normalizeSymbology(String raw) {
  if (raw.length > maxSymbologyNameLength) {
    throw const InputTooLargeError();
  }
  final trimmed = raw.trim();
  if (trimmed.isEmpty) {
    return Symbology.code39;
  }

  final buf = StringBuffer();
  for (final rune in trimmed.runes) {
    if (rune == hyphenRune || rune == underscoreRune) {
      continue;
    }
    if (rune >= asciiUpperA && rune <= asciiUpperZ) {
      buf.writeCharCode(rune + asciiCaseOffset);
    } else {
      buf.writeCharCode(rune);
    }
  }

  return switch (buf.toString()) {
    symbologyCodabar => Symbology.codabar,
    symbologyCode128 => Symbology.code128,
    symbologyCode39 => Symbology.code39,
    symbologyEan13 => Symbology.ean13,
    symbologyItf => Symbology.itf,
    symbologyUpcA => Symbology.upca,
    _ => throw const UnsupportedSymbologyError(),
  };
}

String symbologyName(Symbology symbology) => switch (symbology) {
      Symbology.codabar => symbologyCodabar,
      Symbology.code128 => symbologyCode128,
      Symbology.code39 => symbologyCode39,
      Symbology.ean13 => symbologyEan13,
      Symbology.itf => symbologyItf,
      Symbology.upca => symbologyUpcA,
    };

PaintScene buildScene(String data, [Barcode1DOptions? options]) {
  if (data.length > maxBarcodeDataLength) {
    throw const InputTooLargeError();
  }
  final opts = options ?? defaultOptions;
  final symbology = opts.symbology;

  try {
    return switch (symbology) {
      Symbology.codabar => layoutCodabar(
          data,
          start: opts.codabarStart,
          stop: opts.codabarStop,
          options: opts.sceneOptions,
        ),
      Symbology.code128 => layoutCode128(data, opts.sceneOptions),
      Symbology.code39 => layoutCode39(data, opts.sceneOptions),
      Symbology.ean13 => layoutEan13(data, opts.sceneOptions),
      Symbology.itf => layoutItf(data, opts.sceneOptions),
      Symbology.upca => layoutUpcA(data, opts.sceneOptions),
    };
  } on CodabarError {
    throw EncoderFailureError(symbology);
  } on Code128Error {
    throw EncoderFailureError(symbology);
  } on Code39Error {
    throw EncoderFailureError(symbology);
  } on Ean13Error {
    throw EncoderFailureError(symbology);
  } on ItfError {
    throw EncoderFailureError(symbology);
  } on UpcAError {
    throw EncoderFailureError(symbology);
  } on Barcode1DV1Error {
    throw const LayoutFailureError();
  } on ArgumentError {
    throw EncoderFailureError(symbology);
  }
}

PaintScene buildSceneForSymbology(
  String symbology,
  String data, [
  Barcode1DOptions? options,
]) {
  final resolved = normalizeSymbology(symbology);
  final base = options ?? defaultOptions;
  return buildScene(
    data,
    Barcode1DOptions(
      symbology: resolved,
      sceneOptions: base.sceneOptions,
      codabarStart: base.codabarStart,
      codabarStop: base.codabarStop,
      asciiOptions: base.asciiOptions,
    ),
  );
}

String renderAscii(String data, [Barcode1DOptions? options]) {
  final opts = options ?? defaultOptions;
  final scene = buildScene(data, opts);
  final result = opts.asciiOptions == null
      ? renderDefault(scene)
      : render(scene, opts.asciiOptions!);
  return switch (result) {
    PaintVmAsciiOk(:final text) => text,
    PaintVmAsciiErr() => throw const AsciiBackendFailureError(),
  };
}

String renderAsciiForSymbology(
  String symbology,
  String data, [
  Barcode1DOptions? options,
]) {
  final resolved = normalizeSymbology(symbology);
  final base = options ?? defaultOptions;
  return renderAscii(
    data,
    Barcode1DOptions(
      symbology: resolved,
      sceneOptions: base.sceneOptions,
      codabarStart: base.codabarStart,
      codabarStop: base.codabarStop,
      asciiOptions: base.asciiOptions,
    ),
  );
}

String renderAsciiWithOptions(
  String data,
  AsciiOptions asciiOptions, [
  Barcode1DOptions? options,
]) {
  final base = options ?? defaultOptions;
  return renderAscii(
    data,
    Barcode1DOptions(
      symbology: base.symbology,
      sceneOptions: base.sceneOptions,
      codabarStart: base.codabarStart,
      codabarStop: base.codabarStop,
      asciiOptions: asciiOptions,
    ),
  );
}
