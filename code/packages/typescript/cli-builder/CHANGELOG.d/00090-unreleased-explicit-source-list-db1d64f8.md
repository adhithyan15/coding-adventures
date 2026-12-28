## Unreleased - explicit source list

- `tsconfig.json` names every source file under `"files"` instead of a glob,
  and `BUILD` fails on an orphan or a missing file.
- Interim: the package's Kiln change-log declarations take the list over when it
  joins Kiln (KILN22 slice 2 onward), with tombstones for removed files.
