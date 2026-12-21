# build-tool: deps=python/test-bootstrap
cargo build --release
if [ -f target/release/libgf256_native.so ]; then cp target/release/libgf256_native.so src/gf256_native/gf256_native.so; elif [ -f target/release/libgf256_native.dylib ]; then cp target/release/libgf256_native.dylib src/gf256_native/gf256_native.so; elif [ -f target/release/gf256_native.dll ]; then cp target/release/gf256_native.dll src/gf256_native/gf256_native.pyd; fi
PYTHONPATH="src:../test-bootstrap/src" python3 tests/test_gf256_native.py
