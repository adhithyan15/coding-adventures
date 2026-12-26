# internal/source no longer uses fmt

`internal/source` no longer imports `fmt` (KILN18 §3.5.1, issue #21842).
Its entry (72 references) leaves `fmtBaseline`.

- **What moved where.** The Git and Folder errors (`describe.go`,
  `folder.go`, `git.go`), the pattern and path validators (`pattern.go`,
  `source.go`) and the linux/amd64 descriptor walk's errors
  (`inventory_linux_amd64.go`, `nativefile_linux_amd64.go`,
  `nativepin_linux_amd64.go`) are now built in the new
  `internal/source/messages.go`. That file has no build tag, so it
  compiles on every platform; the builders only the linux/amd64 files call
  are simply unused elsewhere (`go vet` passes for linux, darwin and
  windows).
- **How the bytes stay the same.** The words are constants. Values go in
  with `strconv`, `Duration.String()` and `+`.
  - Each builder takes exactly the types its call site passes (`int`,
    `int64` for the git and read limits, `uint64` for the inventory
    metadata limits), so the compiler checks that each number is written
    the way its old verb wrote it.
  - Every `%s` value was already a string: a `short()` path or pattern, a
    git mode from the index map, a subcommand name or git's stderr.
  - `"empty or %q segment"` of the constant `".."` is now the literal
    `": empty or \"..\" segment"`.
- **Wrapped errors.** Every `%w` now uses one `wrapped` type, which is what
  `fmt.Errorf` builds for a single `%w`: the text fixed when the error is
  made, and an `Unwrap` that returns exactly the one error `%w` named. It
  covers `prefix: %w` and git's `git %s: %w: %s`, where the cause sits in
  the middle. A timed-out git call is still wrapped twice
  (`git fsck: timed out after 10m0s: <exit error>: <stderr>`), and
  `errors.Is` / `errors.As` still reach the `*exec.ExitError`,
  `syscall.Errno` or `fs.ErrNotExist` underneath.
- **The checks.**
  - `TestMessagesMatchTheFmtOutput` keeps every old fmt call and checks
    each builder and constant (1217 comparisons) over strings with quotes,
    backslashes, control characters, invalid UTF-8, non-ASCII and stray
    verbs, extreme `int`, `int64` and `uint64` values, durations including
    negative and `math.MaxInt64`, `syscall.Errno` causes, and the nested
    timeout-inside-git text.
  - `TestWrappedUnwrapsLikeFmt` walks each wrapper's chain beside fmt's,
    link by link, and compares `errors.Unwrap`, `errors.Is` and
    `errors.As` with fmt's errors.
- **Negative controls, both caught:**
  - a changed constant (`msgNotTracked`) fails 15 byte checks;
  - a `fmt.Errorf` put back in `git.go` fails `TestFmtRatchet`.
