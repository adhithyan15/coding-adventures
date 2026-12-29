## Unreleased — sync and console moved to board-vm-serial

- `board_vm_session::{sync, console}` are now re-exports of the same modules
  in `board-vm-serial`; `SerialLine` moved there too. No behaviour changes.
