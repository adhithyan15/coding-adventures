# build-tool: deps=python/test-bootstrap
cargo build --release
if [ -f target/release/libradix_tree_native.so ]; then cp target/release/libradix_tree_native.so src/radix_tree_native/radix_tree_native.so; elif [ -f target/release/libradix_tree_native.dylib ]; then cp target/release/libradix_tree_native.dylib src/radix_tree_native/radix_tree_native.so; elif [ -f target/release/radix_tree_native.dll ]; then cp target/release/radix_tree_native.dll src/radix_tree_native/radix_tree_native.pyd; fi
PYTHONPATH="src:../test-bootstrap/src" python3 tests/test_radix_tree_native.py
