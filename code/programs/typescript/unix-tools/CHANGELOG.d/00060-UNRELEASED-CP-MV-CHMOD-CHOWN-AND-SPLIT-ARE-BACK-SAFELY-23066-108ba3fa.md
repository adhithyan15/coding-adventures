### [Unreleased] cp, mv, chmod, chown and split are back, safely (#23066)

#### Changed

- `cp`, `mv`, `chmod`, `chown` and `split` run again, on Linux. Their file
  access goes through an injected `SafeFs` that holds directories and files
  open instead of looking paths up twice. The exported `copyFile`, `moveFile`,
  `chmodFile`, `chownFile` and their recursive and multiple forms now take that
  capability as their first argument.

- Each of the five exports `run(argv, io, openFs, exit)` and is tested
  in-process. An unsupported platform now exits 2, as documented.

#### Security

- CWE-73: `cp` and `mv` refuse same-file and into-itself operands, `cp -Rf` no
  longer removes a tree, `split` never overwrites its input, and a second
  source no longer overwrites what the first one wrote.
- CWE-59: `chmod -R` and `chown -R` follow no link; `cp`, `split` and
  cross-device `mv` write through none; `cp -R` keeps relative links.
- CWE-367: objects are pinned or opened before they are checked and changed.
- CWE-22, CWE-88: split suffixes cannot contain `/`; IDs and counts are
  matched whole; a mode such as `+w` respects the umask.
- Options that were accepted and ignored are now honoured or refused.
- From the security review: a `--` after `chmod`'s mode or `chown`'s owner is
  not a file name (CWE-88); the `mv` staging directory is verified before use
  (CWE-377); names that cannot be reproduced exactly are refused and link
  targets are copied as bytes; `mv -n` across devices cannot replace a file;
  `cp` sets permissions through held handles, keeps inherited set-group-ID and
  re-checks `-n`/`-u` on the open file; existing files are opened with
  `O_CREAT`; `/proc` is verified; control characters are escaped.
- CWE-88: `chmod` and `chown` refuse a file operand beginning with `-` before
  `--`, so a late or planted option is never acted on as a file.
- CWE-367: `cp -R` verifies each directory it makes before filling it. New
  `split` pieces stay 0600 until complete; `-n` refuses a false size of zero.
- `split` streams its input and caps `-a` at 32. A tool run with `VITEST` set
  in its environment no longer does nothing.
