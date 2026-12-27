- `LinuxConfinement::prepare_verified` read the ELF headers with a plain
  `read` through a duplicate descriptor, which shares its file offset with
  the verified executable. The second preparation of the same program saw
  the end of the file and failed with "not a 64-bit little-endian ELF
  file", so only a daemon's first broker launch worked. The headers are now
  read positionally (`read_at`) from offset 0; a regression test prepares
  one verified executable three times (#22160).

### Added

