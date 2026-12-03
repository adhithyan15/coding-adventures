# Changelog

## Unreleased

- Added checked framing and decoding for opaque uncompressed SST block payloads with a masked CRC-32C trailer.
- Added fixed wire vectors, checksum corruption checks, maximum-size cases, and detached byte ownership tests.
- Add `FramedSize` for allocation-free checked payload-plus-trailer extent
  calculation and share that bound with `Encode`.
