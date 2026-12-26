## [Unreleased] - decode pixel cap

### Security

- A frame header can no longer make the decoder ask for gigabytes (#23124,
  CWE-789). A 107-byte file declaring 65535x65535 aborted the process with a
  17 GB allocation. The size in SOF0 is now checked before anything is sized
  from it, and the buffer sizes use checked arithmetic. A raised cap cannot
  ask for a buffer over `isize::MAX` bytes, which would panic.
- Frames of more than 4096x4096 pixels, the cap the GIF decoder uses, are now
  refused by default.

### Added

- `DecodeLimits` and `decode_jpeg_with_limits` to choose another cap.

