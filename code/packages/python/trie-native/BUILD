# build-tool: deps=python/test-bootstrap
cargo build --release
if [ -f target/release/libtrie_native.so ]; then cp target/release/libtrie_native.so src/trie_native/trie_native.so; elif [ -f target/release/libtrie_native.dylib ]; then cp target/release/libtrie_native.dylib src/trie_native/trie_native.so; elif [ -f target/release/trie_native.dll ]; then cp target/release/trie_native.dll src/trie_native/trie_native.pyd; fi
PYTHONPATH="src:../test-bootstrap/src" python3 tests/test_trie_native.py
