### Changed

- `sim://` is now a virtual board (BVM26 F2c). A background run on it is
  answered `running`, so use `foreground = true` for a finished report; a
  module over 248 bytes and an unknown name after `sim://` are refused.
