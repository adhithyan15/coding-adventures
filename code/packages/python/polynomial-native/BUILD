# build-tool: deps=python/test-bootstrap
cargo build --release
if [ -f target/release/libpolynomial_native.so ]; then cp target/release/libpolynomial_native.so src/polynomial_native/polynomial_native.so; elif [ -f target/release/libpolynomial_native.dylib ]; then cp target/release/libpolynomial_native.dylib src/polynomial_native/polynomial_native.so; elif [ -f target/release/polynomial_native.dll ]; then cp target/release/polynomial_native.dll src/polynomial_native/polynomial_native.pyd; fi
PYTHONPATH="src:../test-bootstrap/src" python3 tests/test_polynomial_native.py
