# FTL checkpoint bank publication plan

Builds detached fragment writes, the final guarded authority write, and the
remaining log suffix for one protected checkpoint bank. `ComposeSuccessor`
plans the same checkpoint with a version-two authority that records its
predecessor generation and leading-block erase count.
