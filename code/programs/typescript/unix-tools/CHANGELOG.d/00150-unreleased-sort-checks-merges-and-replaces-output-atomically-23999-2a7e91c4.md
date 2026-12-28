### [Unreleased] `sort` checks, merges, and replaces `-o` atomically (#23999)

#### Fixed

- `sort -c` was accepted and ignored: it sorted and exited 0. It now checks the
  order without sorting, reports the first line out of order as
  `sort: FILE:LINE: disorder: line` (escaped) and exits 1.
- `sort -c -o FILE` rewrote `FILE`; it is now a usage error.
- `-m`, `-k` and `-t` were accepted and ignored. `-m` now merges inputs that
  are already in order; `-k` and `-t` select the parts of a line to compare.
- Input that was not UTF-8 had its bytes replaced with U+FFFD, permanently so
  under `-o`. Input and output are now byte for byte.
- A failed write could leave the `-o` file cut short. A new file, or a regular
  file of the caller's own with one name, is now written to a temporary file and renamed into
  place, with set-user-ID and set-group-ID cleared. Links, hard-linked files
  and devices, and other users' files, are still written in place, so that the
  kernel's protections (`fs.protected_regular` among them) apply. No name is resolved by `sort`
  itself, so `..` and symbolic links mean what they mean to the kernel.
- `-h` took time in the square of a long run of blanks or digits.

#### Added

- `-C`, the silent form of `-c`.

#### Changed

- Unreadable input, usage errors and failed output exit 2, as in GNU; 1 means
  only "out of order".
- Order is that of the C locale: by byte, folding only ASCII letters.
- Lines that tie are now compared whole, as a last resort, unless `-s` or `-u`
  is given, as in GNU.
- `SortFiles` is now `read(path): Buffer` and `replaceAtomically(path, data)`.
