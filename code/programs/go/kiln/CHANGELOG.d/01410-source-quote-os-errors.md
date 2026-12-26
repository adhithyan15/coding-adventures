# internal/source quotes the os errors and git's stderr

Issue #22449, found by the security review of #22446. Two kinds of text
that the source tree controls still reached error messages raw.

- **Fixed: `*fs.PathError`.** Errors from `os` and `os.Root` were returned
  as they came, with the path pasted in. They now go through `wrapPath`,
  which writes `<op> "<name>": <cause>` with the name through `pathText`
  and keeps only the bare cause underneath. `errors.Is(err, fs.ErrNotExist)`
  and `fs.ErrPermission` answer as before. `errors.As(err, *fs.PathError)`
  no longer matches, on purpose; no caller in the module uses it on these.
  The sites:
  - opening the source root (`Folder.Files`, `Describe`, `Revision`,
    `Open`, `Git.Open`, `Git.Describe` of a link);
  - the folder walk (`Folder.list`);
  - `Lstat`, `Readlink` and `Open` of an entry (`Folder.Describe`,
    `readLinkInfo`, `digestEntry`, `openRegularIn`);
  - `Read` and `Close` of the file that `Open` returns, which is now a
    small wrapper rather than the `*os.File` itself;
  - `Inventory.Close`, and a git program that cannot be started.
- **Fixed: git's stderr.** `wrapGit` now writes it with `strconv.Quote`
  after cutting it to 1 KiB (`MaxGitStderrText`), never inside a UTF-8
  sequence, and marks a cut with `[output truncated]` outside the quotes.
  Before, up to 1 MiB was pasted raw.
- **Tests.** `errpath_test.go` reaches each kind of site with a name holding
  a newline, ESC and U+202E. It checks that none of them is left in the
  message, that the cause still wraps, and, as a negative control, that the
  raw `os` error for the same operation fails the same check. The refused
  `Open` is injected through a one-method-pair interface, because a test run
  as root cannot be denied permission.
