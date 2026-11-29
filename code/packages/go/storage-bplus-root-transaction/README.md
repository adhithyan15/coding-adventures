# B+ root transaction

`Seed` and `Upsert` read and validate the persisted catalog/root state, reserve only zero allocation targets, and pass the complete ordered image plan to the Ready-epoch WAL commit. Planning refusals return a zero result without writes or barriers. After planning succeeds, the proposed root ID and exact lower WAL receipt remain visible even if commit reports an interrupted operation; callers must recover before reading the catalog after a lost acknowledgement.

The package is tested on an eight-byte sparse memory device with 64-byte data pages and 112-byte WAL slots. It covers seed, fitting edits, first split, restart/recovery, ordered images, and failed writes/barriers.

Run `sh BUILD` on Unix. `BUILD_windows` lists the direct Go commands for Windows.
