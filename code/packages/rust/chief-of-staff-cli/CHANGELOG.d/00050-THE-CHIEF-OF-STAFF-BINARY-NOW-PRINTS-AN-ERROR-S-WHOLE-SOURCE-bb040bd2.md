- The `chief-of-staff` binary now prints an error's whole `source()` chain
  through `describe_error`. Before, an operator saw only a generic
  "command failed" and not which flag or record was at fault. A cause the
  parent message already includes is not printed twice.

## 0.1.0 - 2026-08-03

