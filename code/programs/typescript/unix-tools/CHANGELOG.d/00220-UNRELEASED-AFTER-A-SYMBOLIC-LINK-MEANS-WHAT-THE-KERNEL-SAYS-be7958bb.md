### [Unreleased] `..` after a symbolic link means what the kernel says (#24031)

#### Fixed

- `realpath` and `tar -C` removed `..` from the text of a path before resolving
  links. With `l -> deep/sub`, `l/..` now means `deep`, as for GNU and the
  kernel; before, it meant the directory holding `l`. `realpath -s` still
  removes `..` textually.
- `realpath -m` resolves the existing part physically, as GNU does, including
  dangling links, and treats `..` as text only across missing names.
- `tar -c` archives what the kernel finds for names such as `l/../f`, and for
  `-C link .`. `tar -x -C` refuses a link that leads nowhere and a file used as
  a directory.
- `ln`, `diff -r`, `du` and `ls -l` joined names to a directory operand with
  `path.join`, which rewrote `l/..` in the same way.
- `ln -f` and `ln -sf` no longer destroy what they link from, as in
  `ln -f d/g d` or `ln -sf d/g d/.`: they refuse with "are the same file"
  before removing anything. Unlike GNU, they also refuse another hard link to
  the source, and `-s` reads the source from the destination's directory too.
  A hard link whose source is missing or is a directory is refused before the
  destination is removed.
- `tar -x -C` no longer lets `..` cancel a regular file that follows a missing
  name (`d/nope/../file/..`).
