## Unreleased — close's cleanup fails closed

- Security review (LOW): `bvm_close` ran its last cleanup as
  `cd DIR && i=0; while ...; read p < pid && kill -9 $p; read w < watchdog
  && kill $w`. `&&` binds only the first command to the `cd`, so when the
  private directory was gone (a tmp cleaner) the rest ran in the caller's
  working directory and killed whatever its `pid` and `watchdog` files named.
  It is now `cd DIR || exit 0; ...`.
- Every PID read from a file (in `bvm_close` and in the watchdog's `stop`) is
  used only if it is a plain number above 1: never empty, text, or negative
  (`kill -1` is every process the user owns).
- Test `lost-dir`: a lost session whose directory has vanished is closed from
  a directory holding `pid` and `watchdog` files that name a live process;
  the process must survive. Negative control: with `&&` it is killed.
