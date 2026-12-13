# Raw OS descriptors need binary mode for byte-exact Windows captures

The D174 Windows CI run `46481494529` (job `142074750559`) failed the raw-control-capture test. The test expected TAP bytes containing LF; Windows read back CRLF. The diagnostic showed an exact byte mismatch, not a TAP parser disagreement.

The D174 helpers opened descriptors with `os.open` and copied bytes through `os.read`/`os.write` without `O_BINARY`. Windows descriptor text mode can translate line endings and interpret Ctrl-Z, so the captured bytes and physical file size may differ from the byte stream being checked. This differs from `Path.write_text` newline conversion: the code already has bytes, but the descriptor mode changes their transport.

Add `O_BINARY` to every Windows descriptor used for raw byte reads or writes. Test raw LF, CRLF, NUL, Ctrl-Z, and high-bit bytes against `read_bytes()`, and verify caps against actual on-disk bytes. Do not normalize captured evidence; exact bytes are the contract.

The same CI run separately refused the FP bitmap preflight because a child remained in the Windows Job. That is a different failure; the log did not include Job accounting counts, so do not claim the byte-mode finding explains it.

In the supervisor, sample `TotalProcesses` and `ActiveProcesses` as soon as the owned root handle signals, before draining inherited pipes. The total is lifetime accounting, so `(Total > 1, Active = 0)` can describe a clean run whose earlier children already exited. A nonzero snapshot is different: only `(1, 1)` may enter the narrowly reviewed sole-root handle-release check; other nonzero combinations stay refused even if cleanup later reaches zero. Keep this implementation rule separate from the historical CI diagnosis when counts were not recorded.
