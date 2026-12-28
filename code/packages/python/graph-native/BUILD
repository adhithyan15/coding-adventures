# build-tool: deps=python/test-bootstrap
cargo build --release
if [ -f target/release/libgraph_native.so ]; then cp target/release/libgraph_native.so src/graph_native/graph_native.so; elif [ -f target/release/libgraph_native.dylib ]; then cp target/release/libgraph_native.dylib src/graph_native/graph_native.so; elif [ -f target/release/graph_native.dll ]; then cp target/release/graph_native.dll src/graph_native/graph_native.pyd; fi
PYTHONPATH="src:../test-bootstrap/src" python3 tests/test_graph.py
