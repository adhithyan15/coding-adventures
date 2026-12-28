### [Unreleased] chmod accepts modes that start with a dash (#23066)

#### Fixed

- `chmod -x f`, `-rwx`, `-w,u+x` and the like were refused as unknown flags.
  They are modes, as in GNU: `-R`, `-c`, `-f`, `-v` stay options and `-r`
  removes read. A permission the umask left in place is reported (exit 1).
- Symbolic modes accept GNU's grammar: several actions per clause, copying
  (`g=u`) and octal after an operator (`+111`).
- `cp -R` works under a umask that removes the owner's read or search bit.
- The late-option refusal no longer suggests `--`.
