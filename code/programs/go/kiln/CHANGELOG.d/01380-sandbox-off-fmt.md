# internal/sandbox no longer uses fmt

`internal/sandbox` no longer imports `fmt` (KILN18 §3.5.1, issue #21842).
Its entry (143 references: 132 `fmt.Errorf`, 6 `fmt.Sprintf`, 5
`fmt.Fprintf`) leaves `fmtBaseline`, which now holds three directories.

- **What moved where.** Every sentence the configuration checks
  (`config.go`), the argument and descriptor checks (`entry.go`), the host
  checks (`host.go`), the helper processes (`sandbox_linux_amd64.go`,
  `sandbox_other.go`), the native supervisor (`nativeexec_linux_amd64.go`),
  `StraceArgs` (`strace.go`) and the BPF assembler (`bpf.go`) write is now
  built in the new `internal/sandbox/messages.go`. It carries no build tag,
  so it compiles on every OS; the builders only linux/amd64 calls are
  simply unused elsewhere. `go vet` passes for linux, darwin and windows.
- **How the bytes stay the same.** The words are constants. Values go in
  with `strconv` and `+`, and each builder takes exactly the types its call
  site passed to fmt:
  - `%q` is `strconv.Quote`; `%d` of an `int` is `strconv.Itoa`, and of a
    `uint32`, `uint8` or `uintptr` is `strconv.FormatUint`.
  - `%#x` (`waitNativeInit`'s `uint32` status) is `"0x"` and
    `strconv.FormatUint(v, 16)`: lowercase, unpadded, `0x0` for zero.
  - `%s` of a `MountKind` is the string itself (it has no methods).
  - `%v` of an error is its `Error()` text, and `"<nil>"` for a nil error,
    as fmt wrote it: `checkPipeAlive`'s "unexpected state (n=…, err=…)"
    can pass a nil one.
- **The texts that are not errors.** Byte identity is a property of the
  sandbox for these, not just of a message:
  - `tmpfsData` and `devData` (`plan.go`, two `fmt.Sprintf`) are the data
    argument of mount(2) for the scratch tmpfs mounts and `/dev`: the mode
    and the owning uid and gid.
  - `idMapLine` (two `fmt.Sprintf` in `mapIDs`) is the line written to
    `/proc/self/uid_map` and `gid_map`.
  - The five `fmt.Fprintf` calls are the helpers' standard-error lines.
    `internal/record` classifies strace's stderr by their prefixes
    (`kiln sandbox-init: exec-notify:` is the exec listener's refusal).
    `writeText` makes one `Write` per line, as `Fprintf` did.
  - The other two `fmt.Sprintf` (`"%s %d"` of a flag and a descriptor)
    only name a descriptor in an error.
  - Nothing in the package writes a `sandbox-exec` (SBPL) profile, and the
    BPF program, the strace argument vector and the environment were never
    built with fmt: `bpf.go`'s and `strace.go`'s one fmt call each was an
    error.
- **Wrapped errors.** The ten `%w` sites (nine in
  `nativeexec_linux_amd64.go`, and `execStep`'s `exec %q: %w`) now use one
  `wrapped` type, which is what `fmt.Errorf` builds for a single `%w`. No
  message wraps two errors. Every `%w` site has checked its error is not
  nil; `wrap` of a nil error would still write fmt's `%!w(<nil>)` and
  unwrap to nil, rather than panic.
  - The `%v` sites did not wrap, and still do not: `withCause` returns
    `errors.New`, so `errors.Is` reaches nothing new.
- **The checks.**
  - `TestMessagesMatchTheFmtOutput` keeps every old fmt call and checks
    each builder and constant, 13,862 comparisons. The corpus covers
    quotes, backslashes, newlines, NUL and other control bytes, invalid
    UTF-8, CJK, emoji, U+2028/9, a byte-order mark, stray verbs, SBPL
    parentheses and semicolons, mount-option commas, strings around
    `clip`'s 64 bytes and one of 120,000 bytes, `int`, `uint32`, `uintptr`
    and every `byte` value, and nil, joined and path errors.
  - `TestEnforcedTextsMatchFmt` (508 comparisons) checks the mount data,
    the id map line and the stderr lines against the old fmt calls and
    against literals, runs a real `Plan` and checks every tmpfs data string
    in it, and counts the `Write` calls of each stderr line.
  - `TestWrappedUnwrapsLikeFmt` compares `errors.Unwrap`, `errors.Is` and
    `errors.As` (`*json.SyntaxError`, `*os.PathError`) with fmt's errors,
    including a nested wrap and a nil `%w`.
  - `TestWrappedCauseReachableEndToEnd` (linux/amd64) checks that
    `execStep` still reaches `ENOENT` and the native init gate still
    reaches `EBADF`, and that `checkPipeAlive`'s `%v` error still does not.
    `TestCausesStayUnreachable` does the same for `ReadConfig` on any OS.
- **Negative controls, all caught:**
  - a changed constant fails the byte check;
  - a `fmt.Errorf` put back in `config.go` fails `TestFmtRatchet`;
  - a perturbed `idMapLine` fails `TestEnforcedTextsMatchFmt`.
