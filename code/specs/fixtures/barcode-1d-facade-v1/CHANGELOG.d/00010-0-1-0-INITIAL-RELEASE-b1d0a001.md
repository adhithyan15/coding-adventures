## 0.1.0

- Initial neutral conformance corpus `barcode-1d-facade-v1` (40 literal vectors):
  ASCII-only symbology normalization (including Kelvin U+212A rejection), all 6
  symbologies' `PaintScene` geometry and metadata (default & custom options,
  Codabar default/custom guards), pure `paint-vm-ascii` rendering, and closed
  error rejections (`unsupportedSymbology`, `encoderFailure`, `layoutFailure`,
  `asciiBackendFailure`).
