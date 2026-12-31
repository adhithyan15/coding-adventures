### Changed — overlap guarded modality owner validation

Check each available track in language order while later tracks in its
bounded batch finish reading. Keep exact owner validation, byte checks,
and draining of every started read.
