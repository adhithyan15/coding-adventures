# The tests arm deliberate panics, so they run on a build with the panic-probe
# feature. That library must not outlive them, passing or not: a trap deletes
# it. (Each line is its own shell, so it is all one line.) Then the release
# build, and the check of what is left.
trap 'rm -f target/release/libboard_vm_native.so target/release/libboard_vm_native.dylib target/release/board_vm_native.dll' EXIT; trap 'exit 130' INT TERM; cargo build --release --features panic-probe && (cd tests && busted . --verbose --pattern=test_)
cargo build --release
lua tests/check_release.lua "$(ls target/release/libboard_vm_native.dylib target/release/libboard_vm_native.so target/release/board_vm_native.dll 2>/dev/null | head -1)"
