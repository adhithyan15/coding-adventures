# needs-toolchain: python
python3 ../../../scripts/tests/test_board_vm_bluetooth_write_controls.py
python3 ../../../scripts/board_vm_bluetooth_write_controls.py
cargo test -p board-vm-bluetooth --features macos-no-radio-tests -- --nocapture
