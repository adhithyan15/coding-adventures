# build-tool: deps=python/test-bootstrap
cargo build --release
if [ -f target/release/libimmutable_list_native.so ]; then cp target/release/libimmutable_list_native.so src/immutable_list_native/immutable_list_native.so; elif [ -f target/release/libimmutable_list_native.dylib ]; then cp target/release/libimmutable_list_native.dylib src/immutable_list_native/immutable_list_native.so; elif [ -f target/release/immutable_list_native.dll ]; then cp target/release/immutable_list_native.dll src/immutable_list_native/immutable_list_native.pyd; fi
PYTHONPATH="src:../test-bootstrap/src" python3 tests/test_list.py
