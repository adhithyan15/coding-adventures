# build-tool: deps=python/test-bootstrap
cargo build --release
if [ -f target/release/libcommonmark_native.so ]; then cp target/release/libcommonmark_native.so src/commonmark_native/commonmark_native.so; elif [ -f target/release/libcommonmark_native.dylib ]; then cp target/release/libcommonmark_native.dylib src/commonmark_native/commonmark_native.so; elif [ -f target/release/commonmark_native.dll ]; then cp target/release/commonmark_native.dll src/commonmark_native/commonmark_native.pyd; fi
PYTHONPATH="src:../test-bootstrap/src" python3 tests/test_commonmark_native.py
