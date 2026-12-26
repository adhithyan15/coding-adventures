## Unreleased - review fixes

- Record bytes held on the stack are wiped on error paths too.
- `KeyRef`'s `Debug` shows the identifier only, never the check value.
- Add the RS-P42 case for an open that answers `sealed: false`.
- Document that replay entries are matched on the key's check value.
