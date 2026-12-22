# build-tool: deps=python/test-bootstrap
cargo build --release
if [ -f target/release/libfenwick_tree_native.so ]; then cp target/release/libfenwick_tree_native.so src/fenwick_tree_native/fenwick_tree_native.so; elif [ -f target/release/libfenwick_tree_native.dylib ]; then cp target/release/libfenwick_tree_native.dylib src/fenwick_tree_native/fenwick_tree_native.so; elif [ -f target/release/fenwick_tree_native.dll ]; then cp target/release/fenwick_tree_native.dll src/fenwick_tree_native/fenwick_tree_native.pyd; fi
PYTHONPATH="src:../test-bootstrap/src" python3 tests/test_fenwick_tree_native.py
