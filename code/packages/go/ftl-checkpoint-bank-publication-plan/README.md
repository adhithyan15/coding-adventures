# FTL checkpoint bank publication plan

Builds detached fragment writes, the final guarded authority write, and the
remaining log suffix for one protected checkpoint bank. `ComposeSuccessor`
plans a typed version-one checkpoint with a version-two authority that records
its predecessor generation and leading-block erase count. `ComposeFramedSuccessor`
plans already-validated bytes selected by a caller's checkpoint codec and
binds their supplied mixed sequence and trailing checksum into that authority.
