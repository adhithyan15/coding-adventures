# build-tool: deps=python/test-bootstrap
cargo build --release
if [ -f target/release/libheap_native.so ]; then cp target/release/libheap_native.so src/heap_native/heap_native.so; elif [ -f target/release/libheap_native.dylib ]; then cp target/release/libheap_native.dylib src/heap_native/heap_native.so; elif [ -f target/release/heap_native.dll ]; then cp target/release/heap_native.dll src/heap_native/heap_native.pyd; fi
PYTHONPATH="src:../test-bootstrap/src" python3 tests/test_heap_native.py
