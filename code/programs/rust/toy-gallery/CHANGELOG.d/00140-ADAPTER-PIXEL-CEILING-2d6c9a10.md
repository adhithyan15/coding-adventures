## 2026-12-26: a ceiling on the adapters' pixel limit

- The codec adapters hold a caller's `max_pixels` to 2^26
  (`MAX_ADAPTER_PIXELS`). Before, `u64::MAX` let a 65535 x 65535 header reach
  the decoder's allocation and the process was killed (CWE-789).
