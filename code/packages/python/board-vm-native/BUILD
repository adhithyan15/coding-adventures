# build-tool: deps=python/test-bootstrap
cargo build --release --features panic-probe
if [ -f target/release/libboard_vm_native.so ]; then cp target/release/libboard_vm_native.so src/board_vm_native/board_vm_native.so; elif [ -f target/release/libboard_vm_native.dylib ]; then cp target/release/libboard_vm_native.dylib src/board_vm_native/board_vm_native.so; elif [ -f target/release/board_vm_native.dll ]; then cp target/release/board_vm_native.dll src/board_vm_native/board_vm_native.pyd; else echo "no release library to copy" >&2; exit 1; fi
PYTHONPATH="src:../test-bootstrap/src" python3 tests/test_board_vm_native.py
PYTHONPATH="src:../test-bootstrap/src:tests" python3 tests/test_serial_and_program.py
PYTHONPATH="src:../test-bootstrap/src" python3 tests/test_sim.py
PYTHONPATH="src:../test-bootstrap/src" python3 tests/test_refusals.py
PYTHONPATH="src:../test-bootstrap/src" python3 tests/test_reset_vm.py
PYTHONPATH="src:../test-bootstrap/src" python3 tests/check_controls.py
PYTHONPATH="src:../test-bootstrap/src" python3 tests/check_release_control.py
cargo build --release
if [ -f target/release/libboard_vm_native.so ]; then cp target/release/libboard_vm_native.so src/board_vm_native/board_vm_native.so; elif [ -f target/release/libboard_vm_native.dylib ]; then cp target/release/libboard_vm_native.dylib src/board_vm_native/board_vm_native.so; elif [ -f target/release/board_vm_native.dll ]; then cp target/release/board_vm_native.dll src/board_vm_native/board_vm_native.pyd; else echo "no release library to copy" >&2; exit 1; fi
PYTHONPATH="src:../test-bootstrap/src" python3 tests/check_release.py
