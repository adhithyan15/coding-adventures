# build-tool: deps=python/test-bootstrap
cargo build --release
if [ -f target/release/libbitset_native.so ]; then cp target/release/libbitset_native.so src/bitset_native/bitset_native.so; elif [ -f target/release/libbitset_native.dylib ]; then cp target/release/libbitset_native.dylib src/bitset_native/bitset_native.so; elif [ -f target/release/bitset_native.dll ]; then cp target/release/bitset_native.dll src/bitset_native/bitset_native.pyd; fi
PYTHONPATH="src:../test-bootstrap/src" python3 tests/test_bitset.py
