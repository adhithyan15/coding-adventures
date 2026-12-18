# Changelog

## Unreleased

- Extend the literal upload oracle with complete outbound BEGIN/CHUNK/END flags, IDs, and payloads; reject a coherent short CHUNK echo without consuming the queued END reply, with independent CHUNK ID and offset controls.

- Record the RESET controller metadata projection, independent fixture, and tests as Rust-client build inputs. The build-tool selects the Rust client for these metadata inputs and includes them in normal, fallback, and Kiln export routes. This is a developer verification change; the Rust API is unchanged.

- Add a public literal software-stack oracle for the Rust client and loopback board. It checks the BVM1 36-byte blink upload and CRC, HELLO/CAPS values, RUN/STOP/reset lifecycle, FakeHal events and elapsed time, and the permitted legacy empty PING/PONG exchange. Finite checks cover every selected-version byte, nonce boundaries and one-bit mismatches, every RUN status byte, and every GPIO mode byte. The isolated single-guard CRC, PONG-length, and RESET cleanup controls document their exact failure assertions; hardware and full-workspace qualification are outside this scope.

- Validate PROGRAM_BEGIN acknowledgements against the requested program ID,
  BVM format, exact module length, and CRC32 declaration; validate
  PROGRAM_CHUNK acknowledgements against the exact uploaded bytes before
  PROGRAM_END, and validate PROGRAM_END acknowledgements against the requested
  program ID. The literal upload identity suite now exercises the existing
  PROGRAM_END wrong-ID refusal as well as BEGIN and CHUNK mismatches. Supported
  identity mismatches use the existing same-tag UnexpectedMessage error and
  stop before the next request. Unsupported format
  values retain their existing Protocol(UnsupportedValue) decoding error.

- Scope the RESET source-mutant anchor to the full `RESET_VM` exchange and
  payload guard so a repeated generic payload guard in another command cannot
  satisfy the regression. The controller now fails closed for missing or
  duplicate RESET context; the correlated board-error control retains its
  shared `exchange_checked` anchor. The 19 Python source tests and two compiled
  mutant controls preserve the existing PONG and RESET refusal oracles.

- Reject nonempty successful legacy `ping()` PONG payloads with the existing
  `ProtocolError::PayloadLengthMismatch`. Regression coverage exercises literal
  payload lengths 0, 1, 3, 4, and 5; refusal performs no retry and consumes no
  second response.

- Configure the disposable RESET lockfile fixture to disable Git auto garbage
  collection and maintenance in its local repository config before committing.
  The test still makes a real Git commit and keeps its byte-strict source and
  lock checks; no global Git config is changed.

- Fix the Windows RESET controls compile ("could not open 'kernel32.lib'"):
  when `LIB` is unset, forward only the validated MSVC discovery location
  variables (`ProgramFiles`, `ProgramFiles(x86)`, `ProgramW6432`,
  `ProgramData`, `SystemDrive`) into the isolated child environment so rustc
  can find the Visual Studio/Windows SDK library directories. `SystemDrive`
  must be a bare drive on the validated `SystemRoot`, and each location must equal its stock path on that
  drive (for example `C:\Program Files (x86)`, compared case-insensitively)
  and be a directory reached without a junction or symlink, because discovery executes `vswhere.exe` from there:
  UNC shares, other trees, traversal and other drives are refused. The values
  are read through `os.environ` itself, whose lookups are case-insensitive on
  Windows. Names only are recorded in receipts. Linux/macOS environments are
  unchanged.
- Normalize the `board-vm-browser` entry in the tracked Rust workspace lockfile
  to Cargo 1.100's dependency ordering. This preserves the dependency graph
  while keeping the RESET source-bound check stable during unlocked workspace
  resolution; the check remains byte-strict and now has a semantic-reorder
  negative control.
- Add `BoardVmClient::reset_vm`, which reuses `HostSession::reset_vm_frame`
  and the checked response exchange. The method accepts only an empty,
  response-marked `RESET_VM` with the matching request ID; correlated board
  cleanup errors remain `ClientError::Board`, and nonempty successful payloads
  return the existing `ProtocolError::PayloadLengthMismatch` refusal.
- Include the canonical response-exchange TSV in every isolated RESET
  baseline and mutant workspace, and retain its Git blob and SHA-256 in the
  variant evidence; the client unit target now compiles from each reduced copy.
- Test the operation against an independent raw-frame oracle, typed envelope
  refusals and same-client retries, plus the real `BoardVmDevice` and runtime
  cleanup path with a synthetic HAL that fails one close before retrying.
- Bound RUN return-value reservation by the encoded report and validate
  transport response lengths, response markers, ERROR message types, and inner
  request ids.
- Added bounded payload-count boundary cases and a 4,096-case response-envelope
  matrix covering all 256 flag bytes, core and opaque message types, and
  outer/inner request-id relations. The matrix exercises the shared production
  response-envelope validator directly; it is not 4,096 public end-to-end
  sessions. High-level session responses now require flags exactly `0x02` for
  success and `0x06` for ERROR, with matching outer and inner request ids.
  Generic codecs remain structural and unchanged.
- Validate high-level HELLO_ACK selections against the offered v1 version and
  require the returned host nonce to match the outstanding HELLO request.
- Added the public `ClientError::HelloNonceMismatch` and
  `ClientError::ResponseFlagsMismatch` variants. These affect exhaustive
  downstream matches on `ClientError`.
