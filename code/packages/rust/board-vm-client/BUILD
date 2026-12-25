# needs-toolchain: python
cargo test --locked -p board-vm-client -- --nocapture
cargo test --locked --release -p board-vm-client -- --nocapture
cargo clippy --locked -p board-vm-client --all-targets -- -D warnings -D unknown-lints
python3 -I -B ../../../scripts/tests/test_board_vm_client_reset_controls.py
python3 -I -B ../../../scripts/tests/test_board_vm_client_reset_metadata.py
python3 -I -B ../../../scripts/board_vm_client_reset_controls.py
