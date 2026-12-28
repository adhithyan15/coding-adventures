# build-tool: deps=python/test-bootstrap
cargo build --release
if [ -f target/release/libtree_set_native.so ]; then cp target/release/libtree_set_native.so src/tree_set_native/tree_set_native.so; elif [ -f target/release/libtree_set_native.dylib ]; then cp target/release/libtree_set_native.dylib src/tree_set_native/tree_set_native.so; elif [ -f target/release/tree_set_native.dll ]; then cp target/release/tree_set_native.dll src/tree_set_native/tree_set_native.pyd; fi
PYTHONPATH="src:../test-bootstrap/src" python3 tests/test_tree_set_native.py
