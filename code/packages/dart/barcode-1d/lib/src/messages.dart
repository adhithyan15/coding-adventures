const String exceptionPrefix = 'Barcode1DError';

const String errorIdUnsupportedSymbology = 'BARCODE_1D_UNSUPPORTED_SYMBOLOGY';
const String errorIdInputTooLarge = 'BARCODE_1D_INPUT_TOO_LARGE';
const String errorIdEncoderFailure = 'BARCODE_1D_ENCODER_FAILURE';
const String errorIdLayoutFailure = 'BARCODE_1D_LAYOUT_FAILURE';
const String errorIdAsciiBackendFailure = 'BARCODE_1D_ASCII_BACKEND_FAILURE';

const String msgUnsupportedSymbology =
    'Requested 1D barcode symbology is not supported.';
const String msgInputTooLarge =
    'Barcode symbology name or payload exceeded allowed length limits.';
const String msgEncoderFailure =
    'Selected 1D barcode encoder rejected the input payload or guards.';
const String msgLayoutFailure =
    'Shared 1D barcode layout engine rejected scene options.';
const String msgAsciiBackendFailure =
    'ASCII rendering backend failed to render the barcode scene.';
