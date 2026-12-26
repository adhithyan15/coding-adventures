### Changed

- Built against `record-log` format 2: the space promise now counts its
  40-byte segment header (it counted 32, so it could promise up to 8 bytes per
  segment that a snapshot did not have).
