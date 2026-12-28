- Validate PROGRAM_BEGIN acknowledgements against the requested program ID,
  BVM format, exact module length, and CRC32 declaration; validate
  PROGRAM_CHUNK acknowledgements against the exact uploaded bytes before
  PROGRAM_END, and validate PROGRAM_END acknowledgements against the requested
  program ID. The literal upload identity suite now exercises the existing
  PROGRAM_END wrong-ID refusal as well as BEGIN and CHUNK mismatches. Supported
  identity mismatches use the existing same-tag UnexpectedMessage error and
  stop before the next request. Unsupported format
  values retain their existing Protocol(UnsupportedValue) decoding error.

